//! The async application lifecycle engine.
//!
//! Owns the whole spine: composition, staged start, readiness, work admission,
//! drain, provider shutdown and resource disposal. Commands take `&mut self`,
//! which is what makes two concurrent `start()` calls unrepresentable rather
//! than merely unlikely (KAF-001-P1-07).
//!
//! Every state change goes through the kernel's transition tables, so the
//! tables are the authority and this file cannot invent an edge.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kernel::lifecycle::{
    validate_app_transition, validate_transition, AppState, LifecycleState, OwnerKind, ResourceId,
    ResourceLedger,
};
use kernel::CancellationToken;
use keel_lifecycle::{BootError, Provider, ServiceRegistry};

use crate::container::Container;
use crate::lifecycle::contract::{
    lifecycle_error_from_boot, BoxFuture, Disposer, LifecyclePolicy,
};
use crate::lifecycle::errors::{DisposeFailure, LifecycleError};
use crate::lifecycle::stage::{Stage, StageOutcome, StageTrace};

/// Name used for application-level (non-provider) trace events.
const APPLICATION: &str = "<application>";

/// Poll granularity while waiting for in-flight work to finish. Bounded and
/// short: a missed wakeup is impossible because the count is re-read each tick.
const DRAIN_POLL: Duration = Duration::from_millis(5);

#[derive(Default)]
struct InFlight {
    count: AtomicUsize,
}

/// Admission permit for one unit of work. Dropping it releases the slot, so a
/// panicking handler cannot leak the count and strand the drain forever.
pub struct WorkPermit {
    inner: Arc<InFlight>,
}

impl Drop for WorkPermit {
    fn drop(&mut self) {
        self.inner.count.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A running application instance and everything it owns.
pub struct LifecycleEngine {
    policy: LifecyclePolicy,
    providers: Vec<Arc<dyn Provider>>,
    order: Vec<usize>,
    services: ServiceRegistry,
    container: Arc<Container>,
    state: AppState,
    components: BTreeMap<String, LifecycleState>,
    trace: StageTrace,
    ledger: ResourceLedger,
    disposers: BTreeMap<ResourceId, Disposer>,
    started: Vec<usize>,
    failed_optional: Vec<String>,
    cancellation: CancellationToken,
    in_flight: Arc<InFlight>,
    accepting: Arc<AtomicBool>,
}

// Providers, disposers and the registry are not `Debug`; what matters for
// diagnostics is the state, the composition and what is still held.
impl std::fmt::Debug for LifecycleEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LifecycleEngine")
            .field("state", &self.state)
            .field(
                "providers",
                &self.providers.iter().map(|p| p.name()).collect::<Vec<_>>(),
            )
            .field("components", &self.components)
            .field("started", &self.started.len())
            .field("held_resources", &self.ledger.len())
            .field("in_flight", &self.in_flight())
            .field("failed_optional", &self.failed_optional)
            .finish()
    }
}

impl LifecycleEngine {
    /// Builds an engine in `Created`. Refuses an invalid policy here rather
    /// than at start, so a misconfiguration is a construction error.
    pub fn new(policy: LifecyclePolicy) -> Result<Self, LifecycleError> {
        policy.validate()?;
        Ok(Self {
            policy,
            providers: Vec::new(),
            order: Vec::new(),
            services: ServiceRegistry::new(),
            container: Arc::new(Container::new()),
            state: AppState::Created,
            components: BTreeMap::new(),
            trace: StageTrace::new(),
            ledger: ResourceLedger::new(),
            disposers: BTreeMap::new(),
            started: Vec::new(),
            failed_optional: Vec::new(),
            cancellation: CancellationToken::new(),
            in_flight: Arc::new(InFlight::default()),
            accepting: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn with_default_policy() -> Result<Self, LifecycleError> {
        Self::new(LifecyclePolicy::default())
    }

    pub fn state(&self) -> AppState {
        self.state
    }

    pub fn policy(&self) -> &LifecyclePolicy {
        &self.policy
    }

    pub fn trace(&self) -> &StageTrace {
        &self.trace
    }

    pub fn services(&self) -> &ServiceRegistry {
        &self.services
    }

    pub fn container(&self) -> &Arc<Container> {
        &self.container
    }

    pub fn cancellation_token(&self) -> CancellationToken {
        self.cancellation.clone()
    }

    pub fn component_state(&self, provider: &str) -> Option<LifecycleState> {
        self.components.get(provider).copied()
    }

    pub fn component_states(&self) -> &BTreeMap<String, LifecycleState> {
        &self.components
    }

    /// Optional providers whose start failed. The application is serving, but
    /// with reduced capability; the list is what makes that visible instead of
    /// silently reporting a clean boot.
    pub fn failed_optional(&self) -> &[String] {
        &self.failed_optional
    }

    pub fn is_degraded(&self) -> bool {
        !self.failed_optional.is_empty()
            || self
                .components
                .values()
                .any(|s| *s == LifecycleState::Degraded)
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.count.load(Ordering::Acquire)
    }

    /// Registers a provider. Refused once composition has begun, so the boot
    /// order can never change underneath a running start sequence.
    pub fn add_provider(&mut self, provider: Arc<dyn Provider>) -> Result<(), LifecycleError> {
        if !matches!(self.state, AppState::Created | AppState::Configured) {
            return Err(LifecycleError::registration(
                provider.name(),
                format!(
                    "providers may only be added before composition; application is {:?}",
                    self.state
                ),
            ));
        }
        let name = provider.name().to_string();
        if self.providers.iter().any(|p| p.name() == name) {
            return Err(LifecycleError::Duplicate {
                name,
                policy: "provider names are unique within one composition",
            });
        }
        self.components.insert(name, LifecycleState::Discovered);
        self.providers.push(provider);
        Ok(())
    }

    /// Records a resource the engine must dispose, with an explicit teardown
    /// action. Dependency ids must already be held, which is what makes the
    /// disposal order a checked property rather than a convention.
    pub fn own_resource(
        &mut self,
        provider: &str,
        kind: impl Into<String>,
        label: impl Into<String>,
        depends_on: Vec<ResourceId>,
        disposer: Disposer,
    ) -> Result<ResourceId, LifecycleError> {
        let id = self
            .ledger
            .acquire(
                OwnerKind::Provider(provider.to_string()),
                kind,
                label,
                depends_on,
                true,
            )
            .map_err(|e| LifecycleError::ownership(e.to_string()))?;
        self.disposers.insert(id, disposer);
        Ok(id)
    }

    /// Releases a resource early, running its disposer. Refused while a
    /// dependent is still held.
    pub async fn release_resource(&mut self, id: ResourceId) -> Result<(), LifecycleError> {
        let entry = self
            .ledger
            .outstanding()
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| LifecycleError::ownership(format!("resource {id:?} is not held")))?;
        let target = format!("{}:{}", entry.kind, entry.label);
        if let Some(disposer) = self.disposers.get(&id).cloned() {
            match tokio::time::timeout(self.policy.dispose_deadline, disposer()).await {
                Ok(Ok(())) => {}
                Ok(Err(reason)) => {
                    return Err(LifecycleError::Disposal {
                        failures: vec![DisposeFailure {
                            target,
                            stage: Stage::Dispose,
                            reason,
                        }],
                    })
                }
                Err(_) => {
                    return Err(LifecycleError::Disposal {
                        failures: vec![DisposeFailure {
                            target,
                            stage: Stage::Dispose,
                            reason: format!(
                                "dispose deadline of {} ms exceeded",
                                self.policy.dispose_deadline.as_millis()
                            ),
                        }],
                    })
                }
            }
        }
        self.ledger
            .release(id)
            .map_err(|e| LifecycleError::ownership(e.to_string()))?;
        self.disposers.remove(&id);
        Ok(())
    }

    pub fn leak_report(&self) -> kernel::lifecycle::LeakReport {
        self.ledger.leak_report(self.state)
    }

    /// Admits one unit of work. Refused unless the application is `Ready` and
    /// still accepting, which is how "no new work after drain begins" is
    /// enforced rather than documented.
    pub fn enter_work(&self) -> Result<WorkPermit, LifecycleError> {
        // Increment first, then test the flag: a permit taken before the flag
        // flips is counted and drained; one taken after is refused and returned.
        self.in_flight.count.fetch_add(1, Ordering::AcqRel);
        if !self.accepting.load(Ordering::Acquire) || self.state != AppState::Ready {
            self.in_flight.count.fetch_sub(1, Ordering::AcqRel);
            return Err(LifecycleError::Unauthorized {
                reason: format!(
                    "application is {:?} and not accepting work",
                    self.state
                ),
            });
        }
        Ok(WorkPermit {
            inner: Arc::clone(&self.in_flight),
        })
    }

    /// Marks a serving provider as degraded (reduced capability, still serving).
    pub fn degrade(&mut self, provider: &str) -> Result<(), LifecycleError> {
        self.require_serving()?;
        self.advance_component(provider, LifecycleState::Degraded)
    }

    /// Returns a degraded provider to full service.
    pub fn recover(&mut self, provider: &str) -> Result<(), LifecycleError> {
        self.require_serving()?;
        self.advance_component(provider, LifecycleState::Active)
    }

    /// Explicitly disables a provider. Refused mid-drain: teardown is already
    /// owed to the drain path.
    pub fn disable(&mut self, provider: &str) -> Result<(), LifecycleError> {
        self.require_serving()?;
        self.advance_component(provider, LifecycleState::Disabled)
    }

    /// Composes and starts the application, publishing `Ready` only when every
    /// mandatory provider has registered, booted and passed its readiness probe.
    pub async fn start(&mut self) -> Result<(), LifecycleError> {
        if self.state != AppState::Created {
            return Err(LifecycleError::InvalidTransition {
                from: self.state,
                to: AppState::Ready,
            });
        }
        self.advance_app(AppState::Configured)?;
        self.advance_app(AppState::Composed)?;

        let order = match self.compose() {
            Ok(order) => order,
            Err(error) => {
                // A composition that cannot be ordered is a failed application,
                // not one left sitting in `Composed` as if it were still viable.
                let _ = self.advance_app(AppState::Failed);
                return Err(error);
            }
        };

        self.advance_app(AppState::Initializing)?;
        let began = Instant::now();

        match self.run_start(&order, began).await {
            Ok(()) => {
                self.services.freeze();
                self.accepting.store(true, Ordering::Release);
                self.advance_app(AppState::Ready)?;
                self.trace
                    .record(APPLICATION, Stage::Ready, StageOutcome::Completed);
                Ok(())
            }
            Err(error) => {
                self.rollback(&error).await;
                Err(error)
            }
        }
    }

    /// Cancels an in-progress or running application. A running application is
    /// *stopped*, not cancelled; only pre-readiness aborts report `Cancelled`.
    pub async fn cancel(&mut self) -> Result<(), LifecycleError> {
        self.cancellation.cancel();
        if matches!(self.state, AppState::Created | AppState::Configured | AppState::Composed) {
            return self.advance_app(AppState::Cancelled);
        }
        if self.state == AppState::Initializing {
            // `start` owns the rollback; it observes the token and finishes the
            // transition itself. Reporting Cancelled here would double-apply it.
            return Ok(());
        }
        self.shutdown().await
    }

    /// Drains in-flight work, stops providers in reverse dependency order, then
    /// disposes owned resources. Aggregates teardown failures instead of
    /// aborting on the first one, so a single bad provider cannot strand the
    /// rest of the cleanup.
    pub async fn shutdown(&mut self) -> Result<(), LifecycleError> {
        if self.state.is_terminal() {
            return Err(LifecycleError::InvalidTransition {
                from: self.state,
                to: AppState::Stopped,
            });
        }
        if !matches!(self.state, AppState::Ready | AppState::Initializing) {
            return Err(LifecycleError::InvalidTransition {
                from: self.state,
                to: AppState::Draining,
            });
        }

        // Stop admission before announcing the drain, so no permit can be
        // issued against a state that is already tearing down.
        self.accepting.store(false, Ordering::Release);
        self.advance_app(AppState::Draining)?;
        self.trace
            .record(APPLICATION, Stage::Drain, StageOutcome::Entered);
        self.cancellation.cancel();

        let drained = self.drain().await;
        self.trace.record(
            APPLICATION,
            Stage::Drain,
            if drained {
                StageOutcome::Completed
            } else {
                StageOutcome::TimedOut
            },
        );

        self.advance_app(AppState::Stopping)?;
        let mut failures = self.stop_providers().await;
        failures.extend(self.dispose_all().await);

        // Reached only after every teardown step was attempted.
        self.advance_app(AppState::Stopped)?;
        self.trace
            .record(APPLICATION, Stage::Stop, StageOutcome::Completed);

        let leaks = self.leak_report();
        if !leaks.is_clean() {
            failures.push(DisposeFailure {
                target: APPLICATION.to_string(),
                stage: Stage::Dispose,
                reason: leaks.describe(),
            });
        }

        match LifecycleError::aggregation(failures) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    // ---- internals -------------------------------------------------------

    /// Orders providers and validates the declared DI graph. Both checks run
    /// before any provider executes, so a bad composition starts nothing.
    fn compose(&mut self) -> Result<Vec<usize>, LifecycleError> {
        // One sort, owned by the foundation plane (ADR-0053 §3).
        let order = keel_lifecycle::topo_order(&self.providers)
            .map_err(|e| lifecycle_error_from_boot(APPLICATION, Stage::Validate, e))?;
        self.order = order.clone();

        self.container.validate_graph().map_err(|e| match e {
            crate::container::InjectionError::CircularDependency(path) => {
                LifecycleError::DependencyCycle {
                    names: path.split(" -> ").map(str::to_string).collect(),
                }
            }
            other => LifecycleError::Registration {
                registration: "container".to_string(),
                reason: other.to_string(),
            },
        })?;
        Ok(order)
    }

    fn require_serving(&self) -> Result<(), LifecycleError> {
        if self.state != AppState::Ready {
            return Err(LifecycleError::Unauthorized {
                reason: format!(
                    "operational provider control requires a Ready application; state is {:?}",
                    self.state
                ),
            });
        }
        Ok(())
    }

    fn advance_app(&mut self, target: AppState) -> Result<(), LifecycleError> {
        validate_app_transition(self.state, target).map_err(|_| {
            LifecycleError::InvalidTransition {
                from: self.state,
                to: target,
            }
        })?;
        self.state = target;
        Ok(())
    }

    fn advance_component(
        &mut self,
        provider: &str,
        target: LifecycleState,
    ) -> Result<(), LifecycleError> {
        let current = self
            .components
            .get(provider)
            .copied()
            .ok_or_else(|| LifecycleError::Registration {
                registration: provider.to_string(),
                reason: "provider is not part of this composition".to_string(),
            })?;
        validate_transition(current, target).map_err(|_| LifecycleError::ComponentTransition {
            provider: provider.to_string(),
            from: current,
            to: target,
        })?;
        self.components.insert(provider.to_string(), target);
        Ok(())
    }

    fn fail_component(&mut self, provider: &str) {
        if let Some(current) = self.components.get(provider).copied() {
            if !current.is_terminal() {
                self.components
                    .insert(provider.to_string(), LifecycleState::Failed);
            }
        }
    }

    async fn run_start(
        &mut self,
        order: &[usize],
        began: Instant,
    ) -> Result<(), LifecycleError> {
        // Registration is synchronous and must not perform I/O, so it runs as
        // one uninterrupted pass: a failure here leaves nothing started.
        for &idx in order {
            let provider = Arc::clone(&self.providers[idx]);
            let name = provider.name().to_string();
            self.advance_component(&name, LifecycleState::Validated)?;
            self.trace
                .record(&name, Stage::Validate, StageOutcome::Completed);

            if let Err(error) = provider.init(&mut self.services) {
                self.trace
                    .record(&name, Stage::Register, StageOutcome::Failed);
                self.fail_component(&name);
                return Err(lifecycle_error_from_boot(&name, Stage::Register, error));
            }
            self.advance_component(&name, LifecycleState::Registered)?;
            self.trace
                .record(&name, Stage::Register, StageOutcome::Completed);
        }

        for (position, &idx) in order.iter().enumerate() {
            let provider = Arc::clone(&self.providers[idx]);
            let name = provider.name().to_string();
            let pending: Vec<String> = order[position..]
                .iter()
                .map(|&i| self.providers[i].name().to_string())
                .collect();
            self.check_start_deadline(began, Stage::Start, pending)?;

            self.advance_component(&name, LifecycleState::Initialized)?;

            let remaining = self
                .policy
                .start_deadline
                .saturating_sub(began.elapsed());
            let booted = guarded(
                &self.trace,
                &self.cancellation,
                Stage::Start,
                &name,
                remaining,
                async { provider.boot(&self.services).await },
            )
            .await;

            if let Err(error) = booted {
                if provider.is_optional() {
                    self.fail_component(&name);
                    self.failed_optional.push(name);
                    continue;
                }
                self.fail_component(&name);
                return Err(error);
            }
            self.started.push(idx);

            let ready = guarded(
                &self.trace,
                &self.cancellation,
                Stage::Ready,
                &name,
                self.policy.start_deadline.saturating_sub(began.elapsed()),
                async { provider.ready(&self.services).await },
            )
            .await;

            if let Err(error) = ready {
                if provider.is_optional() {
                    self.fail_component(&name);
                    self.failed_optional.push(name);
                    continue;
                }
                self.fail_component(&name);
                return Err(error);
            }
            self.advance_component(&name, LifecycleState::Active)?;
        }
        Ok(())
    }

    fn check_start_deadline(
        &self,
        began: Instant,
        stage: Stage,
        pending: Vec<String>,
    ) -> Result<(), LifecycleError> {
        let elapsed = began.elapsed();
        if elapsed >= self.policy.start_deadline {
            return Err(LifecycleError::DeadlineExceeded {
                stage,
                deadline_ms: self.policy.start_deadline.as_millis() as u64,
                elapsed_ms: elapsed.as_millis() as u64,
                pending,
            });
        }
        Ok(())
    }

    /// Unwinds a failed start. Teardown is deliberately NOT cancellation-raced:
    /// the token is already cancelled on the abort path, and racing it would
    /// skip every shutdown and strand exactly the resources rollback exists to
    /// release.
    async fn rollback(&mut self, cause: &LifecycleError) {
        let started: Vec<usize> = self.started.iter().rev().copied().collect();
        for idx in started {
            let provider = Arc::clone(&self.providers[idx]);
            let name = provider.name().to_string();
            let outcome = deadline_only(
                &self.trace,
                Stage::Stop,
                &name,
                self.policy.stop_deadline,
                async { provider.shutdown(&self.services).await },
            )
            .await;
            if outcome.is_err() {
                self.trace
                    .record(&name, Stage::Stop, StageOutcome::Failed);
            }
            self.fail_component(&name);
        }
        self.dispose_all().await;
        self.started.clear();

        let target = if matches!(cause, LifecycleError::Cancelled { .. }) {
            AppState::Cancelled
        } else {
            AppState::Failed
        };
        let _ = self.advance_app(target);
        self.trace
            .record(APPLICATION, Stage::Stop, StageOutcome::Failed);
    }

    /// Waits for admitted work to finish. Returns false when the deadline won.
    async fn drain(&self) -> bool {
        let deadline = tokio::time::Instant::now() + self.policy.drain_deadline;
        while self.in_flight.count.load(Ordering::Acquire) > 0 {
            if tokio::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(DRAIN_POLL).await;
        }
        true
    }

    async fn stop_providers(&mut self) -> Vec<DisposeFailure> {
        let mut failures = Vec::new();
        let started: Vec<usize> = self.started.iter().rev().copied().collect();
        for idx in started {
            let provider = Arc::clone(&self.providers[idx]);
            let name = provider.name().to_string();
            let result = deadline_only(
                &self.trace,
                Stage::Stop,
                &name,
                self.policy.stop_deadline,
                async { provider.shutdown(&self.services).await },
            )
            .await;
            match result {
                Ok(()) => {
                    let _ = self.advance_component(&name, LifecycleState::Stopped);
                }
                Err(error) => {
                    self.fail_component(&name);
                    failures.push(DisposeFailure {
                        target: name,
                        stage: Stage::Stop,
                        reason: error.to_string(),
                    });
                }
            }
        }
        self.started.clear();
        failures
    }

    /// Disposes held resources in reverse dependency order. A disposer that
    /// fails leaves its resource outstanding, so the leak report names it
    /// rather than the engine claiming a clean shutdown.
    async fn dispose_all(&mut self) -> Vec<DisposeFailure> {
        let mut failures = Vec::new();
        for id in self.ledger.disposal_order() {
            let Some(entry) = self.ledger.outstanding().into_iter().find(|a| a.id == id) else {
                continue;
            };
            let target = format!("{}:{}", entry.kind, entry.label);
            let Some(disposer) = self.disposers.get(&id).cloned() else {
                continue;
            };
            match tokio::time::timeout(self.policy.dispose_deadline, disposer()).await {
                Ok(Ok(())) => {
                    if let Err(error) = self.ledger.release(id) {
                        failures.push(DisposeFailure {
                            target,
                            stage: Stage::Dispose,
                            reason: error.to_string(),
                        });
                    } else {
                        self.disposers.remove(&id);
                        self.trace
                            .record(&target, Stage::Dispose, StageOutcome::Completed);
                    }
                }
                Ok(Err(reason)) => failures.push(DisposeFailure {
                    target,
                    stage: Stage::Dispose,
                    reason,
                }),
                Err(_) => failures.push(DisposeFailure {
                    target,
                    stage: Stage::Dispose,
                    reason: format!(
                        "dispose deadline of {} ms exceeded",
                        self.policy.dispose_deadline.as_millis()
                    ),
                }),
            }
        }
        failures
    }
}

/// Runs one startup stage under both a deadline and the cancellation token.
/// Cancellation is checked first (`biased`) so an abort is never reported as a
/// timeout when both fired.
async fn guarded<F>(
    trace: &StageTrace,
    cancellation: &CancellationToken,
    stage: Stage,
    provider: &str,
    deadline: Duration,
    future: F,
) -> Result<(), LifecycleError>
where
    F: std::future::Future<Output = Result<(), BootError>>,
{
    let began = Instant::now();
    tokio::select! {
        biased;
        () = crate::lifecycle::wait_cancelled(cancellation.clone()) => {
            trace.record(provider, stage, StageOutcome::Cancelled);
            Err(LifecycleError::Cancelled { stage, provider: Some(provider.to_string()) })
        }
        result = tokio::time::timeout(deadline, future) => match result {
            Err(_) => {
                trace.record(provider, stage, StageOutcome::TimedOut);
                Err(LifecycleError::DeadlineExceeded {
                    stage,
                    deadline_ms: deadline.as_millis() as u64,
                    elapsed_ms: began.elapsed().as_millis() as u64,
                    pending: vec![provider.to_string()],
                })
            }
            Ok(Ok(())) => {
                trace.record(provider, stage, StageOutcome::Completed);
                Ok(())
            }
            Ok(Err(error)) => {
                trace.record(provider, stage, StageOutcome::Failed);
                Err(lifecycle_error_from_boot(provider, stage, error))
            }
        },
    }
}

/// Deadline-only variant for teardown, which must run even when cancelled.
async fn deadline_only<F>(
    trace: &StageTrace,
    stage: Stage,
    provider: &str,
    deadline: Duration,
    future: F,
) -> Result<(), LifecycleError>
where
    F: std::future::Future<Output = Result<(), BootError>>,
{
    let began = Instant::now();
    match tokio::time::timeout(deadline, future).await {
        Err(_) => {
            trace.record(provider, stage, StageOutcome::TimedOut);
            Err(LifecycleError::DeadlineExceeded {
                stage,
                deadline_ms: deadline.as_millis() as u64,
                elapsed_ms: began.elapsed().as_millis() as u64,
                pending: vec![provider.to_string()],
            })
        }
        Ok(Ok(())) => {
            trace.record(provider, stage, StageOutcome::Completed);
            Ok(())
        }
        Ok(Err(error)) => {
            trace.record(provider, stage, StageOutcome::Failed);
            Err(lifecycle_error_from_boot(provider, stage, error))
        }
    }
}

/// A resource teardown action, re-exported so composition roots can name it
/// without reaching into the contract module.
pub type ResourceDisposer = Disposer;

/// Convenience alias for building a disposer from an async closure.
pub fn disposer<F, Fut>(action: F) -> Disposer
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<(), String>> + Send + 'static,
{
    Arc::new(move || -> BoxFuture<'static, Result<(), String>> {
        Box::pin(action())
    })
}