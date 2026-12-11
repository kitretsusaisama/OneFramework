//! Five typed delta graphs + explainable minimum-safe-work planner (`P8.3.1`).
//!
//! Cargo remains the sole build authority (`Doc2 §19`): the planner emits
//! Cargo invocations and explanations, never its own compile orchestration.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// 1. Compile Graph (`P8.3.1a`): Cargo-visible inputs per workspace member.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileNode {
    pub crate_name: String,
    pub src_digest: String,
    pub features: Vec<String>,
    /// Local workspace package dependencies. A changed dependency dirties its
    /// reverse dependency closure, not only the package named by the edit.
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// True when build inputs cannot be exhaustively fingerprinted.
    pub opaque: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileGraph {
    pub schema_version: u32,
    pub nodes: BTreeMap<String, CompileNode>,
}

/// 2. Domain Graph (`P8.3.1c`): bounded contexts, ports, owned tables.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainGraph {
    pub schema_version: u32,
    pub contexts: BTreeMap<String, Vec<String>>,
}

/// 3. Runtime Graph (`P8.3.1c`): serializable runtime snapshot revisions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeGraph {
    pub schema_version: u32,
    pub config_rev: u64,
    pub route_rev: u64,
    pub policy_rev: u64,
}

/// 4. Compatibility Graph (`P8.3.1c`): adapter/envelope/ABI versions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityGraph {
    pub schema_version: u32,
    pub module_abi: u32,
    pub adapters: BTreeMap<String, String>,
}

/// 5. Deployment Graph (`P8.3.1c`): artifact/process/cohort topology.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploymentGraph {
    pub schema_version: u32,
    pub topology: String,
    pub cohorts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeltaAction {
    RuntimePublishOnly,
    CargoCheckSubset,
    CargoBuildFullClosure,
    NoOp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaStep {
    pub target: String,
    pub scheduled: bool,
    pub action: DeltaAction,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaPlan {
    pub steps: Vec<DeltaStep>,
    pub cargo_invocations: Vec<String>,
}

/// Explainable delta planner (`P8.3.1b`, `MNC-P8-3`).
pub fn plan_delta(from: &CompileGraph, to: &CompileGraph) -> DeltaPlan {
    let mut all_names = BTreeSet::new();
    all_names.extend(from.nodes.keys().cloned());
    all_names.extend(to.nodes.keys().cloned());

    // Either side being malformed or opaque means the planner cannot prove a
    // minimum-safe subset. Opaque includes build scripts, untracked path inputs,
    // proc macros and compile-time file/environment reads: an external input can
    // change without changing this graph's recorded digest. Therefore even an
    // otherwise empty diff must take the conservative workspace build path.
    let graph_evidence_complete = compile_graph_is_closed(from) && compile_graph_is_closed(to);
    let has_opaque_inputs =
        from.nodes.values().any(|node| node.opaque) || to.nodes.values().any(|node| node.opaque);

    // First identify direct changes, including feature and dependency-edge
    // changes. Package addition/removal is a workspace-graph mutation and is
    // conservatively escalated to a full build.
    let mut dirty = BTreeSet::new();
    let mut force_full = from.schema_version != to.schema_version
        || to.schema_version != 2
        || !graph_evidence_complete
        || has_opaque_inputs;
    for name in &all_names {
        match (from.nodes.get(name), to.nodes.get(name)) {
            (Some(before), Some(after)) if before == after => {}
            (Some(_), Some(_)) => {
                dirty.insert(name.clone());
            }
            _ => {
                dirty.insert(name.clone());
                force_full = true;
            }
        }
    }

    // A malformed/incomplete candidate graph cannot justify a subset build.
    for (name, node) in &to.nodes {
        if name != &node.crate_name
            || node
                .dependencies
                .iter()
                .any(|dependency| !to.nodes.contains_key(dependency))
        {
            force_full = true;
        }
    }

    // Reverse dependency closure: when a local library changes, every local
    // consumer may need a new metadata/build result. Build against candidate
    // topology; if the candidate removed a consumer, the full build is already
    // selected above.
    let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (consumer, node) in &to.nodes {
        for dependency in &node.dependencies {
            reverse
                .entry(dependency.clone())
                .or_default()
                .insert(consumer.clone());
        }
    }
    let mut queue: Vec<String> = dirty.iter().cloned().collect();
    while let Some(changed) = queue.pop() {
        if let Some(consumers) = reverse.get(&changed) {
            for consumer in consumers {
                if dirty.insert(consumer.clone()) {
                    queue.push(consumer.clone());
                }
            }
        }
    }

    // This per-node check is retained as a defensive assertion for callers
    // constructing partially populated plans; any opaque graph already forces
    // full fallback above, including when no direct node appears dirty.
    for name in &dirty {
        if to.nodes.get(name).is_some_and(|node| node.opaque) {
            force_full = true;
        }
    }
    if force_full {
        dirty.extend(all_names.iter().cloned());
    }

    let steps = all_names
        .into_iter()
        .map(|name| {
            let changed = dirty.contains(&name);
            let opaque = to.nodes.get(&name).is_some_and(|node| node.opaque);
            let action = if !changed {
                DeltaAction::NoOp
            } else if force_full || opaque {
                DeltaAction::CargoBuildFullClosure
            } else {
                DeltaAction::CargoCheckSubset
            };
            let reason = if !changed {
                "skipped: compile-graph fingerprint and dependency closure unchanged".into()
            } else if force_full || opaque {
                "scheduled conservative full-closure build: workspace graph changed or an affected node has opaque build inputs".into()
            } else {
                "scheduled subset check: direct inputs or reverse dependency closure changed".into()
            };
            DeltaStep {
                target: name,
                scheduled: changed,
                action,
                reason,
            }
        })
        .collect();

    let cargo_invocations = if force_full {
        vec!["cargo build --workspace".to_string()]
    } else if !dirty.is_empty() {
        let flags: Vec<String> = dirty
            .into_iter()
            .map(|crate_name| format!("-p {crate_name}"))
            .collect();
        vec![format!("cargo check {}", flags.join(" "))]
    } else {
        Vec::new()
    };

    DeltaPlan {
        steps,
        cargo_invocations,
    }
}

/// Verifies graph identity, dependency closure, duplicate edges and acyclicity.
/// Invalid historical *or* candidate metadata cannot justify a subset build.
fn compile_graph_is_closed(graph: &CompileGraph) -> bool {
    if graph.schema_version != 2 || graph.nodes.is_empty() {
        return false;
    }
    let mut indegree = BTreeMap::<String, usize>::new();
    let mut reverse = BTreeMap::<String, Vec<String>>::new();
    for (key, node) in &graph.nodes {
        if key.is_empty() || key != &node.crate_name {
            return false;
        }
        indegree.insert(key.clone(), 0);
    }
    for (consumer, node) in &graph.nodes {
        let mut unique = BTreeSet::new();
        for dependency in &node.dependencies {
            if !unique.insert(dependency) || !graph.nodes.contains_key(dependency) {
                return false;
            }
            *indegree.entry(consumer.clone()).or_default() += 1;
            reverse
                .entry(dependency.clone())
                .or_default()
                .push(consumer.clone());
        }
    }
    let mut ready: Vec<String> = indegree
        .iter()
        .filter_map(|(name, degree)| (*degree == 0).then_some(name.clone()))
        .collect();
    let mut visited = 0usize;
    while let Some(name) = ready.pop() {
        visited += 1;
        if let Some(consumers) = reverse.get(&name) {
            for consumer in consumers {
                let Some(degree) = indegree.get_mut(consumer) else {
                    return false;
                };
                if *degree == 0 {
                    return false;
                }
                *degree -= 1;
                if *degree == 0 {
                    ready.push(consumer.clone());
                }
            }
        }
    }
    visited == graph.nodes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_delta_is_noop_and_opaque_node_forces_conservative_rebuild() {
        let mut g = CompileGraph {
            schema_version: 2,
            nodes: BTreeMap::new(),
        };
        g.nodes.insert(
            "eghil-core".into(),
            CompileNode {
                crate_name: "eghil-core".into(),
                src_digest: "abc".into(),
                features: vec![],
                dependencies: vec![],
                opaque: false,
            },
        );
        let noop = plan_delta(&g, &g);
        assert!(noop.cargo_invocations.is_empty());
        assert!(!noop.steps[0].scheduled);

        let mut g_opaque = g.clone();
        g_opaque.nodes.get_mut("eghil-core").unwrap().opaque = true;
        let full = plan_delta(&g, &g_opaque);
        assert_eq!(full.cargo_invocations, vec!["cargo build --workspace"]);
        assert!(full.steps[0].scheduled);
    }
    #[test]
    fn schema_mismatch_forces_full_workspace_build_and_schedules_every_node() {
        let node = |name: &str| CompileNode {
            crate_name: name.into(),
            src_digest: "unchanged".into(),
            features: vec![],
            dependencies: vec![],
            opaque: false,
        };
        let from = CompileGraph {
            schema_version: 1,
            nodes: BTreeMap::from([("a".into(), node("a")), ("b".into(), node("b"))]),
        };
        let to = CompileGraph {
            schema_version: 2,
            nodes: from.nodes.clone(),
        };
        let plan = plan_delta(&from, &to);
        assert_eq!(plan.cargo_invocations, vec!["cargo build --workspace"]);
        assert!(plan.steps.iter().all(|step| step.scheduled));
    }

    #[test]
    fn a_changed_dependency_dirties_its_transitive_consumers() {
        let node = |name: &str, digest: &str, dependencies: Vec<&str>| CompileNode {
            crate_name: name.into(),
            src_digest: digest.into(),
            features: vec![],
            dependencies: dependencies.into_iter().map(str::to_string).collect(),
            opaque: false,
        };
        let from = CompileGraph {
            schema_version: 2,
            nodes: BTreeMap::from([
                ("kernel".into(), node("kernel", "v1", vec![])),
                ("runtime".into(), node("runtime", "same", vec!["kernel"])),
                (
                    "application".into(),
                    node("application", "same", vec!["runtime"]),
                ),
            ]),
        };
        let mut to = from.clone();
        to.nodes.get_mut("kernel").unwrap().src_digest = "v2".into();
        let plan = plan_delta(&from, &to);
        let scheduled: BTreeSet<_> = plan
            .steps
            .iter()
            .filter(|step| step.scheduled)
            .map(|step| step.target.as_str())
            .collect();
        assert_eq!(
            scheduled,
            BTreeSet::from(["kernel", "runtime", "application"])
        );
        assert!(plan.cargo_invocations[0].contains("-p kernel"));
        assert!(plan.cargo_invocations[0].contains("-p runtime"));
        assert!(plan.cargo_invocations[0].contains("-p application"));
    }

    #[test]
    fn opaque_inputs_force_full_workspace_build_even_when_fingerprints_match() {
        let node = CompileNode {
            crate_name: "opaque".into(),
            src_digest: "same-digest".into(),
            features: vec![],
            dependencies: vec![],
            opaque: true,
        };
        let graph = CompileGraph {
            schema_version: 2,
            nodes: BTreeMap::from([("opaque".into(), node)]),
        };
        let plan = plan_delta(&graph, &graph);
        assert_eq!(plan.cargo_invocations, vec!["cargo build --workspace"]);
        assert!(plan.steps.iter().all(|step| step.scheduled));
    }

    #[test]
    fn malformed_baseline_graph_forces_full_workspace_build() {
        let node = CompileNode {
            crate_name: "a".into(),
            src_digest: "same".into(),
            features: vec![],
            dependencies: vec!["missing".into()],
            opaque: false,
        };
        let from = CompileGraph {
            schema_version: 2,
            nodes: BTreeMap::from([("a".into(), node.clone())]),
        };
        let to = CompileGraph {
            schema_version: 2,
            nodes: BTreeMap::from([(
                "a".into(),
                CompileNode {
                    dependencies: vec![],
                    ..node
                },
            )]),
        };
        let plan = plan_delta(&from, &to);
        assert_eq!(plan.cargo_invocations, vec!["cargo build --workspace"]);
    }

    #[test]
    fn cyclic_compile_graph_forces_full_workspace_build() {
        let node = |name: &str, dependency: &str| CompileNode {
            crate_name: name.into(),
            src_digest: "same".into(),
            features: vec![],
            dependencies: vec![dependency.into()],
            opaque: false,
        };
        let graph = CompileGraph {
            schema_version: 2,
            nodes: BTreeMap::from([("a".into(), node("a", "b")), ("b".into(), node("b", "a"))]),
        };
        let plan = plan_delta(&graph, &graph);
        assert_eq!(plan.cargo_invocations, vec!["cargo build --workspace"]);
    }
}
