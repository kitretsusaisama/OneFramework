//! Tests for Deterministic Topological Dependency Resolution (P18.8).

use control::extension::{DependencyNode, DependencyResolver};
use kernel::extension::{ExtensionDependency, ExtensionId, ExtensionVersion};

#[test]
fn test_dependency_resolution_and_cycle_rejection() {
    let ext_a = ExtensionId::new("ext.a").unwrap();
    let ext_b = ExtensionId::new("ext.b").unwrap();
    let ext_c = ExtensionId::new("ext.c").unwrap();

    let v1 = ExtensionVersion::new(1, 0, 0);

    // Linear chain: C depends on B, B depends on A, A has no deps
    let node_a = DependencyNode {
        extension_id: ext_a.clone(),
        version: v1,
        dependencies: vec![],
    };
    let node_b = DependencyNode {
        extension_id: ext_b.clone(),
        version: v1,
        dependencies: vec![ExtensionDependency::required(ext_a.clone(), "^1.0.0")],
    };
    let node_c = DependencyNode {
        extension_id: ext_c.clone(),
        version: v1,
        dependencies: vec![ExtensionDependency::required(ext_b.clone(), "^1.0.0")],
    };

    let order = DependencyResolver::resolve(&[node_c, node_a, node_b]).expect("resolves cleanly");
    assert_eq!(order, vec![ext_a.clone(), ext_b.clone(), ext_c.clone()]);

    // Circular dependency: X depends on Y, Y depends on X -> MUST FAIL CLOSED
    let ext_x = ExtensionId::new("ext.x").unwrap();
    let ext_y = ExtensionId::new("ext.y").unwrap();

    let node_x = DependencyNode {
        extension_id: ext_x.clone(),
        version: v1,
        dependencies: vec![ExtensionDependency::required(ext_y.clone(), "^1.0.0")],
    };
    let node_y = DependencyNode {
        extension_id: ext_y.clone(),
        version: v1,
        dependencies: vec![ExtensionDependency::required(ext_x.clone(), "^1.0.0")],
    };

    let cycle_result = DependencyResolver::resolve(&[node_x, node_y]);
    assert!(cycle_result.is_err());
    assert!(cycle_result
        .unwrap_err()
        .to_string()
        .contains("Circular dependency"));
}
