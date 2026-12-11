//! Architecture gate (11-SPEC §13 G07): this test fails CI if any crate in the
//! workspace violates the dependency matrix, the external-dependency budget, or
//! if a module manifest cannot compile into the platform graph.

use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn dependency_matrix_has_zero_violations() {
    let root = workspace_root();
    let violations = eghil_analyzer::analyze_workspace(&root);
    let report: Vec<String> = violations
        .iter()
        .map(|v| format!("{} {}: {}", v.code, v.member, v.message))
        .collect();
    assert!(
        violations.is_empty(),
        "architecture violations:\n{}",
        report.join("\n")
    );
}

#[test]
fn every_member_belongs_to_a_topology_class() {
    let root = workspace_root();
    // ADR 0024 §3: once a crate moves into a §3.4 group (`platform/`, …),
    // its folder no longer implies a class - the declaration in
    // `deps-policy.toml` is the source that has to survive. `resolved()`
    // is the declaration-first, folder-fallback answer the gate must use.
    let inventory = eghil_analyzer::class_inventory(&root).expect("class inventory");
    assert!(!inventory.is_empty(), "workspace has no members");
    for m in &inventory {
        assert!(
            m.resolved().is_some(),
            "member {} ({}) is outside the topology: no `class` in deps-policy.toml and no folder-derived class ({})",
            m.member,
            m.package,
            eghil_analyzer::Class::ALL
                .iter()
                .map(|class| class.as_str())
                .collect::<Vec<_>>()
                .join("/")
        );
    }
}

#[test]
fn platform_graph_compiles_from_manifests() {
    let root = workspace_root();
    // The real, shared discovery (layout walk + packages.toml index + root
    // route files) — the same function boot and `kelson graph` use, so a
    // divergence like F3 (the console missing 26a653a's dedupe) can no longer
    // hide behind a private copy that never runs the index pass.
    let manifests = eghil_registry::discover_manifests(&root).expect("discovers manifests");
    let graph = eghil_registry::PlatformGraph::compile(manifests)
        .unwrap_or_else(|v| panic!("graph violations: {v:?}"));
    // Foundation stage: graph must at least compile; modules arrive later.
    let _ = graph.modules.len();
}
