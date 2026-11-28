//! Integration tests for Distributed Observability and Metrics (Gate P14-DX).

use platform_services::observability::PrometheusMetricsRegistry;

#[tokio::test]
async fn test_distributed_fabric_metrics_export() {
    let registry = PrometheusMetricsRegistry::new();

    // 1. Record outbox delivery metrics
    registry
        .increment_counter(
            "kelson_outbox_events_published_total",
            &[("event_type", "order.paid"), ("status", "success")],
            1,
        )
        .await;
    registry
        .increment_counter(
            "kelson_outbox_events_published_total",
            &[
                ("event_type", "payment.charge"),
                ("status", "indeterminate"),
            ],
            1,
        )
        .await;

    // 2. Record workflow execution metrics
    registry
        .increment_counter(
            "kelson_workflows_completed_total",
            &[("workflow", "order_processing"), ("status", "completed")],
            1,
        )
        .await;
    registry
        .increment_counter(
            "kelson_workflows_compensations_total",
            &[("workflow", "travel_booking"), ("status", "success")],
            1,
        )
        .await;

    // 3. Record replay metrics
    registry
        .increment_counter(
            "kelson_replay_events_total",
            &[("mode", "rebuild"), ("type", "internal_mutation")],
            1,
        )
        .await;
    registry
        .increment_counter(
            "kelson_replay_side_effects_skipped_total",
            &[("mode", "rebuild")],
            1,
        )
        .await;

    let output = registry.render_prometheus_exposition().await;

    assert!(output.contains(
        "kelson_outbox_events_published_total{event_type=\"order.paid\",status=\"success\"} 1"
    ));
    assert!(output.contains("kelson_outbox_events_published_total{event_type=\"payment.charge\",status=\"indeterminate\"} 1"));
    assert!(output.contains(
        "kelson_workflows_completed_total{workflow=\"order_processing\",status=\"completed\"} 1"
    ));
    assert!(output.contains("kelson_replay_side_effects_skipped_total{mode=\"rebuild\"} 1"));
}
