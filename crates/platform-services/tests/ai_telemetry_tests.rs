//! Integration Tests for AI Observability & Bounded Prometheus Metrics (P13.9, P13-OBS-001, P13-OBS-002).

use platform_services::observability::{
    AiMetricsRecorder, AiSpanContext, PrometheusMetricsRegistry,
};
use std::sync::Arc;

#[tokio::test]
async fn test_ai_metrics_recorder_and_exposition() {
    let registry = Arc::new(PrometheusMetricsRegistry::new());
    let recorder = AiMetricsRecorder::new(Arc::clone(&registry));

    // Record model invocations
    recorder
        .record_model_invocation("anthropic", "claude-3-5-sonnet", "success", 120, 350)
        .await;
    recorder
        .record_model_invocation("openai", "gpt-4o", "rate_limited", 50, 0)
        .await;

    // Record tool call
    recorder
        .record_tool_call("query_database", "ReadOnly", true)
        .await;

    let exposition = registry.render_prometheus_exposition().await;

    assert!(exposition.contains("# HELP kelson_metrics"));
    assert!(exposition.contains(r#"kelson_ai_invocations_total{provider="anthropic",model="claude-3-5-sonnet",status="success"} 1"#));
    assert!(exposition.contains(
        r#"kelson_ai_invocations_total{provider="openai",model="gpt-4o",status="rate_limited"} 1"#
    ));
    assert!(exposition
        .contains(r#"kelson_ai_tokens_total{model="claude-3-5-sonnet",kind="prompt"} 120"#));
    assert!(exposition
        .contains(r#"kelson_ai_tokens_total{model="claude-3-5-sonnet",kind="completion"} 350"#));
    assert!(exposition.contains(r#"kelson_ai_tool_executions_total{tool="query_database",side_effect="ReadOnly",status="success"} 1"#));

    // Invariant check: No raw prompts or user IDs in exposition output!
    assert!(!exposition.contains("user_id"));
    assert!(!exposition.contains("prompt_text"));
}

#[test]
fn test_ai_span_context_correlation() {
    let span = AiSpanContext {
        trace_id: "00-4bf92f3577b34da6a3ce929d0e0e4736".to_string(),
        parent_span_id: Some("00f067aa0ba902b7".to_string()),
        execution_id: "exec-9901".to_string(),
        agent_id: "agent-alpha".to_string(),
        step_number: 3,
        operation: "tool_execution:query_database".to_string(),
    };

    assert_eq!(span.step_number, 3);
    assert_eq!(span.execution_id, "exec-9901");
}
