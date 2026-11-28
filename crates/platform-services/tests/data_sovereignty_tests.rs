//! Tests for Data Sovereignty, Jurisdiction Boundaries & Spill Security (P17.14).

use kernel::infra::Jurisdiction;
use platform_services::data::{DataSovereigntyGovernor, DataSovereigntyPolicy};

#[test]
fn test_sovereignty_governor_cross_border_rejection() {
    let mut governor = DataSovereigntyGovernor::new();

    // EU GDPR pinned dataset without cross-border permission
    governor.add_policy(DataSovereigntyPolicy {
        dataset_name: "eu_banking_records".to_string(),
        primary_jurisdiction: Jurisdiction::EuGdpr,
        allow_cross_border_analytics: false,
        require_spill_encryption: true,
    });

    // Transfer within same jurisdiction is allowed
    assert!(governor
        .validate_data_transfer("eu_banking_records", &Jurisdiction::EuGdpr)
        .is_ok());

    // Transfer to foreign jurisdiction (e.g. US_FEDRAMP) is rejected fail-closed
    let result = governor.validate_data_transfer("eu_banking_records", &Jurisdiction::UsFedramp);
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("Cross-border transfer rejected"));

    // Spill file encryption check
    assert!(governor.requires_spill_encryption("eu_banking_records"));
}
