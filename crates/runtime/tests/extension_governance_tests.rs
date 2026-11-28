//! Verification tests for Extension & Component Governance Lifecycle (Phase 7 - P7.4).
//!
//! Enforces:
//! - EXT-001: Cryptographic publisher verification.
//! - EXT-002: Key revocation lists and emergency extension quarantine.
//! - EXT-003: Strict declared-vs-granted capability enforcement (default-zero).
//! - EXT-004: ABI version compatibility validation.
//! - EXT-005: Content-digest integrity match between manifest and binary bytes.

use kernel::identity::TenantId;
use runtime::wasm::{
    ExtensionGovernanceEngine, ExtensionGovernanceError, ExtensionManifest,
    CURRENT_HOST_ABI_VERSION,
};
use std::collections::HashSet;

#[test]
fn test_p74_valid_extension_passes_verification() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("pub-acme-corp", "ed25519-public-key-xyz");

    let wasm_bytes = b"\x00asm\x01\x00\x00\x00"; // minimal valid wasm header
    let manifest = ExtensionManifest::new(
        "acme.rate_limiter",
        "ACME Rate Limiter",
        "1.0.0",
        "pub-acme-corp",
        CURRENT_HOST_ABI_VERSION,
        vec!["storage.blob_read".to_string()],
        wasm_bytes,
    );

    // Cryptographic signature verified true
    let validated = engine
        .validate_extension(&manifest, wasm_bytes, true)
        .expect("Valid signed extension matching ABI must pass verification");

    assert_eq!(validated.manifest.extension_id, "acme.rate_limiter");
    assert_eq!(validated.verified_at_abi, CURRENT_HOST_ABI_VERSION);

    // Context provisioning with tenant policy grant
    let tenant = TenantId::new();
    let mut tenant_grants = HashSet::new();
    tenant_grants.insert("storage.blob_read".to_string());

    let ctx = engine
        .prepare_guest_context(&validated, tenant, &tenant_grants)
        .expect("Guest context must be provisioned for authorized capabilities");

    assert!(ctx.check_capability("storage.blob_read").is_ok());
    assert!(ctx.check_capability("network.http_client").is_err());
}

#[test]
fn test_p74_untrusted_publisher_refused() {
    let engine = ExtensionGovernanceEngine::new(); // No publishers registered
    let wasm_bytes = b"\x00asm\x01\x00\x00\x00";

    let manifest = ExtensionManifest::new(
        "rogue.plugin",
        "Rogue Plugin",
        "1.0.0",
        "unknown-attacker-publisher",
        CURRENT_HOST_ABI_VERSION,
        vec![],
        wasm_bytes,
    );

    let err = engine
        .validate_extension(&manifest, wasm_bytes, true)
        .expect_err("Extension from untrusted publisher must be rejected");

    assert_eq!(
        err,
        ExtensionGovernanceError::UntrustedPublisher("unknown-attacker-publisher".to_string())
    );
}

#[test]
fn test_p74_invalid_signature_refused() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("pub-trusted", "ed25519-public-key-trusted");
    let wasm_bytes = b"\x00asm\x01\x00\x00\x00";

    let manifest = ExtensionManifest::new(
        "trusted.plugin",
        "Trusted Plugin",
        "1.0.0",
        "pub-trusted",
        CURRENT_HOST_ABI_VERSION,
        vec![],
        wasm_bytes,
    );

    // Signature verification fails
    let err = engine
        .validate_extension(&manifest, wasm_bytes, false)
        .expect_err("Extension with invalid signature must fail");

    assert_eq!(
        err,
        ExtensionGovernanceError::InvalidSignature("pub-trusted".to_string())
    );
}

#[test]
fn test_p74_revoked_publisher_rejected() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("compromised-vendor", "key-123");
    engine.revoke_publisher(
        "compromised-vendor",
        "Private key exfiltrated in breach incident SEC-2026-9",
    );

    let wasm_bytes = b"\x00asm\x01\x00\x00\x00";
    let manifest = ExtensionManifest::new(
        "vendor.plugin",
        "Vendor Plugin",
        "1.0.0",
        "compromised-vendor",
        CURRENT_HOST_ABI_VERSION,
        vec![],
        wasm_bytes,
    );

    let err = engine
        .validate_extension(&manifest, wasm_bytes, true)
        .expect_err("Revoked publisher must be blocked immediately");

    match err {
        ExtensionGovernanceError::PublisherRevoked(id, reason) => {
            assert_eq!(id, "compromised-vendor");
            assert!(reason.contains("exfiltrated in breach"));
        }
        other => panic!("Expected PublisherRevoked, got {other:?}"),
    }
}

#[test]
fn test_p74_quarantined_extension_blocked_instantly() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("valid-publisher", "key-valid");
    engine.quarantine_extension(
        "vulnerable.extension",
        "CVE-2026-4412: Out-of-bounds heap write vulnerability",
    );

    let wasm_bytes = b"\x00asm\x01\x00\x00\x00";
    let manifest = ExtensionManifest::new(
        "vulnerable.extension",
        "Vulnerable Extension",
        "2.1.0",
        "valid-publisher",
        CURRENT_HOST_ABI_VERSION,
        vec![],
        wasm_bytes,
    );

    let err = engine
        .validate_extension(&manifest, wasm_bytes, true)
        .expect_err("Quarantined extension must be refused immediately");

    match err {
        ExtensionGovernanceError::ExtensionQuarantined(id, reason) => {
            assert_eq!(id, "vulnerable.extension");
            assert!(reason.contains("CVE-2026-4412"));
        }
        other => panic!("Expected ExtensionQuarantined, got {other:?}"),
    }
}

#[test]
fn test_p74_tampered_binary_digest_rejected() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("valid-publisher", "key-valid");

    let original_bytes = b"\x00asm\x01\x00\x00\x00";
    let manifest = ExtensionManifest::new(
        "secure.plugin",
        "Secure Plugin",
        "1.0.0",
        "valid-publisher",
        CURRENT_HOST_ABI_VERSION,
        vec![],
        original_bytes,
    );

    // Attacker modifies binary bytes
    let tampered_bytes = b"\x00asm\x01\x00\x00\x01-MALICIOUS-PAYLOAD";

    let err = engine
        .validate_extension(&manifest, tampered_bytes, true)
        .expect_err("Tampered binary must fail content digest verification");

    match err {
        ExtensionGovernanceError::BinaryDigestMismatch { .. } => {}
        other => panic!("Expected BinaryDigestMismatch, got {other:?}"),
    }
}

#[test]
fn test_p74_incompatible_abi_rejected() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("valid-publisher", "key-valid");
    let wasm_bytes = b"\x00asm\x01\x00\x00\x00";

    let future_abi_version = CURRENT_HOST_ABI_VERSION + 10;
    let manifest = ExtensionManifest::new(
        "future.plugin",
        "Future Plugin",
        "1.0.0",
        "valid-publisher",
        future_abi_version,
        vec![],
        wasm_bytes,
    );

    let err = engine
        .validate_extension(&manifest, wasm_bytes, true)
        .expect_err("Extension targeting future incompatible ABI must be refused");

    match err {
        ExtensionGovernanceError::IncompatibleAbiVersion {
            extension_abi,
            host_abi,
        } => {
            assert_eq!(extension_abi, future_abi_version);
            assert_eq!(host_abi, CURRENT_HOST_ABI_VERSION);
        }
        other => panic!("Expected IncompatibleAbiVersion, got {other:?}"),
    }
}

#[test]
fn test_p74_default_zero_unauthorized_capability_denied() {
    let mut engine = ExtensionGovernanceEngine::new();
    engine.register_publisher("valid-publisher", "key-valid");
    let wasm_bytes = b"\x00asm\x01\x00\x00\x00";

    let manifest = ExtensionManifest::new(
        "privileged.plugin",
        "Privileged Plugin",
        "1.0.0",
        "valid-publisher",
        CURRENT_HOST_ABI_VERSION,
        vec!["network.raw_socket".to_string()],
        wasm_bytes,
    );

    let validated = engine
        .validate_extension(&manifest, wasm_bytes, true)
        .expect("Validation succeeds");

    let tenant = TenantId::new();
    let tenant_grants = HashSet::new(); // Tenant grants NO network capabilities

    let err = engine
        .prepare_guest_context(&validated, tenant, &tenant_grants)
        .expect_err("Unapproved capability requested by plugin must be refused by tenant policy");

    match err {
        ExtensionGovernanceError::CapabilityDeniedByPolicy {
            extension_id,
            capability,
        } => {
            assert_eq!(extension_id, "privileged.plugin");
            assert_eq!(capability, "network.raw_socket");
        }
        other => panic!("Expected CapabilityDeniedByPolicy, got {other:?}"),
    }
}
