//! Bounded durable workflow dispatcher (KF06 CONT-04).
//!
//! This component deliberately does not own a broker relay. Workflow state
//! transactions enqueue wake-ups through the KF04 transactional outbox; a KF04
//! consumer calls `dispatch_instance` after inbox verification. Durable SQL
//! repositories and KF05 lease fencing remain the execution authority.

use std::collections::{HashMap, HashSet};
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
    validate_lease_ttl, AttemptId, DefinitionReference, DurableWorkflowExecutionLeaseStore,
    EffectId, EffectKind, EffectRequestDigest, FailureClass, HandlerKey,
    OutcomeCertainty, RunGeneration, StepAttemptIntent, StepAttemptRecord,
    StepAttemptState, StepAttemptStore, StepCompletionCommit, StepId, WakeupReason, WorkerId,
    WorkflowCheckpointRecord, WorkflowCheckpointStore, WorkflowDefinitionManifest,
    WorkflowDefinitionRegistry, WorkflowEventType, WorkflowInstanceId,
    WorkflowInstanceRecord, WorkflowLease, WorkflowPortError, WorkflowRepository, WorkflowScope,
    WorkflowWakeup, MAX_RETRY_DELAY_MS, MAX_STEPS_PER_WORKFLOW,
};
use super::state_machine::WorkflowState;

pub type WorkflowStepFuture = Pin<Box<dyn Future<Output = WorkflowStepOutcome> + Send + 'static>>;

/// A handler receives a stable effect identity and the latest execution lease.
/// External side-effect adapters must use `effect_id` for provider idempotency
/// and enforce the lease fence in the same transaction as protected writes.
#[derive(Clone)]
pub struct WorkflowStepContext {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub step_id: StepId,
    pub attempt_number: u16,
    pub effect_id: EffectId,
    pub request_digest: EffectRequestDigest,
    lease: Arc<AsyncRwLock<WorkflowLease>>,
    lease_lost: watch::Receiver<bool>,
}

impl WorkflowStepContext {
    /// Snapshot the latest DB-authoritative lease after any heartbeat renewal.
    pub async fn lease_snapshot(&self) -> WorkflowLease {
        self.lease.read().await.clone()
    }

    /// Returns true when the heartbeat has lost the lease. Handlers should also
    /// select on `wait_for_lease_loss` while performing long-running operations.
    pub fn is_lease_lost(&self) -> bool {
        *self.lease_lost.borrow()
    }

    pub async fn wait_for_lease_loss(&self) {
        let mut receiver = self.lease_lost.clone();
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WorkflowStepOutcome {
    Succeeded(serde_json::Value),
    /// The handler can prove that the external operation was not accepted.
    RetryableFailure {
        failure_class: FailureClass,
        reason: String,
    },
    /// The handler can prove that the external operation was not accepted and
    /// retrying it would be unsafe or pointless.
    PermanentFailure {
        failure_class: FailureClass,
        reason: String,
    },
    /// The external operation may have been accepted. This outcome is never retried.
    Indeterminate {
        failure_class: FailureClass,
        reason: String,
    },
}

pub type WorkflowStepHandler =
    Arc<dyn Fn(WorkflowStepContext, serde_json::Value) -> WorkflowStepFuture + Send + Sync>;

/// Cancels a Tokio task when the owning dispatch future is dropped. Dropping a
/// raw JoinHandle detaches its task, which would let a cancelled workflow handler
/// continue after its lease heartbeat has stopped.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HandlerBindingKey {
    definition: DefinitionReference,
    step_id: StepId,
}

#[derive(Clone)]
struct HandlerBinding {
    handler_key: HandlerKey,
    handler: WorkflowStepHandler,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorkflowHandlerRegistryError {
    #[error("handler binding already exists and is immutable")]
    AlreadyRegistered,
    #[error("handler registration does not match its immutable definition reference")]
    DefinitionMismatch,
}

/// Process-local immutable code registry. Durable definitions remain in CONT-03
/// SQL storage; deployments must register every exact version/step binding before
/// admitting work for that definition digest.
#[derive(Default)]
pub struct InMemoryWorkflowHandlerRegistry {
    bindings: RwLock<HashMap<HandlerBindingKey, HandlerBinding>>,
}

impl InMemoryWorkflowHandlerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &self,
        definition: DefinitionReference,
        step_id: StepId,
        expected_handler_key: HandlerKey,
        handler: WorkflowStepHandler,
    ) -> Result<(), WorkflowHandlerRegistryError> {
        definition
            .validate()
            .map_err(|_| WorkflowHandlerRegistryError::DefinitionMismatch)?;
        let key = HandlerBindingKey {
            definition,
            step_id,
        };
        let mut bindings = self
            .bindings
            .write()
            .map_err(|_| WorkflowHandlerRegistryError::DefinitionMismatch)?;
        if bindings.contains_key(&key) {
            return Err(WorkflowHandlerRegistryError::AlreadyRegistered);
        }
        bindings.insert(
            key,
            HandlerBinding {
                handler_key: expected_handler_key,
                handler,
            },
        );
        Ok(())
    }

    /// Number of exact definition/step bindings registered by application modules.
    pub fn len(&self) -> Result<usize, WorkflowHandlerRegistryError> {
        self.bindings
            .read()
            .map(|bindings| bindings.len())
            .map_err(|_| WorkflowHandlerRegistryError::DefinitionMismatch)
    }

    /// A worker must not claim durable workflow jobs until handlers are bound.
    pub fn is_empty(&self) -> Result<bool, WorkflowHandlerRegistryError> {
        self.len().map(|length| length == 0)
    }

    fn resolve(
        &self,
        definition: &DefinitionReference,
        step_id: &StepId,
        expected_handler_key: &HandlerKey,
    ) -> Result<WorkflowStepHandler, WorkflowDispatchError> {
        let bindings = self
            .bindings
            .read()
            .map_err(|_| WorkflowDispatchError::HandlerRegistryUnavailable)?;
        let key = HandlerBindingKey {
            definition: definition.clone(),
            step_id: step_id.clone(),
        };
        let binding = bindings
            .get(&key)
            .ok_or(WorkflowDispatchError::HandlerNotRegistered)?;
        if &binding.handler_key != expected_handler_key {
            return Err(WorkflowDispatchError::HandlerKeyMismatch);
        }
        Ok(binding.handler.clone())
    }
}

#[derive(Debug, Error)]
pub enum WorkflowDispatchError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("dispatcher is at its configured concurrency limit")]
    AtCapacity,
    #[error("dispatcher is draining and no longer accepts new work")]
    Draining,
    #[error("workflow instance was not found")]
    InstanceNotFound,
    #[error("workflow instance is not runnable: {0:?}")]
    NotRunnable(WorkflowState),
    #[error("workflow definition manifest is missing")]
    DefinitionMissing,
    #[error("workflow instance definition reference and manifest disagree")]
    DefinitionMismatch,
    #[error("workflow has no dependency-ready step")]
    NoRunnableStep,
    #[error("workflow current step does not match its immutable manifest")]
    StepIdentityMismatch,
    #[error("handler is not registered for the exact definition digest and step")]
    HandlerNotRegistered,
    #[error("handler key does not match the immutable definition manifest")]
    HandlerKeyMismatch,
    #[error("handler registry lock is unavailable")]
    HandlerRegistryUnavailable,
    #[error("a previous step outcome is inconsistent with the durable checkpoint ledger")]
    AttemptLedgerInconsistent,
    #[error("step attempt limit was exceeded by stored attempt history")]
    AttemptLimitExceeded,
    #[error("workflow execution lease was lost; the running attempt is left for safe recovery")]
    LeaseLost,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum WorkflowDispatchOutcome {
    StepCompleted {
        step_id: StepId,
        next_step: Option<StepId>,
    },
    RetryScheduled {
        step_id: StepId,
        attempt_number: u16,
        delay_ms: u64,
    },
    WorkflowCompleted,
    WorkflowFailed {
        step_id: StepId,
    },
    WorkflowQuarantined {
        step_id: StepId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowDispatchReport {
    pub instance: WorkflowInstanceRecord,
    pub outcome: WorkflowDispatchOutcome,
}

#[derive(Clone, Debug)]
pub struct WorkflowDispatcherConfig {
    pub worker_id: WorkerId,
    pub max_in_flight: usize,
    pub lease_ttl_ms: u64,
}

impl WorkflowDispatcherConfig {
    pub fn validate(&self) -> Result<(), WorkflowDispatchError> {
        if self.max_in_flight == 0 || self.max_in_flight > 4_096 {
            return Err(WorkflowDispatchError::AtCapacity);
        }
        validate_lease_ttl(self.lease_ttl_ms)?;
        Ok(())
    }
}

/// One workflow step per dispatch invocation. This initial scheduler is serial
/// within an instance (it does not yet exploit manifest `max_parallel_steps`) and
/// bounded across instances. The KF04 event/outbox integration invokes this API;
/// this service does not create a second broker relay or local unbounded task queue.
pub struct WorkflowDispatcher {
    definitions: Arc<dyn WorkflowDefinitionRegistry>,
    repository: Arc<dyn WorkflowRepository>,
    leases: Arc<dyn DurableWorkflowExecutionLeaseStore>,
    attempts: Arc<dyn StepAttemptStore>,
    checkpoints: Arc<dyn WorkflowCheckpointStore>,
    handlers: Arc<InMemoryWorkflowHandlerRegistry>,
    config: WorkflowDispatcherConfig,
    admission: Arc<Semaphore>,
    accepting: AtomicBool,
}

impl WorkflowDispatcher {
    pub fn new(
        definitions: Arc<dyn WorkflowDefinitionRegistry>,
        repository: Arc<dyn WorkflowRepository>,
        leases: Arc<dyn DurableWorkflowExecutionLeaseStore>,
        attempts: Arc<dyn StepAttemptStore>,
        checkpoints: Arc<dyn WorkflowCheckpointStore>,
        handlers: Arc<InMemoryWorkflowHandlerRegistry>,
        config: WorkflowDispatcherConfig,
    ) -> Result<Self, WorkflowDispatchError> {
        config.validate()?;
        let admission = Arc::new(Semaphore::new(config.max_in_flight));
        Ok(Self {
            definitions,
            repository,
            leases,
            attempts,
            checkpoints,
            handlers,
            config,
            admission,
            accepting: AtomicBool::new(true),
        })
    }

    /// Stop accepting new wake-ups. Existing executions are allowed to finish
    /// and commit their durable outcomes; callers should then await `wait_for_drain`
    /// under their deployment's shutdown deadline.
    pub fn close_for_drain(&self) {
        self.accepting.store(false, Ordering::SeqCst);
    }

    /// Wait until every in-flight dispatch has released its admission permit.
    /// Wrap this future in a runtime shutdown timeout; on timeout, terminate the
    /// process and let the durable Running attempt be reconciled on restart.
    pub async fn wait_for_drain(&self) -> Result<(), WorkflowDispatchError> {
        self.close_for_drain();
        let permits = u32::try_from(self.config.max_in_flight)
            .map_err(|_| WorkflowDispatchError::AtCapacity)?;
        let _all_permits = self
            .admission
            .clone()
            .acquire_many_owned(permits)
            .await
            .map_err(|_| WorkflowDispatchError::Draining)?;
        Ok(())
    }

    /// Stable worker identity used by the KF03 durable job bridge. Both the
    /// workflow lease and the job claim must be owned by the same runtime worker.
    pub fn worker_id(&self) -> &WorkerId {
        &self.config.worker_id
    }

    /// Fail-fast admission applies backpressure to the KF04 consumer: when all
    /// slots are occupied, the caller must retry/nack the event instead of
    /// spawning another unbounded task.
    pub async fn dispatch_instance(
        &self,
        scope: WorkflowScope,
        instance_id: WorkflowInstanceId,
    ) -> Result<WorkflowDispatchReport, WorkflowDispatchError> {
        if !self.accepting.load(Ordering::SeqCst) {
            return Err(WorkflowDispatchError::Draining);
        }
        let _permit: OwnedSemaphorePermit = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| WorkflowDispatchError::AtCapacity)?;
        // Close the admission race with `close_for_drain`: a caller that read
        // accepting=true just before shutdown must not start a new lease after
        // drain has begun.
        if !self.accepting.load(Ordering::SeqCst) {
            return Err(WorkflowDispatchError::Draining);
        }

        let initial_lease = self
            .leases
            .acquire(
                &scope,
                instance_id,
                self.config.worker_id.clone(),
                self.config.lease_ttl_ms,
            )
            .await?;
        let lease_state = Arc::new(AsyncRwLock::new(initial_lease.clone()));
        let result = self
            .dispatch_claimed(scope, instance_id, lease_state.clone())
            .await;
        let current_lease = lease_state.read().await.clone();
        if let Err(release_error) = self.leases.release(current_lease).await {
            // A successful outcome commit is authoritative. Returning a retryable
            // dispatch error after commit could bypass a delayed wake-up on the
            // caller's retry path. The database lease will expire if release fails.
            tracing::warn!(error = %release_error, "workflow lease release failed; relying on database expiry");
        }
        result
    }

    async fn dispatch_claimed(
        &self,
        scope: WorkflowScope,
        instance_id: WorkflowInstanceId,
        lease_state: Arc<AsyncRwLock<WorkflowLease>>,
    ) -> Result<WorkflowDispatchReport, WorkflowDispatchError> {
        let instance = self
            .repository
            .get(&scope, instance_id)
            .await?
            .ok_or(WorkflowDispatchError::InstanceNotFound)?;
        if instance.scope != scope {
            return Err(WorkflowPortError::ScopeMismatch.into());
        }
        if instance.state != WorkflowState::Running {
            return Err(WorkflowDispatchError::NotRunnable(instance.state));
        }
        let manifest = self
            .definitions
            .get(&instance.definition)
            .await?
            .ok_or(WorkflowDispatchError::DefinitionMissing)?;
        manifest
            .validate()
            .map_err(|_| WorkflowDispatchError::DefinitionMismatch)?;
        if manifest
            .reference(scope.clone())
            .map_err(|_| WorkflowDispatchError::DefinitionMismatch)?
            != instance.definition
        {
            return Err(WorkflowDispatchError::DefinitionMismatch);
        }

        let checkpoints = self.load_checkpoints(&scope, instance_id).await?;
        let completed: HashSet<StepId> = checkpoints
            .iter()
            .filter(|checkpoint| checkpoint.run_generation == instance.run_generation)
            .map(|checkpoint| checkpoint.step_id.clone())
            .collect();
        let step = select_runnable_step(&manifest, &instance, &completed)?;
        let handler =
            self.handlers
                .resolve(&instance.definition, &step.step_id, &step.handler_key)?;
        let input = build_step_input(&instance, step, &checkpoints);
        let request_digest = EffectRequestDigest::for_payload(&input).map_err(|error| {
            WorkflowDispatchError::Port(WorkflowPortError::Adapter(error.to_string()))
        })?;
        let effect_id = EffectId::derive(
            &scope,
            instance_id,
            instance.run_generation,
            &step.step_id,
            EffectKind::Forward,
            "default",
        )
        .map_err(|error| {
            WorkflowDispatchError::Port(WorkflowPortError::Adapter(error.to_string()))
        })?;

        let latest = self.attempts.latest_for_effect(&scope, effect_id).await?;
        let attempt_number = match latest.as_ref() {
            Some(record) => {
                match record.state {
                    StepAttemptState::Intent => record.intent.attempt_number,
                    StepAttemptState::Running => {
                        let lease = lease_state.read().await.clone();
                        let report = self.commit_indeterminate(&instance, step, record, lease,
                        "previous worker left an attempt in Running; external acceptance is unknown").await?;
                        return Ok(report);
                    }
                    StepAttemptState::RetryableFailure => record
                        .intent
                        .attempt_number
                        .checked_add(1)
                        .ok_or(WorkflowDispatchError::AttemptLimitExceeded)?,
                    StepAttemptState::Indeterminate
                    | StepAttemptState::Succeeded
                    | StepAttemptState::PermanentFailure => {
                        return Err(WorkflowDispatchError::AttemptLedgerInconsistent);
                    }
                }
            }
            None => 1,
        };
        if attempt_number > step.retry_policy.max_attempts {
            return Err(WorkflowDispatchError::AttemptLimitExceeded);
        }
        let attempt_id = derive_attempt_id(effect_id, attempt_number);
        let intent = StepAttemptIntent {
            scope: scope.clone(),
            instance_id,
            run_generation: instance.run_generation,
            step_id: step.step_id.clone(),
            attempt_id,
            attempt_number,
            effect_id,
            request_digest: request_digest.clone(),
            input: input.clone(),
        };
        let existing_or_new = self.attempts.begin(intent).await?;
        if existing_or_new.state != StepAttemptState::Intent {
            if existing_or_new.state == StepAttemptState::Running {
                let lease = lease_state.read().await.clone();
                return self
                    .commit_indeterminate(
                        &instance,
                        step,
                        &existing_or_new,
                        lease,
                        "attempt was already Running before this worker could invoke the handler",
                    )
                    .await;
            }
            return Err(WorkflowDispatchError::AttemptLedgerInconsistent);
        }
        let lease_for_start = lease_state.read().await.clone();
        let started = self
            .attempts
            .mark_running(&scope, instance_id, attempt_id, lease_for_start)
            .await?;
        if !started {
            let refreshed = self
                .attempts
                .get(&scope, attempt_id)
                .await?
                .ok_or(WorkflowDispatchError::AttemptLedgerInconsistent)?;
            if refreshed.state == StepAttemptState::Running {
                let lease = lease_state.read().await.clone();
                return self.commit_indeterminate(&instance, step, &refreshed, lease,
                    "attempt transition was observed as already Running; refusing duplicate invocation").await;
            }
            return Err(WorkflowDispatchError::AttemptLedgerInconsistent);
        }

        let (lease_lost_tx, lease_lost_rx) = watch::channel(false);
        let _heartbeat = AbortOnDrop(self.start_heartbeat(lease_state.clone(), lease_lost_tx));
        let context = WorkflowStepContext {
            scope: scope.clone(),
            instance_id,
            run_generation: instance.run_generation,
            step_id: step.step_id.clone(),
            attempt_number,
            effect_id,
            request_digest,
            lease: lease_state.clone(),
            lease_lost: lease_lost_rx.clone(),
        };
        // Keep the handler in an owned task so panic is observable as JoinError,
        // and use abort-on-drop so cancelling this dispatch cannot detach it.
        let mut handler_task = AbortOnDrop(tokio::spawn(handler(context, input)));
        let handler_abort = handler_task.0.abort_handle();
        let timeout =
            tokio::time::timeout(Duration::from_millis(step.timeout_ms), &mut handler_task.0);
        tokio::pin!(timeout);
        let selected = tokio::select! {
            result = &mut timeout => Some(result),
            _ = wait_for_lease_loss(lease_lost_rx) => None,
        };
        let current_lease = lease_state.read().await.clone();
        let handler_outcome = match selected {
            None => {
                handler_abort.abort();
                return Err(WorkflowDispatchError::LeaseLost);
            }
            Some(Err(_elapsed)) => {
                handler_abort.abort();
                WorkflowStepOutcome::Indeterminate {
                    failure_class: FailureClass::parse("workflow.timeout").expect("static failure class is valid"),
                    reason: "step handler deadline elapsed; external acceptance is unknown".into(),
                }
            }
            Some(Ok(Ok(outcome))) => outcome,
            Some(Ok(Err(join_error))) => WorkflowStepOutcome::Indeterminate {
                failure_class: FailureClass::parse(if join_error.is_panic() { "workflow.handler_panic" } else { "workflow.handler_cancelled" })
                    .expect("static failure class is valid"),
                reason: "step handler task terminated without a durable outcome; external acceptance is unknown".into(),
            },
        };
        self.commit_handler_outcome(
            &instance,
            step,
            &existing_or_new,
            current_lease,
            handler_outcome,
        )
        .await
    }

    async fn load_checkpoints(
        &self,
        scope: &WorkflowScope,
        instance_id: WorkflowInstanceId,
    ) -> Result<Vec<WorkflowCheckpointRecord>, WorkflowDispatchError> {
        use super::contracts::MAX_EVENT_PAGE_SIZE;
        let mut all = Vec::with_capacity(MAX_STEPS_PER_WORKFLOW);
        let mut after: Option<StepId> = None;
        // 1024 is the contract maximum; two 1000-row pages are sufficient.
        for _ in 0..2 {
            let page = self
                .checkpoints
                .list_for_instance(scope, instance_id, after.clone(), MAX_EVENT_PAGE_SIZE)
                .await?;
            if page.is_empty() {
                break;
            }
            after = page.last().map(|item| item.step_id.clone());
            let page_len = page.len();
            all.extend(page);
            if page_len < MAX_EVENT_PAGE_SIZE {
                break;
            }
        }
        if all.len() > MAX_STEPS_PER_WORKFLOW {
            return Err(WorkflowDispatchError::AttemptLedgerInconsistent);
        }
        Ok(all)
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
                match leases.renew(lease, ttl_ms).await {
                    Ok(renewed) => *lease_state.write().await = renewed,
                    Err(error) => {
                        tracing::error!(error = %error, "workflow execution lease heartbeat failed; handler cancellation requested");
                        let _ = lease_lost_tx.send(true);
                        return;
                    }
                }
            }
        })
    }

    async fn commit_handler_outcome(
        &self,
        instance: &WorkflowInstanceRecord,
        step: &super::contracts::WorkflowStepManifest,
        attempt: &StepAttemptRecord,
        lease: WorkflowLease,
        outcome: WorkflowStepOutcome,
    ) -> Result<WorkflowDispatchReport, WorkflowDispatchError> {
        let (
            attempt_state,
            certainty,
            failure_class,
            output,
            next_state,
            next_step,
            delay_ms,
            reason,
        ) = match outcome {
            WorkflowStepOutcome::Succeeded(output) => {
                let mut completed = HashSet::new();
                for checkpoint in self.load_checkpoints(&instance.scope, instance.id).await? {
                    if checkpoint.run_generation == instance.run_generation {
                        completed.insert(checkpoint.step_id);
                    }
                }
                completed.insert(step.step_id.clone());
                let manifest = self
                    .definitions
                    .get(&instance.definition)
                    .await?
                    .ok_or(WorkflowDispatchError::DefinitionMissing)?;
                let next = manifest
                    .steps
                    .iter()
                    .find(|candidate| {
                        !completed.contains(&candidate.step_id)
                            && candidate
                                .dependencies
                                .iter()
                                .all(|dependency| completed.contains(dependency))
                    })
                    .map(|candidate| candidate.step_id.clone());
                let state = if next.is_some() {
                    WorkflowState::Running
                } else {
                    WorkflowState::Completed
                };
                (
                    StepAttemptState::Succeeded,
                    OutcomeCertainty::Accepted,
                    None,
                    Some(output),
                    state,
                    next,
                    0,
                    "step completed with accepted outcome".to_string(),
                )
            }
            WorkflowStepOutcome::RetryableFailure {
                failure_class,
                reason,
            } => {
                let delay = retry_delay_ms(
                    &step.retry_policy,
                    attempt.intent.attempt_number,
                    attempt.intent.effect_id,
                );
                if attempt.intent.attempt_number >= step.retry_policy.max_attempts {
                    (
                        StepAttemptState::PermanentFailure,
                        OutcomeCertainty::NotAccepted,
                        Some(failure_class),
                        None,
                        WorkflowState::Failed,
                        None,
                        0,
                        reason,
                    )
                } else {
                    (
                        StepAttemptState::RetryableFailure,
                        OutcomeCertainty::NotAccepted,
                        Some(failure_class),
                        None,
                        WorkflowState::Running,
                        Some(step.step_id.clone()),
                        delay,
                        reason,
                    )
                }
            }
            WorkflowStepOutcome::PermanentFailure {
                failure_class,
                reason,
            } => (
                StepAttemptState::PermanentFailure,
                OutcomeCertainty::NotAccepted,
                Some(failure_class),
                None,
                WorkflowState::Failed,
                None,
                0,
                reason,
            ),
            WorkflowStepOutcome::Indeterminate {
                failure_class,
                reason,
            } => (
                StepAttemptState::Indeterminate,
                OutcomeCertainty::Indeterminate,
                Some(failure_class),
                None,
                WorkflowState::Quarantined,
                None,
                0,
                reason,
            ),
        };
        let event_id = Uuid::now_v7();
        let (event_type, wakeup_reason) = match attempt_state {
            StepAttemptState::Succeeded => ("workflow.step.completed", Some("workflow.step.ready")),
            StepAttemptState::RetryableFailure => {
                ("workflow.step.retry_scheduled", Some("workflow.step.retry"))
            }
            StepAttemptState::PermanentFailure => ("workflow.step.failed", None),
            StepAttemptState::Indeterminate => ("workflow.step.indeterminate", None),
            _ => return Err(WorkflowDispatchError::AttemptLedgerInconsistent),
        };
        let wakeup = wakeup_reason.map(|reason| WorkflowWakeup {
            event_id,
            scope: instance.scope.clone(),
            instance_id: instance.id,
            reason: WakeupReason::parse(reason).expect("static wake-up reason is valid"),
            not_before_delay_ms: delay_ms,
        });
        let output_digest = output
            .as_ref()
            .map(EffectRequestDigest::for_payload)
            .transpose()
            .map_err(|error| {
                WorkflowDispatchError::Port(WorkflowPortError::Adapter(error.to_string()))
            })?;
        let payload = serde_json::json!({
            "step_id": step.step_id.as_str(),
            "attempt_number": attempt.intent.attempt_number,
            "effect_id": attempt.intent.effect_id.0,
            "outcome": format!("{:?}", attempt_state).to_ascii_lowercase(),
            "certainty": format!("{:?}", certainty).to_ascii_lowercase(),
            "output_sha256": output_digest.map(|digest| digest.as_str().to_owned()),
            "failure_class": failure_class.as_ref().map(|class| class.as_str()),
            // Free-form handler text can contain secrets or personal data. Persist
            // only a bounded digest; detailed diagnostics belong in a separately
            // governed, redacted telemetry sink.
            "reason_sha256": reason_digest(&reason),
        });
        let commit = StepCompletionCommit {
            scope: instance.scope.clone(),
            instance_id: instance.id,
            event_id,
            expected_instance_version: instance.version,
            run_generation: instance.run_generation,
            lease_id: lease.lease_id,
            lease_owner_id: lease.owner_id.clone(),
            fence_generation: lease.fence_generation,
            attempt_id: attempt.intent.attempt_id,
            expected_state: instance.state,
            step_id: step.step_id.clone(),
            effect_id: attempt.intent.effect_id,
            outcome: attempt_state,
            certainty,
            failure_class,
            output,
            next_state,
            next_step: next_step.clone(),
            event_type: WorkflowEventType::parse(event_type)
                .expect("static workflow event type is valid"),
            event_payload: payload,
            wakeup,
            approval_gate: None,
            scheduled_timer: None,
        };
        let updated = self.repository.commit_step_completion(commit).await?;
        let report_outcome = match attempt_state {
            StepAttemptState::Succeeded if updated.state == WorkflowState::Completed => {
                WorkflowDispatchOutcome::WorkflowCompleted
            }
            StepAttemptState::Succeeded => WorkflowDispatchOutcome::StepCompleted {
                step_id: step.step_id.clone(),
                next_step,
            },
            StepAttemptState::RetryableFailure => WorkflowDispatchOutcome::RetryScheduled {
                step_id: step.step_id.clone(),
                attempt_number: attempt.intent.attempt_number,
                delay_ms,
            },
            StepAttemptState::PermanentFailure => WorkflowDispatchOutcome::WorkflowFailed {
                step_id: step.step_id.clone(),
            },
            StepAttemptState::Indeterminate => WorkflowDispatchOutcome::WorkflowQuarantined {
                step_id: step.step_id.clone(),
            },
            _ => return Err(WorkflowDispatchError::AttemptLedgerInconsistent),
        };
        Ok(WorkflowDispatchReport {
            instance: updated,
            outcome: report_outcome,
        })
    }

    async fn commit_indeterminate(
        &self,
        instance: &WorkflowInstanceRecord,
        step: &super::contracts::WorkflowStepManifest,
        attempt: &StepAttemptRecord,
        lease: WorkflowLease,
        reason: &str,
    ) -> Result<WorkflowDispatchReport, WorkflowDispatchError> {
        if !matches!(
            attempt.state,
            StepAttemptState::Intent | StepAttemptState::Running
        ) {
            return Err(WorkflowDispatchError::AttemptLedgerInconsistent);
        }
        self.commit_handler_outcome(
            instance,
            step,
            attempt,
            lease,
            WorkflowStepOutcome::Indeterminate {
                failure_class: FailureClass::parse("workflow.uncertain")
                    .expect("static failure class is valid"),
                reason: reason.to_string(),
            },
        )
        .await
    }
}

async fn wait_for_lease_loss(mut receiver: watch::Receiver<bool>) {
    loop {
        if *receiver.borrow() {
            return;
        }
        if receiver.changed().await.is_err() {
            return;
        }
    }
}

fn select_runnable_step<'a>(
    manifest: &'a WorkflowDefinitionManifest,
    instance: &WorkflowInstanceRecord,
    completed: &HashSet<StepId>,
) -> Result<&'a super::contracts::WorkflowStepManifest, WorkflowDispatchError> {
    if let Some(current) = &instance.current_step {
        let step = manifest
            .steps
            .iter()
            .find(|step| &step.step_id == current)
            .ok_or(WorkflowDispatchError::StepIdentityMismatch)?;
        if completed.contains(current)
            || !step
                .dependencies
                .iter()
                .all(|dependency| completed.contains(dependency))
        {
            return Err(WorkflowDispatchError::StepIdentityMismatch);
        }
        return Ok(step);
    }
    manifest
        .steps
        .iter()
        .find(|step| {
            !completed.contains(&step.step_id)
                && step
                    .dependencies
                    .iter()
                    .all(|dependency| completed.contains(dependency))
        })
        .ok_or(WorkflowDispatchError::NoRunnableStep)
}

fn build_step_input(
    instance: &WorkflowInstanceRecord,
    step: &super::contracts::WorkflowStepManifest,
    checkpoints: &[WorkflowCheckpointRecord],
) -> serde_json::Value {
    let relevant: HashMap<&str, &serde_json::Value> = checkpoints
        .iter()
        .filter(|checkpoint| checkpoint.run_generation == instance.run_generation)
        .map(|checkpoint| (checkpoint.step_id.as_str(), &checkpoint.output))
        .collect();
    match step.dependencies.as_slice() {
        [] => instance.input.clone(),
        [dependency] => relevant
            .get(dependency.as_str())
            .map(|value| (**value).clone())
            .unwrap_or(serde_json::Value::Null),
        dependencies => {
            let mut values = serde_json::Map::new();
            for dependency in dependencies {
                if let Some(value) = relevant.get(dependency.as_str()) {
                    values.insert(dependency.as_str().to_string(), (**value).clone());
                }
            }
            serde_json::json!({"workflow_input":instance.input,"dependencies":values})
        }
    }
}

fn derive_attempt_id(effect_id: EffectId, attempt_number: u16) -> AttemptId {
    AttemptId(Uuid::new_v5(&effect_id.0, &attempt_number.to_be_bytes()))
}

fn retry_delay_ms(
    policy: &super::contracts::RetryPolicy,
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
            .expect("digest prefix has eight bytes"),
    );
    let width = spread.saturating_mul(2).saturating_add(1).max(1);
    // Jitter must not escape the declared bound. `base` is capped at
    // `max_delay_ms`, but the symmetric spread is applied *after* that cap, so
    // the raw result lands in `[max - spread, max + spread]` and a policy that
    // says "never wait longer than max_delay_ms" could wait longer than
    // `max_delay_ms`. Clamping to the same ceiling as `base` makes the
    // documented bound the actual bound.
    base.saturating_sub(spread)
        .saturating_add(sample % width)
        .min(policy.max_delay_ms)
        .min(MAX_RETRY_DELAY_MS)
}

fn bounded_reason(reason: &str) -> String {
    let mut end = reason.len().min(1_024);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    reason[..end].to_string()
}

fn reason_digest(reason: &str) -> String {
    use sha2::Digest;
    let bounded = bounded_reason(reason);
    let digest = sha2::Sha256::digest(bounded.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    // `InstanceVersion` is constructed only by these tests.
    use super::super::contracts::InstanceVersion;
    use crate::workflows::contracts::{DefinitionDigest, DefinitionVersion, WorkflowId};

    fn definition_reference() -> DefinitionReference {
        DefinitionReference {
            scope: WorkflowScope::Platform,
            workflow_id: WorkflowId::parse("payments.capture").unwrap(),
            version: DefinitionVersion::new(1).unwrap(),
            digest: DefinitionDigest::parse("a".repeat(64)).unwrap(),
        }
    }

    #[tokio::test]
    async fn abort_on_drop_cancels_owned_handler_task() {
        struct SignalOnDrop(Option<tokio::sync::oneshot::Sender<()>>);
        impl Drop for SignalOnDrop {
            fn drop(&mut self) {
                if let Some(sender) = self.0.take() {
                    let _ = sender.send(());
                }
            }
        }

        let (started_sender, started_receiver) = tokio::sync::oneshot::channel();
        let (dropped_sender, dropped_receiver) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let _signal = SignalOnDrop(Some(dropped_sender));
            let _ = started_sender.send(());
            std::future::pending::<()>().await;
        });
        started_receiver.await.expect("handler task should start");
        drop(AbortOnDrop(task));
        tokio::time::timeout(Duration::from_secs(1), dropped_receiver)
            .await
            .expect("owned handler task should be aborted")
            .expect("task cancellation signal should be delivered");
    }

    #[test]
    fn handler_registration_is_pinned_to_immutable_definition_and_step() {
        let registry = InMemoryWorkflowHandlerRegistry::new();
        let handler_key = HandlerKey::parse("payments.capture.v1").unwrap();
        let handler: WorkflowStepHandler = Arc::new(|_, _| {
            Box::pin(async { WorkflowStepOutcome::Succeeded(serde_json::json!({"ok":true})) })
        });
        registry
            .register(
                definition_reference(),
                StepId::parse("capture").unwrap(),
                handler_key.clone(),
                handler.clone(),
            )
            .unwrap();
        assert_eq!(
            registry.register(
                definition_reference(),
                StepId::parse("capture").unwrap(),
                handler_key,
                handler
            ),
            Err(WorkflowHandlerRegistryError::AlreadyRegistered)
        );
    }

    #[test]
    fn handler_registry_rejects_a_runtime_handler_key_mismatch() {
        let registry = InMemoryWorkflowHandlerRegistry::new();
        let registered_key = HandlerKey::parse("payments.capture.v1").unwrap();
        let requested_key = HandlerKey::parse("payments.capture.v2").unwrap();
        let handler: WorkflowStepHandler = Arc::new(|_, _| {
            Box::pin(async { WorkflowStepOutcome::Succeeded(serde_json::json!({"ok":true})) })
        });
        let step = StepId::parse("capture").unwrap();
        registry
            .register(
                definition_reference(),
                step.clone(),
                registered_key,
                handler,
            )
            .unwrap();
        assert!(matches!(
            registry.resolve(&definition_reference(), &step, &requested_key),
            Err(WorkflowDispatchError::HandlerKeyMismatch)
        ));
    }

    #[test]
    fn attempt_identity_is_stable_per_attempt_but_distinct_between_retries() {
        let effect = EffectId(Uuid::from_u128(7));
        let first = derive_attempt_id(effect, 1);
        assert_eq!(first, derive_attempt_id(effect, 1));
        assert_ne!(first, derive_attempt_id(effect, 2));
    }

    #[test]
    fn dependency_input_uses_only_current_run_checkpoints() {
        use crate::workflows::contracts::{
            RunGeneration, WorkflowCheckpointRecord, WorkflowInstanceId,
        };
        let instance_id = WorkflowInstanceId::new();
        let step = super::super::contracts::WorkflowStepManifest {
            step_id: StepId::parse("settle").unwrap(),
            ordinal: 1,
            handler_key: HandlerKey::parse("payments.settle.v1").unwrap(),
            compensation_handler_key: None,
            dependencies: vec![StepId::parse("capture").unwrap()],
            timeout_ms: 1000,
            retry_policy: super::super::contracts::RetryPolicy::default(),
        };
        let instance = WorkflowInstanceRecord {
            scope: WorkflowScope::Platform,
            id: instance_id,
            definition: definition_reference(),
            state: WorkflowState::Running,
            input: serde_json::json!({"order":7}),
            current_output: serde_json::Value::Null,
            current_step: Some(StepId::parse("settle").unwrap()),
            run_generation: RunGeneration::new(2).unwrap(),
            version: InstanceVersion::new(1).unwrap(),
            created_at_epoch_ms: 1,
            updated_at_epoch_ms: 1,
        };
        let current = WorkflowCheckpointRecord {
            scope: WorkflowScope::Platform,
            instance_id,
            run_generation: RunGeneration::new(2).unwrap(),
            step_id: StepId::parse("capture").unwrap(),
            attempt_id: AttemptId::new(),
            effect_id: EffectId(Uuid::new_v4()),
            output: serde_json::json!({"payment_id":"p-1"}),
            output_sha256: "a".repeat(64),
            completed_at_epoch_ms: 2,
        };
        let old_run = WorkflowCheckpointRecord {
            run_generation: RunGeneration::new(1).unwrap(),
            ..current.clone()
        };
        assert_eq!(
            build_step_input(&instance, &step, &[old_run, current]),
            serde_json::json!({"payment_id":"p-1"})
        );
    }

    #[test]
    fn reason_digest_is_bounded_and_never_returns_handler_text() {
        let private_text = "sensitive customer details".to_string();
        let digest = reason_digest(&private_text);
        assert_eq!(digest.len(), 64);
        assert!(!digest.contains("sensitive"));
        assert_eq!(digest, reason_digest(&private_text));
    }

    #[test]
    fn retry_delay_is_deterministic_bounded_and_jittered() {
        let policy = super::super::contracts::RetryPolicy {
            max_attempts: 5,
            initial_delay_ms: 100,
            max_delay_ms: 1_000,
            jitter_percent: 20,
        };
        let effect = EffectId(Uuid::from_u128(42));
        let first = retry_delay_ms(&policy, 2, effect);
        assert_eq!(first, retry_delay_ms(&policy, 2, effect));
        assert!((160..=240).contains(&first));
        assert!(retry_delay_ms(&policy, 5, effect) <= 1_000);
    }

    #[test]
    fn dependency_selection_requires_every_predecessor_checkpoint() {
        use crate::workflows::contracts::{DefinitionVersion, RetryPolicy, WorkflowStepManifest};
        let manifest = WorkflowDefinitionManifest {
            workflow_id: WorkflowId::parse("payments.capture").unwrap(),
            version: DefinitionVersion::new(1).unwrap(),
            schema_version: 1,
            canonicalization_version: 1,
            compatibility: super::super::contracts::DefinitionCompatibility::Isolated,
            max_runtime_ms: 60_000,
            max_parallel_steps: 2,
            input_schema: None,
            output_schema: None,
            steps: vec![
                WorkflowStepManifest {
                    step_id: StepId::parse("prepare").unwrap(),
                    ordinal: 0,
                    handler_key: HandlerKey::parse("payments.prepare.v1").unwrap(),
                    compensation_handler_key: None,
                    dependencies: vec![],
                    timeout_ms: 5_000,
                    retry_policy: RetryPolicy::default(),
                },
                WorkflowStepManifest {
                    step_id: StepId::parse("capture").unwrap(),
                    ordinal: 1,
                    handler_key: HandlerKey::parse("payments.capture.v1").unwrap(),
                    compensation_handler_key: None,
                    dependencies: vec![StepId::parse("prepare").unwrap()],
                    timeout_ms: 5_000,
                    retry_policy: RetryPolicy::default(),
                },
            ],
        };
        let instance = WorkflowInstanceRecord {
            scope: WorkflowScope::Platform,
            id: WorkflowInstanceId::new(),
            definition: definition_reference(),
            state: WorkflowState::Running,
            input: serde_json::json!({}),
            current_output: serde_json::Value::Null,
            current_step: None,
            run_generation: RunGeneration::new(1).unwrap(),
            version: InstanceVersion::new(1).unwrap(),
            created_at_epoch_ms: 1,
            updated_at_epoch_ms: 1,
        };
        assert_eq!(
            select_runnable_step(&manifest, &instance, &HashSet::new())
                .unwrap()
                .step_id
                .as_str(),
            "prepare"
        );
        let completed = HashSet::from([StepId::parse("prepare").unwrap()]);
        assert_eq!(
            select_runnable_step(&manifest, &instance, &completed)
                .unwrap()
                .step_id
                .as_str(),
            "capture"
        );
    }
}

