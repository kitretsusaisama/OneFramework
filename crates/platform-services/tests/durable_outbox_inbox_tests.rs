//! Integration tests for Transactional Outbox, Inbox, and Atomic Domain Integration (Gate P14-OUTBOX).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use platform_services::events::{
    AtomicDomainContext, ConsumerOutcome, DeliveryStatus, DurableConsumerInbox,
    InMemoryOutboxStore, InboxError, OutboxRecord, OutboxStorage, OutboxStorageError,
};
use serde_json::json;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
struct OrderDomainState {
    pub order_id: String,
    pub status: String,
    pub total_cents: u64,
}

#[tokio::test]
async fn test_atomic_domain_mutation_and_outbox_commit() {
    let outbox = Arc::new(InMemoryOutboxStore::new());
    let initial_state = OrderDomainState {
        order_id: "ord-100".to_string(),
        status: "Draft".to_string(),
        total_cents: 5000,
    };
    let context = AtomicDomainContext::new(initial_state, Arc::clone(&outbox));

    // Successful domain mutation + outbox event
    let res: Result<String, OutboxStorageError> = context
        .mutate_and_enqueue(|order| {
            order.status = "Paid".to_string();
            let event = OutboxRecord::new(
                "evt-paid-100",
                Some("tenant-1".to_string()),
                "order.paid",
                json!({ "order_id": order.order_id, "amount": order.total_cents }),
                1000,
            );
            Ok(("payment_processed".to_string(), vec![event]))
        })
        .await;

    assert_eq!(res.unwrap(), "payment_processed");
    let state = context.get_state();
    assert_eq!(state.status, "Paid");

    // Verify record exists in outbox
    let batch = outbox
        .claim_batch("w1", 10_000, 10, Some("tenant-1"), 1000)
        .await
        .unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].event_type, "order.paid");
}

#[tokio::test]
async fn test_atomic_domain_rollback_on_outbox_failure() {
    let outbox = Arc::new(InMemoryOutboxStore::new());
    // Pre-insert an event with idempotency key "evt-duplicate-key"
    let pre_existing = OutboxRecord::new(
        "evt-duplicate-key",
        Some("tenant-1".to_string()),
        "existing.event",
        json!({}),
        500,
    );
    outbox.enqueue_record(pre_existing).await.unwrap();

    let initial_state = OrderDomainState {
        order_id: "ord-200".to_string(),
        status: "Draft".to_string(),
        total_cents: 9900,
    };
    let context = AtomicDomainContext::new(initial_state, Arc::clone(&outbox));

    // Attempt mutation with a duplicate idempotency key
    let res: Result<(), OutboxStorageError> = context
        .mutate_and_enqueue(|order| {
            order.status = "Cancelled".to_string(); // Staged mutation
            let event = OutboxRecord::new(
                "evt-duplicate-key", // duplicate!
                Some("tenant-1".to_string()),
                "order.cancelled",
                json!({}),
                1000,
            );
            Ok(((), vec![event]))
        })
        .await;

    // Must return DuplicateEvent error
    assert!(matches!(
        res.unwrap_err(),
        OutboxStorageError::DuplicateEvent(_)
    ));

    // Domain state must be completely unchanged (Rollback guaranteed!)
    let state = context.get_state();
    assert_eq!(state.status, "Draft");
}

#[tokio::test]
async fn test_outbox_indeterminate_marking_and_reconciliation() {
    let outbox = InMemoryOutboxStore::new();
    let record = OutboxRecord::new(
        "evt-indet-1",
        Some("tenant-a".to_string()),
        "transfer.initiated",
        json!({ "amount": 1000 }),
        1000,
    );
    outbox.enqueue_record(record.clone()).await.unwrap();

    let batch = outbox
        .claim_batch("worker-1", 5000, 1, None, 1000)
        .await
        .unwrap();
    assert_eq!(batch.len(), 1);
    let record_id = batch[0].id;
    let lease_token = batch[0].lease_token.unwrap();

    // Mark indeterminate when external payment gateway times out
    outbox
        .mark_indeterminate_fenced(record_id, "worker-1", lease_token, "gateway timeout", 1000)
        .await
        .unwrap();

    let rec = outbox.get_record(record_id).unwrap();
    assert_eq!(rec.delivery_status, DeliveryStatus::Indeterminate);

    // Cannot be claimed by regular batch while Indeterminate
    let empty_batch = outbox
        .claim_batch("worker-2", 5000, 10, None, 2000)
        .await
        .unwrap();
    assert_eq!(empty_batch.len(), 0);

    // Reconcile indeterminate record back to Published
    outbox
        .reconcile_indeterminate_fenced(
            record_id,
            "worker-1",
            lease_token,
            DeliveryStatus::Published,
            2000,
        )
        .await
        .unwrap();

    let reconciled = outbox.get_record(record_id).unwrap();
    assert_eq!(reconciled.delivery_status, DeliveryStatus::Published);
}

#[tokio::test]
async fn test_durable_inbox_deduplication_and_conflict_rejection() {
    let inbox = DurableConsumerInbox::new();
    let event_id = Uuid::now_v7();
    let original_payload = b"{\"user_id\":\"u123\",\"action\":\"promote\"}";
    let counter = Arc::new(AtomicU32::new(0));

    // First delivery -> Processed
    let c = Arc::clone(&counter);
    let (outcome1, res1) = inbox
        .execute_verified("indexer-worker", event_id, original_payload, 1000, || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(Some(json!({ "indexed": true })))
            }
        })
        .await
        .unwrap();

    assert_eq!(outcome1, ConsumerOutcome::Processed);
    assert_eq!(counter.load(Ordering::SeqCst), 1);
    assert_eq!(res1, Some(json!({ "indexed": true })));

    // Second delivery with IDENTICAL payload -> SkippedDuplicate without executing handler again
    let c = Arc::clone(&counter);
    let (outcome2, res2) = inbox
        .execute_verified("indexer-worker", event_id, original_payload, 1100, || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst); // Must not execute!
                Ok(Some(json!({ "indexed": true })))
            }
        })
        .await
        .unwrap();

    assert_eq!(outcome2, ConsumerOutcome::SkippedDuplicate);
    assert_eq!(counter.load(Ordering::SeqCst), 1); // Handler was NOT run
    assert_eq!(res2, Some(json!({ "indexed": true }))); // Cached response returned!

    // Third delivery with ALTERED payload for same event_id -> ConflictingDuplicate rejected!
    let altered_payload = b"{\"user_id\":\"u123\",\"action\":\"demote\"}";
    let err = inbox
        .execute_verified(
            "indexer-worker",
            event_id,
            altered_payload,
            1200,
            || async { Ok(None) },
        )
        .await
        .expect_err("altered payload duplicate must fail");

    assert!(matches!(err, InboxError::ConflictingDuplicate { .. }));
}
