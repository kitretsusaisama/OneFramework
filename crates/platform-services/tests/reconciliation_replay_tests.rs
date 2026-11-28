//! Integration tests for Distributed Reconciliation and Controlled Replay (Gate P14-REC).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use kernel::identity::TenantId;
use platform_services::events::{
    DeliveryStatus, EventEnvelope, InMemoryOutboxStore, OutboxRecord, OutboxStorage,
};
use platform_services::reconciliation::{
    HistoricalReplayEngine, IndeterminateReconciler, ProbeResult, ReplayFilter, ReplayMode,
    SideEffectClassification,
};
use serde_json::json;

#[tokio::test]
async fn test_historical_replay_skips_external_non_idempotent_side_effects() {
    let tenant_id = TenantId::new();

    let events = vec![
        EventEnvelope::new("order.created", tenant_id, json!({ "order_id": "1" })),
        EventEnvelope::new(
            "inventory.adjusted",
            tenant_id,
            json!({ "sku": "A", "qty": -1 }),
        ),
        EventEnvelope::new(
            "payment.executed.charge",
            tenant_id,
            json!({ "amount": 100 }),
        ),
        EventEnvelope::new(
            "notification.sms.dispatched",
            tenant_id,
            json!({ "to": "+1555" }),
        ),
        EventEnvelope::new("order.fulfilled", tenant_id, json!({ "order_id": "1" })),
    ];

    let execution_count = Arc::new(AtomicU32::new(0));
    let charged_count = Arc::new(AtomicU32::new(0));

    let c1 = Arc::clone(&execution_count);
    let c2 = Arc::clone(&charged_count);

    let report = HistoricalReplayEngine::replay_events(
        &events,
        &ReplayFilter::default(),
        ReplayMode::ProjectionRebuild,
        move |_envelope, classification| {
            let c1 = Arc::clone(&c1);
            let c2 = Arc::clone(&c2);
            async move {
                c1.fetch_add(1, Ordering::SeqCst);
                if classification == SideEffectClassification::ExternalNonIdempotentSideEffect {
                    c2.fetch_add(1, Ordering::SeqCst);
                }
            }
        },
    )
    .await;

    assert_eq!(report.events_scanned, 5);
    // 3 internal events replayed: order.created, inventory.adjusted, order.fulfilled
    assert_eq!(report.events_replayed, 3);
    // 2 external side effects skipped: payment.executed.charge, notification.sms.dispatched
    assert_eq!(report.side_effects_skipped, 2);

    assert_eq!(execution_count.load(Ordering::SeqCst), 3);
    // CRITICAL INVARIANT: External charges must NEVER execute during projection rebuild!
    assert_eq!(charged_count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn test_indeterminate_reconciliation_resolves_to_published() {
    let outbox = Arc::new(InMemoryOutboxStore::new());
    let record = OutboxRecord::new(
        "evt-rec-1",
        Some("tenant-1".to_string()),
        "payment.charge",
        json!({}),
        1000,
    );
    outbox.enqueue_record(record.clone()).await.unwrap();

    let batch = outbox.claim_batch("w1", 5000, 1, None, 1000).await.unwrap();
    let record_id = batch[0].id;
    let lease_token = batch[0].lease_token.unwrap();

    // Mark indeterminate
    outbox
        .mark_indeterminate_fenced(record_id, "w1", lease_token, "upstream socket closed", 1000)
        .await
        .unwrap();

    let reconciler = IndeterminateReconciler::new(Arc::clone(&outbox));

    // Probe confirms payment gateway actually processed the transaction
    let status = reconciler
        .reconcile_record(record_id, "w1", lease_token, 2000, |_id| async {
            ProbeResult::ConfirmedSuccess
        })
        .await
        .unwrap();

    assert_eq!(status, DeliveryStatus::Published);
    let updated = outbox.get_record(record_id).unwrap();
    assert_eq!(updated.delivery_status, DeliveryStatus::Published);
}

#[tokio::test]
async fn test_indeterminate_reconciliation_resolves_to_retrying() {
    let outbox = Arc::new(InMemoryOutboxStore::new());
    let record = OutboxRecord::new(
        "evt-rec-2",
        Some("tenant-1".to_string()),
        "payment.charge",
        json!({}),
        1000,
    );
    outbox.enqueue_record(record.clone()).await.unwrap();

    let batch = outbox.claim_batch("w1", 5000, 1, None, 1000).await.unwrap();
    let record_id = batch[0].id;
    let lease_token = batch[0].lease_token.unwrap();

    outbox
        .mark_indeterminate_fenced(record_id, "w1", lease_token, "upstream timeout", 1000)
        .await
        .unwrap();

    let reconciler = IndeterminateReconciler::new(Arc::clone(&outbox));

    // Probe confirms transaction never reached the bank
    let status = reconciler
        .reconcile_record(record_id, "w1", lease_token, 2000, |_id| async {
            ProbeResult::ConfirmedFailure
        })
        .await
        .unwrap();

    assert_eq!(status, DeliveryStatus::Retrying);
    let updated = outbox.get_record(record_id).unwrap();
    assert_eq!(updated.delivery_status, DeliveryStatus::Retrying);
}
