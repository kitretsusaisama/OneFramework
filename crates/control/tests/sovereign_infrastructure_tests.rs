use control::infrastructure::{SovereigntyGovernor, SovereigntyPolicy};
use kernel::infra::{InfrastructureError, Jurisdiction};

#[test]
fn test_sovereign_data_residency_and_storage_locality() {
    let governor = SovereigntyGovernor::new();
    let tenant_id = "tenant-swiss-bank";

    governor.set_policy(SovereigntyPolicy {
        tenant_id: tenant_id.to_string(),
        mandated_jurisdiction: Jurisdiction::ChFinma,
        cross_border_export_prohibited: true,
        encryption_at_rest_required: true,
    });

    // 1. Workload locality check
    assert!(governor
        .validate_workload_locality(tenant_id, Jurisdiction::ChFinma, "w-core-ledger")
        .is_ok());

    // Residency violation: attempting to execute in EU or US fails fail-closed
    let eu_res =
        governor.validate_workload_locality(tenant_id, Jurisdiction::EuGdpr, "w-core-ledger");
    match eu_res {
        Err(InfrastructureError::ResidencyViolation {
            workload_id,
            required,
            attempted,
        }) => {
            assert_eq!(workload_id, "w-core-ledger");
            assert_eq!(required, Jurisdiction::ChFinma);
            assert_eq!(attempted, Jurisdiction::EuGdpr);
        }
        other => panic!("Expected ResidencyViolation, got {:?}", other),
    }

    // 2. Storage volume locality & encryption checks
    // Compliant: ChFinma + encrypted
    assert!(governor
        .validate_storage_locality(tenant_id, Jurisdiction::ChFinma, true)
        .is_ok());

    // Violation: ChFinma + UNENCRYPTED
    let unenc_res = governor.validate_storage_locality(tenant_id, Jurisdiction::ChFinma, false);
    match unenc_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("mandates encryption at rest"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // Violation: UsFedramp (even if encrypted)
    let foreign_res = governor.validate_storage_locality(tenant_id, Jurisdiction::UsFedramp, true);
    assert!(matches!(
        foreign_res,
        Err(InfrastructureError::ResidencyViolation { .. })
    ));
}
