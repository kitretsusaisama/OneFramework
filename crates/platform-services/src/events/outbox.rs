//! Outbox record types, storage port contracts, and atomic domain integration (P4.3 / P14.2).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};
use thiserror::Error;
use uuid::Uuid;

pub type OutboxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Local-only handoff topic. Generic broker relays must never claim it.
pub const LOCAL_JOB_ENQUEUE_TOPIC: &str = "eghil.jobs.enqueue";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OutboxStorageError {
    #[error("Duplicate event insertion rejected by idempotency key: {0}")]
    DuplicateEvent(String),
    #[error("Event not found: {0}")]
    NotFound(Uuid),
    #[error("Worker '{worker_id}' was fenced: expected token {expected_token:?}, actual token {actual_token:?}")]
    FencedWorker {
        worker_id: String,
        expected_token: Option<Uuid>,
        actual_token: Option<Uuid>,
    },
    #[error("Storage conflict: {0}")]
    Conflict(String),
    #[error("Indeterminate delivery outcome: {0}")]
    IndeterminateOutcome(String),
    #[error("Outbox storage capability is not implemented: {0}")]
    UnsupportedOperation(String),
}

/// Delivery status of an outbox event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryStatus {
    Pending,
    Leased,
    Published,
    Retrying,
    DeadLetter,
    Indeterminate,
}

/// Rich transactional outbox record supporting stream ordering and lease fencing.
///
/// Idempotency is scoped to `(tenant_id, idempotency_key)`. `tenant_id = None`
/// is a separate platform namespace; two tenants may legitimately reuse the
/// same opaque key without revealing one another's key usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxRecord {
    pub id: Uuid,
    pub idempotency_key: String,
    pub tenant_id: Option<String>,
    pub event_type: String,
    /// Broker routing destination. Defaults to event_type for legacy callers.
    pub topic: String,
    pub aggregate_type: Option<String>,
    pub aggregate_id: Option<String>,
    pub aggregate_version: Option<u64>,
    pub event_sequence: Option<u64>,
    pub payload: serde_json::Value,
    pub delivery_status: DeliveryStatus,
    pub attempt_count: u32,
    pub lease_owner: Option<String>,
    pub lease_token: Option<Uuid>,
    pub lease_expires_at_epoch_ms: Option<u64>,
    pub published_at_epoch_ms: Option<u64>,
    pub available_at_epoch_ms: u64,
    pub created_at_epoch_ms: u64,
}

impl OutboxRecord {
    pub fn new(
        idempotency_key: impl Into<String>,
        tenant_id: Option<String>,
        event_type: impl Into<String>,
        payload: serde_json::Value,
        now_epoch_ms: u64,
    ) -> Self {
        let event_type = event_type.into();
        Self {
            id: Uuid::now_v7(),
            idempotency_key: idempotency_key.into(),
            tenant_id,
            topic: event_type.clone(),
            event_type,
            aggregate_type: None,
            aggregate_id: None,
            aggregate_version: None,
            event_sequence: None,
            payload,
            delivery_status: DeliveryStatus::Pending,
            attempt_count: 0,
            lease_owner: None,
            lease_token: None,
            lease_expires_at_epoch_ms: None,
            published_at_epoch_ms: None,
            available_at_epoch_ms: now_epoch_ms,
            created_at_epoch_ms: now_epoch_ms,
        }
    }

    pub fn with_topic(mut self, topic: impl Into<String>) -> Self {
        self.topic = topic.into();
        self
    }

    pub fn with_aggregate(
        mut self,
        agg_type: impl Into<String>,
        agg_id: impl Into<String>,
        version: u64,
        sequence: u64,
    ) -> Self {
        self.aggregate_type = Some(agg_type.into());
        self.aggregate_id = Some(agg_id.into());
        self.aggregate_version = Some(version);
        self.event_sequence = Some(sequence);
        self
    }
}

/// Abstract storage port for transactional outbox persistence and worker coordination.
///
/// Implementations must enforce idempotency per `(tenant_id, idempotency_key)`;
/// `None` is the isolated platform namespace, not a wildcard across tenants.
/// `now_epoch_ms` exists for deterministic in-memory tests. Durable adapters MUST
/// ignore caller time for claim eligibility, lease expiry, fencing and recovery;
/// they must use the database's own clock for those decisions.
pub trait OutboxStorage: Send + Sync {
    fn enqueue_record(&self, record: OutboxRecord) -> OutboxFuture<Result<(), OutboxStorageError>>;

    /// Atomically inserts every record or inserts none. Implementations that cannot
    /// provide this guarantee must fail closed rather than silently enqueue a prefix.
    fn enqueue_batch_atomic(
        &self,
        records: Vec<OutboxRecord>,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let _ = records;
        Box::pin(std::future::ready(Err(
            OutboxStorageError::UnsupportedOperation("enqueue_batch_atomic".to_string()),
        )))
    }

    /// Reads a record for operational inspection/reconciliation. The default is fail-closed.
    fn get_record(&self, id: Uuid) -> OutboxFuture<Result<OutboxRecord, OutboxStorageError>> {
        Box::pin(std::future::ready(Err(
            OutboxStorageError::UnsupportedOperation(format!("get_record({id})")),
        )))
    }

    fn claim_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>>;

    /// Claim only records for one exact topic. This is used by local handoff
    /// consumers (for example outbox -> durable job store). The topic predicate
    /// MUST be part of the atomic database claim, never applied after claiming.
    /// The default fails closed so old adapters cannot accidentally lease a
    /// wider set of records than the consumer is authorized to process.
    fn claim_topic_batch(
        &self,
        _worker_id: &str,
        _lease_duration_ms: u64,
        _limit: usize,
        _tenant_id: Option<&str>,
        _topic: &str,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        Box::pin(std::future::ready(Err(
            OutboxStorageError::UnsupportedOperation(
                "claim_topic_batch requires an atomic topic predicate".to_string(),
            ),
        )))
    }

    /// Claims expired Indeterminate records for an authorized reconciliation worker.
    /// Unlike delivery claims, this does not make the record publishable.
    fn claim_indeterminate_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        let _ = (worker_id, lease_duration_ms, limit, tenant_id, now_epoch_ms);
        Box::pin(std::future::ready(Err(
            OutboxStorageError::UnsupportedOperation("claim_indeterminate_batch".to_string()),
        )))
    }

    /// Claims only expired indeterminate records for an exact topic. This is
    /// reserved for a topic-specific reconciler whose side effect can be
    /// resolved from an authoritative local store (for example a stable job
    /// UUID). The atomic topic predicate is mandatory; default fails closed.
    fn claim_indeterminate_topic_batch(
        &self,
        _worker_id: &str,
        _lease_duration_ms: u64,
        _limit: usize,
        _tenant_id: Option<&str>,
        _topic: &str,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        Box::pin(std::future::ready(Err(
            OutboxStorageError::UnsupportedOperation(
                "claim_indeterminate_topic_batch requires an atomic topic predicate".to_string(),
            ),
        )))
    }

    /// Extend a live delivery lease under the same `(id, owner, token)` fence.
    /// Durable adapters must derive the new expiry from their database clock;
    /// the timestamp is only a deterministic clock for in-memory tests.
    fn renew_lease_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        lease_duration_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<u64, OutboxStorageError>> {
        let _ = (id, worker_id, lease_token, lease_duration_ms, now_epoch_ms);
        Box::pin(std::future::ready(Err(
            OutboxStorageError::UnsupportedOperation("renew_lease_fenced".to_string()),
        )))
    }

    fn mark_published_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>>;

    fn schedule_retry_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        delay_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>>;

    fn mark_dead_letter_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>>;

    /// Requeues expired delivery leases and reports storage failures. The supplied
    /// timestamp is a deterministic test clock for in-memory stores only; durable
    /// adapters MUST use their database clock and ignore this argument.
    fn recover_expired_leases(
        &self,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<usize, OutboxStorageError>>;

    fn mark_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        reason: &str,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>>;

    fn reconcile_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        resolved: DeliveryStatus,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>>;
}

/// Validates caller-supplied records before they enter the durable outbox.
/// Dispatch state is store-owned and cannot be pre-seeded by an enqueue caller.
pub fn validate_new_record(record: &OutboxRecord) -> Result<(), OutboxStorageError> {
    if record.idempotency_key.trim().is_empty()
        || record.event_type.trim().is_empty()
        || record.topic.trim().is_empty()
    {
        return Err(OutboxStorageError::Conflict(
            "idempotency_key, event_type and topic must be non-empty".to_string(),
        ));
    }
    if record.idempotency_key.len() > 512 {
        return Err(OutboxStorageError::Conflict(
            "idempotency_key must not exceed 512 UTF-8 bytes".to_string(),
        ));
    }
    if record
        .aggregate_type
        .as_ref()
        .map(|v| v.len() > 128)
        .unwrap_or(false)
        || record
            .aggregate_id
            .as_ref()
            .map(|v| v.len() > 128)
            .unwrap_or(false)
    {
        return Err(OutboxStorageError::Conflict(
            "aggregate_type and aggregate_id must not exceed 128 UTF-8 bytes".to_string(),
        ));
    }
    if record.event_type.len() > 255 || record.topic.len() > 255 {
        return Err(OutboxStorageError::Conflict(
            "event_type and topic must not exceed 255 UTF-8 bytes".to_string(),
        ));
    }
    if record
        .aggregate_version
        .map(|v| v > i64::MAX as u64)
        .unwrap_or(false)
        || record
            .event_sequence
            .map(|v| v > i64::MAX as u64)
            .unwrap_or(false)
        || record.available_at_epoch_ms > i64::MAX as u64
        || record.created_at_epoch_ms > i64::MAX as u64
    {
        return Err(OutboxStorageError::Conflict(
            "numeric outbox field exceeds the durable SQL range".to_string(),
        ));
    }
    if record
        .tenant_id
        .as_deref()
        .map(str::trim)
        .map(str::is_empty)
        .unwrap_or(false)
    {
        return Err(OutboxStorageError::Conflict(
            "tenant_id cannot be blank".to_string(),
        ));
    }

    let aggregate_fields = [
        record.aggregate_type.is_some(),
        record.aggregate_id.is_some(),
        record.aggregate_version.is_some(),
        record.event_sequence.is_some(),
    ];
    let any_aggregate_field = aggregate_fields.iter().any(|present| *present);
    let all_aggregate_fields = aggregate_fields.iter().all(|present| *present);
    if any_aggregate_field && !all_aggregate_fields {
        return Err(OutboxStorageError::Conflict(
            "aggregate_type, aggregate_id, aggregate_version and event_sequence must be supplied together".to_string(),
        ));
    }
    if record
        .aggregate_type
        .as_deref()
        .map(str::trim)
        .map(str::is_empty)
        .unwrap_or(false)
        || record
            .aggregate_id
            .as_deref()
            .map(str::trim)
            .map(str::is_empty)
            .unwrap_or(false)
    {
        return Err(OutboxStorageError::Conflict(
            "aggregate_type and aggregate_id cannot be blank".to_string(),
        ));
    }

    if record.delivery_status != DeliveryStatus::Pending
        || record.attempt_count != 0
        || record.lease_owner.is_some()
        || record.lease_token.is_some()
        || record.lease_expires_at_epoch_ms.is_some()
        || record.published_at_epoch_ms.is_some()
    {
        return Err(OutboxStorageError::Conflict(
            "new outbox records must begin in clean Pending state".to_string(),
        ));
    }
    Ok(())
}

fn aggregate_sequence_key(record: &OutboxRecord) -> Option<(Option<String>, String, String, u64)> {
    Some((
        record.tenant_id.clone(),
        record.aggregate_type.clone()?,
        record.aggregate_id.clone()?,
        record.event_sequence?,
    ))
}

/// Validates the complete live-lease fence. Expiry is exclusive: a lease is invalid
/// at the exact expiry instant (`expires_at <= now`).
fn validate_live_lease(
    record: &OutboxRecord,
    worker_id: &str,
    lease_token: Uuid,
    now_epoch_ms: u64,
) -> Result<(), OutboxStorageError> {
    let expiry = record.lease_expires_at_epoch_ms;
    if record.delivery_status != DeliveryStatus::Leased
        || record.lease_owner.as_deref() != Some(worker_id)
        || record.lease_token != Some(lease_token)
        || expiry.map(|value| value <= now_epoch_ms).unwrap_or(true)
    {
        return Err(OutboxStorageError::FencedWorker {
            worker_id: worker_id.to_string(),
            expected_token: Some(lease_token),
            actual_token: record.lease_token,
        });
    }
    Ok(())
}

fn stream_predecessor_blocks(
    candidate: &OutboxRecord,
    all: impl Iterator<Item = OutboxRecord>,
) -> bool {
    let (Some(aggregate_type), Some(aggregate_id), Some(sequence)) = (
        candidate.aggregate_type.as_deref(),
        candidate.aggregate_id.as_deref(),
        candidate.event_sequence,
    ) else {
        return false;
    };

    all.into_iter().any(|prior| {
        prior.id != candidate.id
            && prior.tenant_id == candidate.tenant_id
            && prior.aggregate_type.as_deref() == Some(aggregate_type)
            && prior.aggregate_id.as_deref() == Some(aggregate_id)
            && prior
                .event_sequence
                .map(|prior_sequence| (prior_sequence, prior.id) < (sequence, candidate.id))
                .unwrap_or(false)
            && prior.delivery_status != DeliveryStatus::Published
    })
}

/// Production-grade thread-safe in-memory transactional outbox store.
#[derive(Default)]
pub struct InMemoryOutboxStore {
    records: Mutex<HashMap<Uuid, OutboxRecord>>,
    idempotency_keys: Mutex<HashMap<(Option<String>, String), Uuid>>,
}

impl InMemoryOutboxStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_record(&self, id: Uuid) -> Option<OutboxRecord> {
        let recs = self.records.lock().unwrap();
        recs.get(&id).cloned()
    }

    fn enqueue_batch_atomic_sync(
        &self,
        records: Vec<OutboxRecord>,
    ) -> Result<(), OutboxStorageError> {
        let mut keys = self.idempotency_keys.lock().unwrap();
        let mut recs = self.records.lock().unwrap();
        let mut batch_keys = std::collections::HashSet::with_capacity(records.len());
        let mut batch_ids = std::collections::HashSet::with_capacity(records.len());

        let mut batch_stream_keys = std::collections::HashSet::new();
        for record in &records {
            validate_new_record(record)?;
            let scoped_key = (record.tenant_id.clone(), record.idempotency_key.clone());
            if keys.contains_key(&scoped_key) || !batch_keys.insert(scoped_key) {
                return Err(OutboxStorageError::DuplicateEvent(
                    record.idempotency_key.clone(),
                ));
            }
            if recs.contains_key(&record.id) || !batch_ids.insert(record.id) {
                return Err(OutboxStorageError::Conflict(format!(
                    "Outbox record id already exists in batch or store: {}",
                    record.id
                )));
            }
            if let Some(stream_key) = aggregate_sequence_key(record) {
                if !batch_stream_keys.insert(stream_key.clone())
                    || recs.values().any(|existing| {
                        aggregate_sequence_key(existing).as_ref() == Some(&stream_key)
                    })
                {
                    return Err(OutboxStorageError::Conflict(
                        "duplicate aggregate event_sequence for tenant and aggregate".to_string(),
                    ));
                }
            }
        }

        for record in records {
            keys.insert(
                (record.tenant_id.clone(), record.idempotency_key.clone()),
                record.id,
            );
            recs.insert(record.id, record);
        }
        Ok(())
    }

    fn claim_batch_sync(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        topic_filter: Option<&str>,
        exclude_local_job_topic: bool,
        now_epoch_ms: u64,
    ) -> Result<Vec<OutboxRecord>, OutboxStorageError> {
        if worker_id.trim().is_empty()
            || worker_id.len() > 255
            || lease_duration_ms == 0
            || lease_duration_ms > 86_400_000
            || limit == 0
            || limit > 500
        {
            return Err(OutboxStorageError::Conflict(
                "invalid worker, lease duration, or outbox batch limit".to_string(),
            ));
        }
        let mut recs = self
            .records
            .lock()
            .map_err(|_| OutboxStorageError::Conflict("outbox state lock poisoned".to_string()))?;
        let snapshot: Vec<OutboxRecord> = recs.values().cloned().collect();
        let mut eligible: Vec<OutboxRecord> = snapshot
            .iter()
            .filter(|record| {
                let tenant_ok = tenant_id
                    .map(|t| record.tenant_id.as_deref() == Some(t))
                    .unwrap_or(true);
                let topic_ok = topic_filter
                    .map(|topic| record.topic == topic)
                    .unwrap_or(true)
                    && (!exclude_local_job_topic || record.topic != LOCAL_JOB_ENQUEUE_TOPIC);
                let status_ok = match record.delivery_status {
                    DeliveryStatus::Pending | DeliveryStatus::Retrying => {
                        record.available_at_epoch_ms <= now_epoch_ms
                    }
                    DeliveryStatus::Leased => record
                        .lease_expires_at_epoch_ms
                        .map(|expiry| expiry <= now_epoch_ms)
                        .unwrap_or(true),
                    DeliveryStatus::Indeterminate
                    | DeliveryStatus::Published
                    | DeliveryStatus::DeadLetter => false,
                };
                tenant_ok
                    && topic_ok
                    && status_ok
                    && !stream_predecessor_blocks(record, snapshot.iter().cloned())
            })
            .cloned()
            .collect();
        eligible.sort_by_key(|record| {
            (
                record.created_at_epoch_ms,
                record.aggregate_type.clone().unwrap_or_default(),
                record.aggregate_id.clone().unwrap_or_default(),
                record.event_sequence.unwrap_or(u64::MAX),
                record.id,
            )
        });
        let mut claimed = Vec::with_capacity(limit.min(eligible.len()));
        for candidate in eligible.into_iter().take(limit) {
            if let Some(record) = recs.get_mut(&candidate.id) {
                let token = Uuid::now_v7();
                record.delivery_status = DeliveryStatus::Leased;
                record.lease_owner = Some(worker_id.to_string());
                record.lease_token = Some(token);
                record.lease_expires_at_epoch_ms =
                    Some(now_epoch_ms.saturating_add(lease_duration_ms));
                record.attempt_count = record.attempt_count.saturating_add(1);
                claimed.push(record.clone());
            }
        }
        Ok(claimed)
    }
}

impl OutboxStorage for InMemoryOutboxStore {
    fn enqueue_record(&self, record: OutboxRecord) -> OutboxFuture<Result<(), OutboxStorageError>> {
        if let Err(error) = validate_new_record(&record) {
            return Box::pin(std::future::ready(Err(error)));
        }
        let mut keys = self.idempotency_keys.lock().unwrap();
        let scoped_key = (record.tenant_id.clone(), record.idempotency_key.clone());
        if keys.contains_key(&scoped_key) {
            let key = record.idempotency_key;
            return Box::pin(std::future::ready(Err(OutboxStorageError::DuplicateEvent(
                key,
            ))));
        }
        let mut recs = self.records.lock().unwrap();
        if recs.contains_key(&record.id) {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                format!("Outbox record id already exists: {}", record.id),
            ))));
        }
        if let Some(stream_key) = aggregate_sequence_key(&record) {
            if recs
                .values()
                .any(|existing| aggregate_sequence_key(existing).as_ref() == Some(&stream_key))
            {
                return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                    "duplicate aggregate event_sequence for tenant and aggregate".to_string(),
                ))));
            }
        }
        keys.insert(
            (record.tenant_id.clone(), record.idempotency_key.clone()),
            record.id,
        );
        recs.insert(record.id, record);
        Box::pin(async move { Ok(()) })
    }

    fn enqueue_batch_atomic(
        &self,
        records: Vec<OutboxRecord>,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let result = self.enqueue_batch_atomic_sync(records);
        Box::pin(std::future::ready(result))
    }

    fn get_record(&self, id: Uuid) -> OutboxFuture<Result<OutboxRecord, OutboxStorageError>> {
        let result = self.get_record(id).ok_or(OutboxStorageError::NotFound(id));
        Box::pin(std::future::ready(result))
    }

    fn claim_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        let result = self.claim_batch_sync(
            worker_id,
            lease_duration_ms,
            limit,
            tenant_id,
            None,
            true,
            now_epoch_ms,
        );
        Box::pin(std::future::ready(result))
    }

    fn claim_topic_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        topic: &str,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        if topic.trim().is_empty() || topic.len() > 255 {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "topic must contain 1..=255 UTF-8 bytes".to_string(),
            ))));
        }
        let result = self.claim_batch_sync(
            worker_id,
            lease_duration_ms,
            limit,
            tenant_id,
            Some(topic),
            false,
            now_epoch_ms,
        );
        Box::pin(std::future::ready(result))
    }

    fn claim_indeterminate_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        if worker_id.is_empty() || lease_duration_ms == 0 || limit == 0 {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "worker_id, lease_duration_ms and batch limit must be non-zero".to_string(),
            ))));
        }
        let mut recs = self.records.lock().unwrap();
        let mut eligible: Vec<OutboxRecord> = recs
            .values()
            .filter(|record| {
                record.delivery_status == DeliveryStatus::Indeterminate
                    && record.topic != LOCAL_JOB_ENQUEUE_TOPIC
                    && record
                        .lease_expires_at_epoch_ms
                        .map(|expiry| expiry <= now_epoch_ms)
                        .unwrap_or(true)
                    && tenant_id
                        .map(|tenant| record.tenant_id.as_deref() == Some(tenant))
                        .unwrap_or(true)
            })
            .cloned()
            .collect();
        eligible.sort_by_key(|record| (record.created_at_epoch_ms, record.id));

        let mut claimed = Vec::with_capacity(limit.min(eligible.len()));
        for candidate in eligible.into_iter().take(limit) {
            if let Some(record) = recs.get_mut(&candidate.id) {
                record.lease_owner = Some(worker_id.to_string());
                record.lease_token = Some(Uuid::now_v7());
                record.lease_expires_at_epoch_ms =
                    Some(now_epoch_ms.saturating_add(lease_duration_ms));
                claimed.push(record.clone());
            }
        }
        Box::pin(std::future::ready(Ok(claimed)))
    }

    fn claim_indeterminate_topic_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        topic: &str,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        if worker_id.trim().is_empty()
            || worker_id.len() > 255
            || lease_duration_ms == 0
            || lease_duration_ms > 86_400_000
            || limit == 0
            || limit > 500
            || topic.trim().is_empty()
            || topic.len() > 255
        {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "invalid worker, lease duration, batch limit or topic".to_string(),
            ))));
        }
        let mut recs = match self.records.lock() {
            Ok(records) => records,
            Err(_) => {
                return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                    "outbox state lock poisoned".to_string(),
                ))))
            }
        };
        let mut eligible: Vec<OutboxRecord> = recs
            .values()
            .filter(|record| {
                record.delivery_status == DeliveryStatus::Indeterminate
                    && record.topic == topic
                    && record
                        .lease_expires_at_epoch_ms
                        .map(|expiry| expiry <= now_epoch_ms)
                        .unwrap_or(true)
                    && tenant_id
                        .map(|tenant| record.tenant_id.as_deref() == Some(tenant))
                        .unwrap_or(true)
            })
            .cloned()
            .collect();
        eligible.sort_by_key(|record| (record.created_at_epoch_ms, record.id));
        let mut claimed = Vec::with_capacity(limit.min(eligible.len()));
        for candidate in eligible.into_iter().take(limit) {
            if let Some(record) = recs.get_mut(&candidate.id) {
                record.lease_owner = Some(worker_id.to_string());
                record.lease_token = Some(Uuid::now_v7());
                record.lease_expires_at_epoch_ms =
                    Some(now_epoch_ms.saturating_add(lease_duration_ms));
                claimed.push(record.clone());
            }
        }
        Box::pin(std::future::ready(Ok(claimed)))
    }

    fn renew_lease_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        lease_duration_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<u64, OutboxStorageError>> {
        if lease_duration_ms == 0 || lease_duration_ms > 86_400_000 {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "lease duration must be within 1..=86400000 milliseconds".into(),
            ))));
        }
        let mut recs = self.records.lock().unwrap();
        let record = match recs.get_mut(&id) {
            Some(record) => record,
            None => return Box::pin(std::future::ready(Err(OutboxStorageError::NotFound(id)))),
        };
        if let Err(error) = validate_live_lease(record, worker_id, lease_token, now_epoch_ms) {
            return Box::pin(std::future::ready(Err(error)));
        }
        let expiry = now_epoch_ms.saturating_add(lease_duration_ms);
        record.lease_expires_at_epoch_ms = Some(expiry);
        Box::pin(std::future::ready(Ok(expiry)))
    }

    fn mark_published_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let record = match recs.get_mut(&id) {
            Some(r) => r,
            None => return Box::pin(async move { Err(OutboxStorageError::NotFound(id)) }),
        };

        if let Err(error) = validate_live_lease(record, worker_id, lease_token, now_epoch_ms) {
            return Box::pin(std::future::ready(Err(error)));
        }

        record.delivery_status = DeliveryStatus::Published;
        record.published_at_epoch_ms = Some(now_epoch_ms);
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Box::pin(async move { Ok(()) })
    }

    fn schedule_retry_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        delay_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let record = match recs.get_mut(&id) {
            Some(r) => r,
            None => return Box::pin(async move { Err(OutboxStorageError::NotFound(id)) }),
        };

        if let Err(error) = validate_live_lease(record, worker_id, lease_token, now_epoch_ms) {
            return Box::pin(std::future::ready(Err(error)));
        }

        record.delivery_status = DeliveryStatus::Retrying;
        record.available_at_epoch_ms = now_epoch_ms.saturating_add(delay_ms);
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Box::pin(async move { Ok(()) })
    }

    fn mark_dead_letter_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let record = match recs.get_mut(&id) {
            Some(r) => r,
            None => return Box::pin(async move { Err(OutboxStorageError::NotFound(id)) }),
        };

        if let Err(error) = validate_live_lease(record, worker_id, lease_token, now_epoch_ms) {
            return Box::pin(std::future::ready(Err(error)));
        }

        record.delivery_status = DeliveryStatus::DeadLetter;
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Box::pin(async move { Ok(()) })
    }

    fn recover_expired_leases(
        &self,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<usize, OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let mut count = 0;
        for record in recs.values_mut() {
            if record.delivery_status == DeliveryStatus::Leased
                && record
                    .lease_expires_at_epoch_ms
                    .map(|expiry| expiry <= now_epoch_ms)
                    .unwrap_or(true)
            {
                // A worker may have reached the broker before crashing or losing
                // its acknowledgement. Expiry proves loss of ownership, not
                // non-delivery; never blindly requeue an uncertain publish.
                record.delivery_status = DeliveryStatus::Indeterminate;
                count += 1;
            }
        }
        Box::pin(async move { Ok(count) })
    }

    fn mark_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        _reason: &str,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let record = match recs.get_mut(&id) {
            Some(r) => r,
            None => return Box::pin(async move { Err(OutboxStorageError::NotFound(id)) }),
        };

        if let Err(error) = validate_live_lease(record, worker_id, lease_token, now_epoch_ms) {
            return Box::pin(std::future::ready(Err(error)));
        }

        record.delivery_status = DeliveryStatus::Indeterminate;
        // Keep lease details for reconciliation or clearing
        Box::pin(async move { Ok(()) })
    }

    fn reconcile_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        resolved: DeliveryStatus,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let record = match recs.get_mut(&id) {
            Some(r) => r,
            None => return Box::pin(async move { Err(OutboxStorageError::NotFound(id)) }),
        };

        if record.delivery_status != DeliveryStatus::Indeterminate {
            return Box::pin(async move {
                Err(OutboxStorageError::Conflict(
                    "Cannot reconcile record that is not in Indeterminate status".to_string(),
                ))
            });
        }

        let expiry = record.lease_expires_at_epoch_ms;
        if record.delivery_status != DeliveryStatus::Indeterminate
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || expiry.map(|value| value <= now_epoch_ms).unwrap_or(true)
        {
            return Box::pin(std::future::ready(Err(OutboxStorageError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            })));
        }
        if !matches!(
            resolved,
            DeliveryStatus::Published | DeliveryStatus::Retrying | DeliveryStatus::DeadLetter
        ) {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "Indeterminate reconciliation must resolve to Published, Retrying or DeadLetter"
                    .to_string(),
            ))));
        }

        record.delivery_status = resolved;
        if resolved == DeliveryStatus::Published {
            record.published_at_epoch_ms = Some(now_epoch_ms);
        } else if resolved == DeliveryStatus::Retrying {
            record.available_at_epoch_ms = now_epoch_ms;
        }
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Box::pin(async move { Ok(()) })
    }
}

/// In-process coordinator for cloned domain state plus an atomic outbox batch.
/// This is a test/degraded-mode helper, not a durable database Unit of Work: production
/// domain writes and outbox inserts must share the same database transaction.
pub struct AtomicDomainContext<T> {
    state: RwLock<T>,
    outbox: Arc<dyn OutboxStorage>,
    /// Serializes mutate_and_enqueue so two concurrent callers cannot both
    /// stage from the same snapshot and then overwrite each other's commit.
    /// An async mutex (not the RwLock above) because it is held across the
    /// outbox .await, which a std guard may not be.
    mutation_gate: tokio::sync::Mutex<()>,
}

impl<T: Clone> AtomicDomainContext<T> {
    pub fn new<S>(initial_state: T, outbox: Arc<S>) -> Self
    where
        S: OutboxStorage + 'static,
    {
        let outbox: Arc<dyn OutboxStorage> = outbox;
        Self {
            state: RwLock::new(initial_state),
            outbox,
            mutation_gate: tokio::sync::Mutex::new(()),
        }
    }

    /// Returns a cloned snapshot of current domain state.
    pub fn get_state(&self) -> T {
        self.state.read().unwrap().clone()
    }

    /// Stages a cloned in-process domain mutation, writes the outbox batch all-or-nothing,
    /// then swaps the local state snapshot. This method does not provide crash-atomicity
    /// across a durable business database and an external outbox store.
    pub async fn mutate_and_enqueue<F, R, E>(&self, mutation: F) -> Result<R, E>
    where
        F: FnOnce(&mut T) -> Result<(R, Vec<OutboxRecord>), E>,
        E: From<OutboxStorageError>,
    {
        // One mutation at a time: without this gate two callers could each stage
        // from the same snapshot and the second commit would silently discard
        // the first. The std RwLock below is taken only for the snapshot read
        // and the final commit, never across the outbox await, so this future
        // stays Send.
        let _gate = self.mutation_gate.lock().await;

        let mut staging_state = self.state.read().unwrap().clone();

        // 1. Execute domain mutation on staging copy
        let (result, outbox_records) = mutation(&mut staging_state)?;

        // 2. The storage port must commit the full batch or none of it.
        self.outbox.enqueue_batch_atomic(outbox_records).await?;

        // 3. Commit mutated state only after the complete outbox batch succeeds
        *self.state.write().unwrap() = staging_state;

        Ok(result)
    }
}
