//! Tests for Canonical Extension Manifest and Validation Engine (P18.2).

use kernel::extension::{
    AbiVersion, ExtensionCapability, ExtensionDependency, ExtensionId, ExtensionManifestSpec,
    ExtensionVersion, ManifestValidator, PackageDigest, PublisherId,
};

#[test]
fn test_valid_manifest_validation() {
    let ext_id = ExtensionId::new("kelson.analytics.realtime").unwrap();
    let pub_id = PublisherId::new("pub_core_telemetry").unwrap();
    let digest = PackageDigest::new("sha256:0123456789abcdef0123456789abcdef").unwrap();

    let manifest = ExtensionManifestSpec::new(
        ext_id,
        "Realtime Analytics Extension",
        ExtensionVersion::new(1, 0, 0),
        pub_id,
        digest,
    )
    .with_capability(ExtensionCapability::DatabaseRead)
    .with_capability(ExtensionCapability::NetworkEgress {
        hosts: vec!["analytics.kelson.internal".to_string()],
    })
    .with_dependency(ExtensionDependency::required(
        ExtensionId::new("kelson.auth.jwt").unwrap(),
        "^1.0.0",
    ));

    assert!(ManifestValidator::validate(&manifest).is_ok());
}

#[test]
fn test_invalid_manifest_rejections() {
    let ext_id = ExtensionId::new("kelson.test.bad").unwrap();
    let pub_id = PublisherId::new("pub_test").unwrap();
    let digest = PackageDigest::new("sha256:0123456789abcdef0123456789abcdef").unwrap();

    // 1. Duplicate capability declaration
    let duplicate_cap = ExtensionManifestSpec::new(
        ext_id.clone(),
        "Bad Manifest",
        ExtensionVersion::new(1, 0, 0),
        pub_id.clone(),
        digest.clone(),
    )
    .with_capability(ExtensionCapability::DatabaseRead)
    .with_capability(ExtensionCapability::DatabaseRead);

    let err = ManifestValidator::validate(&duplicate_cap);
    assert!(err.is_err());
    assert!(err
        .unwrap_err()
        .to_string()
        .contains("Duplicate capability"));

    // 2. Unsupported ABI version
    let mut bad_abi = ExtensionManifestSpec::new(
        ext_id,
        "Bad ABI",
        ExtensionVersion::new(1, 0, 0),
        pub_id,
        digest,
    );
    bad_abi.target_abi = AbiVersion(999);

    let err_abi = ManifestValidator::validate(&bad_abi);
    assert!(err_abi.is_err());
    assert!(err_abi
        .unwrap_err()
        .to_string()
        .contains("Incompatible ABI"));
}
