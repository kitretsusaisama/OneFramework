//! KF15.04 cryptographic release-trust regression suite.
mod common;

use common::{key, manifest, pin, sign};
use eghil_integrity::signature::{SigningKey as RootSigningKey, TrustRoot as RootTrustRoot};
use release::trust_root::{
    ArtifactProvenanceVerifier, AttestationError, KeyRevocationList, KeyStatus, PinnedKey,
    SignedKeyRevocationList, TrustRoot,
};

#[test]
fn artifact_provenance_verification_succeeds_only_with_real_signature() {
    let signing = key(11);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "root-2027", &signing);
    let bytes = b"kelson-production-kernel-binary-v1.0.0";
    let mut release = manifest(
        "kelson-enterprise-core",
        "libkernel.so",
        "bin/libkernel.so",
        bytes,
    );
    sign(&mut release, "root-2027", &signing);
    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &release,
        "libkernel.so",
        bytes,
        "root-2027",
        &trust,
        None,
        None,
    )
    .is_ok());
}

#[test]
fn artifact_and_manifest_tampering_are_distinguished_and_rejected() {
    let signing = key(12);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "publisher", &signing);
    let bytes = b"authentic-binary";
    let mut release = manifest("kelson-app", "app.wasm", "modules/app.wasm", bytes);
    sign(&mut release, "publisher", &signing);
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "app.wasm",
            b"tampered-binary",
            "publisher",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::DigestMismatch { .. })
    ));
    release.application_name.push_str("-renamed");
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "app.wasm",
            bytes,
            "publisher",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::BadSignature(_))
    ));
}

#[test]
fn unknown_key_and_forged_signature_fail_closed() {
    let trusted = key(13);
    let attacker = key(14);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "trusted", &trusted);
    let bytes = b"payload";
    let mut release = manifest("kelson", "bin", "bin/kelson", bytes);
    sign(&mut release, "unknown", &attacker);
    assert_eq!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release, "bin", bytes, "unknown", &trust, None, None,
        ),
        Err(AttestationError::UntrustedKey("unknown".into()))
    );

    sign(&mut release, "trusted", &attacker);
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release, "bin", bytes, "trusted", &trust, None, None,
        ),
        Err(AttestationError::BadSignature(_))
    ));
}

#[test]
fn revocation_is_immediate_and_crl_versions_cannot_roll_back() {
    let signing = key(15);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "compromised", &signing);
    let bytes = b"safe-bytes";
    let mut release = manifest("kelson", "app.so", "app.so", bytes);
    sign(&mut release, "compromised", &signing);
    let mut crl = KeyRevocationList::new(9, "2026-11-18T09:01:00Z");
    crl.add_revocation(
        "compromised",
        "HSM compromise incident",
        "2026-11-18T09:00:00Z",
    );
    let crl_signer = RootSigningKey::from_seed(&[18u8; 32]).unwrap();
    let crl_trust = RootTrustRoot::from_toml(&format!(
        "[roles]\nroot = [\"crl-authority\"]\n\n[[key]]\nid = \"crl-authority\"\npublic_key = \"{}\"\n",
        crl_signer.public_key_hex()
    )).unwrap();
    let signed_crl = SignedKeyRevocationList {
        signature: crl_signer.sign("crl-authority", &crl.signing_bytes().unwrap()),
        crl,
    };
    trust.apply_signed_crl(&signed_crl, &crl_trust).unwrap();
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "app.so",
            bytes,
            "compromised",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::RevokedKey { .. })
    ));
    assert!(matches!(
        trust.apply_signed_crl(&signed_crl, &crl_trust),
        Err(AttestationError::StaleCrl { .. })
    ));
    let mut older = KeyRevocationList::new(8, "2026-11-18T09:02:00Z");
    older.add_revocation("compromised", "duplicate stale", "2026-11-18T09:00:00Z");
    let older_signed = SignedKeyRevocationList {
        signature: crl_signer.sign("crl-authority", &older.signing_bytes().unwrap()),
        crl: older,
    };
    assert!(matches!(
        trust.apply_signed_crl(&older_signed, &crl_trust),
        Err(AttestationError::StaleCrl { .. })
    ));
}

#[test]
fn key_rotation_preserves_historical_verification_but_not_post_retirement_signing() {
    let old = key(16);
    let new = key(17);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "generation-1", &old);
    let bytes = b"historical-artifact";
    let mut historical = manifest("kelson", "artifact", "artifact", bytes);
    sign(&mut historical, "generation-1", &old);
    trust
        .rotate_key_at(
            "generation-1",
            PinnedKey::active("generation-2", "ed25519", new.public_key_hex())
                .with_roles(["release".to_string()]),
            "2026-11-19T00:00:00Z",
        )
        .unwrap();
    assert!(matches!(
        trust.get_key("generation-1").unwrap().status,
        KeyStatus::Retired { .. }
    ));
    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &historical,
        "artifact",
        bytes,
        "generation-1",
        &trust,
        None,
        None,
    )
    .is_ok());

    let mut post_retirement = manifest("kelson", "artifact", "artifact", bytes);
    post_retirement.created_at_utc = "2026-11-20T00:00:00Z".into();
    sign(&mut post_retirement, "generation-1", &old);
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &post_retirement,
            "artifact",
            bytes,
            "generation-1",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::KeyNotValidAt { .. })
    ));
}

#[test]
fn sbom_digest_pair_must_be_complete_and_match() {
    let signing = key(18);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "publisher", &signing);
    let bytes = b"binary";
    let mut release = manifest("kelson", "app.wasm", "app.wasm", bytes);
    sign(&mut release, "publisher", &signing);
    let correct = "a".repeat(64);
    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &release,
        "app.wasm",
        bytes,
        "publisher",
        &trust,
        Some(&correct),
        Some(&correct),
    )
    .is_ok());
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "app.wasm",
            bytes,
            "publisher",
            &trust,
            Some(&correct),
            None,
        ),
        Err(AttestationError::SbomMismatch { .. })
    ));
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "app.wasm",
            bytes,
            "publisher",
            &trust,
            Some(&correct),
            Some(&"b".repeat(64)),
        ),
        Err(AttestationError::SbomMismatch { .. })
    ));
}

#[test]
fn schema_v2_requires_distribution_metadata_and_safe_paths() {
    use common::full_v2_manifest;
    let signing = key(19);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "publisher", &signing);
    let bytes = b"binary";
    let mut release = full_v2_manifest("kelson", "app", "bin/app", bytes);
    sign(&mut release, "publisher", &signing);
    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &release,
        "app",
        bytes,
        "publisher",
        &trust,
        None,
        None,
    )
    .is_ok());

    release.artifacts[0].relative_path = "../../outside".into();
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "app",
            bytes,
            "publisher",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::InvalidManifest(_))
    ));
}

#[test]
fn undeclared_artifact_is_refused_before_signature_acceptance() {
    let signing = key(20);
    let mut trust = TrustRoot::new();
    pin(&mut trust, "publisher", &signing);
    let bytes = b"safe";
    let mut release = manifest("kelson", "app", "app", bytes);
    sign(&mut release, "publisher", &signing);
    assert_eq!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "rogue",
            b"rogue",
            "publisher",
            &trust,
            None,
            None,
        ),
        Err(AttestationError::ArtifactNotFound("rogue".into()))
    );
}
