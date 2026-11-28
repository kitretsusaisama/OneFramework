//! Data Fabric Observability, Telemetry, and Prometheus Exposition (P17.17).

use serde::{Deserialize, Serialize};

/// Telemetry record capturing resource usage and latency of a query execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataTelemetryRecord {
    pub query_id: String,
    pub tenant_id: String,
    pub duration_ms: u64,
    pub scanned_bytes: u64,
    pub rows_processed: usize,
    pub spilled_bytes: u64,
    pub cache_hit: bool,
}

/// Collector aggregating metrics across federated queries and data pipelines.
pub struct DataTelemetryCollector {
    records: Vec<DataTelemetryRecord>,
}

impl DataTelemetryCollector {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    pub fn record_query(&mut self, record: DataTelemetryRecord) {
        self.records.push(record);
    }

    pub fn total_queries(&self) -> usize {
        self.records.len()
    }

    pub fn total_scanned_bytes(&self) -> u64 {
        self.records.iter().map(|r| r.scanned_bytes).sum()
    }

    pub fn total_spilled_bytes(&self) -> u64 {
        self.records.iter().map(|r| r.spilled_bytes).sum()
    }

    pub fn cache_hit_ratio(&self) -> f64 {
        if self.records.is_empty() {
            0.0
        } else {
            let hits = self.records.iter().filter(|r| r.cache_hit).count();
            hits as f64 / self.records.len() as f64
        }
    }

    /// Format metrics in standard Prometheus exposition text format.
    pub fn format_prometheus_metrics(&self) -> String {
        format!(
            "# HELP kelson_data_queries_total Total number of federated queries executed\n\
             # TYPE kelson_data_queries_total counter\n\
             kelson_data_queries_total {}\n\
             # HELP kelson_data_scanned_bytes_total Total bytes scanned by data queries\n\
             # TYPE kelson_data_scanned_bytes_total counter\n\
             kelson_data_scanned_bytes_total {}\n\
             # HELP kelson_data_spilled_bytes_total Total bytes spilled to disk\n\
             # TYPE kelson_data_spilled_bytes_total counter\n\
             kelson_data_spilled_bytes_total {}\n\
             # HELP kelson_data_cache_hit_ratio Cache hit ratio for query engine\n\
             # TYPE kelson_data_cache_hit_ratio gauge\n\
             kelson_data_cache_hit_ratio {:.4}\n",
            self.total_queries(),
            self.total_scanned_bytes(),
            self.total_spilled_bytes(),
            self.cache_hit_ratio()
        )
    }
}

impl Default for DataTelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}
