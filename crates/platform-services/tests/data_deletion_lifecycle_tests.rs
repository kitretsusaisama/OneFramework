//! Tests for Data Lifecycle, Legal Hold & Multi-Target Deletion Propagation (P17.15).

use platform_services::data::{DeletionPropagationCoordinator, GovernedStoreTarget, LegalHold};

#[test]
fn test_deletion_propagation_and_legal_hold_enforcement() {
    let mut coordinator = DeletionPropagationCoordinator::new();

    let targets = vec![
        GovernedStoreTarget::PrimaryDatabase,
        GovernedStoreTarget::SearchIndex,
        GovernedStoreTarget::VectorStore,
    ];

    // 1. Normal unconstrained deletion propagates cleanly
    let deleted_count = coordinator
        .propagate_deletion("cust-record-404", &targets)
        .expect("deletion propagates");
    assert_eq!(deleted_count, 3);
    assert!(
        coordinator.is_deleted_in_store(&GovernedStoreTarget::PrimaryDatabase, "cust-record-404")
    );
    assert!(coordinator.is_deleted_in_store(&GovernedStoreTarget::SearchIndex, "cust-record-404"));
    assert!(coordinator.is_deleted_in_store(&GovernedStoreTarget::VectorStore, "cust-record-404"));

    // 2. Resource placed under legal hold
    coordinator.apply_legal_hold(LegalHold {
        hold_id: "HOLD-2026-SEC-09".to_string(),
        target_resource: "cust-record-777".to_string(),
        reason: "Active regulatory inquiry".to_string(),
        active: true,
    });

    // 3. Deletion attempt on legal hold MUST fail closed
    let blocked_result = coordinator.propagate_deletion("cust-record-777", &targets);
    assert!(blocked_result.is_err());
    let err_msg = blocked_result.unwrap_err().to_string();
    assert!(
        err_msg.contains("Deletion blocked: Resource 'cust-record-777' is under active legal hold")
    );

    // 4. Release legal hold and retry -> succeeds
    coordinator.release_legal_hold("cust-record-777");
    let after_release = coordinator
        .propagate_deletion("cust-record-777", &targets)
        .expect("deletion allowed after hold release");
    assert_eq!(after_release, 3);
}
