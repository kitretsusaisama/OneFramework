//! Tests for Enterprise Extension Policy & Certification (P18.16).

use kernel::extension::{
    ExtensionId, ExtensionManifestSpec, ExtensionVersion, PackageDigest, PublisherId,
};
use platform_services::extension::{EnterpriseExtensionPolicy, ExtensionCertificationEngine};
use std::collections::HashSet;

#[test]
fn test_enterprise_extension_certification_policy() {
    let approved_pub = PublisherId::new("pub_verified_enterprise").unwrap();
    let untrusted_pub = PublisherId::new("pub_random_unverified").unwrap();

    let mut approved_publishers = HashSet::new();
    approved_publishers.insert(approved_pub.clone());

    let policy = EnterpriseExtensionPolicy {
        approved_publishers,
        max_allowed_cve_severity: "MEDIUM".to_string(),
        enforce_provenance: true,
    };

    let engine = ExtensionCertificationEngine::new(policy);

    let digest = PackageDigest::new("sha256:0123456789abcdef0123456789abcdef").unwrap();
    let valid_manifest = ExtensionManifestSpec::new(
        ExtensionId::new("kelson.finance.ledger").unwrap(),
        "Enterprise Ledger",
        ExtensionVersion::new(1, 0, 0),
        approved_pub,
        digest.clone(),
    );

    let cert = engine
        .certify_extension(&valid_manifest)
        .expect("certification granted");
    assert!(cert.as_str().starts_with("cert-"));

    // Untrusted publisher must fail certification
    let unapproved_manifest = ExtensionManifestSpec::new(
        ExtensionId::new("kelson.addon.crypto").unwrap(),
        "Crypto Addon",
        ExtensionVersion::new(1, 0, 0),
        untrusted_pub,
        digest,
    );
    let rejected = engine.certify_extension(&unapproved_manifest);
    assert!(rejected.is_err());
    assert!(rejected
        .unwrap_err()
        .to_string()
        .contains("is not in the enterprise approved"));
}
