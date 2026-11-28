//! Capacity admission control and rollback headroom reservation (P15.6).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Total physical/virtual resource envelope of a deployment cluster or fleet slice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterCapacity {
    pub total_cpu_cores: u32,
    pub total_memory_mb: u64,
    pub allocated_cpu_cores: u32,
    pub allocated_memory_mb: u64,
}

impl ClusterCapacity {
    pub fn available_cpu(&self) -> u32 {
        self.total_cpu_cores
            .saturating_sub(self.allocated_cpu_cores)
    }

    pub fn available_memory_mb(&self) -> u64 {
        self.total_memory_mb
            .saturating_sub(self.allocated_memory_mb)
    }
}

/// Resource demand required by a candidate runtime generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationResourceDemand {
    pub cpu_cores: u32,
    pub memory_mb: u64,
}

/// Active reservation protecting rollback capacity buffer during dual-generation rollout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadroomReservation {
    pub reservation_id: String,
    pub candidate_generation_id: String,
    pub reserved_cpu_cores: u32,
    pub reserved_memory_mb: u64,
}

/// Decision returned when evaluating admission for a candidate rollout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapacityAdmissionDecision {
    /// Rollout is permitted; required rollback headroom has been locked.
    Admitted {
        reservation_id: String,
        reserved_headroom_cpu: u32,
        reserved_headroom_memory_mb: u64,
    },
    /// Rollout is rejected fail-closed because executing it would breach rollback safety margin.
    RejectedInsufficientHeadroom {
        reason: String,
        available_cpu: u32,
        required_cpu: u32,
        available_memory_mb: u64,
        required_memory_mb: u64,
    },
}

/// Controller ensuring no rollout starts unless dual-generation rollback headroom is guaranteed.
#[derive(Debug, Default, Clone)]
pub struct CapacityAdmissionController {
    reservations: Arc<RwLock<HashMap<String, HeadroomReservation>>>,
}

impl CapacityAdmissionController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates admission for candidate generation given current cluster state and baseline load.
    ///
    /// Invariant: To prevent catastrophic lockup if a rollback occurs,
    /// AvailableCapacity - CandidateDemand must be >= RollbackHeadroom (minimum 25% of baseline demand).
    pub fn evaluate_and_reserve(
        &self,
        cluster: &ClusterCapacity,
        baseline_demand: &GenerationResourceDemand,
        candidate_demand: &GenerationResourceDemand,
        candidate_generation_id: &str,
    ) -> CapacityAdmissionDecision {
        let mut reservations = self.reservations.write().unwrap();

        // Calculate active headroom currently reserved
        let active_reserved_cpu: u32 = reservations.values().map(|r| r.reserved_cpu_cores).sum();
        let active_reserved_mem: u64 = reservations.values().map(|r| r.reserved_memory_mb).sum();

        let effective_avail_cpu = cluster.available_cpu().saturating_sub(active_reserved_cpu);
        let effective_avail_mem = cluster
            .available_memory_mb()
            .saturating_sub(active_reserved_mem);

        // Required rollback buffer: at least 25% of baseline demand or minimum 1 core / 512 MB
        let required_headroom_cpu =
            ((baseline_demand.cpu_cores as f64 * 0.25).ceil() as u32).max(1);
        let required_headroom_mem =
            ((baseline_demand.memory_mb as f64 * 0.25).ceil() as u64).max(512);

        let total_needed_cpu = candidate_demand.cpu_cores + required_headroom_cpu;
        let total_needed_mem = candidate_demand.memory_mb + required_headroom_mem;

        if effective_avail_cpu < total_needed_cpu || effective_avail_mem < total_needed_mem {
            return CapacityAdmissionDecision::RejectedInsufficientHeadroom {
                reason: format!(
                    "Cluster capacity cannot support candidate demand ({cpu_cand}c/{mem_cand}MB) plus mandatory rollback buffer ({cpu_buf}c/{mem_buf}MB)",
                    cpu_cand = candidate_demand.cpu_cores,
                    mem_cand = candidate_demand.memory_mb,
                    cpu_buf = required_headroom_cpu,
                    mem_buf = required_headroom_mem,
                ),
                available_cpu: effective_avail_cpu,
                required_cpu: total_needed_cpu,
                available_memory_mb: effective_avail_mem,
                required_memory_mb: total_needed_mem,
            };
        }

        // Capacity is guaranteed: generate reservation
        let reservation_id = format!("res-{}", candidate_generation_id);
        let reservation = HeadroomReservation {
            reservation_id: reservation_id.clone(),
            candidate_generation_id: candidate_generation_id.to_string(),
            reserved_cpu_cores: required_headroom_cpu,
            reserved_memory_mb: required_headroom_mem,
        };

        reservations.insert(reservation_id.clone(), reservation);

        CapacityAdmissionDecision::Admitted {
            reservation_id,
            reserved_headroom_cpu: required_headroom_cpu,
            reserved_headroom_memory_mb: required_headroom_mem,
        }
    }

    /// Releases a headroom reservation after successful rollout completion or full rollback.
    pub fn release_reservation(&self, reservation_id: &str) -> bool {
        let mut reservations = self.reservations.write().unwrap();
        reservations.remove(reservation_id).is_some()
    }

    /// Checks whether an active reservation exists for the generation.
    pub fn has_reservation(&self, reservation_id: &str) -> bool {
        let reservations = self.reservations.read().unwrap();
        reservations.contains_key(reservation_id)
    }
}
