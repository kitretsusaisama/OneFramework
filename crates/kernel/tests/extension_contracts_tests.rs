//! Tests for KELSON Extension Contracts & Domain Types (P18.1).

use kernel::extension::{
    ExtensionCapability, ExtensionError, ExtensionId, ExtensionLifecycleState,
    ExtensionPermission, ExtensionVersion, PackageDigest, PermissionScope, PublisherId,
};
use kernel::identity::TenantId;

#[test]
fn test_extension_identity_and_version_compatibility() {
    let ext_id = ExtensionId::new("kelson.connectors.salesforce").unwrap();
    assert_eq!(ext_id.as_str(), "kelson.connectors.salesforce");

    let pub_id = PublisherId::new("pub_enterprise_integrations").unwrap();
    assert_eq!(pub_id.as_str(), "pub_enterprise_integrations");

    let digest = PackageDigest::new("sha256:abcdef0123456789abcdef0123456789").unwrap();
    assert!(digest.as_str().starts_with("sha256:"));

    let v1_0 = ExtensionVersion::new(1, 0, 0);
    let v1_2 = ExtensionVersion::new(1, 2, 0);
    let v2_0 = ExtensionVersion::new(2, 0, 0);

    assert!(v1_2.is_compatible_with(&v1_0));
    assert!(!v1_0.is_compatible_with(&v1_2));
    assert!(!v2_0.is_compatible_with(&v1_0));
}

#[test]
fn test_extension_capabilities_and_scoped_permissions() {
    let tenant = TenantId::new();
    let ext_id = ExtensionId::new("kelson.db.query").unwrap();
    let perm = ExtensionPermission::new(
        ext_id,
        ExtensionCapability::DatabaseRead,
        PermissionScope::Tenant(tenant),
        true,
    );

    assert!(perm.granted);
    assert_eq!(perm.capability, ExtensionCapability::DatabaseRead);
    assert_eq!(perm.scope, PermissionScope::Tenant(tenant));

    let state = ExtensionLifecycleState::Activated;
    assert_eq!(state, ExtensionLifecycleState::Activated);

    let err = ExtensionError::PermissionDenied {
        capability: "DatabaseWrite".to_string(),
        reason: "Tenant has read-only policy".to_string(),
    };
    assert!(err.to_string().contains("Permission denied"));
}
