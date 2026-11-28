//! Tests for Security Intelligence, Measurable Revocation and Quarantine (P18.13).

use control::extension::ExtensionRevocationCoordinator;
use kernel::extension::ExtensionId;

#[test]
fn test_extension_quarantine_and_revocation_sequence() {
    let mut coordinator = ExtensionRevocationCoordinator::new();
    let ext_id = ExtensionId::new("kelson.vulnerable.connector").unwrap();

    // Initial eligibility: Allowed
    assert!(coordinator.verify_execution_eligibility(&ext_id).is_ok());
    assert_eq!(coordinator.sequence_id(), 0);

    // Emergency quarantine triggered
    coordinator.quarantine_extension(ext_id.clone(), "Critical zero-day reported in upstream SDK");
    assert_eq!(coordinator.sequence_id(), 1);

    // Subsequent execution MUST fail closed immediately
    let check = coordinator.verify_execution_eligibility(&ext_id);
    assert!(check.is_err());
    let err_msg = check.unwrap_err().to_string();
    assert!(err_msg.contains("active emergency quarantine"));
}
