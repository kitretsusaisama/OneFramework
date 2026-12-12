//! Transactional Outbox and Inbox Idempotency Engine for Distributed Workloads.

pub use platform_services::events::outbox::{
    DeliveryStatus, OutboxFuture, OutboxRecord, OutboxStorage, OutboxStorageError,
    LOCAL_JOB_ENQUEUE_TOPIC,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OutboxError {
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
}

/// A transactional outbox event record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEvent {
    pub id: Uuid,
    pub idempotency_key: String,
    pub tenant_id: String,
    pub event_type: String,
    pub payload: serde_json::Value,
    pub created_at_epoch_ms: u64,
    pub published: bool,
}

impl OutboxEvent {
    pub fn new(
        idempotency_key: impl Into<String>,
        tenant_id: impl Into<String>,
        event_type: impl Into<String>,
        payload: serde_json::Value,
    ) -> Self {
        Self {
            id: Uuid::now_v7(),
            idempotency_key: idempotency_key.into(),
            tenant_id: tenant_id.into(),
            event_type: event_type.into(),
            payload,
            created_at_epoch_ms: 1_700_000_000_000,
            published: false,
        }
    }
}

fn validate_new_record(record: &OutboxRecord) -> Result<(), OutboxStorageError> {
    if record.idempotency_key.trim().is_empty() || record.event_type.trim().is_empty() {
        return Err(OutboxStorageError::Conflict(
            "idempotency_key and event_type must be non-empty".to_string(),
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

fn validate_active_lease(
    record: &OutboxRecord,
    worker_id: &str,
    lease_token: Uuid,
    now_epoch_ms: u64,
) -> Result<(), OutboxError> {
    if record.delivery_status != DeliveryStatus::Leased
        || record.lease_token != Some(lease_token)
        || record.lease_owner.as_deref() != Some(worker_id)
        || record
            .lease_expires_at_epoch_ms
            .map(|expiry| expiry <= now_epoch_ms)
            .unwrap_or(true)
    {
        return Err(OutboxError::FencedWorker {
            worker_id: worker_id.to_string(),
            expected_token: Some(lease_token),
            actual_token: record.lease_token,
        });
    }
    Ok(())
}

/// Deduplication index: optional partition key plus the idempotency token.
type IdempotencyIndex = Arc<RwLock<HashSet<(Option<String>, String)>>>;

/// Thread-safe in-memory transactional outbox store with lease fencing CAS and inbox deduplication.
#[derive(Default, Clone)]
pub struct InMemoryOutboxStore {
    events: Arc<RwLock<HashMap<Uuid, OutboxEvent>>>,
    records: Arc<RwLock<HashMap<Uuid, OutboxRecord>>>,
    idempotency_index: IdempotencyIndex,
    inbox_processed: Arc<RwLock<HashSet<String>>>,
}

impl InMemoryOutboxStore {
    pub fn new() -> Self {
        Self {
            events: Arc::new(RwLock::new(HashMap::new())),
            records: Arc::new(RwLock::new(HashMap::new())),
            idempotency_index: Arc::new(RwLock::new(HashSet::new())),
            inbox_processed: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    /// Enqueues a legacy OutboxEvent atomically. Rejects duplicate idempotency keys.
    pub fn enqueue(&self, event: OutboxEvent) -> Result<(), OutboxError> {
        if event.idempotency_key.trim().is_empty()
            || event.tenant_id.trim().is_empty()
            || event.event_type.trim().is_empty()
        {
            return Err(OutboxError::Conflict(
                "idempotency_key, tenant_id and event_type must be non-empty".to_string(),
            ));
        }
        let mut idx = self.idempotency_index.write().unwrap();
        let scoped_key = (Some(event.tenant_id.clone()), event.idempotency_key.clone());
        if idx.contains(&scoped_key) {
            return Err(OutboxError::DuplicateEvent(event.idempotency_key));
        }
        let mut map = self.events.write().unwrap();
        let records = self.records.read().unwrap();
        if map.contains_key(&event.id) || records.contains_key(&event.id) {
            return Err(OutboxError::Conflict(format!(
                "Outbox record id already exists: {}",
                event.id
            )));
        }
        idx.insert(scoped_key);
        map.insert(event.id, event);
        Ok(())
    }

    /// Enqueues an advanced OutboxRecord with aggregate versioning and idempotency.
    pub fn enqueue_record(&self, record: OutboxRecord) -> Result<(), OutboxError> {
        validate_new_record(&record).map_err(|error| OutboxError::Conflict(error.to_string()))?;
        let mut idx = self.idempotency_index.write().unwrap();
        let scoped_key = (record.tenant_id.clone(), record.idempotency_key.clone());
        if idx.contains(&scoped_key) {
            return Err(OutboxError::DuplicateEvent(record.idempotency_key));
        }
        let mut map = self.records.write().unwrap();
        let events = self.events.read().unwrap();
        if map.contains_key(&record.id) || events.contains_key(&record.id) {
            return Err(OutboxError::Conflict(format!(
                "Outbox record id already exists: {}",
                record.id
            )));
        }
        if let Some(stream_key) = aggregate_sequence_key(&record) {
            if map
                .values()
                .any(|existing| aggregate_sequence_key(existing).as_ref() == Some(&stream_key))
            {
                return Err(OutboxError::Conflict(
                    "duplicate aggregate event_sequence for tenant and aggregate".to_string(),
                ));
            }
        }
        idx.insert(scoped_key);
        map.insert(record.id, record);
        Ok(())
    }

    /// Fetches pending unpublished events up to `limit` (legacy compatibility).
    pub fn fetch_pending(&self, limit: usize) -> Vec<OutboxEvent> {
        let map = self.events.read().unwrap();
        map.values()
            .filter(|e| !e.published)
            .take(limit)
            .cloned()
            .collect()
    }

    /// Marks an event as published after broker dispatch (legacy compatibility).
    pub fn mark_published(&self, id: Uuid) -> Result<(), OutboxError> {
        let mut map = self.events.write().unwrap();
        let event = map.get_mut(&id).ok_or(OutboxError::NotFound(id))?;
        event.published = true;
        Ok(())
    }

    fn enqueue_batch_atomic_sync(
        &self,
        records: Vec<OutboxRecord>,
    ) -> Result<(), OutboxStorageError> {
        let mut idx = self.idempotency_index.write().unwrap();
        let mut map = self.records.write().unwrap();
        let events = self.events.read().unwrap();
        let mut keys_seen = HashSet::with_capacity(records.len());
        let mut ids_seen = HashSet::with_capacity(records.len());
        let mut stream_keys_seen = HashSet::with_capacity(records.len());

        for record in &records {
            validate_new_record(record)?;
            let scoped_key = (record.tenant_id.clone(), record.idempotency_key.clone());
            if idx.contains(&scoped_key) || !keys_seen.insert(scoped_key) {
                return Err(OutboxStorageError::DuplicateEvent(
                    record.idempotency_key.clone(),
                ));
            }
            if map.contains_key(&record.id)
                || events.contains_key(&record.id)
                || !ids_seen.insert(record.id)
            {
                return Err(OutboxStorageError::Conflict(format!(
                    "Outbox record id already exists: {}",
                    record.id
                )));
            }
            if let Some(stream_key) = aggregate_sequence_key(record) {
                if !stream_keys_seen.insert(stream_key.clone())
                    || map.values().any(|existing| {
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
            idx.insert((record.tenant_id.clone(), record.idempotency_key.clone()));
            map.insert(record.id, record);
        }
        Ok(())
    }

    pub fn get_record(&self, id: Uuid) -> Option<OutboxRecord> {
        self.records.read().unwrap().get(&id).cloned()
    }

    /// Claims a bounded batch of outbox records with lease fencing and stream ordering.
    pub fn claim_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> Result<Vec<OutboxRecord>, OutboxError> {
        let mut map = self.records.write().unwrap();
        if worker_id.is_empty() || lease_duration_ms == 0 || limit == 0 {
            return Err(OutboxError::Conflict(
                "worker_id, lease_duration_ms and batch limit must be non-zero".to_string(),
            ));
        }
        let snapshot: Vec<OutboxRecord> = map.values().cloned().collect();
        let mut eligible: Vec<OutboxRecord> = snapshot
            .iter()
            .filter(|record| {
                let tenant_ok = tenant_id
                    .map(|tenant| record.tenant_id.as_deref() == Some(tenant))
                    .unwrap_or(true);
                let status_ok = match record.delivery_status {
                    DeliveryStatus::Pending | DeliveryStatus::Retrying => {
                        record.available_at_epoch_ms <= now_epoch_ms
                    }
                    DeliveryStatus::Leased => record
                        .lease_expires_at_epoch_ms
                        .map(|expiry| expiry <= now_epoch_ms)
                        .unwrap_or(true),
                    DeliveryStatus::Published
                    | DeliveryStatus::DeadLetter
                    | DeliveryStatus::Indeterminate => false,
                };
                let stream_blocked = match (
                    record.aggregate_type.as_deref(),
                    record.aggregate_id.as_deref(),
                    record.event_sequence,
                ) {
                    (Some(aggregate_type), Some(aggregate_id), Some(sequence)) => {
                        snapshot.iter().any(|prior| {
                            prior.id != record.id
                                && prior.tenant_id == record.tenant_id
                                && prior.aggregate_type.as_deref() == Some(aggregate_type)
                                && prior.aggregate_id.as_deref() == Some(aggregate_id)
                                && prior
                                    .event_sequence
                                    .map(|prior_sequence| {
                                        (prior_sequence, prior.id) < (sequence, record.id)
                                    })
                                    .unwrap_or(false)
                                && prior.delivery_status != DeliveryStatus::Published
                        })
                    }
                    _ => false,
                };
                tenant_ok && status_ok && !stream_blocked && record.topic != LOCAL_JOB_ENQUEUE_TOPIC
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
        eligible.truncate(limit);

        let mut claimed = Vec::new();
        for candidate in eligible {
            if let Some(record) = map.get_mut(&candidate.id) {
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

    /// Marks an outbox record as published under strict lease fencing CAS.
    /// If the lease expired or was reassigned to another worker/token, the call fails closed.
    pub fn mark_published_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> Result<(), OutboxError> {
        let mut map = self.records.write().unwrap();
        let record = map.get_mut(&id).ok_or(OutboxError::NotFound(id))?;

        if record.delivery_status != DeliveryStatus::Leased {
            return Err(OutboxError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            });
        }

        if record.lease_token != Some(lease_token)
            || record.lease_owner.as_deref() != Some(worker_id)
        {
            return Err(OutboxError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            });
        }

        if record
            .lease_expires_at_epoch_ms
            .map(|expiry| expiry <= now_epoch_ms)
            .unwrap_or(true)
        {
            return Err(OutboxError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            });
        }

        record.delivery_status = DeliveryStatus::Published;
        record.published_at_epoch_ms = Some(now_epoch_ms);
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Ok(())
    }

    /// Schedules retry under lease fencing.
    pub fn schedule_retry_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        delay_ms: u64,
        now_epoch_ms: u64,
    ) -> Result<(), OutboxError> {
        let mut map = self.records.write().unwrap();
        let record = map.get_mut(&id).ok_or(OutboxError::NotFound(id))?;

        validate_active_lease(record, worker_id, lease_token, now_epoch_ms)?;

        record.delivery_status = DeliveryStatus::Retrying;
        record.available_at_epoch_ms = now_epoch_ms.saturating_add(delay_ms);
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Ok(())
    }

    /// Marks record as dead-letter under lease fencing.
    pub fn mark_dead_letter_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> Result<(), OutboxError> {
        let mut map = self.records.write().unwrap();
        let record = map.get_mut(&id).ok_or(OutboxError::NotFound(id))?;

        validate_active_lease(record, worker_id, lease_token, now_epoch_ms)?;

        record.delivery_status = DeliveryStatus::DeadLetter;
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Ok(())
    }

    /// Recovers expired leases, returning count of recovered records.
    pub fn recover_expired_leases(&self, now_epoch_ms: u64) -> usize {
        let mut map = self.records.write().unwrap();
        let mut recovered = 0;
        for record in map.values_mut() {
            if record.delivery_status == DeliveryStatus::Leased
                && record
                    .lease_expires_at_epoch_ms
                    .map(|expiry| expiry <= now_epoch_ms)
                    .unwrap_or(true)
            {
                // Expired relay ownership does not prove broker non-acceptance.
                // Park the event for explicit external reconciliation.
                record.delivery_status = DeliveryStatus::Indeterminate;
                recovered += 1;
            }
        }
        recovered
    }

    /// Idempotency check for consumer inbox. Returns true if first time seen, false if duplicate.
    pub fn process_inbox_message(&self, message_id: &str) -> bool {
        let mut inbox = self.inbox_processed.write().unwrap();
        inbox.insert(message_id.to_string())
    }

    /// Consumer inbox deduplication scoped by consumer name and event ID.
    pub fn record_inbox_execution(&self, event_id: Uuid, consumer_name: &str) -> bool {
        let key = format!("{}:{}", consumer_name, event_id);
        let mut inbox = self.inbox_processed.write().unwrap();
        inbox.insert(key)
    }
}

impl OutboxStorage for InMemoryOutboxStore {
    fn enqueue_record(&self, record: OutboxRecord) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let res = self.enqueue_record(record).map_err(|e| match e {
            OutboxError::DuplicateEvent(k) => OutboxStorageError::DuplicateEvent(k),
            OutboxError::NotFound(id) => OutboxStorageError::NotFound(id),
            OutboxError::FencedWorker {
                worker_id,
                expected_token,
                actual_token,
            } => OutboxStorageError::FencedWorker {
                worker_id,
                expected_token,
                actual_token,
            },
            OutboxError::Conflict(m) => OutboxStorageError::Conflict(m),
        });
        Box::pin(std::future::ready(res))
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
        let res = self
            .claim_batch(worker_id, lease_duration_ms, limit, tenant_id, now_epoch_ms)
            .map_err(|_| OutboxStorageError::Conflict("Claim failed".into()));
        Box::pin(std::future::ready(res))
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
        let result = (|| {
            if worker_id.trim().is_empty()
                || worker_id.len() > 255
                || lease_duration_ms == 0
                || lease_duration_ms > 86_400_000
                || limit == 0
                || topic.trim().is_empty()
                || topic.len() > 255
            {
                return Err(OutboxStorageError::Conflict(
                    "worker, bounded lease, non-zero limit and topic are required".into(),
                ));
            }
            let mut records = self.records.write().unwrap();
            let snapshot: Vec<OutboxRecord> = records.values().cloned().collect();
            let mut eligible: Vec<OutboxRecord> = snapshot
                .iter()
                .filter(|record| {
                    let tenant_ok = tenant_id
                        .map(|tenant| record.tenant_id.as_deref() == Some(tenant))
                        .unwrap_or(true);
                    let status_ok = match record.delivery_status {
                        DeliveryStatus::Pending | DeliveryStatus::Retrying => {
                            record.available_at_epoch_ms <= now_epoch_ms
                        }
                        DeliveryStatus::Leased => record
                            .lease_expires_at_epoch_ms
                            .map(|expiry| expiry <= now_epoch_ms)
                            .unwrap_or(true),
                        DeliveryStatus::Published
                        | DeliveryStatus::DeadLetter
                        | DeliveryStatus::Indeterminate => false,
                    };
                    let stream_blocked = match (
                        record.aggregate_type.as_deref(),
                        record.aggregate_id.as_deref(),
                        record.event_sequence,
                    ) {
                        (Some(aggregate_type), Some(aggregate_id), Some(sequence)) => {
                            snapshot.iter().any(|prior| {
                                prior.id != record.id
                                    && prior.tenant_id == record.tenant_id
                                    && prior.aggregate_type.as_deref() == Some(aggregate_type)
                                    && prior.aggregate_id.as_deref() == Some(aggregate_id)
                                    && prior
                                        .event_sequence
                                        .map(|prior_sequence| {
                                            (prior_sequence, prior.id) < (sequence, record.id)
                                        })
                                        .unwrap_or(false)
                                    && prior.delivery_status != DeliveryStatus::Published
                            })
                        }
                        _ => false,
                    };
                    record.topic == topic && tenant_ok && status_ok && !stream_blocked
                })
                .cloned()
                .collect();
            eligible.sort_by_key(|record| (record.created_at_epoch_ms, record.id));
            eligible.truncate(limit);
            let mut claimed = Vec::with_capacity(eligible.len());
            for candidate in eligible {
                if let Some(record) = records.get_mut(&candidate.id) {
                    record.delivery_status = DeliveryStatus::Leased;
                    record.lease_owner = Some(worker_id.to_string());
                    record.lease_token = Some(Uuid::now_v7());
                    record.lease_expires_at_epoch_ms =
                        Some(now_epoch_ms.saturating_add(lease_duration_ms));
                    record.attempt_count = record.attempt_count.saturating_add(1);
                    claimed.push(record.clone());
                }
            }
            Ok(claimed)
        })();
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
        let result = (|| {
            if worker_id.is_empty() || lease_duration_ms == 0 || limit == 0 {
                return Err(OutboxStorageError::Conflict(
                    "worker_id, lease_duration_ms and batch limit must be non-zero".to_string(),
                ));
            }
            let mut records = self.records.write().unwrap();
            let mut eligible: Vec<OutboxRecord> = records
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
                if let Some(record) = records.get_mut(&candidate.id) {
                    record.lease_owner = Some(worker_id.to_string());
                    record.lease_token = Some(Uuid::now_v7());
                    record.lease_expires_at_epoch_ms =
                        Some(now_epoch_ms.saturating_add(lease_duration_ms));
                    claimed.push(record.clone());
                }
            }
            Ok(claimed)
        })();
        Box::pin(std::future::ready(result))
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
        let result = (|| {
            if worker_id.trim().is_empty()
                || worker_id.len() > 255
                || lease_duration_ms == 0
                || lease_duration_ms > 86_400_000
                || limit == 0
                || topic.trim().is_empty()
                || topic.len() > 255
            {
                return Err(OutboxStorageError::Conflict(
                    "worker, bounded lease, non-zero limit and topic are required".into(),
                ));
            }
            let mut records = self.records.write().unwrap();
            let mut eligible: Vec<OutboxRecord> = records
                .values()
                .filter(|record| {
                    record.topic == topic
                        && record.delivery_status == DeliveryStatus::Indeterminate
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
                if let Some(record) = records.get_mut(&candidate.id) {
                    record.lease_owner = Some(worker_id.to_string());
                    record.lease_token = Some(Uuid::now_v7());
                    record.lease_expires_at_epoch_ms =
                        Some(now_epoch_ms.saturating_add(lease_duration_ms));
                    claimed.push(record.clone());
                }
            }
            Ok(claimed)
        })();
        Box::pin(std::future::ready(result))
    }

    fn renew_lease_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        lease_duration_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<u64, OutboxStorageError>> {
        let result = (|| {
            if lease_duration_ms == 0 || lease_duration_ms > 86_400_000 {
                return Err(OutboxStorageError::Conflict(
                    "lease duration must be within 1..=86400000 milliseconds".into(),
                ));
            }
            let mut records = self.records.write().unwrap();
            let record = records
                .get_mut(&id)
                .ok_or(OutboxStorageError::NotFound(id))?;
            validate_active_lease(record, worker_id, lease_token, now_epoch_ms).map_err(
                |error| match error {
                    OutboxError::FencedWorker {
                        worker_id,
                        expected_token,
                        actual_token,
                    } => OutboxStorageError::FencedWorker {
                        worker_id,
                        expected_token,
                        actual_token,
                    },
                    other => OutboxStorageError::Conflict(other.to_string()),
                },
            )?;
            let expiry = now_epoch_ms.saturating_add(lease_duration_ms);
            record.lease_expires_at_epoch_ms = Some(expiry);
            Ok(expiry)
        })();
        Box::pin(std::future::ready(result))
    }

    fn mark_published_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let res = self
            .mark_published_fenced(id, worker_id, lease_token, now_epoch_ms)
            .map_err(|e| match e {
                OutboxError::FencedWorker {
                    worker_id,
                    expected_token,
                    actual_token,
                } => OutboxStorageError::FencedWorker {
                    worker_id,
                    expected_token,
                    actual_token,
                },
                OutboxError::NotFound(id) => OutboxStorageError::NotFound(id),
                other => OutboxStorageError::Conflict(other.to_string()),
            });
        Box::pin(std::future::ready(res))
    }

    fn schedule_retry_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        delay_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let res = self
            .schedule_retry_fenced(id, worker_id, lease_token, delay_ms, now_epoch_ms)
            .map_err(|e| match e {
                OutboxError::FencedWorker {
                    worker_id,
                    expected_token,
                    actual_token,
                } => OutboxStorageError::FencedWorker {
                    worker_id,
                    expected_token,
                    actual_token,
                },
                OutboxError::NotFound(id) => OutboxStorageError::NotFound(id),
                other => OutboxStorageError::Conflict(other.to_string()),
            });
        Box::pin(std::future::ready(res))
    }

    fn mark_dead_letter_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let res = self
            .mark_dead_letter_fenced(id, worker_id, lease_token, now_epoch_ms)
            .map_err(|e| match e {
                OutboxError::FencedWorker {
                    worker_id,
                    expected_token,
                    actual_token,
                } => OutboxStorageError::FencedWorker {
                    worker_id,
                    expected_token,
                    actual_token,
                },
                OutboxError::NotFound(id) => OutboxStorageError::NotFound(id),
                other => OutboxStorageError::Conflict(other.to_string()),
            });
        Box::pin(std::future::ready(res))
    }

    fn mark_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        _reason: &str,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let result = (|| {
            let mut records = self.records.write().unwrap();
            let record = records
                .get_mut(&id)
                .ok_or(OutboxStorageError::NotFound(id))?;
            validate_active_lease(record, worker_id, lease_token, now_epoch_ms).map_err(|err| {
                match err {
                    OutboxError::FencedWorker {
                        worker_id,
                        expected_token,
                        actual_token,
                    } => OutboxStorageError::FencedWorker {
                        worker_id,
                        expected_token,
                        actual_token,
                    },
                    other => OutboxStorageError::Conflict(other.to_string()),
                }
            })?;
            record.delivery_status = DeliveryStatus::Indeterminate;
            Ok(())
        })();
        Box::pin(std::future::ready(result))
    }

    fn reconcile_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        resolved: DeliveryStatus,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let result = (|| {
            let mut records = self.records.write().unwrap();
            let record = records
                .get_mut(&id)
                .ok_or(OutboxStorageError::NotFound(id))?;
            if record.delivery_status != DeliveryStatus::Indeterminate {
                return Err(OutboxStorageError::Conflict(
                    "Cannot reconcile record that is not Indeterminate".to_string(),
                ));
            }
            if record.lease_owner.as_deref() != Some(worker_id)
                || record.lease_token != Some(lease_token)
                || record
                    .lease_expires_at_epoch_ms
                    .map(|expiry| expiry <= now_epoch_ms)
                    .unwrap_or(true)
            {
                return Err(OutboxStorageError::FencedWorker {
                    worker_id: worker_id.to_string(),
                    expected_token: Some(lease_token),
                    actual_token: record.lease_token,
                });
            }
            if !matches!(
                resolved,
                DeliveryStatus::Published | DeliveryStatus::Retrying | DeliveryStatus::DeadLetter
            ) {
                return Err(OutboxStorageError::Conflict(
                    "Invalid indeterminate resolution state".to_string(),
                ));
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
            Ok(())
        })();
        Box::pin(std::future::ready(result))
    }

    fn recover_expired_leases(
        &self,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<usize, OutboxStorageError>> {
        let count = self.recover_expired_leases(now_epoch_ms);
        Box::pin(std::future::ready(Ok(count)))
    }
}

#[cfg(test)]
mod kf13_local_topic_tests {
    use super::*;
    use serde_json::json;

    fn record(key: &str, topic: &str) -> OutboxRecord {
        OutboxRecord::new(
            key,
            None,
            "test.event.v1",
            json!({"opaque": true}),
            1_700_000_000_000,
        )
        .with_topic(topic)
    }

    #[tokio::test]
    async fn generic_relay_claims_exclude_local_job_topic() {
        let store = InMemoryOutboxStore::new();
        store
            .enqueue_record(record("job-1", LOCAL_JOB_ENQUEUE_TOPIC))
            .unwrap();
        store
            .enqueue_record(record("event-1", "billing.invoice.created.v1"))
            .unwrap();
        let claimed =
            OutboxStorage::claim_batch(&store, "relay", 60_000, 10, None, 1_700_000_000_001)
                .await
                .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].topic, "billing.invoice.created.v1");
    }

    #[tokio::test]
    async fn exact_topic_claims_and_reconciles_local_job_intents() {
        let store = InMemoryOutboxStore::new();
        store
            .enqueue_record(record("job-2", LOCAL_JOB_ENQUEUE_TOPIC))
            .unwrap();
        let claimed = OutboxStorage::claim_topic_batch(
            &store,
            "handoff",
            60_000,
            1,
            None,
            LOCAL_JOB_ENQUEUE_TOPIC,
            1_700_000_000_001,
        )
        .await
        .unwrap();
        assert_eq!(claimed.len(), 1);
        let record = &claimed[0];
        OutboxStorage::mark_indeterminate_fenced(
            &store,
            record.id,
            "handoff",
            record.lease_token.unwrap(),
            "uncertain",
            1_700_000_000_002,
        )
        .await
        .unwrap();
        let generic = OutboxStorage::claim_indeterminate_batch(
            &store,
            "reconciler",
            60_000,
            1,
            None,
            1_700_000_060_003,
        )
        .await
        .unwrap();
        assert!(generic.is_empty());
        let local = OutboxStorage::claim_indeterminate_topic_batch(
            &store,
            "handoff",
            60_000,
            1,
            None,
            LOCAL_JOB_ENQUEUE_TOPIC,
            1_700_000_060_003,
        )
        .await
        .unwrap();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].delivery_status, DeliveryStatus::Indeterminate);
    }
}
