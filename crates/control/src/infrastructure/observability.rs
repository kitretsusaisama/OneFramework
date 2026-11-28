//! Infrastructure observability, fleet telemetry, and Prometheus metrics exposition (P16.14).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Telemetry collector aggregating multi-provider infrastructure metrics.
#[derive(Debug, Default, Clone)]
pub struct InfrastructureTelemetryCollector {
    active_hosts: Arc<AtomicUsize>,
    active_workloads: Arc<AtomicUsize>,
    drift_events: Arc<AtomicUsize>,
}

impl InfrastructureTelemetryCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_active_hosts(&self, count: usize) {
        self.active_hosts.store(count, Ordering::Relaxed);
    }

    pub fn set_active_workloads(&self, count: usize) {
        self.active_workloads.store(count, Ordering::Relaxed);
    }

    pub fn increment_drift_events(&self, count: usize) {
        self.drift_events.fetch_add(count, Ordering::Relaxed);
    }

    /// Renders standard Prometheus exposition text for scraping.
    pub fn render_prometheus_exposition(&self) -> String {
        let hosts = self.active_hosts.load(Ordering::Relaxed);
        let workloads = self.active_workloads.load(Ordering::Relaxed);
        let drifts = self.drift_events.load(Ordering::Relaxed);

        format!(
            "# HELP kelson_infra_active_hosts Total active infrastructure hosts\n\
             # TYPE kelson_infra_active_hosts gauge\n\
             kelson_infra_active_hosts {}\n\
             # HELP kelson_infra_active_workloads Total active workloads\n\
             # TYPE kelson_infra_active_workloads gauge\n\
             kelson_infra_active_workloads {}\n\
             # HELP kelson_infra_drift_count Total detected configuration and node drifts\n\
             # TYPE kelson_infra_drift_count counter\n\
             kelson_infra_drift_count {}\n",
            hosts, workloads, drifts
        )
    }
}
