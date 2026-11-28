//! Bounded, version-pinned saga compensation runner (KF06 CONT-05-02).
//!
//! A compensation intent is durably moved to `Running` before invoking application
//! code. The stable EffectId is the provider idempotency key. The current workflow
//! lease fences ledger commits; resource adapters must additionally obtain/use a
//! resource-specific KF05 fencing token and validate it in the same transaction as
//! each protected database mutation. A workflow-instance fence is NOT a substitute
//! for a resource-scoped fence shared by multiple workflows.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{watch, OwnedSemaphorePermit, RwLock as AsyncRwLock, Semaphore};
use uuid::Uuid;

use super::contracts::{
    validate_lease_ttl, CompensationIntent, CompensationOutcomeCommit, CompensationStartCommit,
    CompensationStore, DefinitionReference, DurableWorkflowExecutionLeaseStore, EffectId,
    EffectRequestDigest, FailureClass, HandlerKey, OutcomeCertainty, RetryPolicy, StepAttemptState,
    WakeupReason, WorkerId, WorkflowDefinitionManifest, WorkflowDefinitionRegistry,
    WorkflowEventType, WorkflowExecutionLeaseStore, WorkflowInstanceId, WorkflowInstanceRecord,
    WorkflowLease, WorkflowPortError, WorkflowRepository, WorkflowScope, WorkflowWakeup,
    MAX_RETRY_DELAY_MS,
};
use super::state_machine::WorkflowState;

pub type WorkflowCompensationFuture =
    Pin<Box<dyn Future<Output = WorkflowCompensationOutcome> + Send + 'static>>;

/// The compensation handler receives a stable provider idempotency key and a
/// snapshot-able database-authoritative workflow lease. Handlers MUST:
/// - use `provider_idempotency_key()` for every external provider retry;
/// - classify Retryable/Permanent only when non-acceptance is proven;
/// - return Indeterminate when acceptance cannot be determined;
/// - for local DB mutations, obtain a resource-specific KF05 fence and validate
///   it in the SAME transaction as the protected mutation;
/// - observe lease loss and stop initiating new side effects after it is signalled.
#[derive(Clone)]
pub struct WorkflowCompensationContext {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: super::contracts::RunGeneration,
    pub source_step_id: super::contracts::StepId,
    pub compensation_step_id: super::contracts::StepId,
    pub attempt_number: u16,
    pub effect_id: EffectId,
    pub request_digest: EffectRequestDigest,
    lease: Arc<AsyncRwLock<WorkflowLease>>,
    lease_lost: watch::Receiver<bool>,
}

impl WorkflowCompensationContext {
    /// Exact stable key to send to payment, shipping or other provider APIs.
    /// It remains stable across retries of this effect and changes for a new run.
    pub fn provider_idempotency_key(&self) -> String {
        self.effect_id.0.to_string()
    }

    /// Snapshot the latest database-authoritative lease after heartbeat renewal.
    pub async fn lease_snapshot(&self) -> WorkflowLease {
        self.lease.read().await.clone()
    }

    pub fn is_lease_lost(&self) -> bool {
        *self.lease_lost.borrow()
    }

    pub async fn wait_for_lease_loss(&self) {
        wait_for_lease_loss(self.lease_lost.clone()).await;
    }
}

/// Retryable/Permanent outcomes mean the handler can prove the provider did not
/// accept the operation. Indeterminate is never automatically retried.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum WorkflowCompensationOutcome {
    Succeeded,
    RetryableFailure {
        failure_class: FailureClass,
        reason: String,
    },
    PermanentFailure {
        failure_class: FailureClass,
        reason: String,
    },
    Indeterminate {
        failure_class: FailureClass,
        reason: String,
    },
}

pub type WorkflowCompensationHandler = Arc<
    dyn Fn(WorkflowCompensationContext, serde_json::Value) -> WorkflowCompensationFuture
        + Send
        + Sync,
>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CompensationBindingKey {
    definition: DefinitionReference,
    source_step_id: super::contracts::StepId,
    compensation_step_id: super::contracts::StepId,
}

#[derive(Clone)]
struct CompensationBinding {
    handler_key: HandlerKey,
    handler: WorkflowCompensationHandler,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorkflowCompensationRegistryError {
    #[error("compensation handler binding already exists and is immutable")]
    AlreadyRegistered,
    #[error("compensation binding does not match a valid immutable definition reference")]
    DefinitionMismatch,
}

/// Process-local executable registry. Definition metadata remains durable and
/// immutable in CONT-03; deployments must bind every exact definition/step/key
/// tuple before making the workflow worker ready.
#[derive(Default)]
pub struct InMemoryWorkflowCompensationRegistry {
    bindings: RwLock<HashMap<CompensationBindingKey, CompensationBinding>>,
}

impl InMemoryWorkflowCompensationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &self,
        definition: DefinitionReference,
        source_step_id: super::contracts::StepId,
        compensation_step_id: super::contracts::StepId,
        expected_handler_key: HandlerKey,
        handler: WorkflowCompensationHandler,
    ) -> Result<(), WorkflowCompensationRegistryError> {
        definition
            .validate()
            .map_err(|_| WorkflowCompensationRegistryError::DefinitionMismatch)?;
        let key = CompensationBindingKey {
            definition,
            source_step_id,
            compensation_step_id,
        };
        let mut bindings = self
            .bindings
            .write()
            .map_err(|_| WorkflowCompensationRegistryError::DefinitionMismatch)?;
        if bindings.contains_key(&key) {
            return Err(WorkflowCompensationRegistryError::AlreadyRegistered);
        }
        bindings.insert(
            key,
            CompensationBinding {
                handler_key: expected_handler_key,
                handler,
            },
        );
        Ok(())
    }

    pub fn len(&self) -> Result<usize, WorkflowCompensationRegistryError> {
        self.bindings
            .read()
            .map(|bindings| bindings.len())
            .map_err(|_| WorkflowCompensationRegistryError::DefinitionMismatch)
    }

    pub fn is_empty(&self) -> Result<bool, WorkflowCompensationRegistryError> {
        self.len().map(|length| length == 0)
    }

    fn resolve(
        &self,
        definition: &DefinitionReference,
        intent: &CompensationIntent,
        expected_handler_key: &HandlerKey,
    ) -> Result<WorkflowCompensationHandler, WorkflowCompensationError> {
        let bindings = self
            .bindings
            .read()
            .map_err(|_| WorkflowCompensationError::RegistryUnavailable)?;
        let key = CompensationBindingKey {
            definition: definition.clone(),
            source_step_id: intent.source_step_id.clone(),
            compensation_step_id: intent.compensation_step_id.clone(),
        };
        let binding = bindings
            .get(&key)
            .ok_or(WorkflowCompensationError::HandlerNotRegistered)?;
        if &binding.handler_key != expected_handler_key {
            return Err(WorkflowCompensationError::HandlerKeyMismatch);
        }
        Ok(binding.handler.clone())
    }
}

#[derive(Debug, Clone)]
pub struct WorkflowCompensationRunnerConfig {
    pub worker_id: WorkerId,
    pub max_in_flight: usize,
    pub lease_ttl_ms: u64,
}

impl WorkflowCompensationRunnerConfig {
    fn validate(&self) -> Result<(), WorkflowCompensationError> {
        if self.max_in_flight == 0 || self.max_in_flight > 4_096 {
            return Err(WorkflowCompensationError::AtCapacity);
        }
        validate_lease_ttl(self.lease_ttl_ms)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum WorkflowCompensationRunOutcome {
    Succeeded {
        compensation_step_id: super::contracts::StepId,
    },
    RetryScheduled {
        compensation_step_id: super::contracts::StepId,
        attempt_number: u16,
        delay_ms: u64,
    },
    ReconciliationRequired {
        compensation_step_id: super::contracts::StepId,
        state: StepAttemptState,
    },
    NotStarted {
        compensation_step_id: super::contracts::StepId,
    },
    NoPendingWork,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowCompensationRunReport {
    pub instance: WorkflowInstanceRecord,
    pub outcome: WorkflowCompensationRunOutcome,
}

#[derive(Debug, Error)]
pub enum WorkflowCompensationError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("compensation runner is at its configured concurrency limit")]
    AtCapacity,
    #[error("compensation runner is draining and no longer accepts work")]
    Draining,
    #[error("workflow instance was not found")]
    InstanceNotFound,
    #[error("workflow instance is not in Compensating state: {0:?}")]
    NotCompensating(WorkflowState),
    #[error("immutable workflow definition is missing")]
    DefinitionMissing,
    #[error("workflow definition reference and persisted manifest disagree")]
    DefinitionMismatch,
    #[error("source step has no compensation handler in the immutable definition")]
    CompensationNotDefined,
    #[error("no handler is registered for the exact definition and compensation step")]
    HandlerNotRegistered,
    #[error("registered compensation handler key differs from the immutable manifest")]
    HandlerKeyMismatch,
    #[error("compensation handler registry is unavailable")]
    RegistryUnavailable,
    #[error(
        "workflow execution lease was lost; the Running compensation remains for reconciliation"
    )]
    LeaseLost,
}

/// Executes one reverse-ordinal compensation per invocation. Concurrency is
/// bounded across instances; CONT-05-01 SQL remains the source of ordering and
/// duplicate-start truth, so this process never maintains a second compensation queue.
pub struct WorkflowCompensationRunner {
    definitions: Arc<dyn WorkflowDefinitionRegistry>,
    repository: Arc<dyn WorkflowRepository>,
    leases: Arc<dyn DurableWorkflowExecutionLeaseStore>,
    compensations: Arc<dyn CompensationStore>,
    handlers: Arc<InMemoryWorkflowCompensationRegistry>,
    config: WorkflowCompensationRunnerConfig,
    admission: Arc<Semaphore>,
    accepting: AtomicBool,
}

impl WorkflowCompensationRunner {
    pub fn new(
        definitions: Arc<dyn WorkflowDefinitionRegistry>,
        repository: Arc<dyn WorkflowRepository>,
        leases: Arc<dyn DurableWorkflowExecutionLeaseStore>,
        compensations: Arc<dyn CompensationStore>,
        handlers: Arc<InMemoryWorkflowCompensationRegistry>,
        config: WorkflowCompensationRunnerConfig,
    ) -> Result<Self, WorkflowCompensationError> {
        config.validate()?;
        Ok(Self {
            definitions,
            repository,
            leases,
            compensations,
            handlers,
            admission: Arc::new(Semaphore::new(config.max_in_flight)),
            config,
            accepting: AtomicBool::new(true),
        })
    }

    pub fn close_for_drain(&self) {
        self.accepting.store(false, Ordering::SeqCst);
    }

    pub async fn wait_for_drain(&self) -> Result<(), WorkflowCompensationError> {
        self.close_for_drain();
        let permits = u32::try_from(self.config.max_in_flight)
            .map_err(|_| WorkflowCompensationError::AtCapacity)?;
        let _all_permits = self
            .admission
            .clone()
            .acquire_many_owned(permits)
            .await
            .map_err(|_| WorkflowCompensationError::Draining)?;
        Ok(())
    }

    pub async fn run_next(
        &self,
        scope: WorkflowScope,
        instance_id: WorkflowInstanceId,
    ) -> Result<WorkflowCompensationRunReport, WorkflowCompensationError> {
        if !self.accepting.load(Ordering::SeqCst) {
            return Err(WorkflowCompensationError::Draining);
        }
        let _permit: OwnedSemaphorePermit = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| WorkflowCompensationError::AtCapacity)?;
        if !self.accepting.load(Ordering::SeqCst) {
            return Err(WorkflowCompensationError::Draining);
        }

        let initial = self
            .repository
            .get(&scope, instance_id)
            .await?
            .ok_or(WorkflowCompensationError::InstanceNotFound)?;
        validate_compensating_instance(&scope, instance_id, &initial)?;
        let first_manifest = self.load_manifest(&initial).await?;
        let first_pending = self
            .compensations
            .list_pending(&scope, instance_id, 1)
            .await?;
        let Some(first_record) = first_pending.first() else {
            return self.no_pending_report(initial, &scope, instance_id).await;
        };
        // Resolve before claiming Running: missing deployment bindings must never
        // burn a compensation attempt or create an ambiguous external outcome.
        let source_step = find_compensation_step(&first_manifest, &first_record.intent)?;
        let _ = self.handlers.resolve(
            &initial.definition,
            &first_record.intent,
            source_step
                .compensation_handler_key
                .as_ref()
                .ok_or(WorkflowCompensationError::CompensationNotDefined)?,
        )?;

        let lease = self
            .leases
            .acquire(
                &scope,
                instance_id,
                self.config.worker_id.clone(),
                self.config.lease_ttl_ms,
            )
            .await?;
        let lease_state = Arc::new(AsyncRwLock::new(lease));
        let result = self
            .run_claimed(scope.clone(), instance_id, lease_state.clone())
            .await;
        let current_lease = lease_state.read().await.clone();
        if let Err(error) = self.leases.release(current_lease).await {
            // An already-committed outcome remains authoritative. Lease expiry is
            // the recovery path if release is unavailable.
            tracing::warn!(error = %error, "compensation lease release failed; relying on database expiry");
        }
        result
    }

    async fn no_pending_report(
        &self,
        instance: WorkflowInstanceRecord,
        scope: &WorkflowScope,
        instance_id: WorkflowInstanceId,
    ) -> Result<WorkflowCompensationRunReport, WorkflowCompensationError> {
        let reconciliation = self
            .compensations
            .list_reconciliation(scope, instance_id, 1)
            .await?;
        let outcome = match reconciliation.first() {
            Some(record) => WorkflowCompensationRunOutcome::ReconciliationRequired {
                compensation_step_id: record.intent.compensation_step_id.clone(),
                state: record.state,
            },
            None => WorkflowCompensationRunOutcome::NoPendingWork,
        };
        Ok(WorkflowCompensationRunReport { instance, outcome })
    }

    async fn load_manifest(
        &self,
        instance: &WorkflowInstanceRecord,
    ) -> Result<WorkflowDefinitionManifest, WorkflowCompensationError> {
        let manifest = self
            .definitions
            .get(&instance.definition)
            .await?
            .ok_or(WorkflowCompensationError::DefinitionMissing)?;
        manifest
            .validate()
            .map_err(|_| WorkflowCompensationError::DefinitionMismatch)?;
        if manifest
            .reference(instance.scope.clone())
            .map_err(|_| WorkflowCompensationError::DefinitionMismatch)?
            != instance.definition
        {
            return Err(WorkflowCompensationError::DefinitionMismatch);
        }
        Ok(manifest)
    }

    async fn run_claimed(
        &self,
        scope: WorkflowScope,
        instance_id: WorkflowInstanceId,
        lease_state: Arc<AsyncRwLock<WorkflowLease>>,
    ) -> Result<WorkflowCompensationRunReport, WorkflowCompensationError> {
        let instance = self
            .repository
            .get(&scope, instance_id)
            .await?
            .ok_or(WorkflowCompensationError::InstanceNotFound)?;
        validate_compensating_instance(&scope, instance_id, &instance)?;
        let manifest = self.load_manifest(&instance).await?;
        let pending = self
            .compensations
            .list_pending(&scope, instance_id, 1)
            .await?;
        let Some(record) = pending.into_iter().next() else {
            return self.no_pending_report(instance, &scope, instance_id).await;
        };
        record.intent.validate().map_err(|error| {
            WorkflowCompensationError::Port(WorkflowPortError::Adapter(error.to_string()))
        })?;
        if record.intent.scope != scope
            || record.intent.instance_id != instance_id
            || record.intent.run_generation != instance.run_generation
        {
            return Err(WorkflowPortError::ScopeMismatch.into());
        }
        let source_step = find_compensation_step(&manifest, &record.intent)?;
        let handler_key = source_step
            .compensation_handler_key
            .as_ref()
            .ok_or(WorkflowCompensationError::CompensationNotDefined)?;
        let handler = self
            .handlers
            .resolve(&instance.definition, &record.intent, handler_key)?;
        let attempt_number = record.attempts.checked_add(1).ok_or_else(|| {
            WorkflowCompensationError::Port(WorkflowPortError::Adapter(
                "compensation attempt counter exhausted".into(),
            ))
        })?;
        if attempt_number > source_step.retry_policy.max_attempts {
            return Err(WorkflowPortError::VersionConflict.into());
        }

        let start_event_id = Uuid::now_v7();
        let start_command = CompensationStartCommit {
            scope: scope.clone(),
            instance_id,
            run_generation: instance.run_generation,
            compensation_step_id: record.intent.compensation_step_id.clone(),
            effect_id: record.intent.effect_id,
            lease: lease_state.read().await.clone(),
            event_id: start_event_id,
            event_type: WorkflowEventType::parse("workflow.compensation.started")
                .expect("static workflow event key is valid"),
            event_payload: serde_json::json!({
                "source_step_id": record.intent.source_step_id.as_str(),
                "compensation_step_id": record.intent.compensation_step_id.as_str(),
                "effect_id": record.intent.effect_id.0,
                "attempt_number": attempt_number,
            }),
        };
        if !self.compensations.mark_running(start_command).await? {
            return Ok(WorkflowCompensationRunReport {
                instance,
                outcome: WorkflowCompensationRunOutcome::NotStarted {
                    compensation_step_id: record.intent.compensation_step_id,
                },
            });
        }

        let (lease_lost_tx, lease_lost_rx) = watch::channel(false);
        let _heartbeat = AbortOnDrop(self.start_heartbeat(lease_state.clone(), lease_lost_tx));
        let context = WorkflowCompensationContext {
            scope: scope.clone(),
            instance_id,
            run_generation: instance.run_generation,
            source_step_id: record.intent.source_step_id.clone(),
            compensation_step_id: record.intent.compensation_step_id.clone(),
            attempt_number,
            effect_id: record.intent.effect_id,
            request_digest: record.intent.request_digest.clone(),
            lease: lease_state.clone(),
            lease_lost: lease_lost_rx.clone(),
        };
        let mut handler_task = AbortOnDrop(tokio::spawn(handler(
            context,
            record.intent.request_payload.clone(),
        )));
        let handler_abort = handler_task.0.abort_handle();
        let timeout = tokio::time::timeout(
            Duration::from_millis(source_step.timeout_ms),
            &mut handler_task.0,
        );
        tokio::pin!(timeout);
        let selected = tokio::select! {
            result = &mut timeout => Some(result),
            _ = wait_for_lease_loss(lease_lost_rx) => None,
        };
        let current_lease = lease_state.read().await.clone();
        let outcome = match selected {
            None => {
                handler_abort.abort();
                return Err(WorkflowCompensationError::LeaseLost);
            }
            Some(Err(_elapsed)) => {
                handler_abort.abort();
                WorkflowCompensationOutcome::Indeterminate {
                    failure_class: FailureClass::parse("workflow.compensation_timeout")
                        .expect("static failure class is valid"),
                    reason: "compensation handler deadline elapsed; external acceptance is unknown".into(),
                }
            }
            Some(Ok(Ok(outcome))) => outcome,
            Some(Ok(Err(join_error))) => WorkflowCompensationOutcome::Indeterminate {
                failure_class: FailureClass::parse(if join_error.is_panic() {
                    "workflow.compensation_panic"
                } else {
                    "workflow.compensation_cancelled"
                }).expect("static failure class is valid"),
                reason: "compensation handler task terminated without a durable outcome; external acceptance is unknown".into(),
            },
        };
        let (state, certainty, failure_class, reason, delay_ms, wakeup_reason) = self
            .classify_outcome(
                &source_step.retry_policy,
                attempt_number,
                record.intent.effect_id,
                outcome,
            );
        let event_id = Uuid::now_v7();
        let event_type = event_type_for(state);
        let wakeup = wakeup_reason.map(|reason| WorkflowWakeup {
            event_id,
            scope: scope.clone(),
            instance_id,
            reason: WakeupReason::parse(reason).expect("static wake-up reason is valid"),
            not_before_delay_ms: delay_ms,
        });
        let event_payload = serde_json::json!({
            "source_step_id": record.intent.source_step_id.as_str(),
            "compensation_step_id": record.intent.compensation_step_id.as_str(),
            "effect_id": record.intent.effect_id.0,
            "attempt_number": attempt_number,
            "outcome": state,
            "certainty": certainty,
            "failure_class": failure_class.as_ref().map(FailureClass::as_str),
            "reason": bounded_reason(&reason),
        });
        self.compensations
            .commit_outcome(CompensationOutcomeCommit {
                scope: scope.clone(),
                instance_id,
                run_generation: instance.run_generation,
                compensation_step_id: record.intent.compensation_step_id.clone(),
                effect_id: record.intent.effect_id,
                lease_id: current_lease.lease_id,
                lease_owner_id: current_lease.owner_id.clone(),
                fence_generation: current_lease.fence_generation,
                outcome: state,
                certainty,
                failure_class,
                event_id,
                event_type,
                event_payload,
                wakeup,
            })
            .await?;

        Ok(WorkflowCompensationRunReport {
            instance,
            outcome: match state {
                StepAttemptState::Succeeded => WorkflowCompensationRunOutcome::Succeeded {
                    compensation_step_id: record.intent.compensation_step_id,
                },
                StepAttemptState::RetryableFailure => {
                    WorkflowCompensationRunOutcome::RetryScheduled {
                        compensation_step_id: record.intent.compensation_step_id,
                        attempt_number,
                        delay_ms,
                    }
                }
                StepAttemptState::PermanentFailure | StepAttemptState::Indeterminate => {
                    WorkflowCompensationRunOutcome::ReconciliationRequired {
                        compensation_step_id: record.intent.compensation_step_id,
                        state,
                    }
                }
                _ => return Err(WorkflowPortError::VersionConflict.into()),
            },
        })
    }

    fn classify_outcome(
        &self,
        policy: &RetryPolicy,
        attempt_number: u16,
        effect_id: EffectId,
        outcome: WorkflowCompensationOutcome,
    ) -> (
        StepAttemptState,
        OutcomeCertainty,
        Option<FailureClass>,
        String,
        u64,
        Option<&'static str>,
    ) {
        match outcome {
            WorkflowCompensationOutcome::Succeeded => (
                StepAttemptState::Succeeded,
                OutcomeCertainty::Accepted,
                None,
                "compensation completed".into(),
                0,
                Some("compensation.next"),
            ),
            WorkflowCompensationOutcome::RetryableFailure {
                failure_class,
                reason,
            } => {
                if attempt_number >= policy.max_attempts {
                    (
                        StepAttemptState::PermanentFailure,
                        OutcomeCertainty::NotAccepted,
                        Some(failure_class),
                        reason,
                        0,
                        None,
                    )
                } else {
                    (
                        StepAttemptState::RetryableFailure,
                        OutcomeCertainty::NotAccepted,
                        Some(failure_class),
                        reason,
                        compensation_retry_delay_ms(policy, attempt_number, effect_id),
                        Some("compensation.retry"),
                    )
                }
            }
            WorkflowCompensationOutcome::PermanentFailure {
                failure_class,
                reason,
            } => (
                StepAttemptState::PermanentFailure,
                OutcomeCertainty::NotAccepted,
                Some(failure_class),
                reason,
                0,
                None,
            ),
            WorkflowCompensationOutcome::Indeterminate {
                failure_class,
                reason,
            } => (
                StepAttemptState::Indeterminate,
                OutcomeCertainty::Indeterminate,
                Some(failure_class),
                reason,
                0,
                None,
            ),
        }
    }

    fn start_heartbeat(
        &self,
        lease_state: Arc<AsyncRwLock<WorkflowLease>>,
        lease_lost_tx: watch::Sender<bool>,
    ) -> tokio::task::JoinHandle<()> {
        let leases = self.leases.clone();
        let ttl_ms = self.config.lease_ttl_ms;
        let cadence_ms = (ttl_ms / 3).max(250);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(cadence_ms)).await;
                let lease = lease_state.read().await.clone();
                match tokio::time::timeout(
                    Duration::from_millis(cadence_ms),
                    leases.renew(lease, ttl_ms),
                )
                .await
                {
                    Ok(Ok(renewed)) => *lease_state.write().await = renewed,
                    Ok(Err(error)) => {
                        tracing::error!(error = %error, "compensation execution lease heartbeat failed; handler cancellation requested");
                        let _ = lease_lost_tx.send(true);
                        return;
                    }
                    Err(_) => {
                        tracing::error!("compensation execution lease heartbeat timed out; handler cancellation requested");
                        let _ = lease_lost_tx.send(true);
                        return;
                    }
                }
            }
        })
    }
}

fn validate_compensating_instance(
    scope: &WorkflowScope,
    instance_id: WorkflowInstanceId,
    instance: &WorkflowInstanceRecord,
) -> Result<(), WorkflowCompensationError> {
    scope.validate().map_err(|error| {
        WorkflowCompensationError::Port(WorkflowPortError::Adapter(error.to_string()))
    })?;
    if instance.scope != *scope || instance.id != instance_id {
        return Err(WorkflowPortError::ScopeMismatch.into());
    }
    if instance.state != WorkflowState::Compensating {
        return Err(WorkflowCompensationError::NotCompensating(instance.state));
    }
    Ok(())
}

fn find_compensation_step<'a>(
    manifest: &'a WorkflowDefinitionManifest,
    intent: &CompensationIntent,
) -> Result<&'a super::contracts::WorkflowStepManifest, WorkflowCompensationError> {
    manifest
        .steps
        .iter()
        .find(|step| step.step_id == intent.source_step_id)
        .ok_or(WorkflowCompensationError::DefinitionMismatch)
}

fn wait_for_lease_loss(mut receiver: watch::Receiver<bool>) -> impl Future<Output = ()> + Send {
    async move {
        loop {
            if *receiver.borrow() {
                return;
            }
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Cancels owned tasks when their dispatch future is dropped; raw JoinHandle
/// drop detaches the task and could let an external side effect outlive its lease.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);
impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn event_type_for(state: StepAttemptState) -> WorkflowEventType {
    let value = match state {
        StepAttemptState::Succeeded => "workflow.compensation.completed",
        StepAttemptState::RetryableFailure => "workflow.compensation.retryable_failure",
        StepAttemptState::PermanentFailure => "workflow.compensation.permanent_failure",
        StepAttemptState::Indeterminate => "workflow.compensation.indeterminate",
        _ => "workflow.compensation.invalid",
    };
    WorkflowEventType::parse(value).expect("static workflow event key is valid")
}

fn bounded_reason(reason: &str) -> String {
    let mut end = reason.len().min(1_024);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    reason[..end].to_string()
}

fn compensation_retry_delay_ms(
    policy: &RetryPolicy,
    attempt_number: u16,
    effect_id: EffectId,
) -> u64 {
    if policy.initial_delay_ms == 0 || policy.max_delay_ms == 0 {
        return 0;
    }
    let shift = u32::from(attempt_number.saturating_sub(1)).min(31);
    let multiplier = 1_u64.checked_shl(shift).unwrap_or(u64::MAX);
    let base = policy
        .initial_delay_ms
        .saturating_mul(multiplier)
        .min(policy.max_delay_ms)
        .min(MAX_RETRY_DELAY_MS);
    let spread = base
        .saturating_mul(u64::from(policy.jitter_percent))
        .saturating_div(100);
    if spread == 0 {
        return base;
    }
    use sha2::Digest;
    let mut material = effect_id.0.as_bytes().to_vec();
    material.extend_from_slice(&attempt_number.to_be_bytes());
    let digest = sha2::Sha256::digest(material);
    let sample = u64::from_be_bytes(
        digest[..8]
            .try_into()
            .expect("SHA-256 prefix length is fixed"),
    );
    let width = spread.saturating_mul(2).saturating_add(1).max(1);
    base.saturating_sub(spread)
        .saturating_add(sample % width)
        .min(MAX_RETRY_DELAY_MS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::contracts::{DefinitionDigest, DefinitionVersion, WorkflowId};

    #[test]
    fn retry_delay_is_deterministic_and_bounded() {
        let policy = RetryPolicy {
            max_attempts: 5,
            initial_delay_ms: 100,
            max_delay_ms: 1_000,
            jitter_percent: 25,
        };
        let effect = EffectId(Uuid::from_u128(0x1234));
        let delay = compensation_retry_delay_ms(&policy, 3, effect);
        assert_eq!(delay, compensation_retry_delay_ms(&policy, 3, effect));
        assert!((75..=1_000).contains(&delay));
        assert!(compensation_retry_delay_ms(&policy, 20, effect) <= 1_000);
    }

    #[test]
    fn compensation_registry_rejects_mutable_duplicate_binding() {
        let registry = InMemoryWorkflowCompensationRegistry::new();
        let definition = DefinitionReference {
            scope: WorkflowScope::Platform,
            workflow_id: WorkflowId::parse("billing.capture").unwrap(),
            version: DefinitionVersion::new(1).unwrap(),
            digest: DefinitionDigest::parse("a".repeat(64)).unwrap(),
        };
        let handler_key = HandlerKey::parse("billing.refund.v1").unwrap();
        let handler: WorkflowCompensationHandler =
            Arc::new(|_, _| Box::pin(async { WorkflowCompensationOutcome::Succeeded }));
        registry
            .register(
                definition.clone(),
                super::super::contracts::StepId::parse("capture").unwrap(),
                super::super::contracts::StepId::parse("refund").unwrap(),
                handler_key.clone(),
                handler.clone(),
            )
            .unwrap();
        let duplicate = registry.register(
            definition,
            super::super::contracts::StepId::parse("capture").unwrap(),
            super::super::contracts::StepId::parse("refund").unwrap(),
            handler_key,
            handler,
        );
        assert_eq!(
            duplicate,
            Err(WorkflowCompensationRegistryError::AlreadyRegistered)
        );
    }
}
