use control::infrastructure::{
    EnvironmentBoundaryPolicy, HybridCloudCoordinator, HybridEnvironmentKind,
};
use kernel::infra::{InfrastructureError, ProviderId};

#[test]
fn test_hybrid_environment_governance_and_migration_isolation() {
    let coordinator = HybridCloudCoordinator::new();

    // 1. Register banking production environment: only BareMetal and Kubernetes allowed, cross-cloud migration prohibited
    coordinator.register_environment(EnvironmentBoundaryPolicy {
        environment_id: "banking-prod".to_string(),
        environment_kind: HybridEnvironmentKind::PrivateOnPrem {
            datacenter: "dc-zurich-01".to_string(),
            rack: "rack-a".to_string(),
        },
        allowed_providers: vec![ProviderId::bare_metal(), ProviderId::kubernetes()],
        cross_provider_migration_allowed: false,
        max_aggregate_cost_micros: 50_000_000,
    });

    // Valid intra-provider migration (BareMetal -> BareMetal)
    assert!(coordinator
        .validate_workload_migration(
            "banking-prod",
            &ProviderId::bare_metal(),
            &ProviderId::bare_metal()
        )
        .is_ok());

    // Disallowed target provider (Aws is not in allowed_providers)
    let aws_res = coordinator.validate_workload_migration(
        "banking-prod",
        &ProviderId::bare_metal(),
        &ProviderId::aws(),
    );
    match aws_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("not authorized for environment"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // Prohibited cross-provider migration (BareMetal -> Kubernetes, when cross_provider_migration_allowed is false)
    let k8s_res = coordinator.validate_workload_migration(
        "banking-prod",
        &ProviderId::bare_metal(),
        &ProviderId::kubernetes(),
    );
    match k8s_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("Cross-provider migration"));
            assert!(reason.contains("prohibited"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // 2. Register multi-cloud environment where cross-provider migration IS allowed
    coordinator.register_environment(EnvironmentBoundaryPolicy {
        environment_id: "analytics-hybrid".to_string(),
        environment_kind: HybridEnvironmentKind::PublicCloud {
            provider: ProviderId::aws(),
            account_id: "123456789012".to_string(),
        },
        allowed_providers: vec![ProviderId::aws(), ProviderId::kubernetes()],
        cross_provider_migration_allowed: true,
        max_aggregate_cost_micros: 100_000_000,
    });

    // Cross-provider migration succeeds when authorized
    assert!(coordinator
        .validate_workload_migration(
            "analytics-hybrid",
            &ProviderId::aws(),
            &ProviderId::kubernetes()
        )
        .is_ok());
}
