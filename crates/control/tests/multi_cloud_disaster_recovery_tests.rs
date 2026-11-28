use control::infrastructure::{
    DisasterRecoveryPlan, FailoverStatus, MultiCloudDisasterRecoveryCoordinator,
};
use kernel::infra::{InfrastructureError, ProviderId};

#[test]
fn test_multi_cloud_disaster_recovery_failover_and_rpo_enforcement() {
    let coordinator = MultiCloudDisasterRecoveryCoordinator::new();

    let plan_id = "dr-plan-eu-cloud-to-metal";
    let plan = DisasterRecoveryPlan {
        plan_id: plan_id.to_string(),
        primary_provider: ProviderId::aws(),
        dr_provider: ProviderId::bare_metal(),
        target_rpo_seconds: 15,
        target_rto_seconds: 60,
        dr_capacity_verified: true,
    };

    coordinator.register_plan(plan);

    // Initial status: ActiveOnPrimary
    assert_eq!(
        coordinator.get_status(plan_id),
        Some(FailoverStatus::ActiveOnPrimary)
    );

    // 1. RPO breach rejection (measured lag = 45s > 15s target RPO)
    let rpo_breach_res = coordinator.execute_failover(plan_id, 45, 1_700_000_100);
    match rpo_breach_res {
        Err(InfrastructureError::ProvisioningFailed { reason }) => {
            assert!(reason.contains("replication lag (45s) breaches target RPO (15s)"));
        }
        other => panic!("Expected ProvisioningFailed, got {:?}", other),
    }

    // 2. Successful failover when replication lag is compliant (5s <= 15s)
    let ok_res = coordinator.execute_failover(plan_id, 5, 1_700_000_200);
    assert!(ok_res.is_ok());

    match coordinator.get_status(plan_id) {
        Some(FailoverStatus::FailedOverToDr {
            dr_provider,
            actual_rpo_lag_seconds,
            ..
        }) => {
            assert_eq!(dr_provider, ProviderId::bare_metal());
            assert_eq!(actual_rpo_lag_seconds, 5);
        }
        other => panic!("Expected FailedOverToDr, got {:?}", other),
    }

    // 3. Unverified DR capacity rejection
    let unverified_plan_id = "dr-plan-unverified";
    coordinator.register_plan(DisasterRecoveryPlan {
        plan_id: unverified_plan_id.to_string(),
        primary_provider: ProviderId::kubernetes(),
        dr_provider: ProviderId::aws(),
        target_rpo_seconds: 30,
        target_rto_seconds: 120,
        dr_capacity_verified: false, // NOT VERIFIED
    });

    let unverified_res = coordinator.execute_failover(unverified_plan_id, 10, 1_700_000_300);
    match unverified_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("does not have pre-verified capacity headroom"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }
}
