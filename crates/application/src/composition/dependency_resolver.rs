//! Resolves dependencies across modules and detects cycles deterministically.

use crate::manifest::ModuleManifest;
use kernel::error::AppError;
use std::collections::{BTreeMap, BTreeSet};

pub struct DependencyResolver;

impl DependencyResolver {
    /// Deterministically sorts modules in topological dependency order.
    /// In the presence of independent nodes, alphabetical order is preserved.
    pub fn topo_sort(modules: &[ModuleManifest]) -> Result<Vec<String>, AppError> {
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut in_degree: BTreeMap<&str, usize> = BTreeMap::new();
        let all_names: BTreeSet<&str> = modules.iter().map(|m| m.name.as_str()).collect();

        for m in modules {
            in_degree.entry(m.name.as_str()).or_insert(0);
            for dep in &m.dependencies {
                if all_names.contains(dep.name.as_str()) {
                    adj.entry(dep.name.as_str())
                        .or_default()
                        .push(m.name.as_str());
                    *in_degree.entry(m.name.as_str()).or_insert(0) += 1;
                }
            }
        }

        // Sort neighbor lists for determinism
        for neighbors in adj.values_mut() {
            neighbors.sort();
        }

        let mut queue: Vec<&str> = in_degree
            .iter()
            .filter(|&(_, &deg)| deg == 0)
            .map(|(&name, _)| name)
            .collect();
        queue.sort(); // Deterministic priority queue

        let mut sorted = Vec::new();

        while !queue.is_empty() {
            // Pop the smallest alphabetical candidate with in-degree 0
            let node = queue.remove(0);
            sorted.push(node.to_string());

            if let Some(neighbors) = adj.get(node) {
                for &neighbor in neighbors {
                    if let Some(deg) = in_degree.get_mut(neighbor) {
                        *deg -= 1;
                        if *deg == 0 {
                            queue.push(neighbor);
                            queue.sort();
                        }
                    }
                }
            }
        }

        if sorted.len() != modules.len() {
            return Err(AppError::conflict(
                "Cyclic dependency detected among modules",
            ));
        }

        Ok(sorted)
    }
}
