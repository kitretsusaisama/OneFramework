//! Verification tests for KELSON application composition, manifests, and deterministic plans.
//! Governed by AGENTS.md, Gate RES-001, and Gate GEN-001.

use application::composition::composer::Composer;
use application::composition::dependency_resolver::DependencyResolver;
use application::manifest::dependency_manifest::DependencyManifest;
use application::manifest::{ApplicationManifest, ModuleManifest};
use kernel::error::ErrorCategory;

#[test]
fn test_deterministic_topological_sort() {
    // Auth depends on Core
    // Billing depends on Core and Auth
    // Reporting depends on Core
    let core = ModuleManifest {
        name: "core".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![],
        exported_capabilities: vec!["core.events".into()],
    };

    let auth = ModuleManifest {
        name: "auth".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![DependencyManifest::new("core", "1.0.0")],
        exported_capabilities: vec!["auth.tokens".into()],
    };

    let billing = ModuleManifest {
        name: "billing".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![
            DependencyManifest::new("core", "1.0.0"),
            DependencyManifest::new("auth", "1.0.0"),
        ],
        exported_capabilities: vec!["billing.invoices".into()],
    };

    let reporting = ModuleManifest {
        name: "reporting".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![DependencyManifest::new("core", "1.0.0")],
        exported_capabilities: vec!["reporting.exports".into()],
    };

    // Permutation 1
    let modules_order1 = vec![
        billing.clone(),
        reporting.clone(),
        auth.clone(),
        core.clone(),
    ];
    let sorted1 = DependencyResolver::topo_sort(&modules_order1).expect("sorts cleanly");

    // Permutation 2
    let modules_order2 = vec![
        core.clone(),
        auth.clone(),
        billing.clone(),
        reporting.clone(),
    ];
    let sorted2 = DependencyResolver::topo_sort(&modules_order2).expect("sorts cleanly");

    // Must be identical regardless of input permutation (GEN-001 / RES-001)
    assert_eq!(sorted1, sorted2);
    assert_eq!(sorted1[0], "core");
    // Between auth and reporting (both depend only on core), alphabetical order selects auth first
    assert_eq!(sorted1[1], "auth");
    assert_eq!(sorted1[2], "billing");
    assert_eq!(sorted1[3], "reporting");
}

#[test]
fn test_composer_deterministic_plan_and_digest() {
    let app_manifest = ApplicationManifest {
        name: "kelson-enterprise-app".into(),
        version: "2.0.0".into(),
        description: Some("Production SaaS Application".into()),
        modules: vec!["core".into(), "auth".into()],
    };

    let core = ModuleManifest {
        name: "core".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![],
        exported_capabilities: vec![],
    };

    let auth = ModuleManifest {
        name: "auth".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![DependencyManifest::new("core", "1.0.0")],
        exported_capabilities: vec![],
    };

    let plan1 = Composer::compose(&app_manifest, &[auth.clone(), core.clone()])
        .expect("composes successfully");
    let plan2 = Composer::compose(&app_manifest, &[core.clone(), auth.clone()])
        .expect("composes successfully");

    assert_eq!(plan1, plan2);

    let digest1 = plan1.digest().expect("computes digest");
    let digest2 = plan2.digest().expect("computes digest");

    assert_eq!(digest1, digest2);
    assert_eq!(digest1.to_hex(), digest2.to_hex());
}

#[test]
fn test_composer_rejects_missing_dependency() {
    let app_manifest = ApplicationManifest {
        name: "test-app".into(),
        version: "1.0.0".into(),
        description: None,
        modules: vec!["billing".into()],
    };

    let billing = ModuleManifest {
        name: "billing".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![DependencyManifest::new("missing-auth-module", "1.0.0")],
        exported_capabilities: vec![],
    };

    let err = Composer::compose(&app_manifest, &[billing]).unwrap_err();
    assert_eq!(err.category, ErrorCategory::NotFound);
    assert!(err.message.contains("missing-auth-module"));
}

#[test]
fn test_composer_rejects_cyclic_dependencies() {
    let app_manifest = ApplicationManifest {
        name: "test-app".into(),
        version: "1.0.0".into(),
        description: None,
        modules: vec!["a".into(), "b".into()],
    };

    let a = ModuleManifest {
        name: "a".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![DependencyManifest::new("b", "1.0.0")],
        exported_capabilities: vec![],
    };

    let b = ModuleManifest {
        name: "b".into(),
        version: "1.0.0".into(),
        description: None,
        dependencies: vec![DependencyManifest::new("a", "1.0.0")],
        exported_capabilities: vec![],
    };

    let err = Composer::compose(&app_manifest, &[a, b]).unwrap_err();
    assert_eq!(err.category, ErrorCategory::Conflict);
    assert!(err.message.contains("Cyclic dependency"));
}
