//! Data Lineage Tracking and Downstream Impact Analysis (P17.10).

use kernel::data::identity::LineageId;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Kind of node in the enterprise data lineage graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineageNodeType {
    SourceDataset,
    TransformationJob,
    ExposedProduct,
    Dashboard,
}

/// A node representing an artifact or transformation step in the lineage graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageNode {
    pub id: LineageId,
    pub name: String,
    pub node_type: LineageNodeType,
    pub tenant_id: Option<TenantId>,
}

impl LineageNode {
    pub fn new(id: LineageId, name: impl Into<String>, node_type: LineageNodeType) -> Self {
        Self {
            id,
            name: name.into(),
            node_type,
            tenant_id: None,
        }
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }
}

/// A directed transformation edge in the lineage graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageEdge {
    pub from_id: LineageId,
    pub to_id: LineageId,
    pub transformation_description: Option<String>,
}

/// Enterprise data lineage graph with impact analysis capabilities.
pub struct LineageGraph {
    nodes: HashMap<LineageId, LineageNode>,
    edges: Vec<LineageEdge>,
}

impl LineageGraph {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            edges: Vec::new(),
        }
    }

    pub fn add_node(&mut self, node: LineageNode) {
        self.nodes.insert(node.id.clone(), node);
    }

    pub fn add_edge(&mut self, from_id: LineageId, to_id: LineageId, desc: Option<String>) {
        self.edges.push(LineageEdge {
            from_id,
            to_id,
            transformation_description: desc,
        });
    }

    /// Retrieve all direct and indirect downstream nodes impacted by a change to `source_id`.
    pub fn get_downstream_impact(&self, source_id: &LineageId) -> Vec<&LineageNode> {
        let mut visited = HashSet::new();
        let mut queue = vec![source_id.clone()];
        let mut impacted = Vec::new();

        while let Some(current) = queue.pop() {
            for edge in &self.edges {
                if &edge.from_id == &current && visited.insert(edge.to_id.clone()) {
                    if let Some(node) = self.nodes.get(&edge.to_id) {
                        impacted.push(node);
                    }
                    queue.push(edge.to_id.clone());
                }
            }
        }

        impacted
    }

    /// Retrieve direct upstream dependencies for a given node.
    pub fn get_upstream(&self, target_id: &LineageId) -> Vec<&LineageNode> {
        let mut upstream = Vec::new();
        for edge in &self.edges {
            if &edge.to_id == target_id {
                if let Some(node) = self.nodes.get(&edge.from_id) {
                    upstream.push(node);
                }
            }
        }
        upstream
    }
}

impl Default for LineageGraph {
    fn default() -> Self {
        Self::new()
    }
}
