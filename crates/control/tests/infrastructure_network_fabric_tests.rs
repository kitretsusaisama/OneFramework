use control::infrastructure::{NetworkPolicyRule, NetworkSecurityFabric};
use kernel::infra::InfrastructureError;

#[test]
fn test_network_fabric_default_deny_and_partition_injection() {
    let fabric = NetworkSecurityFabric::new();

    let cluster_east = "cluster-aws-east";
    let cluster_west = "cluster-k8s-west";

    // 1. Intra-tenant communication allowed by default
    assert!(fabric
        .evaluate_traffic(
            cluster_east,
            cluster_west,
            "tenant-alpha",
            "tenant-alpha",
            8080
        )
        .is_ok());

    // 2. Cross-tenant communication rejected by default (Default-Deny)
    let cross_res = fabric.evaluate_traffic(
        cluster_east,
        cluster_west,
        "tenant-alpha",
        "tenant-beta",
        443,
    );
    match cross_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("Default-deny network policy"));
            assert!(reason.contains("tenant-alpha"));
            assert!(reason.contains("tenant-beta"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // 3. Explicit rule allows authorized cross-tenant communication
    fabric.add_rule(NetworkPolicyRule {
        rule_id: "rule-alpha-to-beta-auth".to_string(),
        source_tenant: "tenant-alpha".to_string(),
        destination_tenant: "tenant-beta".to_string(),
        port: 443,
        allowed: true,
    });

    assert!(fabric
        .evaluate_traffic(
            cluster_east,
            cluster_west,
            "tenant-alpha",
            "tenant-beta",
            443
        )
        .is_ok());

    // Still blocked on other ports (e.g. 8080)
    assert!(fabric
        .evaluate_traffic(
            cluster_east,
            cluster_west,
            "tenant-alpha",
            "tenant-beta",
            8080
        )
        .is_err());

    // 4. Injected network partition drops traffic fail-closed
    fabric.inject_partition(cluster_east, cluster_west);

    let part_res = fabric.evaluate_traffic(
        cluster_east,
        cluster_west,
        "tenant-alpha",
        "tenant-alpha",
        8080,
    );
    match part_res {
        Err(InfrastructureError::ProviderUnavailable { reason, .. }) => {
            assert!(reason.contains("Network partition active"));
        }
        other => panic!("Expected ProviderUnavailable, got {:?}", other),
    }
}
