//! Unified infrastructure inventory and fine-grained drift detection engine (P16.3).

use kernel::infra::{ClusterId, ProviderId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Desired specification of an infrastructure resource governed by the control plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredResource {
    pub resource_id: String,
    pub provider_id: ProviderId,
    pub cluster_id: ClusterId,
    pub cpu_cores: u32,
    pub memory_mb: u64,
    pub network_isolated: bool,
    pub version: u64,
}

/// Observed physical or virtual resource reported by infrastructure agents or adapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedResource {
    pub resource_id: String,
    pub provider_id: ProviderId,
    pub cluster_id: ClusterId,
    pub cpu_cores: u32,
    pub memory_mb: u64,
    pub network_isolated: bool,
    pub status: String,
    pub last_heartbeat_epoch_ms: u64,
}

/// Classification of divergence between desired and observed infrastructure state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResourceDriftKind {
    /// Desired and observed states are in complete harmony.
    InSync,
    /// Resource exists in desired state but is completely absent from provider telemetry.
    Missing {
        desired_cpu: u32,
        desired_memory: u64,
    },
    /// Resource exists in provider telemetry without any authoritative desired state or lease.
    Orphaned { observed_status: String },
    /// Resource properties (CPU, RAM, networking) have drifted from specification.
    ConfigurationDrift {
        field: String,
        desired: String,
        observed: String,
    },
    /// Resource heartbeat is stale, indicating host partition or node failure.
    StaleHeartbeat {
        last_seen_epoch_ms: u64,
        threshold_ms: u64,
    },
}

/// Report summarizing drift evaluation for a single resource.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftReport {
    pub resource_id: String,
    pub drift_kind: ResourceDriftKind,
}

/// The enterprise infrastructure inventory reconciling desired and observed topology.
#[derive(Debug, Default, Clone)]
pub struct InfrastructureInventory {
    desired: Arc<RwLock<HashMap<String, DesiredResource>>>,
    observed: Arc<RwLock<HashMap<String, ObservedResource>>>,
}

impl InfrastructureInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_desired(&self, resource: DesiredResource) {
        let mut map = self.desired.write().unwrap();
        map.insert(resource.resource_id.clone(), resource);
    }

    pub fn remove_desired(&self, resource_id: &str) -> Option<DesiredResource> {
        let mut map = self.desired.write().unwrap();
        map.remove(resource_id)
    }

    pub fn record_observed(&self, resource: ObservedResource) {
        let mut map = self.observed.write().unwrap();
        map.insert(resource.resource_id.clone(), resource);
    }

    pub fn remove_observed(&self, resource_id: &str) -> Option<ObservedResource> {
        let mut map = self.observed.write().unwrap();
        map.remove(resource_id)
    }

    /// Evaluates desired vs observed topology and produces fine-grained drift classifications.
    pub fn detect_drift(
        &self,
        current_epoch_ms: u64,
        heartbeat_threshold_ms: u64,
    ) -> Vec<DriftReport> {
        let desired = self.desired.read().unwrap();
        let observed = self.observed.read().unwrap();
        let mut reports = Vec::new();

        // 1. Check all desired resources
        for (id, d) in desired.iter() {
            if let Some(obs) = observed.get(id) {
                // Heartbeat freshness check
                if current_epoch_ms.saturating_sub(obs.last_heartbeat_epoch_ms)
                    > heartbeat_threshold_ms
                {
                    reports.push(DriftReport {
                        resource_id: id.clone(),
                        drift_kind: ResourceDriftKind::StaleHeartbeat {
                            last_seen_epoch_ms: obs.last_heartbeat_epoch_ms,
                            threshold_ms: heartbeat_threshold_ms,
                        },
                    });
                    continue;
                }

                // Configuration drift checks
                if d.cpu_cores != obs.cpu_cores {
                    reports.push(DriftReport {
                        resource_id: id.clone(),
                        drift_kind: ResourceDriftKind::ConfigurationDrift {
                            field: "cpu_cores".to_string(),
                            desired: d.cpu_cores.to_string(),
                            observed: obs.cpu_cores.to_string(),
                        },
                    });
                } else if d.memory_mb != obs.memory_mb {
                    reports.push(DriftReport {
                        resource_id: id.clone(),
                        drift_kind: ResourceDriftKind::ConfigurationDrift {
                            field: "memory_mb".to_string(),
                            desired: d.memory_mb.to_string(),
                            observed: obs.memory_mb.to_string(),
                        },
                    });
                } else if d.network_isolated != obs.network_isolated {
                    reports.push(DriftReport {
                        resource_id: id.clone(),
                        drift_kind: ResourceDriftKind::ConfigurationDrift {
                            field: "network_isolated".to_string(),
                            desired: d.network_isolated.to_string(),
                            observed: obs.network_isolated.to_string(),
                        },
                    });
                } else {
                    reports.push(DriftReport {
                        resource_id: id.clone(),
                        drift_kind: ResourceDriftKind::InSync,
                    });
                }
            } else {
                // Missing in provider telemetry
                reports.push(DriftReport {
                    resource_id: id.clone(),
                    drift_kind: ResourceDriftKind::Missing {
                        desired_cpu: d.cpu_cores,
                        desired_memory: d.memory_mb,
                    },
                });
            }
        }

        // 2. Check for orphaned resources (observed without desired specification)
        for (id, obs) in observed.iter() {
            if !desired.contains_key(id) {
                reports.push(DriftReport {
                    resource_id: id.clone(),
                    drift_kind: ResourceDriftKind::Orphaned {
                        observed_status: obs.status.clone(),
                    },
                });
            }
        }

        reports
    }
}
