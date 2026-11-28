//! Deterministic Dependency Resolution Engine with Cycle Detection (P18.8).

use kernel::extension::{ExtensionDependency, ExtensionError, ExtensionId, ExtensionVersion};
use std::collections::{HashMap, HashSet};

/// Declared node for dependency graph resolution.
#[derive(Debug, Clone)]
pub struct DependencyNode {
    pub extension_id: ExtensionId,
    pub version: ExtensionVersion,
    pub dependencies: Vec<ExtensionDependency>,
}

/// Topological dependency resolver.
pub struct DependencyResolver;

impl DependencyResolver {
    /// Resolve a set of extension packages into a deterministic linear load order.
    /// Invariant: Detects cycles and rejects cyclic dependency graphs fail-closed.
    pub fn resolve(nodes: &[DependencyNode]) -> Result<Vec<ExtensionId>, ExtensionError> {
        let node_map: HashMap<ExtensionId, &DependencyNode> =
            nodes.iter().map(|n| (n.extension_id.clone(), n)).collect();

        let mut order = Vec::new();
        let mut visited = HashSet::new();
        let mut visiting = HashSet::new();

        for node in nodes {
            if !visited.contains(&node.extension_id) {
                Self::visit(
                    &node.extension_id,
                    &node_map,
                    &mut visited,
                    &mut visiting,
                    &mut order,
                )?;
            }
        }

        Ok(order)
    }

    fn visit(
        current: &ExtensionId,
        node_map: &HashMap<ExtensionId, &DependencyNode>,
        visited: &mut HashSet<ExtensionId>,
        visiting: &mut HashSet<ExtensionId>,
        order: &mut Vec<ExtensionId>,
    ) -> Result<(), ExtensionError> {
        if visiting.contains(current) {
            return Err(ExtensionError::CyclicDependency(format!(
                "Circular dependency involving '{}'",
                current
            )));
        }

        if !visited.contains(current) {
            visiting.insert(current.clone());

            if let Some(node) = node_map.get(current) {
                for dep in &node.dependencies {
                    if node_map.contains_key(&dep.extension_id) {
                        Self::visit(&dep.extension_id, node_map, visited, visiting, order)?;
                    } else if !dep.optional {
                        return Err(ExtensionError::DependencyResolutionFailed(format!(
                            "Missing required dependency '{}' for extension '{}'",
                            dep.extension_id, current
                        )));
                    }
                }
            }

            visiting.remove(current);
            visited.insert(current.clone());
            order.push(current.clone());
        }

        Ok(())
    }
}
