//! Durable job-intent publication over the canonical KF04 transactional outbox.
//!
//! This module is shared by API/business producers and the worker-side local
//! handoff consumer. It creates only the local `kelson.jobs.enqueue` topic;
//! broker relays must continue excluding that topic.

use std::sync::Arc;

use eghil_jobs::DurableJob;
use platform_services::events::{
    OutboxRecord, OutboxStorage, OutboxStorageError, LOCAL_JOB_ENQUEUE_TOPIC,
};
use serde_json::json;

pub const JOB_ENQUEUE_EVENT_TYPE: &str = "kelson.jobs.enqueue.v1";
pub const JOB_ENQUEUE_SCHEMA: &str = "kelson.jobs.enqueue.v1";

/// Application-facing publisher. This is an at-least-once handoff contract,
/// not a two-database transaction: the consumer materializes the stable job
/// identity and acknowledges the outbox only after authoritative read-back.
#[derive(Clone)]
pub struct JobIntentPublisher {
    outbox: Arc<dyn OutboxStorage>,
}

impl JobIntentPublisher {
    pub fn new(outbox: Arc<dyn OutboxStorage>) -> Self {
        Self { outbox }
    }

    /// Append one fresh job intent. A domain producer that already owns the
    /// database transaction must instead call the driver's
    /// `enqueue_batch_in_transaction` with `job_enqueue_outbox_record` so the
    /// domain mutation and intent commit together.
    pub async fn enqueue(
        &self,
        job: &DurableJob,
        now_epoch_ms: u64,
    ) -> Result<(), OutboxStorageError> {
        enqueue_job_intent(self.outbox.as_ref(), job, now_epoch_ms).await
    }
}

/// Build the canonical versioned envelope consumed by the worker's local
/// outbox-to-job handoff. The stable idempotency key is bound to the job UUID.
pub fn job_enqueue_outbox_record(
    job: &DurableJob,
    now_epoch_ms: u64,
) -> Result<OutboxRecord, OutboxStorageError> {
    job.validate_enqueue_state().map_err(|_| {
        OutboxStorageError::Conflict("job enqueue intent must contain a fresh pending job".into())
    })?;
    let job_value = serde_json::to_value(job).map_err(|_| {
        OutboxStorageError::Conflict("job enqueue intent could not be serialized".into())
    })?;
    let tenant_id = job.tenant_id.map(|tenant| tenant.to_string());
    let payload = json!({
        "schema": JOB_ENQUEUE_SCHEMA,
        "job_id": job.id.to_string(),
        "job": job_value,
    });
    Ok(OutboxRecord::new(
        format!("job-enqueue:{}", job.id),
        tenant_id,
        JOB_ENQUEUE_EVENT_TYPE,
        payload,
        now_epoch_ms,
    )
    .with_topic(LOCAL_JOB_ENQUEUE_TOPIC))
}

pub async fn enqueue_job_intent(
    outbox: &dyn OutboxStorage,
    job: &DurableJob,
    now_epoch_ms: u64,
) -> Result<(), OutboxStorageError> {
    outbox
        .enqueue_record(job_enqueue_outbox_record(job, now_epoch_ms)?)
        .await
}

/// Caller-clock value for deterministic in-memory outbox implementations.
/// PostgreSQL/MySQL lease and claim decisions still use database time.
pub fn system_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}
