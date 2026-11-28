//! Declarative resource graph and topological dependency validator for KDEF.

use kernel::digest::ContentDigest;
use kernel::error::AppError;
use kernel::lifecycle::DynamicResourceEnvelope;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Directed acyclic dependency graph of dynamic runtime resources.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceGraph {
    nodes: BTreeMap<String, DynamicResourceEnvelope>,
    edges: BTreeMap<String, Vec<String>>,
}

impl ResourceGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a resource envelope and extracts its declared dependencies as graph edges.
    pub fn add_resource(&mut self, envelope: DynamicResourceEnvelope) -> Result<(), AppError> {
        let id = envelope.resource_id.clone();
        let deps: Vec<String> = envelope
            .dependencies
            .iter()
            .map(|d| d.name.clone())
            .collect();

        self.nodes.insert(id.clone(), envelope);
        self.edges.insert(id, deps);
        Ok(())
    }

    /// Returns a reference to a resource by ID.
    pub fn get_resource(&self, id: &str) -> Option<&DynamicResourceEnvelope> {
        self.nodes.get(id)
    }

    /// Returns the total count of registered resources.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns true if no resources are registered.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Validates that the dependency graph has no cycles and returns topological execution order.
    pub fn validate_acyclic(&self) -> Result<Vec<String>, AppError> {
        let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
        let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for node_id in self.nodes.keys() {
            in_degree.insert(node_id.clone(), 0);
            adj.insert(node_id.clone(), Vec::new());
        }

        // Edge (dependency -> dependent): dependency must be satisfied before dependent
        for (dependent, deps) in &self.edges {
            for dep in deps {
                if in_degree.contains_key(dep) {
                    adj.get_mut(dep).unwrap().push(dependent.clone());
                    *in_degree.get_mut(dependent).unwrap() += 1;
                }
            }
        }

        // Kahn's algorithm using deterministic BTreeSet for queue
        let mut ready: BTreeSet<String> = BTreeSet::new();
        for (node, &deg) in &in_degree {
            if deg == 0 {
                ready.insert(node.clone());
            }
        }

        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(node) = ready.iter().next().cloned() {
            ready.remove(&node);
            order.push(node.clone());

            if let Some(neighbors) = adj.get(&node) {
                for neighbor in neighbors {
                    let deg = in_degree.get_mut(neighbor).unwrap();
                    *deg -= 1;
                    if *deg == 0 {
                        ready.insert(neighbor.clone());
                    }
                }
            }
        }

        if order.len() != self.nodes.len() {
            let unresolved: Vec<String> = in_degree
                .into_iter()
                .filter(|(_, deg)| *deg > 0)
                .map(|(node, _)| node)
                .collect();
            return Err(AppError::validation(format!(
                "Cyclic dependency detected in resource graph among: {}",
                unresolved.join(", ")
            )));
        }

        Ok(order)
    }

    /// Computes a composite cryptographic digest over the topologically ordered graph.
    pub fn compute_composite_digest(&self) -> Result<ContentDigest, AppError> {
        let topo_order = self.validate_acyclic()?;
        let mut bytes = Vec::new();

        for node_id in topo_order {
            if let Some(env) = self.nodes.get(&node_id) {
                bytes.extend_from_slice(env.resource_id.as_bytes());
                bytes.extend_from_slice(&env.revision.to_be_bytes());
                bytes.extend_from_slice(env.content_digest.as_bytes());
            }
        }

        Ok(ContentDigest::of_bytes(&bytes))
    }
}
