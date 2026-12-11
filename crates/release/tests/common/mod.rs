use eghil_integrity::signature::SigningKey;
use kernel::version::SemanticVersion;
use release::manifest::{ArtifactDescriptor, ReleaseManifest, ReleaseSignature};
use release::trust_root::{PinnedKey, TrustRoot};
use std::collections::BTreeMap;

pub fn key(seed: u8) -> SigningKey {
    SigningKey::from_seed(&[seed; 32]).expect("fixture Ed25519 key")
}

pub fn pin(trust: &mut TrustRoot, key_id: &str, key: &SigningKey) {
    trust
        .add_key(
            PinnedKey::active(key_id, "ed25519", key.public_key_hex())
                .with_roles(["release".to_string()]),
        )
        .expect("unique valid Ed25519 key pin");
}

pub fn trust(key_id: &str, key: &SigningKey) -> TrustRoot {
    let mut root = TrustRoot::new();
    pin(&mut root, key_id, key);
    root
}

pub fn manifest(
    application: &str,
    artifact_name: &str,
    path: &str,
    bytes: &[u8],
) -> ReleaseManifest {
    let mut manifest = ReleaseManifest::new(
        application,
        SemanticVersion::new(1, 0, 0),
        "2026-11-18T12:00:00Z",
    );
    manifest.add_artifact(ArtifactDescriptor::new(
        artifact_name,
        path,
        kernel::digest::ContentDigest::of_bytes(bytes).to_hex(),
        bytes.len() as u64,
        "application/octet-stream",
    ));
    manifest
}

pub fn sign(manifest: &mut ReleaseManifest, key_id: &str, key: &SigningKey) {
    let payload = manifest.signing_bytes().expect("valid unsigned manifest");
    let envelope = key.sign(key_id, &payload);
    manifest.signatures.add(ReleaseSignature {
        key_id: envelope.key_id,
        algorithm: envelope.alg,
        signature_hex: envelope.sig,
        role: Some("release".to_string()),
    });
}

pub fn full_v2_manifest(
    application: &str,
    artifact_name: &str,
    path: &str,
    bytes: &[u8],
) -> ReleaseManifest {
    use release::manifest::{EvidenceReference, MigrationCompatibility};
    let mut manifest = manifest(application, artifact_name, path, bytes);
    manifest.use_schema_v2(
        "x86_64-unknown-linux-gnu",
        "x86_64",
        MigrationCompatibility {
            schema_family: "kelson-main".into(),
            minimum_reader_version: "1.0.0".into(),
            maximum_writer_version: "1.0.0".into(),
            required_migration: Some("2026-11-18.001".into()),
        },
        2,
    );
    manifest.sbom = Some(EvidenceReference {
        relative_path: "evidence/sbom.cdx.json".into(),
        sha256_hex: "a".repeat(64),
    });
    manifest.provenance = Some(EvidenceReference {
        relative_path: "evidence/provenance.intoto.json".into(),
        sha256_hex: "b".repeat(64),
    });
    manifest.dependencies = vec![release::manifest::DependencyDescriptor {
        name: "serde".into(),
        version: "1.0.0".into(),
        sha256_hex: "c".repeat(64),
        source: Some("registry+https://github.com/rust-lang/crates.io-index".into()),
    }];
    for artifact in &mut manifest.artifacts {
        artifact.target_triple = Some("x86_64-unknown-linux-gnu".into());
        artifact.architecture = Some("x86_64".into());
    }
    manifest
}

pub fn provenance_predicate(
    subject_name: &str,
    subject_sha256: &str,
) -> release::provenance::SlsaPredicate {
    use release::provenance::{SlsaBuilder, SlsaPredicate, SlsaRecipe};
    SlsaPredicate {
        builder: SlsaBuilder {
            id: "https://ci.example/kelson".into(),
        },
        recipe: SlsaRecipe {
            r#type: "https://slsa.dev/provenance/v1".into(),
            entry_point: "cargo build --locked --release".into(),
            arguments: vec!["--workspace".into()],
        },
        invocation_id: "build-2026-11-18-001".into(),
        source_revision: "a".repeat(40),
        build_environment: BTreeMap::from([
            ("os".into(), "linux".into()),
            ("architecture".into(), "x86_64".into()),
            ("target".into(), "x86_64-unknown-linux-gnu".into()),
            ("rustc".into(), "rustc 1.92.0".into()),
            ("cargo".into(), "cargo 1.92.0".into()),
        ]),
        dependency_digests: BTreeMap::from([("Cargo.lock".into(), "d".repeat(64))]),
        build_steps: vec![
            "cargo metadata --locked".into(),
            "cargo build --locked --release".into(),
        ],
        artifact_digests: BTreeMap::from([(subject_name.into(), subject_sha256.into())]),
        reproducible_claim: false,
    }
}
