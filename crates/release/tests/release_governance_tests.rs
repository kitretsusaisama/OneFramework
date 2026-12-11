mod common;

use common::{key, manifest, pin, sign};
use eghil_integrity::signature::{SigningKey as RootSigningKey, TrustRoot as RootTrustRoot};
use release::{
    ArtifactProvenanceVerifier, AttestationError, KeyRevocationList, SignedKeyRevocationList,
    TrustRoot,
};

#[test]
fn release_artifact_requires_real_ed25519_signature_over_manifest() {
    let signing = key(1);
    let mut trust_root = TrustRoot::new();
    pin(&mut trust_root, "rel-key-001", &signing);
    let bytes = b"kelson-runtime-binary-v15.0.0-windows-x64";
    let mut release = manifest(
        "kelson-server",
        "kelson-server.exe",
        "bin/kelson-server.exe",
        bytes,
    );
    sign(&mut release, "rel-key-001", &signing);

    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &release,
        "kelson-server.exe",
        bytes,
        "rel-key-001",
        &trust_root,
        None,
        None,
    )
    .is_ok());

    // A metadata edit invalidates the signature even when the artifact bytes
    // and descriptor digest remain unchanged.
    release.application_name = "attacker-relabelled-release".into();
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "kelson-server.exe",
            bytes,
            "rel-key-001",
            &trust_root,
            None,
            None,
        ),
        Err(AttestationError::BadSignature(_))
    ));
}

#[test]
fn release_quorum_requires_distinct_independent_signatures() {
    let ci = key(2);
    let security = key(3);
    let mut trust_root = TrustRoot::new();
    pin(&mut trust_root, "ci-pipeline-key", &ci);
    pin(&mut trust_root, "sec-ops-key", &security);
    let bytes = b"kelson-app-core-v15.0";
    let mut release = manifest(
        "kelson-core",
        "kelson-core.dll",
        "lib/kelson-core.dll",
        bytes,
    );
    sign(&mut release, "ci-pipeline-key", &ci);
    sign(&mut release, "sec-ops-key", &security);

    assert!(ArtifactProvenanceVerifier::verify_release_quorum(
        &release,
        "kelson-core.dll",
        bytes,
        &["ci-pipeline-key", "sec-ops-key"],
        &trust_root,
    )
    .is_ok());
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_quorum(
            &release,
            "kelson-core.dll",
            bytes,
            &["ci-pipeline-key", "ci-pipeline-key"],
            &trust_root,
        ),
        Err(AttestationError::InvalidManifest(_))
    ));

    let tampered = b"malicious-payload-tampered";
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "kelson-core.dll",
            tampered,
            "ci-pipeline-key",
            &trust_root,
            None,
            None,
        ),
        Err(AttestationError::DigestMismatch { .. })
    ));
}

#[test]
fn crl_is_monotonic_and_revoked_key_is_never_reaccepted() {
    let signing = key(4);
    let mut trust_root = TrustRoot::new();
    pin(&mut trust_root, "compromised-key", &signing);
    let bytes = b"plugin-data";
    let mut release = manifest("kelson-plugin", "plugin.wasm", "wasm/plugin.wasm", bytes);
    sign(&mut release, "compromised-key", &signing);
    assert!(ArtifactProvenanceVerifier::verify_release_artifact(
        &release,
        "plugin.wasm",
        bytes,
        "compromised-key",
        &trust_root,
        None,
        None,
    )
    .is_ok());

    let mut crl = KeyRevocationList::new(1, "2026-11-18T12:30:00Z");
    crl.add_revocation("compromised-key", "key leaked", "2026-11-18T12:29:00Z");
    let root_signer = RootSigningKey::from_seed(&[9u8; 32]).unwrap();
    let root_trust = RootTrustRoot::from_toml(&format!(
        "[roles]\nroot = [\"crl-root\"]\n\n[[key]]\nid = \"crl-root\"\npublic_key = \"{}\"\n",
        root_signer.public_key_hex()
    ))
    .unwrap();
    let signed_crl = SignedKeyRevocationList {
        signature: root_signer.sign("crl-root", &crl.signing_bytes().unwrap()),
        crl,
    };
    trust_root
        .apply_signed_crl(&signed_crl, &root_trust)
        .unwrap();
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "plugin.wasm",
            bytes,
            "compromised-key",
            &trust_root,
            None,
            None,
        ),
        Err(AttestationError::RevokedKey { .. })
    ));
    assert!(matches!(
        trust_root.apply_signed_crl(&signed_crl, &root_trust),
        Err(AttestationError::StaleCrl { .. })
    ));
    assert!(matches!(
        trust_root.add_key(
            release::trust_root::PinnedKey::active(
                "compromised-key",
                "ed25519",
                signing.public_key_hex()
            )
            .with_roles(["release".to_string()])
        ),
        Err(AttestationError::KeyMaterialConflict(_))
    ));
}

#[test]
fn wrong_key_and_invalid_signature_are_rejected_cryptographically() {
    let trusted = key(5);
    let attacker = key(6);
    let mut trust_root = TrustRoot::new();
    pin(&mut trust_root, "publisher", &trusted);
    let bytes = b"release bytes";
    let mut release = manifest("kelson", "kelson", "bin/kelson", bytes);
    sign(&mut release, "publisher", &attacker);
    assert!(matches!(
        ArtifactProvenanceVerifier::verify_release_artifact(
            &release,
            "kelson",
            bytes,
            "publisher",
            &trust_root,
            None,
            None,
        ),
        Err(AttestationError::BadSignature(_))
    ));
}
