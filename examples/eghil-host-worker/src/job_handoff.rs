//! Durable local handoff from the platform outbox to the durable job store.
//!
//! `kelson.jobs.enqueue` is a local-only topic. Broker relays exclude it at the
//! storage claim boundary; this consumer claims it with an exact topic predicate
//! and acknowledges only after the job is durably present. The stable job UUID
//! makes the two-store handoff at-least-once and safely reconcilable after an
//! uncertain enqueue result. It is intentionally not described as a distributed
//! transaction across the outbox and job tables.

use std::sync::Arc;

use adapters::job_intent::{JOB_ENQUEUE_EVENT_TYPE, JOB_ENQUEUE_SCHEMA};
use eghil_foundation::AppError;
use eghil_jobs::{DurableJob, JobStore, JobStoreAdmin};
use platform_services::events::{
    DeliveryStatus, OutboxRecord, OutboxStorage, OutboxStorageError, LOCAL_JOB_ENQUEUE_TOPIC,
};
use serde_json::Value;
use uuid::Uuid;

pub const JOB_HANDOFF_LEASE_MS: u64 = 300_000;
pub const JOB_HANDOFF_MAX_ATTEMPTS: u32 = 12;

/// Composite capability needed by the handoff: enqueue new work and read it
/// back after an ambiguous result. Both operations are synchronous store ports,
/// so the pump invokes them on Tokio's blocking pool.
pub trait JobEnqueueStore: JobStore + JobStoreAdmin {}
impl<T: JobStore + JobStoreAdmin> JobEnqueueStore for T {}

pub use adapters::job_intent::system_epoch_ms;
pub use adapters::job_intent::JobIntentPublisher;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobHandoffReport {
    pub claimed: usize,
    pub enqueued: usize,
    pub reconciled: usize,
    pub retried: usize,
    pub dead_lettered: usize,
    pub indeterminate: usize,
}

#[derive(Clone)]
pub struct JobOutboxHandoffPump {
    outbox: Arc<dyn OutboxStorage>,
    jobs: Arc<dyn JobEnqueueStore>,
    worker_id: String,
}

impl JobOutboxHandoffPump {
    pub fn new(
        outbox: Arc<dyn OutboxStorage>,
        jobs: Arc<dyn JobEnqueueStore>,
        worker_id: impl Into<String>,
    ) -> Result<Self, AppError> {
        let worker_id = worker_id.into();
        if worker_id.trim().is_empty() || worker_id.len() > 255 {
            return Err(AppError::validation(
                "job handoff worker identity must contain 1..=255 bytes",
            ));
        }
        Ok(Self {
            outbox,
            jobs,
            worker_id,
        })
    }

    /// Claim and process at most one local job-intent record. A small batch
    /// and a five-minute lease bound the time a synchronous job-store call may
    /// hold an outbox claim without requiring hidden, unbounded renewal loops.
    pub async fn run_once(
        &self,
        now_epoch_ms: u64,
    ) -> Result<JobHandoffReport, OutboxStorageError> {
        // Reconcile expired uncertain handoffs before taking fresh work. The
        // database claim filters by exact topic and does not convert an
        // indeterminate delivery into an ordinary retry.
        let indeterminate = self
            .outbox
            .claim_indeterminate_topic_batch(
                &self.worker_id,
                JOB_HANDOFF_LEASE_MS,
                1,
                None,
                LOCAL_JOB_ENQUEUE_TOPIC,
                now_epoch_ms,
            )
            .await?;
        let was_indeterminate = !indeterminate.is_empty();
        let records = if was_indeterminate {
            indeterminate
        } else {
            self.outbox
                .claim_topic_batch(
                    &self.worker_id,
                    JOB_HANDOFF_LEASE_MS,
                    1,
                    None,
                    LOCAL_JOB_ENQUEUE_TOPIC,
                    now_epoch_ms,
                )
                .await?
        };

        let mut report = JobHandoffReport {
            claimed: records.len(),
            ..Default::default()
        };
        for record in records {
            let expected_status = if was_indeterminate {
                DeliveryStatus::Indeterminate
            } else {
                DeliveryStatus::Leased
            };
            let lease_token = match validate_lease(&record, &self.worker_id, expected_status) {
                Ok(token) => token,
                Err(_) => {
                    // A malformed claim is not safe to mutate without its
                    // exact fence. Leave it for expiry/recovery.
                    continue;
                }
            };

            let job = match decode_job_intent(&record) {
                Ok(job) => job,
                Err(_) => {
                    if was_indeterminate {
                        self.outbox
                            .reconcile_indeterminate_fenced(
                                record.id,
                                &self.worker_id,
                                lease_token,
                                DeliveryStatus::DeadLetter,
                                now_epoch_ms,
                            )
                            .await?;
                    } else {
                        self.outbox
                            .mark_dead_letter_fenced(
                                record.id,
                                &self.worker_id,
                                lease_token,
                                now_epoch_ms,
                            )
                            .await?;
                    }
                    report.dead_lettered += 1;
                    continue;
                }
            };

            if was_indeterminate {
                // Do not blindly repeat a side effect after an expired lease.
                // Resolve against the authoritative job table first; missing
                // identity becomes Retrying and is inserted on a later pass.
                match self.reconcile_job(&job).await {
                    ReconcileResult::Present => {
                        self.outbox
                            .reconcile_indeterminate_fenced(
                                record.id,
                                &self.worker_id,
                                lease_token,
                                DeliveryStatus::Published,
                                now_epoch_ms,
                            )
                            .await?;
                        report.reconciled += 1;
                    }
                    ReconcileResult::ConflictingIdentity => {
                        self.outbox
                            .reconcile_indeterminate_fenced(
                                record.id,
                                &self.worker_id,
                                lease_token,
                                DeliveryStatus::DeadLetter,
                                now_epoch_ms,
                            )
                            .await?;
                        report.dead_lettered += 1;
                    }
                    ReconcileResult::Missing => {
                        self.outbox
                            .reconcile_indeterminate_fenced(
                                record.id,
                                &self.worker_id,
                                lease_token,
                                DeliveryStatus::Retrying,
                                now_epoch_ms,
                            )
                            .await?;
                        report.retried += 1;
                    }
                    ReconcileResult::Unknown => {
                        // Keep the indeterminate lease intact. A later
                        // reconciler may retry after this lease expires.
                        report.indeterminate += 1;
                    }
                }
                continue;
            }

            let expected_id = job.id;
            let jobs_for_insert = self.jobs.clone();
            let insert_job = job.clone();
            let insert_result =
                tokio::task::spawn_blocking(move || jobs_for_insert.enqueue(insert_job)).await;

            match insert_result {
                Ok(Ok(inserted_id)) if inserted_id == expected_id => {
                    self.outbox
                        .mark_published_fenced(
                            record.id,
                            &self.worker_id,
                            lease_token,
                            now_epoch_ms,
                        )
                        .await?;
                    report.enqueued += 1;
                }
                _ => {
                    // The enqueue can fail after the database committed, or a
                    // previous attempt can already have inserted this job. A
                    // primary-store read resolves that ambiguity without
                    // generating a second job or trusting an error string.
                    match self.reconcile_job(&job).await {
                        ReconcileResult::Present => {
                            self.outbox
                                .mark_published_fenced(
                                    record.id,
                                    &self.worker_id,
                                    lease_token,
                                    now_epoch_ms,
                                )
                                .await?;
                            report.reconciled += 1;
                        }
                        ReconcileResult::ConflictingIdentity => {
                            self.outbox
                                .mark_dead_letter_fenced(
                                    record.id,
                                    &self.worker_id,
                                    lease_token,
                                    now_epoch_ms,
                                )
                                .await?;
                            report.dead_lettered += 1;
                        }
                        ReconcileResult::Missing => {
                            self.retry_or_dead_letter(
                                &record,
                                lease_token,
                                now_epoch_ms,
                                &mut report,
                            )
                            .await?;
                        }
                        ReconcileResult::Unknown => {
                            self.outbox
                                .mark_indeterminate_fenced(
                                    record.id,
                                    &self.worker_id,
                                    lease_token,
                                    "job store read-back was inconclusive",
                                    now_epoch_ms,
                                )
                                .await?;
                            report.indeterminate += 1;
                        }
                    }
                }
            }
        }
        Ok(report)
    }

    async fn reconcile_job(&self, expected: &DurableJob) -> ReconcileResult {
        let jobs = self.jobs.clone();
        let id = expected.id;
        match tokio::task::spawn_blocking(move || jobs.get(id)).await {
            Ok(Ok(Some(found))) if same_job_identity(expected, &found) => ReconcileResult::Present,
            Ok(Ok(Some(_))) => ReconcileResult::ConflictingIdentity,
            Ok(Ok(None)) => ReconcileResult::Missing,
            Ok(Err(_)) | Err(_) => ReconcileResult::Unknown,
        }
    }

    async fn retry_or_dead_letter(
        &self,
        record: &OutboxRecord,
        lease_token: Uuid,
        now_epoch_ms: u64,
        report: &mut JobHandoffReport,
    ) -> Result<(), OutboxStorageError> {
        if record.attempt_count >= JOB_HANDOFF_MAX_ATTEMPTS {
            self.outbox
                .mark_dead_letter_fenced(record.id, &self.worker_id, lease_token, now_epoch_ms)
                .await?;
            report.dead_lettered += 1;
        } else {
            let exponent = record.attempt_count.saturating_sub(1).min(8);
            let delay_ms = 1_000_u64.saturating_mul(1_u64 << exponent).min(300_000);
            self.outbox
                .schedule_retry_fenced(
                    record.id,
                    &self.worker_id,
                    lease_token,
                    delay_ms,
                    now_epoch_ms,
                )
                .await?;
            report.retried += 1;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReconcileResult {
    Present,
    ConflictingIdentity,
    Missing,
    Unknown,
}

/// The shared adapter implementation owns the canonical job-intent envelope.
/// The local handoff keeps decoding/validation private to its consumer.

fn validate_lease(
    record: &OutboxRecord,
    worker_id: &str,
    expected_status: DeliveryStatus,
) -> Result<Uuid, ()> {
    if record.delivery_status != expected_status || record.lease_owner.as_deref() != Some(worker_id)
    {
        return Err(());
    }
    record.lease_token.ok_or(())
}

fn decode_job_intent(record: &OutboxRecord) -> Result<DurableJob, ()> {
    if record.topic != LOCAL_JOB_ENQUEUE_TOPIC
        || record.event_type != JOB_ENQUEUE_EVENT_TYPE
        || record.idempotency_key
            != format!("job-enqueue:{}", payload_job_id(&record.payload).ok_or(())?)
    {
        return Err(());
    }

    let object = record.payload.as_object().ok_or(())?;
    if object.len() != 3 || object.get("schema").and_then(Value::as_str) != Some(JOB_ENQUEUE_SCHEMA)
    {
        return Err(());
    }
    let declared_id = payload_job_id(&record.payload).ok_or(())?;
    let job_value = object.get("job").cloned().ok_or(())?;
    let job: DurableJob = serde_json::from_value(job_value).map_err(|_| ())?;
    let job_tenant = job.tenant_id.map(|tenant| tenant.to_string());
    if job.id != declared_id
        || record.tenant_id != job_tenant
        || job.validate_enqueue_state().is_err()
    {
        return Err(());
    }
    Ok(job)
}

fn payload_job_id(payload: &Value) -> Option<Uuid> {
    Uuid::parse_str(payload.as_object()?.get("job_id")?.as_str()?).ok()
}

/// Compare only immutable enqueue identity. A job may already have been claimed,
/// retried, completed or dead-lettered when the outbox retry arrives; those
/// mutable execution fields must not turn a legitimate replay into a collision.
fn same_job_identity(expected: &DurableJob, found: &DurableJob) -> bool {
    expected.id == found.id
        && expected.execution_id == found.execution_id
        && expected.name == found.name
        && expected.schema_version == found.schema_version
        && expected.payload == found.payload
        && expected.queue == found.queue
        && expected.max_attempts == found.max_attempts
        && expected.deadline == found.deadline
        && expected.available_at == found.available_at
        && expected.priority == found.priority
        && expected.causation_id == found.causation_id
        && expected.correlation_id == found.correlation_id
        && expected.enqueued_at == found.enqueued_at
        && expected.tenant_id == found.tenant_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use adapters::job_intent::job_enqueue_outbox_record;
    use eghil_jobs::{build_from_def, InMemoryJobStore, JobDef, JobStoreAdmin};
    use platform_services::events::InMemoryOutboxStore;
    use serde_json::json;
    use time::OffsetDateTime;

    fn sample_job() -> DurableJob {
        build_from_def(
            &JobDef::new("kf13.handoff.test"),
            json!({"sample": true}),
            OffsetDateTime::UNIX_EPOCH,
        )
    }

    fn pump(outbox: Arc<InMemoryOutboxStore>, jobs: Arc<InMemoryJobStore>) -> JobOutboxHandoffPump {
        JobOutboxHandoffPump::new(outbox, jobs, "kf13-test-worker").expect("valid worker")
    }

    #[tokio::test]
    async fn local_intent_is_inserted_before_outbox_ack() {
        let outbox = Arc::new(InMemoryOutboxStore::new());
        let jobs = Arc::new(InMemoryJobStore::new());
        let job = sample_job();
        let record = job_enqueue_outbox_record(&job, 1_700_000_000_000).unwrap();
        let record_id = record.id;
        outbox.enqueue_record(record).await.unwrap();

        let report = pump(outbox.clone(), jobs.clone())
            .run_once(1_700_000_000_001)
            .await
            .unwrap();
        assert_eq!(report.claimed, 1);
        assert_eq!(report.enqueued, 1);
        assert_eq!(
            jobs.get(job.id).unwrap().map(|stored| stored.id),
            Some(job.id)
        );
        assert_eq!(
            outbox.get_record(record_id).unwrap().delivery_status,
            DeliveryStatus::Published
        );
    }

    #[tokio::test]
    async fn duplicate_job_id_is_reconciled_without_a_second_insert() {
        let outbox = Arc::new(InMemoryOutboxStore::new());
        let jobs = Arc::new(InMemoryJobStore::new());
        let job = sample_job();
        jobs.enqueue(job.clone()).unwrap();
        let record = job_enqueue_outbox_record(&job, 1_700_000_000_000).unwrap();
        let record_id = record.id;
        outbox.enqueue_record(record).await.unwrap();

        let report = pump(outbox.clone(), jobs.clone())
            .run_once(1_700_000_000_001)
            .await
            .unwrap();
        assert_eq!(report.reconciled, 1);
        assert_eq!(jobs.list(None, 10).unwrap().len(), 1);
        assert_eq!(
            outbox.get_record(record_id).unwrap().delivery_status,
            DeliveryStatus::Published
        );
    }

    #[tokio::test]
    async fn generic_delivery_and_reconciliation_claims_exclude_local_job_topic() {
        let outbox = Arc::new(InMemoryOutboxStore::new());
        let job = sample_job();
        let local = job_enqueue_outbox_record(&job, 1_700_000_000_000).unwrap();
        outbox.enqueue_record(local).await.unwrap();
        outbox
            .enqueue_record(OutboxRecord::new(
                "broker-event-1",
                None,
                "billing.invoice.created.v1",
                json!({"invoice": "opaque"}),
                1_700_000_000_000,
            ))
            .await
            .unwrap();

        let relay_claim = outbox
            .claim_batch("broker-relay", 60_000, 10, None, 1_700_000_000_001)
            .await
            .unwrap();
        assert_eq!(relay_claim.len(), 1);
        assert_ne!(relay_claim[0].topic, LOCAL_JOB_ENQUEUE_TOPIC);

        let local_claim = outbox
            .claim_topic_batch(
                "job-handoff",
                JOB_HANDOFF_LEASE_MS,
                1,
                None,
                LOCAL_JOB_ENQUEUE_TOPIC,
                1_700_000_000_001,
            )
            .await
            .unwrap()
            .pop()
            .unwrap();
        outbox
            .mark_indeterminate_fenced(
                local_claim.id,
                "job-handoff",
                local_claim.lease_token.unwrap(),
                "test uncertain delivery",
                1_700_000_000_002,
            )
            .await
            .unwrap();

        let generic_indeterminate = outbox
            .claim_indeterminate_batch("broker-reconciler", 60_000, 10, None, 1_700_300_000_003)
            .await
            .unwrap();
        assert!(generic_indeterminate.is_empty());
        let local_indeterminate = outbox
            .claim_indeterminate_topic_batch(
                "job-handoff",
                JOB_HANDOFF_LEASE_MS,
                1,
                None,
                LOCAL_JOB_ENQUEUE_TOPIC,
                1_700_300_000_003,
            )
            .await
            .unwrap();
        assert_eq!(local_indeterminate.len(), 1);
        assert_eq!(local_indeterminate[0].topic, LOCAL_JOB_ENQUEUE_TOPIC);
        assert_eq!(
            local_indeterminate[0].delivery_status,
            DeliveryStatus::Indeterminate
        );
    }

    #[tokio::test]
    async fn expired_indeterminate_handoff_reconciles_without_blind_reenqueue() {
        let outbox = Arc::new(InMemoryOutboxStore::new());
        let jobs = Arc::new(InMemoryJobStore::new());
        let job = sample_job();
        jobs.enqueue(job.clone()).unwrap();
        let record = job_enqueue_outbox_record(&job, 1_700_000_000_000).unwrap();
        let record_id = record.id;
        outbox.enqueue_record(record).await.unwrap();

        let leased = outbox
            .claim_topic_batch(
                "kf13-test-worker",
                JOB_HANDOFF_LEASE_MS,
                1,
                None,
                LOCAL_JOB_ENQUEUE_TOPIC,
                1_700_000_000_001,
            )
            .await
            .unwrap()
            .pop()
            .unwrap();
        outbox
            .mark_indeterminate_fenced(
                leased.id,
                "kf13-test-worker",
                leased.lease_token.unwrap(),
                "simulated process crash after possible insertion",
                1_700_000_000_002,
            )
            .await
            .unwrap();

        let report = pump(outbox.clone(), jobs.clone())
            .run_once(1_700_300_000_002)
            .await
            .unwrap();
        assert_eq!(report.reconciled, 1);
        assert_eq!(jobs.list(None, 10).unwrap().len(), 1);
        assert_eq!(
            outbox.get_record(record_id).unwrap().delivery_status,
            DeliveryStatus::Published
        );
    }

    #[tokio::test]
    async fn malformed_job_intent_is_dead_lettered_without_echoing_payload() {
        let outbox = Arc::new(InMemoryOutboxStore::new());
        let jobs = Arc::new(InMemoryJobStore::new());
        let record = OutboxRecord::new(
            "job-enqueue:malformed",
            None,
            JOB_ENQUEUE_EVENT_TYPE,
            json!({"schema": JOB_ENQUEUE_SCHEMA, "job_id": "invalid", "job": {"secret": "not-for-logs"}}),
            1_700_000_000_000,
        ).with_topic(LOCAL_JOB_ENQUEUE_TOPIC);
        let record_id = record.id;
        outbox.enqueue_record(record.clone()).await.unwrap();

        let report = pump(outbox.clone(), jobs)
            .run_once(1_700_000_000_001)
            .await
            .unwrap();
        assert_eq!(report.dead_lettered, 1);
        assert_eq!(
            outbox.get_record(record_id).unwrap().delivery_status,
            DeliveryStatus::DeadLetter
        );
    }
}
