use super::node_registry::NodeRegistry;
use kernel::identity::GenerationId;

#[derive(Debug, Clone)]
pub struct ConvergenceStatus {
    pub target_generation: GenerationId,
    pub total_healthy_nodes: usize,
    pub converged_nodes: usize,
    pub is_fully_converged: bool,
}

pub struct GenerationConvergence;

impl GenerationConvergence {
    pub fn check(registry: &NodeRegistry, target: GenerationId) -> ConvergenceStatus {
        let healthy = registry.healthy_nodes();
        let total = healthy.len();
        let converged = healthy
            .iter()
            .filter(|n| n.active_generation == target)
            .count();
        let is_fully_converged = total > 0 && converged == total;

        ConvergenceStatus {
            target_generation: target,
            total_healthy_nodes: total,
            converged_nodes: converged,
            is_fully_converged,
        }
    }
}
