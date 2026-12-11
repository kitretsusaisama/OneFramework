//! KF06 CONT-04-02: bridge workflow wake-ups onto the durable KF03 job queue.
//!
//! Queue claims are explicitly filtered to the `workflow` queue so this worker
//! cannot steal and fail unrelated application jobs. Job claims are heartbeated
//! with the KF03 claim-generation fence while the KF06 dispatcher independently
//! renews its database-authoritative workflow lease.

use std::sync::Arc;
use std::time::Duration;

use eghil_foundation::{AppError, ExecutionId, TenantId};
use eghil_jobs::{DurableJob, JobStatus, JobStore, JobStoreAdmin};
use platform_services::workflows::{
    WorkflowDispatchError, WorkflowDispatchJobPayload, WorkflowDispatcher, WorkflowScope,
    WorkflowWakeup, WORKFLOW_DISPATCH_DEADLINE_MS, WORKFLOW_DISPATCH_JOB_NAME,
    WORKFLOW_DISPATCH_MAX_ATTEMPTS, WORKFLOW_DISPATCH_QUEUE,
};
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use uuid::Uuid;

mod wakeup_handoff;
#[cfg(feature = "mysql")]
pub use wakeup_handoff::MySqlWorkflowWakeupHandoff;
#[cfg(feature = "postgres")]
pub use wakeup_handoff::PgWorkflowWakeupHandoff;
pub use wakeup_handoff::{
    WorkflowWakeupHandoffOutcome, WorkflowWakeupOutboxEvent, WorkflowWakeupRepumpReport,
    MAX_REPUMP_BATCH, WORKFLOW_WAKEUP_CONSUMER_ID, WORKFLOW_WAKEUP_OUTBOX_SCHEMA,
};

/// Convert one canonical wake-up into a stable KF03 durable job. The
/// `available_at` field is the sole schedule authority; the original delay is
/// normalized out of the persisted payload so a re-pump never applies it twice.
pub fn durable_job_for_workflow_wakeup(wakeup: WorkflowWakeup) -> Result<DurableJob, AppError> {
    let validated = WorkflowDispatchJobPayload::from_wakeup(wakeup.clone())
        .map_err(|error| AppError::validation(format!("invalid workflow wake-up: {error}")))?;
    let delay_ms = i64::try_from(validated.wakeup.not_before_delay_ms)
        .map_err(|_| AppError::validation("workflow wake-up delay exceeds supported range"))?;
    let available_at = OffsetDateTime::now_utc() + time::Duration::milliseconds(delay_ms);
    durable_job_for_workflow_wakeup_at(wakeup, available_at)
}

/// Build a durable job using the exact database-scheduled wake-up instant.
///
/// `not_before_delay_ms` is deliberately normalized to zero in the job payload:
/// the authoritative schedule is `jobs_queue.available_at`. This prevents a
/// replay/re-pump performed later from applying the original delay a second
/// time, while preserving the deterministic payload used for duplicate checks.
pub fn durable_job_for_workflow_wakeup_at(
    mut wakeup: WorkflowWakeup,
    available_at: OffsetDateTime,
) -> Result<DurableJob, AppError> {
    if wakeup.not_before_delay_ms > platform_services::workflows::MAX_RETRY_DELAY_MS {
        return Err(AppError::validation(
            "workflow wake-up delay exceeds configured bound",
        ));
    }
    wakeup.not_before_delay_ms = 0;
    let payload = WorkflowDispatchJobPayload::from_wakeup(wakeup)
        .map_err(|error| AppError::validation(format!("invalid workflow wake-up: {error}")))?;
    let now = OffsetDateTime::now_utc();
    let deadline = now + time::Duration::milliseconds(WORKFLOW_DISPATCH_DEADLINE_MS);
    let tenant_id = match &payload.wakeup.scope {
        WorkflowScope::Platform => None,
        WorkflowScope::Tenant(tenant) => Some(TenantId::from_uuid(tenant.0)),
    };
    let serialized = serde_json::to_value(&payload).map_err(|error| {
        AppError::validation(format!(
            "workflow job payload serialization failed: {error}"
        ))
    })?;
    let job = DurableJob {
        id: payload.durable_job_id(),
        execution_id: ExecutionId::from_uuid(payload.wakeup.event_id),
        name: WORKFLOW_DISPATCH_JOB_NAME.to_owned(),
        schema_version: 1,
        payload: serialized,
        queue: WORKFLOW_DISPATCH_QUEUE.to_owned(),
        attempt: 0,
        claim_generation: 0,
        max_attempts: WORKFLOW_DISPATCH_MAX_ATTEMPTS,
        deadline,
        available_at,
        status: JobStatus::Pending,
        priority: 0,
        claimed_by: None,
        claimed_at: None,
        lease_expires_at: None,
        causation_id: None,
        correlation_id: None,
        last_error: None,
        enqueued_at: now,
        finished_at: None,
        tenant_id,
    };
    job.validate_enqueue_state()?;
    Ok(job)
}

/// Idempotently ensure the wake-up's deterministic job exists.
///
/// A duplicate key with a different payload, queue, job type or tenant is a
/// hard conflict. A database failure is not mistaken for a duplicate.
pub fn enqueue_workflow_wakeup<S>(store: &S, wakeup: WorkflowWakeup) -> Result<Uuid, AppError>
where
    S: JobStore + JobStoreAdmin,
{
    let job = durable_job_for_workflow_wakeup(wakeup)?;
    let id = job.id;
    match store.enqueue(job.clone()) {
        Ok(inserted) => Ok(inserted),
        Err(insert_error) => match store.get(id)? {
            Some(existing)
                if existing.id == id
                    && existing.name == job.name
                    && existing.queue == job.queue
                    && existing.payload == job.payload
                    && existing.schema_version == job.schema_version
                    && existing.max_attempts == job.max_attempts
                    && existing.tenant_id == job.tenant_id
                    && existing.execution_id == job.execution_id =>
            {
                Ok(id)
            }
            Some(_) => Err(AppError::conflict(
                "workflow wake-up job identity is already bound to different content",
            )),
            None => Err(insert_error),
        },
    }
}

#[derive(Clone, Debug)]
pub struct WorkflowJobWorkerConfig {
    pub worker_id: platform_services::workflows::WorkerId,
    /// JobStore::claim uses the KF03 default 900-second lease. The heartbeat
    /// must run at no more than one-third of that interval.
    pub heartbeat_interval_ms: u64,
}

impl WorkflowJobWorkerConfig {
    pub fn validate(&self) -> Result<(), AppError> {
        let max_interval = eghil_jobs::DEFAULT_CLAIM_LEASE_SECS.saturating_mul(1_000) / 3;
        if self.heartbeat_interval_ms == 0 || self.heartbeat_interval_ms > max_interval {
            return Err(AppError::validation(format!(
                "workflow job heartbeat must be between 1 and {max_interval} milliseconds"
            )));
        }
        Ok(())
    }
}

/// One-at-a-time worker bridge. Horizontal scaling is provided by multiple
/// instances using the KF03 SKIP LOCKED claim operation, not a local queue.
pub struct WorkflowJobWorker {
    store: Arc<dyn JobStore>,
    admin: Arc<dyn JobStoreAdmin>,
    dispatcher: Arc<WorkflowDispatcher>,
    config: WorkflowJobWorkerConfig,
}

impl WorkflowJobWorker {
    pub fn new(
        store: Arc<dyn JobStore>,
        admin: Arc<dyn JobStoreAdmin>,
        dispatcher: Arc<WorkflowDispatcher>,
        config: WorkflowJobWorkerConfig,
    ) -> Result<Self, AppError> {
        config.validate()?;
        if dispatcher.worker_id() != &config.worker_id {
            return Err(AppError::validation(
                "KF03 job owner and KF06 workflow lease owner must use the same worker identity",
            ));
        }
        Ok(Self {
            store,
            admin,
            dispatcher,
            config,
        })
    }

    /// Claim and process at most one workflow job. Returns false when the
    /// workflow queue has no due job; other queues are never inspected.
    pub async fn pump_once(&self) -> Result<bool, AppError> {
        let store = Arc::clone(&self.store);
        let worker = self.config.worker_id.as_str().to_owned();
        let job = tokio::task::spawn_blocking(move || {
            store.claim_from_queue(&worker, WORKFLOW_DISPATCH_QUEUE)
        })
        .await
        .map_err(|error| {
            AppError::internal(format!("workflow job claim task failed: {error}"))
        })??;
        let Some(job) = job else {
            return Ok(false);
        };
        self.process_claimed_job(job).await?;
        Ok(true)
    }

    async fn process_claimed_job(&self, job: DurableJob) -> Result<(), AppError> {
        let owner = self.config.worker_id.as_str().to_owned();
        if job.status != JobStatus::Running
            || job.claim_generation == 0
            || job.claimed_by.as_deref() != Some(owner.as_str())
            || job
                .lease_expires_at
                .is_none_or(|expires| expires <= OffsetDateTime::now_utc())
            || job.deadline <= OffsetDateTime::now_utc()
        {
            return Err(AppError::conflict(
                "KF03 returned an invalid or expired workflow job claim",
            ));
        }

        let payload: WorkflowDispatchJobPayload = match serde_json::from_value(job.payload.clone())
        {
            Ok(payload) => payload,
            Err(_) => {
                self.kill_claim(&job, &owner, "workflow_dispatch.invalid_payload")
                    .await?;
                return Err(AppError::validation(
                    "workflow dispatch job payload is invalid",
                ));
            }
        };
        if payload.validate().is_err()
            || job.id != payload.durable_job_id()
            || job.name != WORKFLOW_DISPATCH_JOB_NAME
            || job.queue != WORKFLOW_DISPATCH_QUEUE
            || job.tenant_id != tenant_for_scope(&payload.wakeup.scope)
            || job.execution_id.as_uuid() != &payload.wakeup.event_id
        {
            self.kill_claim(&job, &owner, "workflow_dispatch.identity_mismatch")
                .await?;
            return Err(AppError::validation(
                "workflow dispatch job identity or scope mismatch",
            ));
        }

        let (lost_tx, lost_rx) = watch::channel(false);
        let heartbeat = AbortOnDrop(tokio::spawn(run_job_heartbeat(
            Arc::clone(&self.store),
            job.id,
            job.claim_generation,
            owner.clone(),
            self.config.heartbeat_interval_ms,
            lost_tx,
        )));
        let mut dispatch = Box::pin(
            self.dispatcher
                .dispatch_instance(payload.wakeup.scope.clone(), payload.wakeup.instance_id),
        );
        let dispatch_result = tokio::select! {
            result = &mut dispatch => Some(result),
            _ = wait_for_claim_loss(lost_rx) => None,
        };
        drop(heartbeat);

        let Some(dispatch_result) = dispatch_result else {
            // The job claim is no longer authoritative. Dropping the dispatch
            // future aborts owned handlers; KF03 will reclaim after lease expiry.
            return Err(AppError::conflict(
                "KF03 workflow job claim was lost; dispatch was cancelled",
            ));
        };

        match dispatch_result {
            Ok(report) => {
                tracing::debug!(job_id = %job.id, instance_id = %report.instance.id.0, outcome = ?report.outcome,
                    "workflow dispatch job completed");
                self.complete_claim(&job, &owner).await
            }
            Err(WorkflowDispatchError::NotRunnable(_state)) => {
                // A delayed or duplicate wake-up can arrive after the instance
                // has become terminal/waiting. This is a safe no-op, not a retry.
                self.complete_claim(&job, &owner).await
            }
            Err(
                WorkflowDispatchError::HandlerNotRegistered
                | WorkflowDispatchError::HandlerKeyMismatch
                | WorkflowDispatchError::HandlerRegistryUnavailable,
            ) => {
                // A mixed-version rollout may start a worker before every
                // pinned handler binding is installed. Preserve the durable
                // job without burning its retry budget or executing another
                // definition's code.
                let available_at = OffsetDateTime::now_utc() + time::Duration::seconds(60);
                self.defer_claim(&job, &owner, available_at).await?;
                Err(AppError::conflict(
                    "version-pinned workflow handler is not ready; durable job deferred",
                ))
            }
            Err(error) => {
                self.fail_claim(&job, &owner, "workflow_dispatch.execution_failed")
                    .await?;
                Err(AppError::internal(format!(
                    "workflow dispatcher failed; durable job scheduled for retry: {error}"
                )))
            }
        }
    }

    async fn complete_claim(&self, job: &DurableJob, owner: &str) -> Result<(), AppError> {
        let store = Arc::clone(&self.store);
        let id = job.id;
        let generation = job.claim_generation;
        let owner = owner.to_owned();
        tokio::task::spawn_blocking(move || store.complete_claim(id, generation, &owner))
            .await
            .map_err(|error| {
                AppError::internal(format!("workflow job completion task failed: {error}"))
            })??;
        Ok(())
    }

    async fn defer_claim(
        &self,
        job: &DurableJob,
        owner: &str,
        available_at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let admin = Arc::clone(&self.admin);
        let id = job.id;
        let generation = job.claim_generation;
        let owner = owner.to_owned();
        tokio::task::spawn_blocking(move || {
            admin.defer_claim(id, generation, &owner, available_at)
        })
        .await
        .map_err(|error| {
            AppError::internal(format!("workflow job defer task failed: {error}"))
        })??;
        Ok(())
    }

    async fn kill_claim(
        &self,
        job: &DurableJob,
        owner: &str,
        failure_code: &'static str,
    ) -> Result<(), AppError> {
        let store = Arc::clone(&self.admin);
        let id = job.id;
        let generation = job.claim_generation;
        let owner = owner.to_owned();
        tokio::task::spawn_blocking(move || store.kill_claim(id, generation, &owner, failure_code))
            .await
            .map_err(|error| {
                AppError::internal(format!("workflow job quarantine task failed: {error}"))
            })??;
        Ok(())
    }

    async fn fail_claim(
        &self,
        job: &DurableJob,
        owner: &str,
        failure_code: &'static str,
    ) -> Result<(), AppError> {
        let store = Arc::clone(&self.store);
        let id = job.id;
        let generation = job.claim_generation;
        let owner = owner.to_owned();
        tokio::task::spawn_blocking(move || store.fail_claim(id, generation, &owner, failure_code))
            .await
            .map_err(|error| {
                AppError::internal(format!("workflow job failure task failed: {error}"))
            })??;
        Ok(())
    }
}

fn tenant_for_scope(scope: &WorkflowScope) -> Option<TenantId> {
    match scope {
        WorkflowScope::Platform => None,
        WorkflowScope::Tenant(tenant) => Some(TenantId::from_uuid(tenant.0)),
    }
}

async fn run_job_heartbeat(
    store: Arc<dyn JobStore>,
    job_id: Uuid,
    generation: u64,
    owner: String,
    heartbeat_interval_ms: u64,
    lost: watch::Sender<bool>,
) {
    let cadence = Duration::from_millis(heartbeat_interval_ms);
    let start = tokio::time::Instant::now() + cadence;
    let mut interval = tokio::time::interval_at(start, cadence);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let store = Arc::clone(&store);
        let owner_for_call = owner.clone();
        let renewed = tokio::task::spawn_blocking(move || {
            store.renew_claim(
                job_id,
                generation,
                &owner_for_call,
                eghil_jobs::DEFAULT_CLAIM_LEASE_SECS,
            )
        })
        .await;
        match renewed {
            Ok(Ok(_expires_at)) => {}
            Ok(Err(error)) => {
                tracing::warn!(job_id = %job_id, error = %error, "KF03 job heartbeat lost; workflow dispatch will be cancelled");
                let _ = lost.send(true);
                return;
            }
            Err(error) => {
                tracing::error!(job_id = %job_id, error = %error, "KF03 job heartbeat task failed; workflow dispatch will be cancelled");
                let _ = lost.send(true);
                return;
            }
        }
    }
}

async fn wait_for_claim_loss(mut receiver: watch::Receiver<bool>) {
    loop {
        if *receiver.borrow() {
            return;
        }
        if receiver.changed().await.is_err() {
            return;
        }
    }
}

struct AbortOnDrop(JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_jobs::InMemoryJobStore;
    use platform_services::workflows::{WakeupReason, WorkflowInstanceId};

    #[test]
    fn enqueue_wakeup_is_idempotent_and_rejects_identity_reuse_with_changed_payload() {
        let store = InMemoryJobStore::new();
        let wakeup = WorkflowWakeup {
            event_id: Uuid::now_v7(),
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId(Uuid::now_v7()),
            reason: WakeupReason::parse("workflow.step.ready").unwrap(),
            not_before_delay_ms: 0,
        };
        let first = enqueue_workflow_wakeup(&store, wakeup.clone()).unwrap();
        let duplicate = enqueue_workflow_wakeup(&store, wakeup.clone()).unwrap();
        assert_eq!(first, duplicate);
        assert_eq!(store.list(Some(JobStatus::Pending), 10).unwrap().len(), 1);

        let mut changed = wakeup;
        changed.instance_id = WorkflowInstanceId(Uuid::now_v7());
        assert!(enqueue_workflow_wakeup(&store, changed).is_err());
        assert_eq!(store.list(Some(JobStatus::Pending), 10).unwrap().len(), 1);
    }

    #[test]
    fn workflow_wakeup_job_is_stable_scoped_and_delayed() {
        let tenant_id = Uuid::now_v7();
        let wakeup = WorkflowWakeup {
            event_id: Uuid::now_v7(),
            scope: WorkflowScope::Tenant(kernel::identity::TenantId(tenant_id)),
            instance_id: WorkflowInstanceId(Uuid::now_v7()),
            reason: WakeupReason::parse("workflow.step.retry").unwrap(),
            not_before_delay_ms: 5_000,
        };
        let job = durable_job_for_workflow_wakeup(wakeup.clone()).unwrap();
        let duplicate = durable_job_for_workflow_wakeup(wakeup).unwrap();
        assert_eq!(job.id, duplicate.id);
        assert_eq!(job.payload, duplicate.payload);
        assert_eq!(job.queue, WORKFLOW_DISPATCH_QUEUE);
        assert_eq!(job.name, WORKFLOW_DISPATCH_JOB_NAME);
        assert_eq!(job.tenant_id, Some(TenantId::from_uuid(tenant_id)));
        assert!(job.available_at > job.enqueued_at);
        assert_eq!(job.claim_generation, 0);
        assert_eq!(job.status, JobStatus::Pending);
    }
}
