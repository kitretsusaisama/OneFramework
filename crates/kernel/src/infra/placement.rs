//! Workload placement specifications and sovereign constraints (P16.1 & P16.4).

use super::capability::{ComputeKind, HardwareArchitecture};
use super::identity::WorkloadId;
use serde::{Deserialize, Serialize};

/// Sovereign jurisdictional domain governing data residency and legal processing boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Jurisdiction {
    EuGdpr,
    UsFedramp,
    ChFinma,
    ApacSovereign,
    GlobalUnrestricted,
}

/// Hard constraints that MUST be strictly satisfied (Fail-Closed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementHardConstraints {
    pub required_jurisdiction: Option<Jurisdiction>,
    pub required_architecture: Option<HardwareArchitecture>,
    pub required_compute_kind: Option<ComputeKind>,
    pub min_cpu_cores: u32,
    pub min_memory_mb: u64,
    pub required_rollback_headroom_mb: u64,
}

impl Default for PlacementHardConstraints {
    fn default() -> Self {
        Self {
            required_jurisdiction: None,
            required_architecture: None,
            required_compute_kind: None,
            min_cpu_cores: 1,
            min_memory_mb: 512,
            required_rollback_headroom_mb: 256,
        }
    }
}

/// Soft optimization preferences for scoring valid candidates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlacementSoftPreferences {
    pub cost_weight: f64,
    pub latency_weight: f64,
    pub provider_diversity_weight: f64,
}

impl Default for PlacementSoftPreferences {
    fn default() -> Self {
        Self {
            cost_weight: 0.4,
            latency_weight: 0.4,
            provider_diversity_weight: 0.2,
        }
    }
}

/// Request to place and schedule a workload across available infrastructure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkloadPlacementRequest {
    pub workload_id: WorkloadId,
    pub application_name: String,
    pub generation_id: String,
    pub hard_constraints: PlacementHardConstraints,
    pub soft_preferences: PlacementSoftPreferences,
}
