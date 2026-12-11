use eghil_integrity::artifact::ArtifactEncryptionManifestV1;

fn valid_manifest() -> ArtifactEncryptionManifestV1 {
    ArtifactEncryptionManifestV1 {
        format: "KELSA-v1".into(),
        profile_id: "kelson.aes-256-gcm.chunked.v1".into(),
        artifact_id: "module-orders".into(),
        tenant_id: "tenant-a".into(),
        release_id: "release-7".into(),
        plaintext_sha256: "a".repeat(64),
        ciphertext_sha256: "b".repeat(64),
        plaintext_size: 1,
        ciphertext_size: 49,
        chunk_size: 16 * 1024,
        wrapping_key_id: "kms/kelson/artifacts".into(),
        wrapping_key_version: "3".into(),
        // Canonical base64 encoding of a 32-byte opaque wrapped-key fixture.
        wrapped_dek_base64: format!("{}=", "A".repeat(43)),
    }
}

#[test]
fn encrypted_manifest_validates_framing_and_identity() {
    assert!(valid_manifest().validate().is_ok());
    let mut wrong_size = valid_manifest();
    wrong_size.ciphertext_size += 1;
    assert!(wrong_size.validate().is_err());
    let mut wrong_hash = valid_manifest();
    wrong_hash.ciphertext_sha256 = "B".repeat(64);
    assert!(wrong_hash.validate().is_err());
}

#[test]
fn encrypted_manifest_rejects_malformed_or_unbounded_wrapped_key() {
    let mut invalid = valid_manifest();
    invalid.wrapped_dek_base64 = "====".into();
    assert!(invalid.validate().is_err());
    let mut oversized = valid_manifest();
    oversized.wrapped_dek_base64 = "A".repeat(24 * 1024 + 4);
    assert!(oversized.validate().is_err());
}
