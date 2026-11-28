//! Policy-driven workload placement engine with hard constraint gating and explainable scoring (P16.4).

use kernel::infra::{
    ClusterId, ComputeKind, HardwareArchitecture, HostId, Jurisdiction, ProviderId,
    WorkloadPlacementRequest,
};
use serde::{Deserialize, Serialize};

/// Candidate infrastructure host node evaluated during placement scheduling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementCandidateHost {
    pub host_id: HostId,
    pub cluster_id: ClusterId,
    pub provider_id: ProviderId,
    pub jurisdiction: Jurisdiction,
    pub architecture: HardwareArchitecture,
    pub compute_kind: ComputeKind,
    pub available_cpu_cores: u32,
    pub available_memory_mb: u64,
    pub cost_per_hour_micros: u64,
    pub network_latency_ms: u32,
}

/// The authoritative, auditable outcome of a placement evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PlacementDecision {
    /// Workload is successfully scheduled to an eligible host.
    Admitted {
        host_id: HostId,
        cluster_id: ClusterId,
        provider_id: ProviderId,
        score: f64,
        explanation: String,
        reserved_headroom_mb: u64,
    },
    /// Workload scheduling is rejected fail-closed due to hard constraint violation.
    Rejected {
        reason: String,
        violated_constraint: String,
    },
}

/// Two-phase placement engine evaluating hard constraints before deterministic optimization.
pub struct PolicyPlacementEngine;

impl PolicyPlacementEngine {
    /// Evaluates placement for a workload request across candidate hosts.
    pub fn evaluate_placement(
        request: &WorkloadPlacementRequest,
        candidates: &[PlacementCandidateHost],
    ) -> PlacementDecision {
        if candidates.is_empty() {
            return PlacementDecision::Rejected {
                reason: "No candidate hosts available in infrastructure pool".to_string(),
                violated_constraint: "candidate_pool_empty".to_string(),
            };
        }

        let hard = &request.hard_constraints;
        let mut eligible = Vec::new();

        // Phase 1: Hard constraint evaluation (Fail-Closed)
        for host in candidates {
            // 1. Sovereign jurisdiction check
            if let Some(req_jur) = hard.required_jurisdiction {
                if req_jur != Jurisdiction::GlobalUnrestricted && host.jurisdiction != req_jur {
                    continue;
                }
            }

            // 2. Processor architecture check
            if let Some(req_arch) = hard.required_architecture {
                if host.architecture != req_arch {
                    continue;
                }
            }

            // 3. Compute execution kind check
            if let Some(req_kind) = hard.required_compute_kind {
                if host.compute_kind != req_kind {
                    continue;
                }
            }

            // 4. CPU capacity check
            if host.available_cpu_cores < hard.min_cpu_cores {
                continue;
            }

            // 5. Memory capacity + Rollback headroom check
            let total_mem_needed = hard.min_memory_mb + hard.required_rollback_headroom_mb;
            if host.available_memory_mb < total_mem_needed {
                continue;
            }

            eligible.push(host);
        }

        if eligible.is_empty() {
            return PlacementDecision::Rejected {
                reason: format!(
                    "No candidate hosts satisfied hard constraints (jurisdiction={:?}, arch={:?}, mem={}MB+{}MB_buf)",
                    hard.required_jurisdiction,
                    hard.required_architecture,
                    hard.min_memory_mb,
                    hard.required_rollback_headroom_mb
                ),
                violated_constraint: "hard_constraints_unsatisfied".to_string(),
            };
        }

        // Phase 2: Explainable soft preference scoring
        let soft = &request.soft_preferences;
        let mut best_host = eligible[0];
        let mut best_score = -1.0;
        let mut best_explanation = String::new();

        for host in eligible {
            // Cost score: lower cost yields higher score (normalized against arbitrary baseline 1,000,000 micros = $1.00/hr)
            let cost_score = 100.0 / (1.0 + (host.cost_per_hour_micros as f64 / 100_000.0));
            // Latency score: lower latency yields higher score
            let latency_score = 100.0 / (1.0 + (host.network_latency_ms as f64 / 20.0));
            // Provider diversity bonus (e.g. bare-metal / k8s bonus = 80.0)
            let diversity_score = 80.0;

            let total_score = (cost_score * soft.cost_weight)
                + (latency_score * soft.latency_weight)
                + (diversity_score * soft.provider_diversity_weight);

            if total_score > best_score {
                best_score = total_score;
                best_host = host;
                best_explanation = format!(
                    "Selected host '{}' in cluster '{}' (score={:.2}): cost={:.1}, latency={:.1}ms, rollback_headroom_reserved={}MB",
                    host.host_id,
                    host.cluster_id,
                    total_score,
                    cost_score,
                    host.network_latency_ms,
                    hard.required_rollback_headroom_mb
                );
            }
        }

        PlacementDecision::Admitted {
            host_id: best_host.host_id.clone(),
            cluster_id: best_host.cluster_id.clone(),
            provider_id: best_host.provider_id.clone(),
            score: best_score,
            explanation: best_explanation,
            reserved_headroom_mb: hard.required_rollback_headroom_mb,
        }
    }
}
