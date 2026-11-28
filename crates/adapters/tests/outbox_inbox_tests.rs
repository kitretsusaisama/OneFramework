use adapters::messaging::{InMemoryOutboxStore, OutboxError, OutboxEvent};
use serde_json::json;

#[test]
fn test_transactional_outbox_enqueue_and_idempotency() {
    let store = InMemoryOutboxStore::new();

    let event1 = OutboxEvent::new(
        "idemp-evt-001",
        "tenant-finance-1",
        "invoice.created",
        json!({"invoice_id": "inv_12345", "amount": 9999}),
    );
    let event1_id = event1.id;

    assert!(store.enqueue(event1).is_ok());

    // Duplicate idempotency key must be rejected
    let duplicate_event = OutboxEvent::new(
        "idemp-evt-001",
        "tenant-finance-1",
        "invoice.created",
        json!({"invoice_id": "inv_12345", "amount": 9999}),
    );
    let err = store
        .enqueue(duplicate_event)
        .expect_err("must reject duplicate idempotency key");
    assert_eq!(err, OutboxError::DuplicateEvent("idemp-evt-001".into()));

    // Fetch pending
    let pending = store.fetch_pending(10);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, event1_id);
    assert!(!pending[0].published);

    // Mark published
    assert!(store.mark_published(event1_id).is_ok());

    // After publishing, pending list is empty
    let pending_after = store.fetch_pending(10);
    assert!(pending_after.is_empty());
}

#[test]
fn test_idempotency_keys_are_tenant_scoped() {
    let store = InMemoryOutboxStore::new();
    assert!(store
        .enqueue(OutboxEvent::new(
            "same-opaque-key",
            "tenant-a",
            "invoice.created",
            json!({"tenant": "a"}),
        ))
        .is_ok());
    assert!(store
        .enqueue(OutboxEvent::new(
            "same-opaque-key",
            "tenant-b",
            "invoice.created",
            json!({"tenant": "b"}),
        ))
        .is_ok());
    assert!(matches!(
        store.enqueue(OutboxEvent::new(
            "same-opaque-key",
            "tenant-a",
            "invoice.created",
            json!({"tenant": "a"}),
        )),
        Err(OutboxError::DuplicateEvent(_))
    ));
}

#[test]
fn test_consumer_inbox_deduplication() {
    let store = InMemoryOutboxStore::new();
    let msg_id = "msg_kafka_partition_0_offset_42";

    // First arrival: successfully processed
    assert!(store.process_inbox_message(msg_id));

    // Duplicate delivery replay: rejected / skipped by consumer deduplication
    assert!(!store.process_inbox_message(msg_id));
}

#[test]
fn test_outbox_lease_fencing_cas() {
    use adapters::messaging::{DeliveryStatus, OutboxRecord};
    let store = InMemoryOutboxStore::new();

    let record = OutboxRecord::new(
        "idemp-fence-001",
        Some("tenant-finance-1".into()),
        "payment.authorized",
        json!({"payment_id": "pay_987", "amount": 5000}),
        1000,
    )
    .with_aggregate("Payment", "pay_987", 1, 1);
    let record_id = record.id;

    store.enqueue_record(record).expect("Enqueue must succeed");

    // 1. Worker 1 claims record at t = 1000 with a 1000ms lease (expires at t = 2000)
    let batch_w1 = store
        .claim_batch("worker-1", 1000, 10, None, 1000)
        .expect("Claim must succeed");
    assert_eq!(batch_w1.len(), 1);
    let token_w1 = batch_w1[0].lease_token.expect("Must have lease token");
    assert_eq!(batch_w1[0].delivery_status, DeliveryStatus::Leased);
    assert_eq!(batch_w1[0].attempt_count, 1);

    // 2. Worker 1 experiences a long pause / GC stall until t = 2500 (lease expired at 2000!)
    // Worker 2 claims the expired lease at t = 2500 with a fresh 1000ms lease
    let batch_w2 = store
        .claim_batch("worker-2", 1000, 10, None, 2500)
        .expect("Worker 2 claim must succeed");
    assert_eq!(batch_w2.len(), 1);
    let token_w2 = batch_w2[0].lease_token.expect("Worker 2 lease token");
    assert_ne!(
        token_w1, token_w2,
        "Lease tokens must be unique per assignment"
    );
    assert_eq!(batch_w2[0].attempt_count, 2);

    // 3. Worker 1 wakes up late at t = 2600 and tries to complete publishing using token_w1
    // MUST BE FENCED and rejected with FencedWorker error!
    let fence_err = store.mark_published_fenced(record_id, "worker-1", token_w1, 2600);
    assert!(
        fence_err.is_err(),
        "Worker 1 with stale/expired lease token must be fenced!"
    );
    match fence_err.unwrap_err() {
        OutboxError::FencedWorker {
            worker_id,
            expected_token,
            actual_token,
        } => {
            assert_eq!(worker_id, "worker-1");
            assert_eq!(expected_token, Some(token_w1));
            assert_eq!(actual_token, Some(token_w2));
        }
        other => panic!("Expected FencedWorker error, got: {other:?}"),
    }

    // 4. Worker 2 completes publishing within valid lease at t = 2700 using token_w2
    // MUST SUCCEED
    store
        .mark_published_fenced(record_id, "worker-2", token_w2, 2700)
        .expect("Worker 2 with valid lease token must succeed");
}

#[test]
fn test_outbox_lease_recovery_and_retry() {
    use adapters::messaging::{DeliveryStatus, OutboxRecord};
    let store = InMemoryOutboxStore::new();

    let record = OutboxRecord::new(
        "idemp-retry-001",
        Some("tenant-ops-1".into()),
        "shipment.dispatched",
        json!({"tracking": "TRK-001"}),
        1000,
    );
    let record_id = record.id;
    store.enqueue_record(record).unwrap();

    // Worker 1 claims at t = 1000 for 500ms (expires at 1500)
    let batch = store.claim_batch("worker-1", 500, 10, None, 1000).unwrap();
    assert_eq!(batch.len(), 1);
    let token = batch[0].lease_token.unwrap();

    // Worker 1 fails temporarily and schedules retry with 1000ms delay at t = 1200
    store
        .schedule_retry_fenced(record_id, "worker-1", token, 1000, 1200)
        .expect("Schedule retry must succeed");

    // At t = 1500, record is not yet available (available_at = 2200)
    let empty_claim = store.claim_batch("worker-2", 500, 10, None, 1500).unwrap();
    assert!(
        empty_claim.is_empty(),
        "Retrying record must not be claimable before delay"
    );

    // At t = 2300, record is now available for retry!
    let retried_batch = store.claim_batch("worker-2", 500, 10, None, 2300).unwrap();
    assert_eq!(retried_batch.len(), 1);
    assert_eq!(retried_batch[0].delivery_status, DeliveryStatus::Leased);
    assert_eq!(retried_batch[0].attempt_count, 2);
}

#[test]
fn test_adapter_fences_retry_and_deadletter_at_exact_lease_expiry() {
    use adapters::messaging::{DeliveryStatus, OutboxRecord};

    let store = InMemoryOutboxStore::new();
    let retry_record =
        OutboxRecord::new("exp-retry", Some("tenant".into()), "retry", json!({}), 1000);
    let retry_id = retry_record.id;
    store.enqueue_record(retry_record).unwrap();
    let retry_claim = store.claim_batch("w1", 1000, 1, None, 1000).unwrap();
    let retry_token = retry_claim[0].lease_token.unwrap();
    let retry_result = store.schedule_retry_fenced(retry_id, "w1", retry_token, 0, 2000);
    assert!(matches!(
        retry_result,
        Err(OutboxError::FencedWorker { .. })
    ));
    assert_eq!(
        store.get_record(retry_id).unwrap().delivery_status,
        DeliveryStatus::Leased
    );

    let dead_record = OutboxRecord::new("exp-dead", Some("tenant".into()), "dead", json!({}), 1000);
    let dead_id = dead_record.id;
    store.enqueue_record(dead_record).unwrap();
    let dead_claim = store.claim_batch("w2", 1000, 1, None, 1000).unwrap();
    let dead_token = dead_claim
        .iter()
        .find(|item| item.id == dead_id)
        .unwrap()
        .lease_token
        .unwrap();
    let dead_result = store.mark_dead_letter_fenced(dead_id, "w2", dead_token, 2000);
    assert!(matches!(dead_result, Err(OutboxError::FencedWorker { .. })));
}

#[test]
fn test_duplicate_record_id_does_not_overwrite_existing_outbox_record() {
    use adapters::messaging::OutboxRecord;
    use uuid::Uuid;

    let store = InMemoryOutboxStore::new();
    let shared_id = Uuid::now_v7();
    let mut first = OutboxRecord::new("same-id-1", Some("t".into()), "first", json!({}), 1);
    first.id = shared_id;
    let mut second = OutboxRecord::new("same-id-2", Some("t".into()), "second", json!({}), 1);
    second.id = shared_id;
    store.enqueue_record(first).unwrap();
    let result = store.enqueue_record(second);
    assert!(matches!(result, Err(OutboxError::Conflict(_))));
    assert_eq!(store.get_record(shared_id).unwrap().event_type, "first");
}

#[tokio::test]
async fn test_adapter_reclaims_expired_indeterminate_with_reconciliation_fence() {
    use adapters::messaging::{DeliveryStatus, OutboxRecord};
    use platform_services::events::OutboxStorage;

    let store = InMemoryOutboxStore::new();
    let record = OutboxRecord::new(
        "adapter-indet",
        Some("tenant".into()),
        "payment",
        json!({}),
        1000,
    );
    let id = record.id;
    store.enqueue_record(record).unwrap();
    let original = OutboxStorage::claim_batch(&store, "relay", 1000, 1, None, 1000)
        .await
        .unwrap();
    let original_token = original[0].lease_token.unwrap();
    OutboxStorage::mark_indeterminate_fenced(&store, id, "relay", original_token, "lost ack", 1100)
        .await
        .unwrap();

    let delivery = OutboxStorage::claim_batch(&store, "delivery-2", 1000, 1, None, 2000)
        .await
        .unwrap();
    assert!(
        delivery.is_empty(),
        "indeterminate delivery must not be blindly redelivered"
    );

    let reconciliation = OutboxStorage::claim_indeterminate_batch(
        &store,
        "reconciler",
        1000,
        1,
        Some("tenant"),
        2000,
    )
    .await
    .unwrap();
    assert_eq!(reconciliation.len(), 1);
    let new_token = reconciliation[0].lease_token.unwrap();
    assert_ne!(new_token, original_token);

    OutboxStorage::reconcile_indeterminate_fenced(
        &store,
        id,
        "reconciler",
        new_token,
        DeliveryStatus::Published,
        2100,
    )
    .await
    .unwrap();
    assert_eq!(
        store.get_record(id).unwrap().delivery_status,
        DeliveryStatus::Published
    );
}

#[test]
fn test_adapter_rejects_preseeded_lease_state_and_duplicate_aggregate_sequence() {
    use adapters::messaging::{DeliveryStatus, OutboxRecord};
    use uuid::Uuid;

    let store = InMemoryOutboxStore::new();
    let mut forged = OutboxRecord::new("adapter-forged", Some("t".into()), "payment", json!({}), 1);
    let forged_id = forged.id;
    forged.delivery_status = DeliveryStatus::Leased;
    forged.lease_owner = Some("attacker".into());
    forged.lease_token = Some(Uuid::now_v7());
    forged.lease_expires_at_epoch_ms = Some(9999);
    assert!(matches!(
        store.enqueue_record(forged),
        Err(OutboxError::Conflict(_))
    ));
    assert!(store.get_record(forged_id).is_none());

    let first = OutboxRecord::new("adapter-seq-1", Some("t".into()), "one", json!({}), 1)
        .with_aggregate("Order", "42", 1, 1);
    store.enqueue_record(first).unwrap();
    let second = OutboxRecord::new("adapter-seq-2", Some("t".into()), "two", json!({}), 1)
        .with_aggregate("Order", "42", 2, 1);
    assert!(matches!(
        store.enqueue_record(second),
        Err(OutboxError::Conflict(_))
    ));
}
