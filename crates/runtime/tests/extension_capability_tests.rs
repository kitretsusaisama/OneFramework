//! Tests for HostCallMediator, Capability Boundary & Milestone 1 Vertical Slice (P18.6).

use kernel::extension::{ExtensionCapability, ExtensionId, ExtensionPermission, PermissionScope};
use kernel::identity::TenantId;
use runtime::wasm::host_call::HostCallMediator;

#[test]
fn test_milestone_1_vertical_slice_grant_execute_revoke_fail_closed() {
    let mut mediator = HostCallMediator::new();

    let tenant_alpha = TenantId::new();
    let tenant_beta = TenantId::new();
    let ext_id = ExtensionId::new("kelson.finance.tax_calculator").unwrap();

    // 1. Initial State: No capabilities granted -> Call MUST fail closed
    let initial_call = mediator.authorize_call(
        &ext_id,
        Some(&tenant_alpha),
        &ExtensionCapability::DatabaseRead,
    );
    assert!(initial_call.is_err());
    let err_msg = initial_call.unwrap_err().to_string();
    assert!(err_msg.contains("Permission denied"));

    // 2. Grant DatabaseRead capability specifically for tenant_alpha
    mediator.grant_permission(ExtensionPermission::new(
        ext_id.clone(),
        ExtensionCapability::DatabaseRead,
        PermissionScope::Tenant(tenant_alpha),
        true,
    ));

    // 3. Execution in tenant_alpha context -> SUCCEEDS
    assert!(mediator
        .authorize_call(
            &ext_id,
            Some(&tenant_alpha),
            &ExtensionCapability::DatabaseRead
        )
        .is_ok());

    // 4. Execution in tenant_beta context -> FAILS (Tenant isolation maintained!)
    let beta_call = mediator.authorize_call(
        &ext_id,
        Some(&tenant_beta),
        &ExtensionCapability::DatabaseRead,
    );
    assert!(beta_call.is_err());

    // 5. Host escape attempt (Path traversal in filesystem read) -> REJECTED as HostEscapeAttempt
    let escape_call = mediator.authorize_call(
        &ext_id,
        Some(&tenant_alpha),
        &ExtensionCapability::FilesystemRead {
            paths: vec!["../../etc/shadow".to_string()],
        },
    );
    assert!(escape_call.is_err());
    let escape_err = escape_call.unwrap_err().to_string();
    assert!(escape_err.contains("Path traversal or restricted system path detected"));

    // 6. Revoke permission for tenant_alpha -> SUBSEQUENT CALL MUST FAIL CLOSED IMMEDIATELY
    mediator.revoke_permission(
        &ext_id,
        &PermissionScope::Tenant(tenant_alpha),
        &ExtensionCapability::DatabaseRead,
    );

    let after_revocation = mediator.authorize_call(
        &ext_id,
        Some(&tenant_alpha),
        &ExtensionCapability::DatabaseRead,
    );
    assert!(after_revocation.is_err());
    let revoked_err = after_revocation.unwrap_err().to_string();
    assert!(revoked_err.contains("Permission denied"));
}
