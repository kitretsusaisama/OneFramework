//! Fleet-wide desired state reconciliation, staged canary progression, and automated rollback (P15.3).

use super::node_registry::NodeRegistry;
use crate::rollout::{CanaryEvaluator, CanaryMetrics, CanaryThresholds};
use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};

/// Target desired generation state for a fleet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredFleetState {
    pub target_generation: GenerationId,
    pub target_sequence: u64,
    pub baseline_generation: GenerationId,
    pub canary_percentage: u8,
}

/// The observable execution status of a fleet rollout cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FleetRolloutStatus {
    /// Fleet is fully converged to the target generation.
    Converged {
        generation: GenerationId,
        node_count: usize,
    },
    /// Canary stage is active and healthy.
    CanaryActive {
        canary_nodes: usize,
        total_nodes: usize,
    },
    /// Staged promotion is progressing across the fleet.
    RolloutProgress {
        percentage: u8,
        converged_nodes: usize,
        total_nodes: usize,
    },
    /// Canary failed metrics evaluation; all nodes were safely rolled back to baseline.
    AbortedRollback {
        reason: String,
        rollback_generation: GenerationId,
    },
    /// Promotion rejected because target sequence does not exceed current sequence.
    RejectedStaleSequence {
        desired_seq: u64,
        current_seq: u64,
    },
}

/// Reconciler that drives observed node states toward the desired fleet generation.
pub struct FleetReconciler;

impl FleetReconciler {
    /// Executes a reconciliation step for the fleet given current observed nodes and telemetry.
    pub fn reconcile_step(
        registry: &mut NodeRegistry,
        desired: &DesiredFleetState,
        current_active_sequence: u64,
        metrics: Option<&CanaryMetrics>,
        thresholds: &CanaryThresholds,
    ) -> FleetRolloutStatus {
        // Monotonic fencing check
        if desired.target_sequence <= current_active_sequence {
            return FleetRolloutStatus::RejectedStaleSequence {
                desired_seq: desired.target_sequence,
                current_seq: current_active_sequence,
            };
        }

        let healthy_nodes = registry.healthy_nodes();
        let total_healthy = healthy_nodes.len();

        if total_healthy == 0 {
            return FleetRolloutStatus::Converged {
                generation: desired.target_generation,
                node_count: 0,
            };
        }

        // Count how many nodes are already on target generation
        let converged_count = healthy_nodes
            .iter()
            .filter(|n| n.active_generation == desired.target_generation)
            .count();

        // 1. If already fully converged
        if converged_count == total_healthy {
            return FleetRolloutStatus::Converged {
                generation: desired.target_generation,
                node_count: total_healthy,
            };
        }

        // 2. If canary nodes are currently deployed, evaluate their health
        if converged_count > 0 {
            if let Some(m) = metrics {
                if !CanaryEvaluator::is_healthy(m, thresholds) {
                    // Canary health check failed! Rollback all nodes to baseline generation
                    let mut rollback_count = 0;
                    let node_ids: Vec<String> = registry
                        .healthy_nodes()
                        .iter()
                        .map(|n| n.node_id.clone())
                        .collect();

                    for node_id in node_ids {
                        registry.update_generation(&node_id, desired.baseline_generation);
                        rollback_count += 1;
                    }

                    return FleetRolloutStatus::AbortedRollback {
                        reason: format!(
                            "Canary metrics breached thresholds (error_rate={:.4}, p99={}ms) across {} nodes",
                            m.error_rate(),
                            m.p99_latency_ms,
                            rollback_count
                        ),
                        rollback_generation: desired.baseline_generation,
                    };
                }
            }
        }

        // 3. Promote next batch
        if converged_count == 0 {
            // Initial canary batch (e.g. at least 1 node or canary_percentage)
            let canary_count = ((total_healthy as f64 * (desired.canary_percentage as f64 / 100.0)).ceil() as usize)
                .max(1)
                .min(total_healthy);

            let node_ids_to_update: Vec<String> = registry
                .healthy_nodes()
                .iter()
                .take(canary_count)
                .map(|n| n.node_id.clone())
                .collect();

            for id in &node_ids_to_update {
                registry.update_generation(id, desired.target_generation);
            }

            if canary_count == total_healthy {
                FleetRolloutStatus::Converged {
                    generation: desired.target_generation,
                    node_count: total_healthy,
                }
            } else {
                FleetRolloutStatus::CanaryActive {
                    canary_nodes: canary_count,
                    total_nodes: total_healthy,
                }
            }
        } else {
            // Advance remaining nodes to target generation
            let node_ids_to_update: Vec<String> = registry
                .healthy_nodes()
                .iter()
                .filter(|n| n.active_generation != desired.target_generation)
                .map(|n| n.node_id.clone())
                .collect();

            for id in &node_ids_to_update {
                registry.update_generation(id, desired.target_generation);
            }

            FleetRolloutStatus::Converged {
                generation: desired.target_generation,
                node_count: total_healthy,
            }
        }
    }
}
