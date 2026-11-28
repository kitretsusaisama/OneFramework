use control::infrastructure::{
    NetworkSecurityFabric, StorageClassKind, StoragePortabilityCoordinator, StoragePortabilitySpec,
    ZeroTrustInfrastructureSecurity,
};
use kernel::infra::{InfrastructureError, ProviderId};

#[test]
fn test_adversarial_network_partition_and_default_deny_attack() {
    let fabric = NetworkSecurityFabric::new();

    // Adversary attempts unauthorized cross-tenant data access from external cluster
    let res = fabric.evaluate_traffic(
        "cluster-untrusted-east",
        "cluster-secure-core",
        "attacker-tenant",
        "victim-tenant",
        443,
    );
    match res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("Default-deny network policy"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // Adversary induces network partition between production clusters
    fabric.inject_partition("cluster-prod-a", "cluster-prod-b");
    let part_res = fabric.evaluate_traffic(
        "cluster-prod-a",
        "cluster-prod-b",
        "tenant-corp",
        "tenant-corp",
        80,
    );
    assert!(matches!(
        part_res,
        Err(InfrastructureError::ProviderUnavailable { .. })
    ));
}

#[test]
fn test_adversarial_storage_tampering_and_cutover_abort() {
    let coordinator = StoragePortabilityCoordinator::new();

    let genuine_checksum = "a665a45920422f9d417e4867efdc4fb8a04a1f3fff1fa07e998e86f7f7a27ae3";
    let spec = StoragePortabilitySpec {
        volume_id: "vol-financial-ledger".to_string(),
        storage_class: StorageClassKind::Block,
        source_provider: ProviderId::bare_metal(),
        target_provider: ProviderId::aws(),
        source_checksum_sha256: genuine_checksum.to_string(),
        size_bytes: 500 * 1024 * 1024 * 1024,
    };

    let migration_id = coordinator.initiate_migration(spec);

    // Attacker modifies bytes in transit, causing target checksum to differ
    let malicious_checksum = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
    let verify_res = coordinator.verify_integrity(&migration_id, malicious_checksum);

    match verify_res {
        Err(InfrastructureError::ProvisioningFailed { reason }) => {
            assert!(reason.contains("integrity verification failed"));
        }
        other => panic!("Expected ProvisioningFailed, got {:?}", other),
    }

    // Cutover is strictly prohibited after failed integrity check
    let cutover_res = coordinator.commit_cutover(&migration_id);
    assert!(matches!(
        cutover_res,
        Err(InfrastructureError::PermissionDenied { .. })
    ));
}

#[test]
fn test_adversarial_credential_revocation_race() {
    let security = ZeroTrustInfrastructureSecurity::new();
    let now = 1_700_000_000;

    let cred = security.issue_credential("agent-compromised-99", "workload-id", 3600_000, now);

    // Fast-fail emergency revocation
    security.revoke_credential("agent-compromised-99", "Compromised SSH key on host");

    // Replay attack with previously valid token
    let auth_res = security.authenticate("agent-compromised-99", &cred.token, now + 100);
    match auth_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("has been revoked"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }
}
