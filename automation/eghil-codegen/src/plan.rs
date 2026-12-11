//! Application Plan loading from a workspace root (W12-W13 automation-plane
//! start).
//!
//! This is the single root-to-plan path: the same `discover_manifests` walk the
//! console and demo use, then `PlatformGraph::compile`, then the root
//! `middleware.toml` (or the builtin catalog), then the canonical
//! [`ApplicationPlan`]. No file is written and no second discovery rule is
//! introduced.
//!
//! This is a probe, not gate acceptance. `PLAN-001..003` remain `NOT RUN` until
//! commit-bound evidence exists.

use std::path::Path;

use eghil_registry::{
    discover_manifests, ApplicationPlan, GraphViolation, MiddlewareCatalog, PlatformGraph,
};

/// Load the canonical plan for one workspace root.
///
/// Discovery is fail-closed: a malformed manifest, a graph violation or a
/// malformed `middleware.toml` returns an error instead of a partial plan.
pub fn load_application_plan(root: &Path) -> Result<ApplicationPlan, String> {
    let manifests = discover_manifests(root)?;
    let graph = PlatformGraph::compile(manifests).map_err(format_violations)?;
    let catalog = MiddlewareCatalog::load(root)?;
    ApplicationPlan::from_graph(&graph, &catalog).map_err(format_violations)
}

fn format_violations(violations: Vec<GraphViolation>) -> String {
    if violations.is_empty() {
        return "graph compilation failed without a violation".to_string();
    }
    violations
        .into_iter()
        .map(|violation| format!("{}: {}", violation.code, violation.message))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use eghil_registry::APPLICATION_PLAN_SCHEMA;

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn fresh_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-plan-loader-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("applications")).expect("root creates");
        dir
    }

    fn write_module(root: &Path, name: &str, path: &str, operation: &str) {
        let dir = root.join("applications").join(name);
        std::fs::create_dir_all(&dir).expect("module dir creates");
        let manifest = format!(
            r#"
[module]
name = "{name}"
version = "0.1.0"
api = 1

[capabilities]
index = {{ profile = "READ" }}

[[routes]]
method = "GET"
path = "{path}"
operation = "{operation}"
"#
        );
        std::fs::write(dir.join("module.toml"), manifest).expect("manifest writes");
    }

    fn cleanup(root: &Path) {
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn loads_the_same_plan_from_the_same_root_twice() {
        let root = fresh_root("stable");
        write_module(&root, "alpha", "/api/v1/alpha", "index");

        let first = load_application_plan(&root).expect("plan loads");
        let second = load_application_plan(&root).expect("plan loads again");
        assert_eq!(first.canonical_bytes(), second.canonical_bytes());
        assert_eq!(first.hash(), second.hash());
        assert_eq!(first.schema, APPLICATION_PLAN_SCHEMA);
        assert_eq!(first.modules.len(), 1);
        assert_eq!(first.routes.len(), 1);

        cleanup(&root);
    }

    #[test]
    fn root_path_and_discovery_order_do_not_change_the_plan() {
        let first_root = fresh_root("order-a");
        write_module(&first_root, "alpha", "/api/v1/alpha", "index");
        write_module(&first_root, "beta", "/api/v1/beta", "index");

        let second_root = fresh_root("order-b");
        write_module(&second_root, "beta", "/api/v1/beta", "index");
        write_module(&second_root, "alpha", "/api/v1/alpha", "index");

        let first = load_application_plan(&first_root).expect("first plan loads");
        let second = load_application_plan(&second_root).expect("second plan loads");
        assert_eq!(first.canonical_bytes(), second.canonical_bytes());
        assert_eq!(first.hash(), second.hash());

        cleanup(&first_root);
        cleanup(&second_root);
    }

    #[test]
    fn a_malformed_manifest_refuses_the_plan() {
        let root = fresh_root("malformed");
        let dir = root.join("applications").join("broken");
        std::fs::create_dir_all(&dir).expect("module dir creates");
        std::fs::write(dir.join("module.toml"), "not = [").expect("manifest writes");

        let error = load_application_plan(&root).expect_err("malformed manifest refuses");
        assert!(error.contains("module.toml"), "{error}");

        cleanup(&root);
    }

    #[test]
    fn a_graph_violation_refuses_the_plan() {
        let root = fresh_root("violation");
        write_module(&root, "alpha", "/api/v1/alpha", "missing");

        let error = load_application_plan(&root).expect_err("graph violation refuses");
        assert!(error.contains("GRAPH-ROUTE-OP"), "{error}");

        cleanup(&root);
    }
}
