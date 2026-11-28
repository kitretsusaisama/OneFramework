use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetNode {
    pub node_id: String,
    pub address: String,
    pub active_generation: GenerationId,
    pub is_healthy: bool,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct NodeRegistry {
    nodes: HashMap<String, FleetNode>,
}

impl NodeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, node: FleetNode) {
        self.nodes.insert(node.node_id.clone(), node);
    }

    pub fn update_generation(&mut self, node_id: &str, generation: GenerationId) -> bool {
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.active_generation = generation;
            true
        } else {
            false
        }
    }

    pub fn set_health(&mut self, node_id: &str, is_healthy: bool) -> bool {
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.is_healthy = is_healthy;
            true
        } else {
            false
        }
    }

    pub fn get_node(&self, node_id: &str) -> Option<&FleetNode> {
        self.nodes.get(node_id)
    }

    pub fn healthy_nodes(&self) -> Vec<&FleetNode> {
        self.nodes.values().filter(|n| n.is_healthy).collect()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}
