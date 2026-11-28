use kernel::identity::GenerationId;
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct GenerationBarrier {
    pub generation_id: GenerationId,
    pub expected_nodes: HashSet<String>,
    pub acknowledged_nodes: HashSet<String>,
}

impl GenerationBarrier {
    pub fn new(generation_id: GenerationId, nodes: impl IntoIterator<Item = String>) -> Self {
        Self {
            generation_id,
            expected_nodes: nodes.into_iter().collect(),
            acknowledged_nodes: HashSet::new(),
        }
    }

    pub fn acknowledge(&mut self, node_id: &str) -> bool {
        if self.expected_nodes.contains(node_id) {
            self.acknowledged_nodes.insert(node_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn is_ready(&self) -> bool {
        self.acknowledged_nodes.len() >= self.expected_nodes.len()
    }

    pub fn pending_nodes(&self) -> Vec<String> {
        self.expected_nodes
            .difference(&self.acknowledged_nodes)
            .cloned()
            .collect()
    }
}
