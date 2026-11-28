//! AI Observability, End-to-End Tracing, and Bounded-Cardinality Metrics (P13.9).

use crate::observability::PrometheusMetricsRegistry;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Correlation span context linking agent workflows across distributed steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSpanContext {
    pub trace_id: String,
    pub parent_span_id: Option<String>,
    pub execution_id: String,
    pub agent_id: String,
    pub step_number: u32,
    pub operation: String,
}

/// Structured AI observability recorder enforcing bounded metric labels.
#[derive(Clone)]
pub struct AiMetricsRecorder {
    registry: Arc<PrometheusMetricsRegistry>,
}

impl AiMetricsRecorder {
    pub fn new(registry: Arc<PrometheusMetricsRegistry>) -> Self {
        Self { registry }
    }

    /// Records a model completion invocation with bounded provider and model labels.
    pub async fn record_model_invocation(
        &self,
        provider: &str,
        model: &str,
        status: &str,
        prompt_tokens: usize,
        completion_tokens: usize,
    ) {
        // Enforce bounded cardinality: only stable model & status labels
        self.registry
            .increment_counter(
                "kelson_ai_invocations_total",
                &[("provider", provider), ("model", model), ("status", status)],
                1,
            )
            .await;

        self.registry
            .increment_counter(
                "kelson_ai_tokens_total",
                &[("model", model), ("kind", "prompt")],
                prompt_tokens as u64,
            )
            .await;

        self.registry
            .increment_counter(
                "kelson_ai_tokens_total",
                &[("model", model), ("kind", "completion")],
                completion_tokens as u64,
            )
            .await;
    }

    /// Records tool invocation with side-effect category label.
    pub async fn record_tool_call(&self, tool: &str, side_effect: &str, success: bool) {
        let status = if success { "success" } else { "failure" };
        self.registry
            .increment_counter(
                "kelson_ai_tool_executions_total",
                &[
                    ("tool", tool),
                    ("side_effect", side_effect),
                    ("status", status),
                ],
                1,
            )
            .await;
    }
}
