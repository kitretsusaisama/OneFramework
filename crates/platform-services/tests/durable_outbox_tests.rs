use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use kernel::error::AppError;
use platform_services::events::{
    DeliveryStatus, EventEnvelope, EventPublisher, FailureClassifier, FailureKind, OutboxFuture,
    OutboxRecord, OutboxStorage, OutboxStorageError, PublishFailure, PublishFailureKind,
    RelayWorker, RetryPolicy, WorkerConfig,
};
use serde_json::json;
use uuid::Uuid;

#[derive(Default)]
struct InMemoryOutboxStorage {
    records: Mutex<HashMap<Uuid, OutboxRecord>>,
    idempotency_keys: Mutex<HashMap<(Option<String>, String), Uuid>>,
    renewal_count: AtomicU32,
}

impl OutboxStorage for InMemoryOutboxStorage {
    fn enqueue_record(&self, record: OutboxRecord) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut keys = self.idempotency_keys.lock().unwrap();
        let scoped_key = (record.tenant_id.clone(), record.idempotency_key.clone());
        if keys.contains_key(&scoped_key) {
            return Box::pin(async move {
                Err(OutboxStorageError::DuplicateEvent(record.idempotency_key))
            });
        }
        keys.insert(scoped_key, record.id);
        let mut recs = self.records.lock().unwrap();
        recs.insert(record.id, record);
        Box::pin(async move { Ok(()) })
    }

    fn claim_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        _tenant_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        let mut recs = self.records.lock().unwrap();
        let mut claimed = Vec::new();

        for record in recs.values_mut() {
            if claimed.len() >= limit {
                break;
            }

            let eligible = match record.delivery_status {
                DeliveryStatus::Pending | DeliveryStatus::Retrying => {
                    record.available_at_epoch_ms <= now_epoch_ms
                }
                DeliveryStatus::Leased => record
                    .lease_expires_at_epoch_ms
                    .map(|expiry| expiry <= now_epoch_ms)
                    .unwrap_or(true),
                _ => false,
            };

            if eligible {
                let token = Uuid::now_v7();
                record.delivery_status = DeliveryStatus::Leased;
                record.lease_owner = Some(worker_id.to_string());
                record.lease_token = Some(token);
                record.lease_expires_at_epoch_ms = Some(now_epoch_ms + lease_duration_ms);
                record.attempt_count += 1;
                claimed.push(record.clone());
            }
        }

        Box::pin(async move { Ok(claimed) })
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

        let worker = worker_id.to_string();
        if record.delivery_status != DeliveryStatus::Leased
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || record
                .lease_expires_at_epoch_ms
                .map(|expiry| expiry <= now_epoch_ms)
                .unwrap_or(true)
        {
            let actual = record.lease_token;
            return Box::pin(async move {
                Err(OutboxStorageError::FencedWorker {
                    worker_id: worker,
                    expected_token: Some(lease_token),
                    actual_token: actual,
                })
            });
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

        let worker = worker_id.to_string();
        if record.delivery_status != DeliveryStatus::Leased
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || record
                .lease_expires_at_epoch_ms
                .map(|expiry| expiry <= now_epoch_ms)
                .unwrap_or(true)
        {
            let actual = record.lease_token;
            return Box::pin(async move {
                Err(OutboxStorageError::FencedWorker {
                    worker_id: worker,
                    expected_token: Some(lease_token),
                    actual_token: actual,
                })
            });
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

        let worker = worker_id.to_string();
        if record.delivery_status != DeliveryStatus::Leased
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || record
                .lease_expires_at_epoch_ms
                .map(|expiry| expiry <= now_epoch_ms)
                .unwrap_or(true)
        {
            let actual = record.lease_token;
            return Box::pin(async move {
                Err(OutboxStorageError::FencedWorker {
                    worker_id: worker,
                    expected_token: Some(lease_token),
                    actual_token: actual,
                })
            });
        }

        record.delivery_status = DeliveryStatus::DeadLetter;
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;

        Box::pin(async move { Ok(()) })
    }

    fn mark_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        _reason: &str,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut records = self.records.lock().unwrap();
        let record = match records.get_mut(&id) {
            Some(record) => record,
            None => return Box::pin(std::future::ready(Err(OutboxStorageError::NotFound(id)))),
        };
        if record.delivery_status != DeliveryStatus::Leased
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || record
                .lease_expires_at_epoch_ms
                .map(|expiry| expiry <= now_epoch_ms)
                .unwrap_or(true)
        {
            return Box::pin(std::future::ready(Err(OutboxStorageError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            })));
        }
        record.delivery_status = DeliveryStatus::Indeterminate;
        Box::pin(std::future::ready(Ok(())))
    }

    fn reconcile_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        resolved: DeliveryStatus,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let mut records = self.records.lock().unwrap();
        let record = match records.get_mut(&id) {
            Some(record) => record,
            None => return Box::pin(std::future::ready(Err(OutboxStorageError::NotFound(id)))),
        };
        if record.delivery_status != DeliveryStatus::Indeterminate
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || record
                .lease_expires_at_epoch_ms
                .map(|expiry| expiry <= now_epoch_ms)
                .unwrap_or(true)
        {
            return Box::pin(std::future::ready(Err(OutboxStorageError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            })));
        }
        record.delivery_status = resolved;
        record.lease_owner = None;
        record.lease_token = None;
        record.lease_expires_at_epoch_ms = None;
        Box::pin(std::future::ready(Ok(())))
    }

    fn renew_lease_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        lease_duration_ms: u64,
        now_epoch_ms: u64,
    ) -> OutboxFuture<Result<u64, OutboxStorageError>> {
        let mut records = self.records.lock().unwrap();
        let record = match records.get_mut(&id) {
            Some(record) => record,
            None => return Box::pin(std::future::ready(Err(OutboxStorageError::NotFound(id)))),
        };
        if record.delivery_status != DeliveryStatus::Leased
            || record.lease_owner.as_deref() != Some(worker_id)
            || record.lease_token != Some(lease_token)
            || record
                .lease_expires_at_epoch_ms
                .map(|expiry| expiry <= now_epoch_ms)
                .unwrap_or(true)
        {
            return Box::pin(std::future::ready(Err(OutboxStorageError::FencedWorker {
                worker_id: worker_id.to_string(),
                expected_token: Some(lease_token),
                actual_token: record.lease_token,
            })));
        }
        let expiry = now_epoch_ms.saturating_add(lease_duration_ms);
        record.lease_expires_at_epoch_ms = Some(expiry);
        self.renewal_count.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::ready(Ok(expiry)))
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
                record.delivery_status = DeliveryStatus::Indeterminate;
                count += 1;
            }
        }
        Box::pin(async move { Ok(count) })
    }
}

// Test 1: Idempotency deduplication at outbox enqueue
#[tokio::test]
async fn test_outbox_enqueue_and_idempotency_key_deduplication() {
    let storage = InMemoryOutboxStorage::default();
    let record1 = OutboxRecord::new(
        "idempotency-key-001",
        Some("tenant-a".to_string()),
        "order.created",
        json!({"order_id": 100}),
        1000,
    );

    let record2_dup = OutboxRecord::new(
        "idempotency-key-001", // Duplicate key
        Some("tenant-a".to_string()),
        "order.created",
        json!({"order_id": 100}),
        1000,
    );

    // First enqueue succeeds
    storage
        .enqueue_record(record1)
        .await
        .expect("First enqueue must succeed");

    // Second enqueue with same key is rejected
    let err = storage
        .enqueue_record(record2_dup)
        .await
        .expect_err("Duplicate key must be rejected");

    assert!(matches!(err, OutboxStorageError::DuplicateEvent(_)));
}

#[tokio::test]
async fn test_real_inmemory_outbox_store_uses_tenant_scoped_idempotency() {
    use platform_services::events::outbox::InMemoryOutboxStore as RealInMemoryOutboxStore;

    let storage = RealInMemoryOutboxStore::new();
    storage
        .enqueue_record(OutboxRecord::new(
            "shared-key",
            Some("tenant-a".to_string()),
            "order.created",
            json!({"tenant": "a"}),
            1000,
        ))
        .await
        .unwrap();
    storage
        .enqueue_record(OutboxRecord::new(
            "shared-key",
            Some("tenant-b".to_string()),
            "order.created",
            json!({"tenant": "b"}),
            1000,
        ))
        .await
        .unwrap();
    storage
        .enqueue_record(OutboxRecord::new(
            "shared-key",
            None,
            "platform.maintenance",
            json!({"scope": "platform"}),
            1000,
        ))
        .await
        .unwrap();

    let duplicate = OutboxRecord::new(
        "shared-key",
        Some("tenant-a".to_string()),
        "order.created",
        json!({"tenant": "a", "duplicate": true}),
        1000,
    );
    assert!(matches!(
        storage.enqueue_record(duplicate).await,
        Err(OutboxStorageError::DuplicateEvent(_))
    ));
}

#[tokio::test]
async fn test_outbox_idempotency_namespace_isolated_by_tenant() {
    let storage = InMemoryOutboxStorage::default();
    storage
        .enqueue_record(OutboxRecord::new(
            "same-opaque-key",
            Some("tenant-a".to_string()),
            "order.created",
            json!({"tenant": "a"}),
            1000,
        ))
        .await
        .unwrap();

    // A different tenant can use the same key without learning tenant A's history.
    storage
        .enqueue_record(OutboxRecord::new(
            "same-opaque-key",
            Some("tenant-b".to_string()),
            "order.created",
            json!({"tenant": "b"}),
            1000,
        ))
        .await
        .unwrap();

    let duplicate_in_tenant_a = OutboxRecord::new(
        "same-opaque-key",
        Some("tenant-a".to_string()),
        "order.created",
        json!({"tenant": "a", "duplicate": true}),
        1000,
    );
    assert!(matches!(
        storage.enqueue_record(duplicate_in_tenant_a).await,
        Err(OutboxStorageError::DuplicateEvent(_))
    ));
}

// Test 2: Lease claiming and strict CAS fencing check
#[tokio::test]
async fn test_outbox_lease_claiming_and_token_fencing() {
    let storage = InMemoryOutboxStorage::default();
    let record = OutboxRecord::new(
        "idempotency-key-002",
        Some("tenant-b".to_string()),
        "payment.completed",
        json!({"amount": 500}),
        1000,
    );
    let record_id = record.id;
    storage.enqueue_record(record).await.unwrap();

    // Worker 1 claims batch
    let batch = storage
        .claim_batch("worker-1", 5000, 10, None, 1000)
        .await
        .unwrap();
    assert_eq!(batch.len(), 1);
    let token_1 = batch[0].lease_token.unwrap();

    // Stale/foreign token from worker-2 must be rejected with FencedWorker error
    let bad_token = Uuid::now_v7();
    let fence_err = storage
        .mark_published_fenced(record_id, "worker-1", bad_token, 1100)
        .await
        .expect_err("Mismatched lease token must fail");
    assert!(matches!(fence_err, OutboxStorageError::FencedWorker { .. }));

    // Valid lease token succeeds
    storage
        .mark_published_fenced(record_id, "worker-1", token_1, 1100)
        .await
        .expect("Matching lease token must succeed");

    // Verify record marked published
    let recs = storage.records.lock().unwrap();
    assert_eq!(
        recs.get(&record_id).unwrap().delivery_status,
        DeliveryStatus::Published
    );
}

// Mock EventPublisher
struct MockPublisher {
    fail_with: Mutex<Option<AppError>>,
    fail_kind: Mutex<Option<PublishFailureKind>>,
    publish_count: Arc<AtomicU32>,
}

impl EventPublisher for MockPublisher {
    fn publish(
        &self,
        _event: EventEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let err = self.fail_with.lock().unwrap().clone();
        let count = Arc::clone(&self.publish_count);
        Box::pin(async move {
            count.fetch_add(1, Ordering::SeqCst);
            if let Some(e) = err {
                Err(e)
            } else {
                Ok(())
            }
        })
    }

    fn publish_with_outcome(
        &self,
        event: EventEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), PublishFailure>> + Send>> {
        let kind = (*self.fail_kind.lock().unwrap()).unwrap_or(PublishFailureKind::UnknownOutcome);
        let future = self.publish(event);
        Box::pin(async move { future.await.map_err(|error| PublishFailure { error, kind }) })
    }
}

// Test 3: RelayWorker end-to-end pump with successful publishing
#[tokio::test]
async fn test_relay_worker_successful_pump() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    let pub_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(MockPublisher {
        fail_with: Mutex::new(None),
        fail_kind: Mutex::new(None),
        publish_count: Arc::clone(&pub_count),
    });

    let record = OutboxRecord::new(
        "key-pump-1",
        Some(Uuid::now_v7().to_string()),
        "invoice.generated",
        json!({"inv": 1}),
        1000,
    );
    storage.enqueue_record(record).await.unwrap();

    let worker = RelayWorker::new(WorkerConfig::default(), storage.clone(), publisher);
    let processed = worker.pump_once(1050).await.unwrap();
    assert_eq!(processed, 1);
    assert_eq!(pub_count.load(Ordering::SeqCst), 1);

    // Next pump processes 0 (already published)
    let processed_second = worker.pump_once(1060).await.unwrap();
    assert_eq!(processed_second, 0);
}

// Test 4: Failure classification distinguishes permanent vs retryable errors
#[test]
fn test_failure_classifier_and_retry_decision() {
    let policy = RetryPolicy {
        max_attempts: 3,
        base_delay_ms: 100,
        max_delay_ms: 1000,
        jitter_factor: 0.1,
    };

    // 1. Poison payload -> Permanent -> Do NOT retry
    let permanent_err = "Schema unknown or validation error";
    let kind_perm = FailureClassifier::classify(permanent_err);
    assert_eq!(kind_perm, FailureKind::Permanent);
    assert!(!FailureClassifier::should_retry(&policy, kind_perm, 0));

    // 2. Network timeout -> UnknownOutcome -> MUST NOT be blindly retried
    let timeout_err = "Connection timed out connecting to message broker";
    let kind_retry = FailureClassifier::classify(timeout_err);
    assert_eq!(kind_retry, FailureKind::UnknownOutcome);
    assert!(!FailureClassifier::should_retry(&policy, kind_retry, 0));
    assert!(!FailureClassifier::should_retry(&policy, kind_retry, 2));

    // 3. Rate limited (429) -> RateLimited -> DO retry with exponential backoff
    let rate_err = "HTTP 429 Too Many Requests";
    let kind_rate = FailureClassifier::classify(rate_err);
    assert_eq!(kind_rate, FailureKind::RateLimited);
    let delay_0 = FailureClassifier::calculate_backoff(&policy, 0);
    let delay_2 = FailureClassifier::calculate_backoff(&policy, 2);
    assert!(delay_2 >= delay_0);
}

#[tokio::test]
async fn test_relay_worker_moves_ambiguous_publish_to_indeterminate() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    let pub_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(MockPublisher {
        fail_with: Mutex::new(Some(AppError::persistence(
            "Connection timed out after publish request was sent",
        ))),
        fail_kind: Mutex::new(Some(PublishFailureKind::UnknownOutcome)),
        publish_count: Arc::clone(&pub_count),
    });
    let record = OutboxRecord::new(
        "key-pump-unknown",
        Some(Uuid::now_v7().to_string()),
        "payment.dispatch",
        json!({"payment_id":"p-1"}),
        1000,
    );
    let record_id = record.id;
    storage.enqueue_record(record).await.unwrap();

    let mut config = WorkerConfig::default();
    config.worker_id = "worker-unknown".to_string();
    config.lease_duration_ms = 10_000;
    config.heartbeat_interval_ms = 1_000;
    let worker = RelayWorker::new(config, storage.clone(), publisher);
    assert_eq!(worker.pump_once(1000).await.unwrap(), 1);
    assert_eq!(pub_count.load(Ordering::SeqCst), 1);

    let records = storage.records.lock().unwrap();
    assert_eq!(
        records.get(&record_id).unwrap().delivery_status,
        DeliveryStatus::Indeterminate
    );
}

#[tokio::test]
async fn test_typed_publish_failure_overrides_ambiguous_error_text_when_not_accepted() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    let pub_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(MockPublisher {
        fail_with: Mutex::new(Some(AppError::persistence(
            "request timed out before dispatch",
        ))),
        fail_kind: Mutex::new(Some(PublishFailureKind::RetryableNotAccepted)),
        publish_count: Arc::clone(&pub_count),
    });
    let record = OutboxRecord::new(
        "typed-safe-retry",
        Some(Uuid::now_v7().to_string()),
        "invoice.created",
        json!({}),
        1000,
    );
    let id = record.id;
    storage.enqueue_record(record).await.unwrap();
    let mut config = WorkerConfig::default();
    config.worker_id = "typed-retry-worker".into();
    let worker = RelayWorker::new(config, storage.clone(), publisher);

    assert_eq!(worker.pump_once(1000).await.unwrap(), 1);
    let records = storage.records.lock().unwrap();
    let saved = records.get(&id).unwrap();
    assert_eq!(saved.delivery_status, DeliveryStatus::Retrying);
    assert!(saved.available_at_epoch_ms > 1000);
}

#[tokio::test]
async fn test_typed_publish_unknown_outcome_ignores_permanent_looking_error_text() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    let pub_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(MockPublisher {
        fail_with: Mutex::new(Some(AppError::persistence("permanent validation failure"))),
        fail_kind: Mutex::new(Some(PublishFailureKind::UnknownOutcome)),
        publish_count: Arc::clone(&pub_count),
    });
    let record = OutboxRecord::new(
        "typed-unknown",
        Some(Uuid::now_v7().to_string()),
        "payment.dispatch",
        json!({}),
        1000,
    );
    let id = record.id;
    storage.enqueue_record(record).await.unwrap();
    let mut config = WorkerConfig::default();
    config.worker_id = "typed-unknown-worker".into();
    let worker = RelayWorker::new(config, storage.clone(), publisher);

    assert_eq!(worker.pump_once(1000).await.unwrap(), 1);
    assert_eq!(
        storage
            .records
            .lock()
            .unwrap()
            .get(&id)
            .unwrap()
            .delivery_status,
        DeliveryStatus::Indeterminate
    );
}

#[tokio::test]
async fn test_typed_permanent_not_accepted_deadletters_even_if_error_says_timeout() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    let pub_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(MockPublisher {
        fail_with: Mutex::new(Some(AppError::persistence("timeout"))),
        fail_kind: Mutex::new(Some(PublishFailureKind::PermanentNotAccepted)),
        publish_count: Arc::clone(&pub_count),
    });
    let record = OutboxRecord::new(
        "typed-permanent",
        Some(Uuid::now_v7().to_string()),
        "invoice.created",
        json!({}),
        1000,
    );
    let id = record.id;
    storage.enqueue_record(record).await.unwrap();
    let mut config = WorkerConfig::default();
    config.worker_id = "typed-permanent-worker".into();
    let worker = RelayWorker::new(config, storage.clone(), publisher);

    assert_eq!(worker.pump_once(1000).await.unwrap(), 1);
    assert_eq!(
        storage
            .records
            .lock()
            .unwrap()
            .get(&id)
            .unwrap()
            .delivery_status,
        DeliveryStatus::DeadLetter
    );
}

// `start_paused` freezes `tokio::time::Instant`, so the elapsed time measured
// around the publish is exactly zero and the typed `retry_after_ms` can be
// asserted as an absolute value. Without it the assertion races the scheduler.
#[tokio::test(start_paused = true)]
async fn test_typed_rate_limit_honors_retry_after_without_text_parsing() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    let pub_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(MockPublisher {
        fail_with: Mutex::new(Some(AppError::persistence("provider response"))),
        fail_kind: Mutex::new(Some(PublishFailureKind::RateLimited {
            retry_after_ms: Some(7000),
        })),
        publish_count: Arc::clone(&pub_count),
    });
    let record = OutboxRecord::new(
        "typed-rate-limit",
        Some(Uuid::now_v7().to_string()),
        "invoice.created",
        json!({}),
        1000,
    );
    let id = record.id;
    storage.enqueue_record(record).await.unwrap();
    let mut config = WorkerConfig::default();
    config.worker_id = "typed-rate-limit-worker".into();
    let worker = RelayWorker::new(config, storage.clone(), publisher);

    assert_eq!(worker.pump_once(1000).await.unwrap(), 1);
    let records = storage.records.lock().unwrap();
    let saved = records.get(&id).unwrap();
    assert_eq!(saved.delivery_status, DeliveryStatus::Retrying);
    assert_eq!(saved.available_at_epoch_ms, 8000);
}

struct BoundedSlowPublisher {
    active: Arc<AtomicU32>,
    max_active: Arc<AtomicU32>,
    publish_count: Arc<AtomicU32>,
}

impl EventPublisher for BoundedSlowPublisher {
    fn publish(
        &self,
        _event: EventEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let active = Arc::clone(&self.active);
        let max_active = Arc::clone(&self.max_active);
        let publish_count = Arc::clone(&self.publish_count);
        Box::pin(async move {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            max_active.fetch_max(now, Ordering::SeqCst);
            publish_count.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            active.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

#[tokio::test]
async fn relay_worker_publishes_with_configured_bounded_concurrency() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    for index in 0..4 {
        storage
            .enqueue_record(OutboxRecord::new(
                format!("bounded-concurrency-{index}"),
                Some(Uuid::now_v7().to_string()),
                "test.concurrent",
                json!({"index": index}),
                1000,
            ))
            .await
            .unwrap();
    }
    let active = Arc::new(AtomicU32::new(0));
    let max_active = Arc::new(AtomicU32::new(0));
    let publish_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(BoundedSlowPublisher {
        active,
        max_active: Arc::clone(&max_active),
        publish_count: Arc::clone(&publish_count),
    });
    let mut config = WorkerConfig::default();
    config.batch_size = 4;
    config.max_in_flight = 2;
    config.worker_id = "bounded-concurrency-worker".into();
    let worker = RelayWorker::new(config, storage, publisher);

    assert_eq!(worker.pump_once(1000).await.unwrap(), 2);
    assert_eq!(publish_count.load(Ordering::SeqCst), 2);
    assert_eq!(max_active.load(Ordering::SeqCst), 2);
    assert_eq!(worker.pump_once(1100).await.unwrap(), 2);
    assert_eq!(publish_count.load(Ordering::SeqCst), 4);
}

struct HeartbeatSlowPublisher {
    publish_count: Arc<AtomicU32>,
}

impl EventPublisher for HeartbeatSlowPublisher {
    fn publish(
        &self,
        _event: EventEnvelope,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send>> {
        let count = Arc::clone(&self.publish_count);
        Box::pin(async move {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            Ok(())
        })
    }
}

#[tokio::test]
async fn relay_worker_renews_lease_during_long_running_publish() {
    let storage = Arc::new(InMemoryOutboxStorage::default());
    storage
        .enqueue_record(OutboxRecord::new(
            "heartbeat-renewal",
            Some(Uuid::now_v7().to_string()),
            "test.heartbeat",
            json!({}),
            1000,
        ))
        .await
        .unwrap();
    let publish_count = Arc::new(AtomicU32::new(0));
    let publisher = Arc::new(HeartbeatSlowPublisher {
        publish_count: Arc::clone(&publish_count),
    });
    let mut config = WorkerConfig::default();
    config.lease_duration_ms = 90;
    config.heartbeat_interval_ms = 20;
    config.publisher_timeout_ms = 300;
    config.batch_size = 1;
    config.max_in_flight = 1;
    config.worker_id = "heartbeat-qualification-worker".into();
    let worker = RelayWorker::new(config, Arc::clone(&storage), publisher);

    assert_eq!(worker.pump_once(1000).await.unwrap(), 1);
    assert_eq!(publish_count.load(Ordering::SeqCst), 1);
    assert!(storage.renewal_count.load(Ordering::SeqCst) >= 2);
    assert_eq!(
        storage
            .records
            .lock()
            .unwrap()
            .values()
            .next()
            .unwrap()
            .delivery_status,
        DeliveryStatus::Published
    );
}
