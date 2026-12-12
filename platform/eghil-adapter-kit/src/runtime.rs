//! Managed adapter operation runtime (`KF12.03` / `KF12.05`).
//!
//! This is the single execution boundary that composes the manifest's operation
//! contract with lifecycle readiness, caller/operation deadlines, bounded
//! concurrency, circuit-breaker admission, retry policy and retry budget.
//! Provider adapters should call this boundary rather than independently
//! reimplementing retry or admission behavior.
//!
//! The runtime is deliberately provider-agnostic. It does not make a provider
//! operation idempotent, infer error classifications, or reconcile an
//! ambiguous external effect. The adapter must classify provider outcomes and
//! the caller must handle `ReconciliationRequired` using its durable intent.

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant as StdInstant};

use eghil_foundation::AppError;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::time::{sleep_until, Instant};

use crate::contract::{CancellationGuarantee, OperationSemantics, RetrySafety};
use crate::lifecycle::{
    AdapterLifecycleController, AdapterState, DrainReport, HealthReport, LifecycleDeadlines,
};
use crate::manifest::AdapterManifest;
use crate::resilience::{
    BreakerPermit, Bulkhead, BulkheadPermit, CircuitBreaker, RetryBudget, RetryDecision,
    RetryDenial, RetryPolicy,
};

const MAX_IDEMPOTENCY_KEY_BYTES: usize = 256;

/// Metadata passed to the provider closure for each execution attempt.
///
/// Idempotency material is redacted from Debug. Do not add tenant, resource,
/// payload or credential material to this type or to runtime events.
#[derive(Clone)]
pub struct AttemptContext {
    pub adapter_id: Arc<str>,
    pub operation: Arc<str>,
    pub attempt: u32,
    idempotency_key: Option<Arc<str>>,
}

impl AttemptContext {
    pub fn idempotency_key(&self) -> Option<&str> {
        self.idempotency_key.as_deref()
    }
}

impl fmt::Debug for AttemptContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttemptContext")
            .field("adapter_id", &self.adapter_id)
            .field("operation", &self.operation)
            .field("attempt", &self.attempt)
            .field(
                "idempotency_key",
                &self.idempotency_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// Provider error classification required by the shared retry boundary.
///
/// `retryable` alone is insufficient: a timeout after provider acceptance may
/// have an unknown outcome and must not be replayed blindly. `breaker_failure`
/// separates dependency-health failures from operation-level rejections such
/// as validation or authorization errors.
pub struct OperationFailure {
    pub error: AppError,
    pub retryable: bool,
    pub ambiguous_outcome: bool,
    pub breaker_failure: bool,
}

impl fmt::Debug for OperationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // AppError carries process-local internal/meta fields. Never forward
        // its Debug representation into provider logs or diagnostics.
        f.debug_struct("OperationFailure")
            .field("error_category", &self.error.category)
            .field("retryable", &self.retryable)
            .field("ambiguous_outcome", &self.ambiguous_outcome)
            .field("breaker_failure", &self.breaker_failure)
            .finish()
    }
}

impl OperationFailure {
    pub fn new(
        error: AppError,
        retryable: bool,
        ambiguous_outcome: bool,
        breaker_failure: bool,
    ) -> Self {
        Self {
            error,
            retryable,
            ambiguous_outcome,
            breaker_failure,
        }
    }

    pub fn permanent(error: AppError) -> Self {
        Self::new(error, false, false, false)
    }

    pub fn transient(error: AppError) -> Self {
        Self::new(error, true, false, true)
    }

    pub fn ambiguous(error: AppError) -> Self {
        Self::new(error, true, true, true)
    }
}

/// Reconciliation is an explicit hand-off, not an automatic retry.
pub enum AdapterExecutionError {
    Configuration(AppError),
    AdapterNotReady(AdapterState),
    AdmissionClosed,
    UnknownOperation(String),
    InvalidIdempotencyKey,
    MissingIdempotencyKey,
    CallerOrOperationDeadlineExceeded,
    CircuitOpen,
    BulkheadSaturated,
    RetryDenied {
        reason: RetryDenial,
        cause: AppError,
    },
    ReconciliationRequired {
        operation: String,
        cause: AppError,
    },
    Operation(AppError),
}

impl fmt::Debug for AdapterExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration(error) => f
                .debug_tuple("Configuration")
                .field(&error.category)
                .finish(),
            Self::AdapterNotReady(state) => f.debug_tuple("AdapterNotReady").field(state).finish(),
            Self::AdmissionClosed => f.write_str("AdmissionClosed"),
            Self::UnknownOperation(_) => f.write_str("UnknownOperation"),
            Self::InvalidIdempotencyKey => f.write_str("InvalidIdempotencyKey"),
            Self::MissingIdempotencyKey => f.write_str("MissingIdempotencyKey"),
            Self::CallerOrOperationDeadlineExceeded => {
                f.write_str("CallerOrOperationDeadlineExceeded")
            }
            Self::CircuitOpen => f.write_str("CircuitOpen"),
            Self::BulkheadSaturated => f.write_str("BulkheadSaturated"),
            Self::RetryDenied { reason, cause } => f
                .debug_struct("RetryDenied")
                .field("reason", reason)
                .field("cause_category", &cause.category)
                .finish(),
            Self::ReconciliationRequired { operation, cause } => f
                .debug_struct("ReconciliationRequired")
                .field("operation", operation)
                .field("cause_category", &cause.category)
                .finish(),
            Self::Operation(error) => f
                .debug_struct("Operation")
                .field("cause_category", &error.category)
                .finish(),
        }
    }
}

impl fmt::Display for AdapterExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Error messages and `public_message` can be influenced by upstream
        // code. Expose only stable codes and bounded identifiers here; detailed
        // diagnostics belong in a separately reviewed, redacted logging path.
        match self {
            Self::Configuration(_) => f.write_str("adapter runtime configuration failed"),
            Self::AdapterNotReady(state) => write!(f, "adapter is not ready (state: {state:?})"),
            Self::AdmissionClosed => f.write_str("adapter is not accepting new operations"),
            Self::UnknownOperation(_) => f.write_str("adapter operation is not declared"),
            Self::InvalidIdempotencyKey => f.write_str("adapter idempotency key is invalid"),
            Self::MissingIdempotencyKey => {
                f.write_str("adapter operation requires an idempotency key")
            }
            Self::CallerOrOperationDeadlineExceeded => {
                f.write_str("adapter operation deadline exceeded")
            }
            Self::CircuitOpen => f.write_str("adapter circuit breaker rejected the operation"),
            Self::BulkheadSaturated => f.write_str("adapter concurrency limit is saturated"),
            Self::RetryDenied { reason, cause } => write!(
                f,
                "adapter retry denied ({reason:?}, category {:?})",
                cause.category
            ),
            Self::ReconciliationRequired { operation, cause } => write!(
                f,
                "adapter operation '{operation}' requires outcome reconciliation (category {:?})",
                cause.category
            ),
            Self::Operation(error) => write!(
                f,
                "adapter operation failed (category {:?})",
                error.category
            ),
        }
    }
}

impl std::error::Error for AdapterExecutionError {}

/// Low-cardinality runtime event kinds. No request, tenant, resource, key,
/// payload, endpoint, credential or raw provider error is included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterRuntimeEventKind {
    AttemptStarted,
    AttemptSucceeded {
        elapsed_ms: u64,
    },
    AttemptFailed {
        elapsed_ms: u64,
        retryable: bool,
        ambiguous_outcome: bool,
    },
    RetryScheduled {
        delay_ms: u64,
    },
    ReconciliationRequired,
    Rejected(AdapterRuntimeRejection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterRuntimeRejection {
    NotReady,
    AdmissionClosed,
    InvalidIdempotencyKey,
    MissingIdempotencyKey,
    CallerOrOperationDeadlineExceeded,
    CircuitOpen,
    BulkheadSaturated,
    RetryBudgetExhausted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterRuntimeEvent {
    pub adapter_id: Arc<str>,
    pub operation: Arc<str>,
    pub attempt: u32,
    pub kind: AdapterRuntimeEventKind,
}

/// Implementations must be non-blocking and must not panic. Metric labels must
/// use only adapter_id, operation and event kind; never attach tenant/key IDs.
pub trait AdapterRuntimeObserver: Send + Sync + 'static {
    fn observe(&self, event: AdapterRuntimeEvent);
}

struct NoopObserver;
impl AdapterRuntimeObserver for NoopObserver {
    fn observe(&self, _event: AdapterRuntimeEvent) {}
}

/// Ensures a breaker permit is completed even when the calling task is
/// cancelled or panics while a provider future is in flight. An abandoned
/// half-open probe therefore cannot permanently wedge the breaker.
struct BreakerExecutionGuard {
    breaker: Arc<CircuitBreaker>,
    permit: Option<BreakerPermit>,
}

impl BreakerExecutionGuard {
    fn new(breaker: Arc<CircuitBreaker>, permit: BreakerPermit) -> Self {
        Self {
            breaker,
            permit: Some(permit),
        }
    }

    fn success(&mut self) {
        if let Some(permit) = self.permit.take() {
            self.breaker.record_success(permit);
        }
    }

    fn failure(&mut self) {
        if let Some(permit) = self.permit.take() {
            self.breaker.record_failure(permit);
        }
    }
}

impl Drop for BreakerExecutionGuard {
    fn drop(&mut self) {
        // Cancellation/panic while the call is outstanding is conservatively
        // treated as dependency failure. The side-effect outcome may still be
        // ambiguous; durable reconciliation remains the caller's obligation.
        self.failure();
    }
}

#[derive(Default)]
struct AdmissionState {
    accepting: bool,
    in_flight: usize,
}

/// Atomic lifecycle admission gate. Closing admission and acquiring an
/// operation lease use the same mutex, so drain cannot race a stale Ready
/// check and admit new work after shutdown has begun.
struct OperationAdmissionGate {
    state: StdMutex<AdmissionState>,
    changed: Notify,
}

impl OperationAdmissionGate {
    fn new() -> Self {
        Self {
            state: StdMutex::new(AdmissionState::default()),
            changed: Notify::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, AdmissionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn open(&self) {
        self.lock().accepting = true;
    }

    fn close(&self) {
        self.lock().accepting = false;
    }

    /// Only the admission tests poll this; production callers observe closure
    /// through `try_enter` returning `None`. Gated to test builds so the release
    /// binary carries no dead accessor.
    #[cfg(test)]
    fn is_accepting(&self) -> bool {
        self.lock().accepting
    }

    fn in_flight(&self) -> usize {
        self.lock().in_flight
    }

    fn try_enter(self: &Arc<Self>) -> Option<OperationAdmissionPermit> {
        let mut state = self.lock();
        if !state.accepting {
            return None;
        }
        state.in_flight = state.in_flight.checked_add(1)?;
        Some(OperationAdmissionPermit {
            gate: Arc::clone(self),
        })
    }

    async fn wait_until_idle(&self) {
        loop {
            // Register before inspecting the count so a concurrent final
            // release cannot be missed between the check and await.
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.in_flight() == 0 {
                return;
            }
            notified.await;
        }
    }
}

struct OperationAdmissionPermit {
    gate: Arc<OperationAdmissionGate>,
}

impl Drop for OperationAdmissionPermit {
    fn drop(&mut self) {
        let became_idle = {
            let mut state = self.gate.lock();
            debug_assert!(
                state.in_flight > 0,
                "operation admission lease released more than once"
            );
            state.in_flight = state.in_flight.saturating_sub(1);
            state.in_flight == 0
        };
        if became_idle {
            self.gate.changed.notify_waiters();
        }
    }
}

/// Shared runtime for one configured adapter instance. Clones share the same
/// retry budget, breaker, bulkhead and lifecycle admission gate; creating a
/// runtime per request defeats those protections and is intentionally unsupported.
#[derive(Clone)]
pub struct AdapterOperationRuntime {
    adapter_id: Arc<str>,
    operations: Arc<BTreeMap<String, OperationSemantics>>,
    lifecycle: Arc<AdapterLifecycleController>,
    lifecycle_operation: Arc<AsyncMutex<()>>,
    admission: Arc<OperationAdmissionGate>,
    retry_policy: RetryPolicy,
    retry_budget: Option<Arc<RetryBudget>>,
    breaker: Arc<CircuitBreaker>,
    bulkhead: Arc<Bulkhead>,
    observer: Arc<dyn AdapterRuntimeObserver>,
}

impl AdapterOperationRuntime {
    /// Builds runtime controls from the exact validated manifest. The supplied
    /// lifecycle controller must have deadlines derived from that same manifest.
    pub fn from_manifest(
        manifest: &AdapterManifest,
        lifecycle: Arc<AdapterLifecycleController>,
    ) -> Result<Self, AdapterExecutionError> {
        manifest
            .validate()
            .map_err(AdapterExecutionError::Configuration)?;
        if manifest.schema_version != "2" {
            return Err(AdapterExecutionError::Configuration(AppError::validation(
                "managed adapter runtime requires capability manifest schema v2",
            )));
        }
        let declared_deadlines = LifecycleDeadlines::from_manifest(&manifest.lifecycle)
            .map_err(AdapterExecutionError::Configuration)?;
        if lifecycle.deadlines() != declared_deadlines {
            return Err(AdapterExecutionError::Configuration(AppError::validation(
                "lifecycle controller deadlines do not match the adapter manifest",
            )));
        }
        let resilience = manifest.resilience.as_ref().ok_or_else(|| {
            AdapterExecutionError::Configuration(AppError::validation(
                "managed adapter runtime requires a resilience contract",
            ))
        })?;
        let retry_policy =
            RetryPolicy::from_spec(resilience).map_err(AdapterExecutionError::Configuration)?;
        let retry_budget =
            RetryBudget::from_spec(resilience).map_err(AdapterExecutionError::Configuration)?;
        let breaker =
            CircuitBreaker::from_spec(resilience).map_err(AdapterExecutionError::Configuration)?;
        let bulkhead =
            Bulkhead::from_spec(resilience).map_err(AdapterExecutionError::Configuration)?;

        Ok(Self {
            adapter_id: Arc::from(manifest.adapter.id.as_str()),
            operations: Arc::new(manifest.operations.clone()),
            lifecycle,
            lifecycle_operation: Arc::new(AsyncMutex::new(())),
            admission: Arc::new(OperationAdmissionGate::new()),
            retry_policy,
            retry_budget,
            breaker: Arc::new(breaker),
            bulkhead: Arc::new(bulkhead),
            observer: Arc::new(NoopObserver),
        })
    }

    /// Installs an observer shared by clones made from the returned runtime.
    /// The observer is invoked on the operation path, so it must be fast,
    /// bounded and panic-free.
    pub fn with_observer(mut self, observer: Arc<dyn AdapterRuntimeObserver>) -> Self {
        self.observer = observer;
        self
    }

    pub fn adapter_id(&self) -> &str {
        &self.adapter_id
    }
    pub fn state(&self) -> AdapterState {
        self.lifecycle.state()
    }

    pub async fn configure(&self) -> Result<(), AppError> {
        let _lifecycle = self.lifecycle_operation.lock().await;
        self.lifecycle.configure().await
    }

    pub async fn start(&self) -> Result<HealthReport, AppError> {
        let _lifecycle = self.lifecycle_operation.lock().await;
        let result = self.lifecycle.start().await;
        if result.is_ok() && self.lifecycle.state() == AdapterState::Ready {
            self.admission.open();
        } else {
            self.admission.close();
        }
        result
    }

    pub async fn health(&self) -> Result<HealthReport, AppError> {
        let _lifecycle = self.lifecycle_operation.lock().await;
        let result = self.lifecycle.health().await;
        if result.is_ok() && self.lifecycle.state() == AdapterState::Ready {
            self.admission.open();
        } else {
            self.admission.close();
        }
        result
    }

    /// Stops new admissions atomically, waits for all previously admitted
    /// operations, then asks the provider lifecycle to drain within the same
    /// manifest drain deadline. A timeout leaves admission closed (fail-closed)
    /// so the caller can retry shutdown without accepting more work.
    pub async fn drain(&self) -> Result<DrainReport, AppError> {
        let _lifecycle = self.lifecycle_operation.lock().await;
        self.admission.close();
        let deadline = Instant::now() + self.lifecycle.deadlines().drain;
        tokio::time::timeout_at(deadline, self.admission.wait_until_idle())
            .await
            .map_err(|_| AppError::timeout())?;
        if self.lifecycle.state() == AdapterState::Drained {
            return Ok(DrainReport {
                in_flight_at_start: 0,
                completed: 0,
                timed_out: false,
            });
        }
        tokio::time::timeout_at(deadline, self.lifecycle.drain())
            .await
            .map_err(|_| AppError::timeout())?
    }

    /// Closes admission, drains accepted work and the provider, then closes
    /// resources. This is the host-supervisor shutdown path; it is safe before
    /// start and retries a previously interrupted/failed drain.
    pub async fn close(&self) -> Result<(), AppError> {
        let _lifecycle = self.lifecycle_operation.lock().await;
        self.admission.close();
        let deadline = Instant::now() + self.lifecycle.deadlines().drain;
        tokio::time::timeout_at(deadline, self.admission.wait_until_idle())
            .await
            .map_err(|_| AppError::timeout())?;
        if self.lifecycle.requires_drain_before_close() {
            tokio::time::timeout_at(deadline, self.lifecycle.drain())
                .await
                .map_err(|_| AppError::timeout())??;
        }
        self.lifecycle.close().await
    }

    fn emit(&self, operation: &Arc<str>, attempt: u32, kind: AdapterRuntimeEventKind) {
        self.observer.observe(AdapterRuntimeEvent {
            adapter_id: Arc::clone(&self.adapter_id),
            operation: Arc::clone(operation),
            attempt,
            kind,
        });
    }

    /// Executes one declared operation under the manifest's semantic contract.
    ///
    /// The operation deadline is the minimum of the caller's absolute deadline
    /// and the manifest timeout. The timeout covers all attempts and backoff,
    /// not each attempt independently. Retryable provider failures are retried
    /// only when the operation contract permits it and the shared retry budget
    /// admits another attempt. Ambiguous outcomes are never blindly retried.
    pub async fn execute<T, F, Fut>(
        &self,
        operation: &str,
        idempotency_key: Option<&str>,
        caller_deadline: Instant,
        mut invoke: F,
    ) -> Result<T, AdapterExecutionError>
    where
        T: Send,
        F: FnMut(AttemptContext) -> Fut + Send,
        Fut: Future<Output = Result<T, OperationFailure>> + Send,
    {
        if !valid_operation_identifier(operation) {
            return Err(AdapterExecutionError::UnknownOperation(
                operation.chars().take(64).collect(),
            ));
        }
        let semantics = self
            .operations
            .get(operation)
            .or_else(|| self.operations.get("default"))
            .ok_or_else(|| AdapterExecutionError::UnknownOperation(operation.to_string()))?;
        let operation_label: Arc<str> = Arc::from(if self.operations.contains_key(operation) {
            operation
        } else {
            "default"
        });
        let key = match idempotency_key {
            Some(value) if valid_idempotency_key(value) => Some(Arc::<str>::from(value)),
            Some(_) => {
                self.emit(
                    &operation_label,
                    0,
                    AdapterRuntimeEventKind::Rejected(
                        AdapterRuntimeRejection::InvalidIdempotencyKey,
                    ),
                );
                return Err(AdapterExecutionError::InvalidIdempotencyKey);
            }
            None => None,
        };
        if matches!(
            semantics.retry_safety,
            RetrySafety::IdempotencyKeyRequired | RetrySafety::ReconcileAfterAmbiguous
        ) && key.is_none()
        {
            self.emit(
                &operation_label,
                0,
                AdapterRuntimeEventKind::Rejected(AdapterRuntimeRejection::MissingIdempotencyKey),
            );
            return Err(AdapterExecutionError::MissingIdempotencyKey);
        }

        // This lease is the authoritative readiness/admission decision. It is
        // acquired atomically with the drain gate, unlike a state check that
        // can race a subsequent lifecycle transition.
        let _admission = match self.admission.try_enter() {
            Some(permit) => permit,
            None => {
                let state = self.lifecycle.state();
                if state != AdapterState::Ready {
                    self.emit(
                        &operation_label,
                        0,
                        AdapterRuntimeEventKind::Rejected(AdapterRuntimeRejection::NotReady),
                    );
                    return Err(AdapterExecutionError::AdapterNotReady(state));
                }
                self.emit(
                    &operation_label,
                    0,
                    AdapterRuntimeEventKind::Rejected(AdapterRuntimeRejection::AdmissionClosed),
                );
                return Err(AdapterExecutionError::AdmissionClosed);
            }
        };

        let started = Instant::now();
        let operation_deadline =
            (started + Duration::from_millis(semantics.timeout_ms)).min(caller_deadline);
        if operation_deadline <= started {
            self.emit(
                &operation_label,
                0,
                AdapterRuntimeEventKind::Rejected(
                    AdapterRuntimeRejection::CallerOrOperationDeadlineExceeded,
                ),
            );
            return Err(AdapterExecutionError::CallerOrOperationDeadlineExceeded);
        }

        let mut attempt = 1u32;
        let mut retry_started: Option<StdInstant> = None;
        loop {
            if Instant::now() >= operation_deadline {
                self.emit(
                    &operation_label,
                    attempt,
                    AdapterRuntimeEventKind::Rejected(
                        AdapterRuntimeRejection::CallerOrOperationDeadlineExceeded,
                    ),
                );
                return Err(AdapterExecutionError::CallerOrOperationDeadlineExceeded);
            }

            // Acquire the bounded concurrency permit before breaker admission.
            // If the breaker is open, the permit is immediately released.
            let bulkhead_permit: BulkheadPermit = self.bulkhead.try_acquire().map_err(|_| {
                self.emit(
                    &operation_label,
                    attempt,
                    AdapterRuntimeEventKind::Rejected(AdapterRuntimeRejection::BulkheadSaturated),
                );
                AdapterExecutionError::BulkheadSaturated
            })?;
            let breaker_permit = self.breaker.try_acquire().map_err(|_| {
                self.emit(
                    &operation_label,
                    attempt,
                    AdapterRuntimeEventKind::Rejected(AdapterRuntimeRejection::CircuitOpen),
                );
                AdapterExecutionError::CircuitOpen
            })?;
            let mut breaker_guard =
                BreakerExecutionGuard::new(Arc::clone(&self.breaker), breaker_permit);
            self.emit(
                &operation_label,
                attempt,
                AdapterRuntimeEventKind::AttemptStarted,
            );
            let attempt_started = StdInstant::now();
            let context = AttemptContext {
                adapter_id: Arc::clone(&self.adapter_id),
                operation: Arc::clone(&operation_label),
                attempt,
                idempotency_key: key.clone(),
            };

            let result = tokio::time::timeout_at(operation_deadline, invoke(context)).await;
            let failure = match result {
                Ok(Ok(value)) => {
                    breaker_guard.success();
                    self.emit(
                        &operation_label,
                        attempt,
                        AdapterRuntimeEventKind::AttemptSucceeded {
                            elapsed_ms: elapsed_millis(attempt_started),
                        },
                    );
                    drop(bulkhead_permit);
                    return Ok(value);
                }
                Ok(Err(failure)) => failure,
                Err(_) => OperationFailure::new(
                    AppError::timeout(),
                    true,
                    !matches!(
                        semantics.cancellation,
                        CancellationGuarantee::BeforeCommit | CancellationGuarantee::NotApplicable
                    ),
                    true,
                ),
            };

            if failure.breaker_failure {
                breaker_guard.failure();
            } else {
                // A provider response (including a permanent rejection) proves
                // the dependency is reachable and releases a half-open probe.
                breaker_guard.success();
            }
            self.emit(
                &operation_label,
                attempt,
                AdapterRuntimeEventKind::AttemptFailed {
                    elapsed_ms: elapsed_millis(attempt_started),
                    retryable: failure.retryable,
                    ambiguous_outcome: failure.ambiguous_outcome,
                },
            );
            drop(bulkhead_permit);

            let retry_elapsed = retry_started
                .map(|instant| instant.elapsed())
                .unwrap_or(Duration::ZERO);
            match self.retry_policy.decide(
                semantics,
                attempt,
                failure.retryable,
                failure.ambiguous_outcome,
                key.is_some(),
                retry_elapsed,
            ) {
                RetryDecision::ReconcileFirst => {
                    self.emit(
                        &operation_label,
                        attempt,
                        AdapterRuntimeEventKind::ReconciliationRequired,
                    );
                    return Err(AdapterExecutionError::ReconciliationRequired {
                        operation: operation_label.to_string(),
                        cause: failure.error,
                    });
                }
                RetryDecision::Refuse(reason) => {
                    return Err(AdapterExecutionError::RetryDenied {
                        reason,
                        cause: failure.error,
                    });
                }
                RetryDecision::RetryAfter(delay) => {
                    let retry_start = *retry_started.get_or_insert_with(StdInstant::now);
                    let elapsed = retry_start.elapsed();
                    if elapsed.saturating_add(delay) > self.retry_policy.total_retry_budget {
                        return Err(AdapterExecutionError::RetryDenied {
                            reason: RetryDenial::BudgetExhausted,
                            cause: failure.error,
                        });
                    }
                    let wake_at = Instant::now() + delay;
                    if wake_at >= operation_deadline {
                        self.emit(
                            &operation_label,
                            attempt,
                            AdapterRuntimeEventKind::Rejected(
                                AdapterRuntimeRejection::CallerOrOperationDeadlineExceeded,
                            ),
                        );
                        return Err(AdapterExecutionError::CallerOrOperationDeadlineExceeded);
                    }
                    if let Some(budget) = self.retry_budget.as_ref() {
                        if !budget.try_take() {
                            self.emit(
                                &operation_label,
                                attempt,
                                AdapterRuntimeEventKind::Rejected(
                                    AdapterRuntimeRejection::RetryBudgetExhausted,
                                ),
                            );
                            return Err(AdapterExecutionError::RetryDenied {
                                reason: RetryDenial::BudgetExhausted,
                                cause: failure.error,
                            });
                        }
                    } else {
                        // A manifest permitting multiple attempts must always
                        // have a non-zero shared process-local retry budget.
                        return Err(AdapterExecutionError::Configuration(AppError::validation(
                            "retryable adapter operation has no configured retry budget",
                        )));
                    }
                    self.emit(
                        &operation_label,
                        attempt,
                        AdapterRuntimeEventKind::RetryScheduled {
                            delay_ms: delay.as_millis().min(u64::MAX as u128) as u64,
                        },
                    );
                    sleep_until(wake_at).await;
                    attempt = attempt.saturating_add(1);
                }
            }
        }
    }
}

fn valid_operation_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn valid_idempotency_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_IDEMPOTENCY_KEY_BYTES
        && !value.bytes().any(|byte| byte.is_ascii_control())
        && value.trim() == value
}

fn elapsed_millis(started: StdInstant) -> u64 {
    started.elapsed().as_millis().min(u64::MAX as u128) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::{AdapterLifecycle, HealthStatus, ReadinessReport};
    use eghil_foundation::futures::BoxFuture;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeLifecycle;

    impl AdapterLifecycle for FakeLifecycle {
        fn validate_config(&self) -> Result<(), AppError> {
            Ok(())
        }
        fn start(&self) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async { Ok(()) })
        }
        fn readiness(&self) -> BoxFuture<'_, Result<ReadinessReport, AppError>> {
            Box::pin(async {
                Ok(ReadinessReport {
                    ready: true,
                    reason_code: None,
                })
            })
        }
        fn health(&self) -> BoxFuture<'_, Result<HealthReport, AppError>> {
            Box::pin(async {
                Ok(HealthReport {
                    status: HealthStatus::Healthy,
                    dependency_status: BTreeMap::new(),
                    reason_codes: vec![],
                    latency_ms: Some(0),
                })
            })
        }
        fn drain(&self, _timeout: Duration) -> BoxFuture<'_, Result<DrainReport, AppError>> {
            Box::pin(async {
                Ok(DrainReport {
                    in_flight_at_start: 0,
                    completed: 0,
                    timed_out: false,
                })
            })
        }
        fn close(&self) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn runtime(manifest_path: &str) -> (AdapterOperationRuntime, Arc<AdapterLifecycleController>) {
        runtime_with(manifest_path, |_| {})
    }

    fn runtime_with(
        manifest_path: &str,
        configure_manifest: impl FnOnce(&mut AdapterManifest),
    ) -> (AdapterOperationRuntime, Arc<AdapterLifecycleController>) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let raw = std::fs::read_to_string(root.join(manifest_path)).unwrap();
        let mut manifest = AdapterManifest::parse_toml(&raw).unwrap();
        if let Some(resilience) = manifest.resilience.as_mut() {
            resilience.initial_backoff_ms = 0;
            resilience.max_backoff_ms = 0;
        }
        configure_manifest(&mut manifest);
        let deadlines = LifecycleDeadlines::from_manifest(&manifest.lifecycle).unwrap();
        let lifecycle = Arc::new(AdapterLifecycleController::new(
            Arc::new(FakeLifecycle),
            deadlines,
        ));
        let runtime =
            AdapterOperationRuntime::from_manifest(&manifest, Arc::clone(&lifecycle)).unwrap();
        (runtime, lifecycle)
    }

    async fn ready(runtime: &AdapterOperationRuntime) {
        runtime.configure().await.unwrap();
        runtime.start().await.unwrap();
    }

    #[tokio::test]
    async fn operation_is_rejected_until_lifecycle_is_ready() {
        let (runtime, _) = runtime("adapters/eghil-persistence-postgres/adapter.toml");
        let calls = AtomicUsize::new(0);
        let result = runtime
            .execute(
                "read",
                None,
                Instant::now() + Duration::from_secs(1),
                |_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Ok::<_, OperationFailure>(()) }
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(AdapterExecutionError::AdapterNotReady(_))
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn safe_read_retries_within_shared_budget_then_succeeds() {
        let (runtime, _) = runtime("adapters/eghil-persistence-postgres/adapter.toml");
        ready(&runtime).await;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let value = runtime
            .execute(
                "read",
                None,
                Instant::now() + Duration::from_secs(3),
                move |_| {
                    let call = seen.fetch_add(1, Ordering::SeqCst) + 1;
                    async move {
                        if call < 3 {
                            Err(OperationFailure::transient(AppError::external(
                                "test-provider",
                                "temporary outage",
                            )))
                        } else {
                            Ok(42usize)
                        }
                    }
                },
            )
            .await
            .unwrap();
        assert_eq!(value, 42);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn ambiguous_non_idempotent_write_is_not_retried() {
        let (runtime, _) = runtime_with("adapters/eghil-storage-s3/adapter.toml", |manifest| {
            let resilience = manifest.resilience.as_mut().unwrap();
            resilience.max_attempts = 3;
            resilience.retry_budget_per_minute = 2;
            resilience.total_retry_budget_ms = 1000;
        });
        ready(&runtime).await;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let result = runtime
            .execute(
                "put",
                None,
                Instant::now() + Duration::from_secs(2),
                move |_| {
                    seen.fetch_add(1, Ordering::SeqCst);
                    async { Err::<(), _>(OperationFailure::ambiguous(AppError::timeout())) }
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(AdapterExecutionError::RetryDenied {
                reason: RetryDenial::AmbiguousOutcome,
                ..
            })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn caller_key_is_required_before_side_effect_for_keyed_operations() {
        let (runtime, _) = runtime_with(
            "adapters/eghil-persistence-postgres/adapter.toml",
            |manifest| {
                manifest.operations.get_mut("write").unwrap().retry_safety =
                    RetrySafety::IdempotencyKeyRequired;
            },
        );
        ready(&runtime).await;
        let calls = AtomicUsize::new(0);
        let result = runtime
            .execute(
                "write",
                None,
                Instant::now() + Duration::from_secs(1),
                |_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Ok::<_, OperationFailure>(()) }
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(AdapterExecutionError::MissingIdempotencyKey)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn retry_budget_is_shared_across_runtime_clones() {
        let (runtime, _) = runtime_with(
            "adapters/eghil-persistence-postgres/adapter.toml",
            |manifest| {
                manifest
                    .resilience
                    .as_mut()
                    .unwrap()
                    .retry_budget_per_minute = 2;
            },
        );
        ready(&runtime).await;
        let clone = runtime.clone();
        let fail = || async {
            Err::<(), _>(OperationFailure::transient(AppError::external(
                "test-provider",
                "temporary outage",
            )))
        };
        let first = runtime
            .execute(
                "read",
                None,
                Instant::now() + Duration::from_secs(2),
                |_| fail(),
            )
            .await;
        assert!(matches!(
            first,
            Err(AdapterExecutionError::RetryDenied {
                reason: RetryDenial::AttemptsExhausted,
                ..
            }) | Err(AdapterExecutionError::RetryDenied {
                reason: RetryDenial::BudgetExhausted,
                ..
            })
        ));
        // Each execution can retry, but both consume the same process-local budget.
        let second = clone
            .execute(
                "read",
                None,
                Instant::now() + Duration::from_secs(2),
                |_| fail(),
            )
            .await;
        assert!(matches!(
            second,
            Err(AdapterExecutionError::RetryDenied {
                reason: RetryDenial::BudgetExhausted,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn ambiguous_write_with_reconciliation_contract_hands_off_without_retry() {
        let (runtime, _) = runtime_with(
            "adapters/eghil-persistence-postgres/adapter.toml",
            |manifest| {
                let write = manifest.operations.get_mut("write").unwrap();
                write.idempotency = crate::contract::IdempotencyGuarantee::CallerKey;
                write.cancellation = CancellationGuarantee::UnknownAfterSubmit;
                write.retry_safety = RetrySafety::ReconcileAfterAmbiguous;
                write
                    .failure_modes
                    .push(crate::contract::FailureMode::UnknownOutcome);
            },
        );
        ready(&runtime).await;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let result = runtime
            .execute(
                "write",
                Some("receipt-001"),
                Instant::now() + Duration::from_secs(2),
                move |_| {
                    seen.fetch_add(1, Ordering::SeqCst);
                    async { Err::<(), _>(OperationFailure::ambiguous(AppError::timeout())) }
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(AdapterExecutionError::ReconciliationRequired { .. })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn ambiguous_write_hands_off_even_when_retry_ceiling_is_one() {
        let (runtime, _) = runtime_with(
            "adapters/eghil-persistence-postgres/adapter.toml",
            |manifest| {
                let resilience = manifest.resilience.as_mut().unwrap();
                resilience.max_attempts = 1;
                resilience.retry_budget_per_minute = 0;
                resilience.total_retry_budget_ms = 0;
                let write = manifest.operations.get_mut("write").unwrap();
                write.idempotency = crate::contract::IdempotencyGuarantee::CallerKey;
                write.cancellation = CancellationGuarantee::UnknownAfterSubmit;
                write.retry_safety = RetrySafety::ReconcileAfterAmbiguous;
                write
                    .failure_modes
                    .push(crate::contract::FailureMode::UnknownOutcome);
            },
        );
        ready(&runtime).await;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let result = runtime
            .execute(
                "write",
                Some("receipt-final-attempt"),
                Instant::now() + Duration::from_secs(2),
                move |_| {
                    seen.fetch_add(1, Ordering::SeqCst);
                    async {
                        Err::<(), _>(OperationFailure::new(
                            AppError::timeout(),
                            false,
                            true,
                            true,
                        ))
                    }
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(AdapterExecutionError::ReconciliationRequired { .. })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dropped_execution_guard_opens_breaker_and_releases_half_open_probe() {
        let breaker = Arc::new(CircuitBreaker::new(1, Duration::from_secs(30)).unwrap());
        let permit = breaker.try_acquire().unwrap();
        drop(BreakerExecutionGuard::new(Arc::clone(&breaker), permit));
        assert_eq!(breaker.state(), crate::resilience::BreakerState::Open);
    }

    #[tokio::test]
    async fn caller_deadline_bounds_the_whole_operation() {
        let (runtime, _) = runtime("adapters/eghil-persistence-postgres/adapter.toml");
        ready(&runtime).await;
        let calls = AtomicUsize::new(0);
        let result = runtime
            .execute(
                "read",
                None,
                Instant::now() + Duration::from_millis(10),
                |_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        Ok::<_, OperationFailure>(())
                    }
                },
            )
            .await;
        assert!(matches!(
            result,
            Err(AdapterExecutionError::RetryDenied {
                reason: RetryDenial::AmbiguousOutcome,
                ..
            })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn drain_closes_admission_and_waits_for_previously_accepted_operations() {
        let (runtime, _) = runtime("adapters/eghil-persistence-postgres/adapter.toml");
        ready(&runtime).await;
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (finish_tx, finish_rx) = tokio::sync::oneshot::channel();
        let operation_runtime = runtime.clone();
        let operation = tokio::spawn(async move {
            let mut finish_rx = Some(finish_rx);
            let mut started_tx = Some(started_tx);
            operation_runtime
                .execute(
                    "read",
                    None,
                    Instant::now() + Duration::from_secs(3),
                    move |_| {
                        let finish = finish_rx.take().expect("single-attempt test closure");
                        let started = started_tx.take().map(|sender| sender.send(()));
                        async move {
                            let _ = started;
                            let _ = finish.await;
                            Ok::<_, OperationFailure>(())
                        }
                    },
                )
                .await
        });
        started_rx.await.unwrap();

        let drain_runtime = runtime.clone();
        let drain = tokio::spawn(async move { drain_runtime.drain().await });
        tokio::time::timeout(Duration::from_secs(1), async {
            while runtime.admission.is_accepting() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("drain must close admission before waiting");

        let rejected = runtime
            .execute(
                "read",
                None,
                Instant::now() + Duration::from_secs(1),
                |_| async { Ok::<_, OperationFailure>(()) },
            )
            .await;
        assert!(matches!(
            rejected,
            Err(AdapterExecutionError::AdmissionClosed)
        ));
        assert!(
            !drain.is_finished(),
            "drain must wait for the accepted operation lease"
        );

        finish_tx.send(()).unwrap();
        operation.await.unwrap().unwrap();
        let report = drain.await.unwrap().unwrap();
        assert_eq!(
            report.in_flight_at_start, 0,
            "provider drain begins only after runtime operations finish"
        );
        assert_eq!(runtime.state(), AdapterState::Drained);
        assert_eq!(runtime.admission.in_flight(), 0);
    }

    #[tokio::test]
    async fn close_drains_accepted_work_before_closing_provider_lifecycle() {
        let (runtime, _) = runtime("adapters/eghil-persistence-postgres/adapter.toml");
        ready(&runtime).await;
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (finish_tx, finish_rx) = tokio::sync::oneshot::channel();
        let operation_runtime = runtime.clone();
        let operation = tokio::spawn(async move {
            let mut finish_rx = Some(finish_rx);
            let mut started_tx = Some(started_tx);
            operation_runtime
                .execute(
                    "read",
                    None,
                    Instant::now() + Duration::from_secs(3),
                    move |_| {
                        let finish = finish_rx.take().expect("single-attempt test closure");
                        let started = started_tx.take().map(|sender| sender.send(()));
                        async move {
                            let _ = started;
                            let _ = finish.await;
                            Ok::<_, OperationFailure>(())
                        }
                    },
                )
                .await
        });
        started_rx.await.unwrap();

        let close_runtime = runtime.clone();
        let close = tokio::spawn(async move { close_runtime.close().await });
        tokio::time::timeout(Duration::from_secs(1), async {
            while runtime.admission.is_accepting() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("close must close admission before waiting");
        assert!(
            !close.is_finished(),
            "close must not close provider resources while work is active"
        );

        finish_tx.send(()).unwrap();
        operation.await.unwrap().unwrap();
        close.await.unwrap().unwrap();
        assert_eq!(runtime.state(), AdapterState::Closed);
        assert_eq!(runtime.admission.in_flight(), 0);
    }

    #[test]
    fn operation_errors_redact_internal_provider_diagnostics_in_debug_and_display() {
        let canary = "KF12-PROVIDER-SECRET-CANARY";
        let error = AppError::external("provider", format!("authorization=Bearer {canary}"));
        let failure = OperationFailure::ambiguous(error.clone());
        assert!(!format!("{failure:?}").contains(canary));

        let execution_error = AdapterExecutionError::ReconciliationRequired {
            operation: "send".to_string(),
            cause: error.clone(),
        };
        assert!(!format!("{execution_error:?}").contains(canary));
        assert!(!format!("{execution_error}").contains(canary));
        assert!(format!("{execution_error}").contains("requires outcome reconciliation"));

        let unknown_operation =
            AdapterExecutionError::UnknownOperation(format!("operation-{canary}"));
        assert!(!format!("{unknown_operation:?}").contains(canary));
        assert!(!format!("{unknown_operation}").contains(canary));
    }

    #[tokio::test]
    async fn attempt_context_debug_redacts_idempotency_key() {
        let context = AttemptContext {
            adapter_id: Arc::from("eghil.test.adapter"),
            operation: Arc::from("send"),
            attempt: 1,
            idempotency_key: Some(Arc::from("canary-secret-key")),
        };
        let debug = format!("{context:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("canary-secret-key"));
    }
}
