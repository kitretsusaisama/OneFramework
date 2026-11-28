//! Tests for Enterprise Extension Registry & Immutability (P18.7).

use control::extension::{EnterpriseExtensionRegistry, ExtensionPackage};
use kernel::extension::{
    ExtensionId, ExtensionManifestSpec, ExtensionVersion, PackageDigest, PublisherId,
};

#[test]
fn test_extension_registry_publication_and_immutability() {
    let mut registry = EnterpriseExtensionRegistry::new();

    let ext_id = ExtensionId::new("kelson.auth.saml").unwrap();
    let pub_id = PublisherId::new("pub_enterprise_security").unwrap();
    let version = ExtensionVersion::new(1, 0, 0);
    let digest = PackageDigest::new("sha256:0123456789abcdef0123456789abcdef").unwrap();

    let manifest = ExtensionManifestSpec::new(
        ext_id.clone(),
        "SAML Authentication Extension",
        version,
        pub_id.clone(),
        digest.clone(),
    );

    let pkg = ExtensionPackage::new(manifest, "sig_hex_123456", "key_rsa_01");
    assert!(registry.publish_package(pkg.clone()).is_ok());

    // 1. Fetch package successfully
    let fetched = registry.get_package(&ext_id, &version).unwrap();
    assert_eq!(fetched.manifest.name, "SAML Authentication Extension");

    // 2. Immutability violation: Publishing same version with different digest MUST FAIL
    let diff_digest = PackageDigest::new("sha256:fedcba9876543210fedcba9876543210").unwrap();
    let mut tampered_manifest = fetched.manifest.clone();
    tampered_manifest.package_digest = diff_digest;
    let tampered_pkg = ExtensionPackage::new(tampered_manifest, "sig_hex_999", "key_rsa_01");

    let err = registry.publish_package(tampered_pkg);
    assert!(err.is_err());
    assert!(err
        .unwrap_err()
        .to_string()
        .contains("Package immutability violation"));

    // 3. Revoked publisher rejection
    registry.revoke_publisher("pub_compromised", "Key compromised in incident INC-88");
    let compromised_manifest = ExtensionManifestSpec::new(
        ExtensionId::new("kelson.malicious").unwrap(),
        "Malicious",
        ExtensionVersion::new(1, 0, 0),
        PublisherId::new("pub_compromised").unwrap(),
        digest,
    );
    let compromised_pkg = ExtensionPackage::new(compromised_manifest, "sig_hex", "key_01");
    let err_revoked = registry.publish_package(compromised_pkg);
    assert!(err_revoked.is_err());
    assert!(err_revoked
        .unwrap_err()
        .to_string()
        .contains("Publisher is revoked"));
}
