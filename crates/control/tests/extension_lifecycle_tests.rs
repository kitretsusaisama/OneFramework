//! Tests for Extension Lifecycle State Transitions (P18.9).

use control::extension::ExtensionLifecycleManager;
use kernel::extension::{ExtensionId, ExtensionLifecycleState};

#[test]
fn test_extension_lifecycle_transitions() {
    let mut manager = ExtensionLifecycleManager::new();
    let ext_id = ExtensionId::new("kelson.analytics.realtime").unwrap();

    assert_eq!(manager.get_state(&ext_id), ExtensionLifecycleState::Draft);

    // Draft -> Staged -> Installed -> Activated
    assert!(manager
        .transition(&ext_id, ExtensionLifecycleState::Staged, "Package verified")
        .is_ok());
    assert!(manager
        .transition(
            &ext_id,
            ExtensionLifecycleState::Installed,
            "Installed to cluster"
        )
        .is_ok());
    assert!(manager
        .transition(
            &ext_id,
            ExtensionLifecycleState::Activated,
            "Activated by admin"
        )
        .is_ok());
    assert_eq!(
        manager.get_state(&ext_id),
        ExtensionLifecycleState::Activated
    );

    // Activated -> Suspended -> Activated
    assert!(manager
        .transition(&ext_id, ExtensionLifecycleState::Suspended, "Maintenance")
        .is_ok());
    assert!(manager
        .transition(&ext_id, ExtensionLifecycleState::Activated, "Resumed")
        .is_ok());

    // Emergency Quarantine -> Revoked -> Retired
    assert!(manager
        .transition(
            &ext_id,
            ExtensionLifecycleState::Quarantined,
            "Security alert"
        )
        .is_ok());
    assert!(manager
        .transition(&ext_id, ExtensionLifecycleState::Revoked, "Key compromised")
        .is_ok());
    assert!(manager
        .transition(&ext_id, ExtensionLifecycleState::Retired, "Archived")
        .is_ok());

    // Prohibited invalid transition (Retired -> Activated) MUST fail closed
    let bad_trans = manager.transition(
        &ext_id,
        ExtensionLifecycleState::Activated,
        "Invalid reactivate",
    );
    assert!(bad_trans.is_err());
    assert!(bad_trans
        .unwrap_err()
        .to_string()
        .contains("Invalid extension state transition"));
}
