//! Conformance tests for Unified Event Architecture and Consumer Inbox Deduplication (EVT-002).

use kernel::identity::TenantId;
use platform_services::events::{EventBus, EventEnvelope, EventPublisher};
use serde_json::json;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn test_event_bus_subscription_and_dispatch() {
    let bus = EventBus::new();
    let call_count = Arc::new(AtomicU32::new(0));
    let count_clone = Arc::clone(&call_count);

    bus.subscribe("order.created", move |_env| {
        let count = Arc::clone(&count_clone);
        Box::pin(async move {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    });

    let tenant = TenantId::new();
    let event = EventEnvelope::new("order.created", tenant, json!({"order_id": "ord-123"}));

    bus.publish(event).await.expect("Publish should succeed");
    assert_eq!(call_count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_consumer_inbox_deduplication() {
    let bus = EventBus::new();
    let call_count = Arc::new(AtomicU32::new(0));
    let count_clone = Arc::clone(&call_count);

    bus.subscribe("invoice.paid", move |_env| {
        let count = Arc::clone(&count_clone);
        Box::pin(async move {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    });

    let tenant = TenantId::new();
    let event = EventEnvelope::new("invoice.paid", tenant, json!({"invoice_id": "inv-999"}));

    // First delivery: executed
    let first_res = bus.publish_deduplicated(event.clone()).await.unwrap();
    assert!(first_res, "First delivery must be processed");
    assert_eq!(call_count.load(Ordering::SeqCst), 1);

    // Second delivery (duplicate): suppressed (EVT-002)
    let second_res = bus.publish_deduplicated(event).await.unwrap();
    assert!(!second_res, "Duplicate delivery must be suppressed");
    assert_eq!(
        call_count.load(Ordering::SeqCst),
        1,
        "Handler must not run twice"
    );
}

#[tokio::test]
async fn test_multi_tenant_event_differentiation() {
    let bus = EventBus::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let event_a = EventEnvelope::new("customer.updated", tenant_a, json!({"name": "Alice"}));
    let event_b = EventEnvelope::new("customer.updated", tenant_b, json!({"name": "Alice"}));

    // Different tenants produce different idempotency keys
    assert_ne!(event_a.idempotency_key(), event_b.idempotency_key());

    let res_a = bus.publish_deduplicated(event_a).await.unwrap();
    let res_b = bus.publish_deduplicated(event_b).await.unwrap();

    assert!(res_a, "Event for tenant A must process");
    assert!(
        res_b,
        "Event for tenant B must process even with identical payload"
    );
}

#[tokio::test]
async fn test_consumer_inbox_side_effect_idempotency_and_external_token() {
    use platform_services::events::{ConsumerInbox, ConsumerOutcome};
    let inbox = ConsumerInbox::new();
    let event_id = uuid::Uuid::now_v7();
    let counter = Arc::new(AtomicU32::new(0));

    // First delivery: executes side effect (e.g. charging credit card)
    let c = Arc::clone(&counter);
    let token = ConsumerInbox::external_idempotency_token("BillingConsumer", event_id);
    assert_eq!(token, format!("ext:BillingConsumer:{}", event_id));

    let outcome_1 = inbox
        .execute_idempotent("BillingConsumer", event_id, || {
            let cnt = Arc::clone(&c);
            async move {
                cnt.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        })
        .await
        .expect("First execution must succeed");

    assert_eq!(outcome_1, ConsumerOutcome::Processed);
    assert_eq!(counter.load(Ordering::SeqCst), 1);

    // Duplicate delivery: side effect MUST BE SKIPPED
    let c2 = Arc::clone(&counter);
    let outcome_2 = inbox
        .execute_idempotent("BillingConsumer", event_id, || {
            let cnt = Arc::clone(&c2);
            async move {
                cnt.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        })
        .await
        .expect("Duplicate delivery check must succeed");

    assert_eq!(outcome_2, ConsumerOutcome::SkippedDuplicate);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        1,
        "Side effect must not execute twice"
    );
}

#[test]
fn test_failure_classifier_and_retry_backoff() {
    use platform_services::events::{FailureClassifier, FailureKind, RetryPolicy};

    // 1. Rate limiting detection
    let k1 = FailureClassifier::classify("HTTP 429 Too Many Requests");
    assert_eq!(k1, FailureKind::RateLimited);

    // 2. Poison pill / malformed detection
    let k2 = FailureClassifier::classify("Poison pill: invalid schema version 99");
    assert_eq!(k2, FailureKind::Permanent);

    let policy = RetryPolicy::default();
    assert!(
        !FailureClassifier::should_retry(&policy, k2, 1),
        "Permanent error must not be retried"
    );

    // 3. Timeout / unknown outcome detection
    //
    // An unknown outcome is *not* blindly redelivered: the worker parks the row
    // `Indeterminate` and reconciles it, because retrying a send whose effect
    // may already have landed is how duplicate payments happen. The classifier
    // therefore reports "do not auto-retry", and that is the posture this test
    // exists to pin.
    let k3 = FailureClassifier::classify("Network timed out waiting for ACK");
    assert_eq!(k3, FailureKind::UnknownOutcome);
    assert!(
        !FailureClassifier::should_retry(&policy, k3, 1),
        "an unknown outcome must be parked for reconciliation, not auto-retried"
    );

    // 4. Exponential backoff progression
    let b1 = FailureClassifier::calculate_backoff(&policy, 1);
    let b3 = FailureClassifier::calculate_backoff(&policy, 3);
    assert!(b3 > b1, "Backoff must increase with attempt count");
}
