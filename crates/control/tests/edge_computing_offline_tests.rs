use control::infrastructure::{EdgeCoordinator, EdgeOfflineLease};
use kernel::infra::InfrastructureError;

#[test]
fn test_edge_offline_lease_and_quarantine_enforcement() {
    let coordinator = EdgeCoordinator::new();

    let lease_expiry_ms = 1_700_010_000;
    let node_id = "wind-turbine-edge-44";

    coordinator.register_node(EdgeOfflineLease {
        node_id: node_id.to_string(),
        granted_at_epoch_ms: 1_700_000_000,
        expires_at_epoch_ms: lease_expiry_ms,
        allowed_offline_operations: vec!["read_sensor".to_string(), "local_aggregate".to_string()],
    });

    // 1. Authorized offline execution within lease duration
    let valid_time_ms = 1_700_005_000;
    assert!(coordinator
        .validate_offline_execution(node_id, "read_sensor", valid_time_ms)
        .is_ok());

    // 2. Disallowed operation while offline
    let unauth_op =
        coordinator.validate_offline_execution(node_id, "remote_wire_transfer", valid_time_ms);
    match unauth_op {
        Err(InfrastructureError::UnsupportedCapability { operation, .. }) => {
            assert!(operation.contains("remote_wire_transfer"));
        }
        other => panic!("Expected UnsupportedCapability, got {:?}", other),
    }

    // 3. Expired offline lease fails fail-closed with StaleEdgeAuthority
    let expired_time_ms = 1_700_015_000;
    let stale_res = coordinator.validate_offline_execution(node_id, "read_sensor", expired_time_ms);
    match stale_res {
        Err(InfrastructureError::StaleEdgeAuthority {
            edge_node_id,
            lease_expired_at,
        }) => {
            assert_eq!(edge_node_id, node_id);
            assert_eq!(lease_expired_at, lease_expiry_ms);
        }
        other => panic!("Expected StaleEdgeAuthority, got {:?}", other),
    }

    // 4. Quarantine enforcement
    coordinator.quarantine_node(node_id, "Tamper alert detected on chassis");
    let quar_res = coordinator.validate_offline_execution(node_id, "read_sensor", valid_time_ms);
    match quar_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("quarantined"));
            assert!(reason.contains("Tamper alert"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // 5. Quarantined node cannot be reconciled upon reconnection
    let recon_err = coordinator
        .reconcile_reconnected_node(node_id, 15)
        .unwrap_err();
    assert!(matches!(
        recon_err,
        InfrastructureError::PermissionDenied { .. }
    ));

    // 6. Healthy node reconnection reconciliation succeeds
    let healthy_node_id = "solar-inverter-edge-02";
    coordinator.register_node(EdgeOfflineLease {
        node_id: healthy_node_id.to_string(),
        granted_at_epoch_ms: 1_700_000_000,
        expires_at_epoch_ms: lease_expiry_ms,
        allowed_offline_operations: vec!["read_sensor".to_string()],
    });

    let recon_msg = coordinator
        .reconcile_reconnected_node(healthy_node_id, 42)
        .unwrap();
    assert!(recon_msg.contains("reconciled 42 offline operations"));
}
