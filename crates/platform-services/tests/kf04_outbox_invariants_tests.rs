use std::sync::Arc;

use platform_services::events::{
    AtomicDomainContext, DeliveryStatus, InMemoryOutboxStore, OutboxRecord, OutboxStorage,
    OutboxStorageError,
};
use platform_services::reconciliation::{IndeterminateReconciler, ProbeResult};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn expired_lease_cannot_finalize_before_another_worker_reclaims_it() {
    let store = InMemoryOutboxStore::new();
    let record = OutboxRecord::new(
        "kf04-expiry",
        Some("t1".into()),
        "test.event",
        json!({}),
        1000,
    );
    let id = record.id;
    store.enqueue_record(record).await.unwrap();

    let claimed = store
        .claim_batch("worker-a", 1000, 1, None, 1000)
        .await
        .unwrap();
    let token = claimed[0].lease_token.unwrap();
    assert_eq!(claimed[0].lease_expires_at_epoch_ms, Some(2000));

    // Expiry is exclusive: a worker cannot finalize at exactly t=2000 even when
    // the recovery sweep has not run and no new worker has claimed the row.
    let result = store
        .mark_published_fenced(id, "worker-a", token, 2000)
        .await;
    assert!(matches!(
        result,
        Err(OutboxStorageError::FencedWorker { .. })
    ));

    let state = store.get_record(id).unwrap();
    assert_eq!(state.delivery_status, DeliveryStatus::Leased);
}

#[tokio::test]
async fn atomic_domain_batch_does_not_leak_prefix_when_later_record_conflicts() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct State {
        balance: i64,
    }

    let store = Arc::new(InMemoryOutboxStore::new());
    store
        .enqueue_record(OutboxRecord::new(
            "already-exists",
            Some("t1".into()),
            "existing",
            json!({}),
            1,
        ))
        .await
        .unwrap();

    let context = AtomicDomainContext::new(State { balance: 100 }, Arc::clone(&store));
    let first = OutboxRecord::new("new-prefix", Some("t1".into()), "first", json!({}), 2);
    let first_id = first.id;
    let duplicate = OutboxRecord::new(
        "already-exists",
        Some("t1".into()),
        "duplicate",
        json!({}),
        2,
    );

    let result: Result<(), OutboxStorageError> = context
        .mutate_and_enqueue(|state| {
            state.balance -= 10;
            Ok(((), vec![first, duplicate]))
        })
        .await;

    assert!(matches!(result, Err(OutboxStorageError::DuplicateEvent(_))));
    assert_eq!(context.get_state().balance, 100);
    assert!(
        store.get_record(first_id).is_none(),
        "the valid prefix must not leak into the outbox"
    );
}

#[tokio::test]
async fn aggregate_stream_claims_only_the_oldest_unpublished_sequence() {
    let store = InMemoryOutboxStore::new();
    let newer = OutboxRecord::new(
        "stream-2",
        Some("t1".into()),
        "changed",
        json!({"n":2}),
        1000,
    )
    .with_aggregate("Order", "42", 2, 2);
    let newer_id = newer.id;
    let older = OutboxRecord::new(
        "stream-1",
        Some("t1".into()),
        "created",
        json!({"n":1}),
        900,
    )
    .with_aggregate("Order", "42", 1, 1);
    store.enqueue_record(newer).await.unwrap();
    store.enqueue_record(older).await.unwrap();

    let first = store
        .claim_batch("worker", 5000, 10, None, 1000)
        .await
        .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].event_sequence, Some(1));
    let first_token = first[0].lease_token.unwrap();
    store
        .mark_published_fenced(first[0].id, "worker", first_token, 1100)
        .await
        .unwrap();

    let second = store
        .claim_batch("worker", 5000, 10, None, 1200)
        .await
        .unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].id, newer_id);
    assert_eq!(second[0].event_sequence, Some(2));
}

#[tokio::test]
async fn expired_indeterminate_record_can_be_reclaimed_for_reconciliation_only() {
    let store = Arc::new(InMemoryOutboxStore::new());
    let record = OutboxRecord::new(
        "kf04-indeterminate",
        Some("t1".into()),
        "payment",
        json!({}),
        1000,
    );
    let id = record.id;
    store.enqueue_record(record).await.unwrap();
    let original = store
        .claim_batch("relay", 1000, 1, None, 1000)
        .await
        .unwrap();
    let original_token = original[0].lease_token.unwrap();
    store
        .mark_indeterminate_fenced(id, "relay", original_token, "timeout", 1100)
        .await
        .unwrap();

    // It stays excluded from delivery claims after expiry.
    assert!(store
        .claim_batch("relay-2", 1000, 1, None, 2000)
        .await
        .unwrap()
        .is_empty());

    let reconciler = IndeterminateReconciler::new(Arc::clone(&store));
    let reconciliation_claims = reconciler
        .claim_indeterminate_batch("reconciler", 1000, 10, Some("t1"), 2000)
        .await
        .unwrap();
    assert_eq!(reconciliation_claims.len(), 1);
    let new_token = reconciliation_claims[0].lease_token.unwrap();
    assert_ne!(new_token, original_token);

    // Original relay owner cannot finalize with stale token after reconciliation takeover.
    let stale = store
        .reconcile_indeterminate_fenced(
            id,
            "relay",
            original_token,
            DeliveryStatus::Published,
            2100,
        )
        .await;
    assert!(matches!(
        stale,
        Err(OutboxStorageError::FencedWorker { .. })
    ));

    let status = reconciler
        .reconcile_record(id, "reconciler", new_token, 2100, |_| async {
            ProbeResult::ConfirmedSuccess
        })
        .await
        .unwrap();
    assert_eq!(status, DeliveryStatus::Published);
    assert_eq!(
        store.get_record(id).unwrap().delivery_status,
        DeliveryStatus::Published
    );
}

#[tokio::test]
async fn atomic_batch_rejects_duplicate_record_ids_without_partial_write() {
    let store = InMemoryOutboxStore::new();
    let shared_id = Uuid::now_v7();
    let mut first = OutboxRecord::new("id-a", Some("t1".into()), "a", json!({}), 1);
    first.id = shared_id;
    let mut second = OutboxRecord::new("id-b", Some("t1".into()), "b", json!({}), 1);
    second.id = shared_id;

    let result = store.enqueue_batch_atomic(vec![first, second]).await;
    assert!(matches!(result, Err(OutboxStorageError::Conflict(_))));
    assert!(store.get_record(shared_id).is_none());
}

#[tokio::test]
async fn enqueue_rejects_caller_preseeded_lease_state() {
    let store = InMemoryOutboxStore::new();
    let mut forged = OutboxRecord::new(
        "forged-state",
        Some("t1".into()),
        "test.event",
        json!({}),
        1,
    );
    forged.delivery_status = DeliveryStatus::Leased;
    forged.lease_owner = Some("attacker".into());
    forged.lease_token = Some(Uuid::now_v7());
    forged.lease_expires_at_epoch_ms = Some(10_000);

    let result = store.enqueue_record(forged.clone()).await;
    assert!(matches!(result, Err(OutboxStorageError::Conflict(_))));
    assert!(store.get_record(forged.id).is_none());
}

#[tokio::test]
async fn enqueue_rejects_partial_aggregate_identity() {
    let store = InMemoryOutboxStore::new();
    let mut malformed = OutboxRecord::new(
        "partial-aggregate",
        Some("t1".into()),
        "test.event",
        json!({}),
        1,
    );
    malformed.aggregate_type = Some("Order".into());
    malformed.aggregate_id = Some("42".into());
    malformed.event_sequence = Some(1);
    // aggregate_version deliberately missing

    let result = store.enqueue_record(malformed.clone()).await;
    assert!(matches!(result, Err(OutboxStorageError::Conflict(_))));
    assert!(store.get_record(malformed.id).is_none());
}

#[tokio::test]
async fn enqueue_batch_rejects_duplicate_aggregate_sequence_atomically() {
    let store = InMemoryOutboxStore::new();
    let first = OutboxRecord::new("same-stream-a", Some("t1".into()), "one", json!({}), 1)
        .with_aggregate("Order", "42", 1, 7);
    let leaked_id = first.id;
    let second = OutboxRecord::new("same-stream-b", Some("t1".into()), "two", json!({}), 1)
        .with_aggregate("Order", "42", 2, 7);

    let result = store.enqueue_batch_atomic(vec![first, second]).await;
    assert!(matches!(result, Err(OutboxStorageError::Conflict(_))));
    assert!(store.get_record(leaked_id).is_none());
}

#[tokio::test]
async fn lease_renewal_extends_fenced_owner_and_preserves_token() {
    let store = InMemoryOutboxStore::new();
    let record = OutboxRecord::new(
        "kf04-renew",
        Some("t1".into()),
        "test.event",
        json!({}),
        1000,
    );
    let id = record.id;
    store.enqueue_record(record).await.unwrap();
    let claimed = store
        .claim_batch("worker-renew", 1000, 1, None, 1000)
        .await
        .unwrap();
    let token = claimed[0].lease_token.unwrap();
    assert_eq!(claimed[0].lease_expires_at_epoch_ms, Some(2000));

    let expiry = store
        .renew_lease_fenced(id, "worker-renew", token, 1500, 1500)
        .await
        .unwrap();
    assert_eq!(expiry, 3000);
    let renewed = store.get_record(id).unwrap();
    assert_eq!(renewed.lease_token, Some(token));
    assert_eq!(renewed.lease_expires_at_epoch_ms, Some(3000));

    store
        .mark_published_fenced(id, "worker-renew", token, 2999)
        .await
        .unwrap();
    assert_eq!(
        store.get_record(id).unwrap().delivery_status,
        DeliveryStatus::Published
    );
}

#[tokio::test]
async fn expired_delivery_lease_is_indeterminate_not_automatically_retried() {
    let store = InMemoryOutboxStore::new();
    let record = OutboxRecord::new(
        "kf04-recover-uncertain",
        Some("t1".into()),
        "test.event",
        json!({}),
        1000,
    );
    let id = record.id;
    store.enqueue_record(record).await.unwrap();
    let first = store
        .claim_batch("relay-a", 1000, 1, None, 1000)
        .await
        .unwrap();
    let first_token = first[0].lease_token.unwrap();

    assert_eq!(store.recover_expired_leases(2000).await.unwrap(), 1);
    let recovered = store.get_record(id).unwrap();
    assert_eq!(recovered.delivery_status, DeliveryStatus::Indeterminate);
    assert_eq!(
        recovered.lease_token,
        Some(first_token),
        "retain old lease evidence until reconciliation takes over"
    );
    assert!(store
        .claim_batch("relay-b", 1000, 1, None, 2000)
        .await
        .unwrap()
        .is_empty());

    let reconciliation = store
        .claim_indeterminate_batch("reconcile", 1000, 1, None, 2000)
        .await
        .unwrap();
    assert_eq!(reconciliation.len(), 1);
    assert_eq!(reconciliation[0].id, id);
    assert_ne!(reconciliation[0].lease_token, Some(first_token));
}
