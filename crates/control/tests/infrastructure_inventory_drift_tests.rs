use control::infrastructure::{
    DesiredResource, InfrastructureInventory, ObservedResource, ResourceDriftKind,
};
use kernel::infra::{ClusterId, ProviderId};

#[test]
fn test_infrastructure_inventory_and_drift_classification() {
    let inventory = InfrastructureInventory::new();
    let cluster = ClusterId::new("k8s-cluster-eu-west");
    let provider = ProviderId::kubernetes();

    let now_epoch_ms = 1_700_000_000;
    let heartbeat_threshold_ms = 30_000; // 30s threshold

    // 1. InSync resource
    inventory.set_desired(DesiredResource {
        resource_id: "res-sync-01".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 4,
        memory_mb: 8192,
        network_isolated: true,
        version: 1,
    });
    inventory.record_observed(ObservedResource {
        resource_id: "res-sync-01".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 4,
        memory_mb: 8192,
        network_isolated: true,
        status: "Running".to_string(),
        last_heartbeat_epoch_ms: now_epoch_ms - 5_000, // 5s ago (fresh)
    });

    // 2. Missing resource (desired without observed)
    inventory.set_desired(DesiredResource {
        resource_id: "res-missing-02".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 2,
        memory_mb: 4096,
        network_isolated: true,
        version: 1,
    });

    // 3. Orphaned resource (observed without desired)
    inventory.record_observed(ObservedResource {
        resource_id: "res-orphan-03".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 1,
        memory_mb: 2048,
        network_isolated: false,
        status: "Running".to_string(),
        last_heartbeat_epoch_ms: now_epoch_ms - 10_000,
    });

    // 4. Configuration drift (CPU mismatch)
    inventory.set_desired(DesiredResource {
        resource_id: "res-drift-04".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 8,
        memory_mb: 16384,
        network_isolated: true,
        version: 2,
    });
    inventory.record_observed(ObservedResource {
        resource_id: "res-drift-04".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 4, // drifted down to 4
        memory_mb: 16384,
        network_isolated: true,
        status: "Running".to_string(),
        last_heartbeat_epoch_ms: now_epoch_ms - 2_000,
    });

    // 5. Stale heartbeat (last seen 45s ago > 30s threshold)
    inventory.set_desired(DesiredResource {
        resource_id: "res-stale-05".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 2,
        memory_mb: 4096,
        network_isolated: true,
        version: 1,
    });
    inventory.record_observed(ObservedResource {
        resource_id: "res-stale-05".to_string(),
        provider_id: provider.clone(),
        cluster_id: cluster.clone(),
        cpu_cores: 2,
        memory_mb: 4096,
        network_isolated: true,
        status: "Running".to_string(),
        last_heartbeat_epoch_ms: now_epoch_ms - 45_000,
    });

    // Run drift detection
    let drifts = inventory.detect_drift(now_epoch_ms, heartbeat_threshold_ms);
    assert_eq!(drifts.len(), 5);

    for report in drifts {
        match report.resource_id.as_str() {
            "res-sync-01" => assert_eq!(report.drift_kind, ResourceDriftKind::InSync),
            "res-missing-02" => match report.drift_kind {
                ResourceDriftKind::Missing {
                    desired_cpu,
                    desired_memory,
                } => {
                    assert_eq!(desired_cpu, 2);
                    assert_eq!(desired_memory, 4096);
                }
                other => panic!("Expected Missing, got {:?}", other),
            },
            "res-orphan-03" => match report.drift_kind {
                ResourceDriftKind::Orphaned { observed_status } => {
                    assert_eq!(observed_status, "Running");
                }
                other => panic!("Expected Orphaned, got {:?}", other),
            },
            "res-drift-04" => match report.drift_kind {
                ResourceDriftKind::ConfigurationDrift {
                    field,
                    desired,
                    observed,
                } => {
                    assert_eq!(field, "cpu_cores");
                    assert_eq!(desired, "8");
                    assert_eq!(observed, "4");
                }
                other => panic!("Expected ConfigurationDrift, got {:?}", other),
            },
            "res-stale-05" => match report.drift_kind {
                ResourceDriftKind::StaleHeartbeat {
                    last_seen_epoch_ms: seen,
                    threshold_ms,
                } => {
                    assert_eq!(seen, now_epoch_ms - 45_000);
                    assert_eq!(threshold_ms, 30_000);
                }
                other => panic!("Expected StaleHeartbeat, got {:?}", other),
            },
            other => panic!("Unexpected resource_id: {}", other),
        }
    }
}
