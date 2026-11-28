use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanaryMetrics {
    pub total_requests: u64,
    pub failed_requests: u64,
    pub p99_latency_ms: u64,
}

impl CanaryMetrics {
    pub fn error_rate(&self) -> f64 {
        if self.total_requests == 0 {
            0.0
        } else {
            self.failed_requests as f64 / self.total_requests as f64
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanaryThresholds {
    pub max_error_rate: f64,
    pub max_p99_latency_ms: u64,
}

impl Default for CanaryThresholds {
    fn default() -> Self {
        Self {
            max_error_rate: 0.01,
            max_p99_latency_ms: 500,
        }
    }
}

pub struct CanaryEvaluator;

impl CanaryEvaluator {
    pub fn is_healthy(metrics: &CanaryMetrics, thresholds: &CanaryThresholds) -> bool {
        metrics.error_rate() <= thresholds.max_error_rate
            && metrics.p99_latency_ms <= thresholds.max_p99_latency_ms
    }
}
