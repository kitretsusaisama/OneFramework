//! Verification tests for Enterprise SLOs, Error Budgets, and Distributed Tracing (Phase 7 - P7.6).
//!
//! Enforces:
//! - W3C TraceContext child-span causality and roundtrip parsing.
//! - Strict redaction of secrets, tokens, and PII from telemetry logs.
//! - Real-time SLI measurement across availability and latency thresholds.
//! - Automatic freeze of deployment/promotion when error budget is exhausted.

use platform_services::observability::{
    redact_sensitive_data, BudgetStatus, SloDefinition, SloError, SloTracker, W3cTraceContext,
};

#[test]
fn test_p76_w3c_trace_context_propagation_and_child_span_correlation() {
    let root = W3cTraceContext::new();
    let header = root.to_traceparent();
    assert!(header.starts_with("00-"));

    // Parse header on receiving service
    let parsed = W3cTraceContext::from_traceparent(&header).expect("Must parse valid header");
    assert_eq!(parsed.trace_id, root.trace_id);
    assert_eq!(parsed.span_id, root.span_id);
    assert!(parsed.sampled);

    // Spawn child span
    let (child, parent_span) = parsed.create_child_span();
    assert_eq!(
        child.trace_id, root.trace_id,
        "Child span must inherit root trace_id"
    );
    assert_ne!(
        child.span_id, root.span_id,
        "Child span must have unique span_id"
    );
    assert_eq!(parent_span, root.span_id);
}

#[test]
fn test_p76_slo_healthy_budget_allows_deployment() {
    let def = SloDefinition::new("checkout.api", 0.999, 100, 50);
    let tracker = SloTracker::new(def);

    // Record 100 successful, fast requests
    for _ in 0..100 {
        tracker.record_event(true, 25);
    }

    let status = tracker.evaluate_budget();
    match status {
        BudgetStatus::Healthy { remaining_ppm } => {
            assert!(remaining_ppm > 900_000);
        }
        other => panic!("Expected Healthy budget, got {other:?}"),
    }

    assert!(
        tracker.assert_deployment_permitted().is_ok(),
        "Healthy budget must allow deployment"
    );
}

#[test]
fn test_p76_slo_error_budget_exhaustion_freezes_deployment() {
    // 99.0% target with minimum 100 sample size (allows 1 failure per 100 requests)
    let def = SloDefinition::new("payment.gateway", 0.990, 200, 100);
    let tracker = SloTracker::new(def);

    // Record 95 successes and 5 failures (5% failure rate > 1% allowed)
    for _ in 0..95 {
        tracker.record_event(true, 50);
    }
    for _ in 0..5 {
        tracker.record_event(false, 50);
    }

    let status = tracker.evaluate_budget();
    match status {
        BudgetStatus::Exhausted { burn_rate } => {
            assert!(burn_rate >= 5, "Burn rate must reflect 5x budget burn");
        }
        other => panic!("Expected Exhausted budget, got {other:?}"),
    }

    let err = tracker
        .assert_deployment_permitted()
        .expect_err("Deployment must be refused when error budget is exhausted");

    match err {
        SloError::ErrorBudgetExhausted { name, burn_rate } => {
            assert_eq!(name, "payment.gateway");
            assert!(burn_rate >= 5);
        }
    }
}

#[test]
fn test_p76_slo_latency_violation_consumes_error_budget() {
    // 99.9% target, 50ms latency ceiling
    let def = SloDefinition::new("search.query", 0.999, 50, 100);
    let tracker = SloTracker::new(def);

    // 90 fast successes (<50ms)
    for _ in 0..90 {
        tracker.record_event(true, 20);
    }
    // 10 slow successes (300ms > 50ms ceiling)
    for _ in 0..10 {
        tracker.record_event(true, 300);
    }

    let status = tracker.evaluate_budget();
    match status {
        BudgetStatus::Exhausted { .. } => {}
        other => panic!("Latency violations must count against error budget, got {other:?}"),
    }

    assert!(tracker.assert_deployment_permitted().is_err());
}

#[test]
fn test_p76_sensitive_telemetry_redaction() {
    let raw_payload =
        r#"{"user":"alice","password":"super_secret_password_123","token":"Bearer eyJhbGciOi..."}"#;
    let redacted = redact_sensitive_data(raw_payload);

    assert!(!redacted.contains("super_secret_password_123"));
    assert!(!redacted.contains("eyJhbGciOi"));
    assert!(redacted.contains("[REDACTED]"));
}
