mod common;

use common::full_v2_manifest;
use eghil_integrity::artifact::ArtifactEncryptionManifestV1;
use kernel::digest::ContentDigest;
use release::manifest::MigrationCompatibility;

fn encrypted_descriptor() -> (Vec<u8>, ArtifactEncryptionManifestV1) {
    // KELSA v1 framing for one plaintext byte and one 16 KiB chunk is 49 bytes.
    let ciphertext = vec![0x5a; 49];
    let manifest = ArtifactEncryptionManifestV1 {
        format: "KELSA-v1".into(),
        profile_id: "kelson.aes-256-gcm.chunked.v1".into(),
        artifact_id: "module-orders".into(),
        tenant_id: "tenant-a".into(),
        release_id: "release-7".into(),
        plaintext_sha256: "a".repeat(64),
        ciphertext_sha256: ContentDigest::of_bytes(&ciphertext).to_hex(),
        plaintext_size: 1,
        ciphertext_size: ciphertext.len() as u64,
        chunk_size: 16 * 1024,
        wrapping_key_id: "kms/kelson/artifacts".into(),
        wrapping_key_version: "3".into(),
        wrapped_dek_base64: format!("{}=", "A".repeat(43)),
    };
    (ciphertext, manifest)
}

fn mark_v3(manifest: &mut release::manifest::ReleaseManifest) {
    manifest.use_schema_v3(
        "x86_64-unknown-linux-gnu",
        "x86_64",
        MigrationCompatibility {
            schema_family: "kelson-main".into(),
            minimum_reader_version: "1.0.0".into(),
            maximum_writer_version: "1.0.0".into(),
            required_migration: Some("2026-11-27.001".into()),
        },
        23,
    );
}

#[test]
fn schema_v3_requires_encryption_for_wasm_artifacts() {
    let (ciphertext, _) = encrypted_descriptor();
    let mut manifest = full_v2_manifest(
        "orders",
        "orders-module",
        "modules/orders.wasm",
        &ciphertext,
    );
    mark_v3(&mut manifest);
    manifest.artifacts[0].media_type = "application/wasm".into();
    assert!(manifest.validate().is_err());
}

#[test]
fn schema_v3_binds_encryption_metadata_to_ciphertext_descriptor() {
    let (ciphertext, encryption) = encrypted_descriptor();
    let mut manifest = full_v2_manifest(
        "orders",
        "orders-module",
        "modules/orders.wasm",
        &ciphertext,
    );
    mark_v3(&mut manifest);
    manifest.artifacts[0].media_type = "application/wasm".into();
    manifest.artifacts[0].encryption = Some(encryption);
    assert!(manifest.validate().is_ok());

    manifest.artifacts[0].sha256_hex = "b".repeat(64);
    assert!(manifest.validate().is_err());
}

#[test]
fn legacy_schema_v2_rejects_v3_encryption_descriptor() {
    let (ciphertext, encryption) = encrypted_descriptor();
    let mut manifest = full_v2_manifest(
        "orders",
        "orders-module",
        "modules/orders.wasm",
        &ciphertext,
    );
    manifest.artifacts[0].encryption = Some(encryption);
    assert!(manifest.validate().is_err());
}
