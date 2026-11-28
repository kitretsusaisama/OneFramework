use control::infrastructure::{
    MigrationPhase, StorageClassKind, StoragePortabilityCoordinator, StoragePortabilitySpec,
};
use kernel::infra::{InfrastructureError, ProviderId};

#[test]
fn test_storage_portability_migration_and_cutover_integrity() {
    let coordinator = StoragePortabilityCoordinator::new();

    let source_checksum = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let spec = StoragePortabilitySpec {
        volume_id: "vol-analytics-db".to_string(),
        storage_class: StorageClassKind::Block,
        source_provider: ProviderId::bare_metal(),
        target_provider: ProviderId::kubernetes(),
        source_checksum_sha256: source_checksum.to_string(),
        size_bytes: 100 * 1024 * 1024 * 1024, // 100 GB
    };

    // 1. Initiate migration
    let migration_id = coordinator.initiate_migration(spec);
    assert_eq!(
        coordinator.get_phase(&migration_id),
        Some(MigrationPhase::Synchronizing)
    );

    // 2. Premature cutover rejected fail-closed
    let premature_cutover = coordinator.commit_cutover(&migration_id);
    match premature_cutover {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("Cannot cut over migration"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // 3. Corrupted target data fails integrity verification
    let corrupted_checksum = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";
    let corrupt_res = coordinator.verify_integrity(&migration_id, corrupted_checksum);
    match corrupt_res {
        Err(InfrastructureError::ProvisioningFailed { reason }) => {
            assert!(reason.contains("integrity verification failed"));
        }
        other => panic!("Expected ProvisioningFailed, got {:?}", other),
    }
    assert!(matches!(
        coordinator.get_phase(&migration_id),
        Some(MigrationPhase::RolledBack { .. })
    ));

    // 4. Valid migration with matching checksum
    let spec2 = StoragePortabilitySpec {
        volume_id: "vol-customer-docs".to_string(),
        storage_class: StorageClassKind::Object,
        source_provider: ProviderId::aws(),
        target_provider: ProviderId::bare_metal(),
        source_checksum_sha256: source_checksum.to_string(),
        size_bytes: 10 * 1024 * 1024 * 1024,
    };
    let migration_id2 = coordinator.initiate_migration(spec2);

    assert!(coordinator
        .verify_integrity(&migration_id2, source_checksum)
        .is_ok());
    assert_eq!(
        coordinator.get_phase(&migration_id2),
        Some(MigrationPhase::IntegrityVerified)
    );

    // 5. Commit cutover succeeds
    assert!(coordinator.commit_cutover(&migration_id2).is_ok());
    assert_eq!(
        coordinator.get_phase(&migration_id2),
        Some(MigrationPhase::CutoverComplete)
    );
}
