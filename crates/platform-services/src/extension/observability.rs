//! Extension Observability, Fuel Telemetry, and Prometheus Exposition (P18.14).

use serde::{Deserialize, Serialize};

/// Telemetry record capturing runtime resource usage of an extension execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtensionTelemetryRecord {
    pub extension_id: String,
    pub tenant_id: String,
    pub duration_ms: u64,
    pub fuel_consumed: u64,
    pub host_calls_count: usize,
    pub host_calls_rejected: usize,
}

/// Collector aggregating metrics across sandboxed extension invocations.
pub struct ExtensionTelemetryCollector {
    records: Vec<ExtensionTelemetryRecord>,
}

impl ExtensionTelemetryCollector {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    pub fn record_invocation(&mut self, record: ExtensionTelemetryRecord) {
        self.records.push(record);
    }

    pub fn total_invocations(&self) -> usize {
        self.records.len()
    }

    pub fn total_fuel_consumed(&self) -> u64 {
        self.records.iter().map(|r| r.fuel_consumed).sum()
    }

    pub fn total_rejections(&self) -> usize {
        self.records.iter().map(|r| r.host_calls_rejected).sum()
    }

    /// Format metrics in standard Prometheus exposition text format.
    pub fn format_prometheus_metrics(&self) -> String {
        format!(
            "# HELP kelson_extension_invocations_total Total number of extension guest invocations\n\
             # TYPE kelson_extension_invocations_total counter\n\
             kelson_extension_invocations_total {}\n\
             # HELP kelson_extension_fuel_consumed_total Total execution fuel consumed by extensions\n\
             # TYPE kelson_extension_fuel_consumed_total counter\n\
             kelson_extension_fuel_consumed_total {}\n\
             # HELP kelson_extension_host_call_rejections_total Total unauthorized host calls rejected\n\
             # TYPE kelson_extension_host_call_rejections_total counter\n\
             kelson_extension_host_call_rejections_total {}\n",
            self.total_invocations(),
            self.total_fuel_consumed(),
            self.total_rejections()
        )
    }
}

impl Default for ExtensionTelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}
