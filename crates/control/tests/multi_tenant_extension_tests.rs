//! Tests for Multi-Tenant Extension Governance, Allowlists & Capability Ceilings (P18.11).

use control::extension::{TenantExtensionGovernor, TenantExtensionPolicy};
use kernel::extension::{ExtensionCapability, ExtensionId};
use kernel::identity::TenantId;
use std::collections::HashSet;

#[test]
fn test_tenant_extension_allowlist_and_capability_ceilings() {
    let mut governor = TenantExtensionGovernor::new();
    let tenant = TenantId::new();

    let allowed_ext = ExtensionId::new("kelson.reporting.pdf").unwrap();
    let denylisted_ext = ExtensionId::new("kelson.untrusted.analytics").unwrap();
    let unlisted_ext = ExtensionId::new("kelson.custom.addon").unwrap();

    let mut allowlist = HashSet::new();
    allowlist.insert(allowed_ext.clone());

    let mut denylist = HashSet::new();
    denylist.insert(denylisted_ext.clone());

    // Ceiling: Only allow DatabaseRead, explicitly disallowing DatabaseWrite
    let mut capability_ceiling = HashSet::new();
    capability_ceiling.insert(ExtensionCapability::DatabaseRead);

    governor.set_policy(
        tenant,
        TenantExtensionPolicy {
            allowlist,
            denylist,
            capability_ceiling,
        },
    );

    // 1. Allowed extension with within-ceiling capability -> Allowed
    assert!(governor
        .authorize_tenant_extension(&tenant, &allowed_ext, &ExtensionCapability::DatabaseRead)
        .is_ok());

    // 2. Allowed extension requesting capability beyond ceiling (DatabaseWrite) -> Denied
    let write_denied = governor.authorize_tenant_extension(
        &tenant,
        &allowed_ext,
        &ExtensionCapability::DatabaseWrite,
    );
    assert!(write_denied.is_err());
    assert!(write_denied
        .unwrap_err()
        .to_string()
        .contains("exceeds maximum capability ceiling"));

    // 3. Denylisted extension -> Denied
    let denylist_err = governor.authorize_tenant_extension(
        &tenant,
        &denylisted_ext,
        &ExtensionCapability::DatabaseRead,
    );
    assert!(denylist_err.is_err());
    assert!(denylist_err
        .unwrap_err()
        .to_string()
        .contains("explicitly denylisted"));

    // 4. Unlisted extension when allowlist is populated -> Denied
    let unlisted_err = governor.authorize_tenant_extension(
        &tenant,
        &unlisted_ext,
        &ExtensionCapability::DatabaseRead,
    );
    assert!(unlisted_err.is_err());
    assert!(unlisted_err
        .unwrap_err()
        .to_string()
        .contains("is not in tenant"));
}
