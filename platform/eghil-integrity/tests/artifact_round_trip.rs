use eghil_integrity::artifact::{
    aad::encode_aad, decrypt_bytes, encrypt_reader, ArtifactCryptoError, ArtifactKey,
};
use std::io::Cursor;

fn context() -> Vec<u8> {
    encode_aad(
        "tenant-a",
        "artifact-a",
        "release-7",
        "kelson.aes-256-gcm.chunked.v1",
    )
    .unwrap()
}

#[test]
fn kelsa_round_trip_authenticates_context_and_content() {
    let key = ArtifactKey::from_bytes(&[0x42; 32]).unwrap();
    let plaintext = vec![b'K'; 80 * 1024 + 17];
    let mut encrypted = Vec::new();
    let written = encrypt_reader(
        Cursor::new(&plaintext),
        &mut encrypted,
        &key,
        &context(),
        plaintext.len() as u64,
        16 * 1024,
    )
    .unwrap();

    let (read, recovered) = decrypt_bytes(&encrypted, &key, &context(), 128 * 1024).unwrap();
    assert_eq!(recovered.as_slice(), plaintext.as_slice());
    assert_eq!(written.plaintext_sha256, read.plaintext_sha256);
    assert_eq!(written.ciphertext_sha256, read.ciphertext_sha256);
    assert_eq!(written.chunk_count, 6);
    assert_eq!(written.chunk_size, 16 * 1024);

    let manifest = eghil_integrity::artifact::ArtifactEncryptionManifestV1 {
        format: "KELSA-v1".into(),
        profile_id: "kelson.aes-256-gcm.chunked.v1".into(),
        artifact_id: "artifact-a".into(),
        tenant_id: "tenant-a".into(),
        release_id: "release-7".into(),
        plaintext_sha256: lower_hex(&written.plaintext_sha256),
        ciphertext_sha256: lower_hex(&written.ciphertext_sha256),
        plaintext_size: written.plaintext_size,
        ciphertext_size: written.ciphertext_size,
        chunk_size: written.chunk_size,
        wrapping_key_id: "kms/key/1".into(),
        wrapping_key_version: "1".into(),
        wrapped_dek_base64: format!("{}=", "A".repeat(43)),
    };
    assert!(manifest.verify_crypto_summary(&read).is_ok());
    let mut mismatched = manifest;
    mismatched.plaintext_sha256 = "0".repeat(64);
    assert!(mismatched.verify_crypto_summary(&read).is_err());
}

#[test]
fn kelsa_rejects_wrong_context_tag_tamper_truncation_and_trailing_data() {
    let key = ArtifactKey::from_bytes(&[0x24; 32]).unwrap();
    let plaintext = vec![0x5a; 32 * 1024];
    let mut encrypted = Vec::new();
    encrypt_reader(
        Cursor::new(&plaintext),
        &mut encrypted,
        &key,
        &context(),
        plaintext.len() as u64,
        16 * 1024,
    )
    .unwrap();

    let wrong_context = encode_aad(
        "tenant-b",
        "artifact-a",
        "release-7",
        "kelson.aes-256-gcm.chunked.v1",
    )
    .unwrap();
    assert_eq!(
        decrypt_bytes(&encrypted, &key, &wrong_context, 64 * 1024).unwrap_err(),
        ArtifactCryptoError::AuthenticationFailed
    );

    let mut tampered = encrypted.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x80;
    assert_eq!(
        decrypt_bytes(&tampered, &key, &context(), 64 * 1024).unwrap_err(),
        ArtifactCryptoError::AuthenticationFailed
    );

    let truncated = &encrypted[..encrypted.len() - 1];
    assert_eq!(
        decrypt_bytes(truncated, &key, &context(), 64 * 1024).unwrap_err(),
        ArtifactCryptoError::Truncated
    );

    let mut trailing = encrypted.clone();
    trailing.push(0);
    assert_eq!(
        decrypt_bytes(&trailing, &key, &context(), 64 * 1024).unwrap_err(),
        ArtifactCryptoError::TrailingData
    );
}

#[test]
fn kelsa_rejects_wrong_key_and_bounds() {
    let key = ArtifactKey::from_bytes(&[0x42; 32]).unwrap();
    let wrong = ArtifactKey::from_bytes(&[0x43; 32]).unwrap();
    let plaintext = b"short protected payload";
    let mut encrypted = Vec::new();
    assert_eq!(
        encrypt_reader(
            Cursor::new(plaintext),
            &mut encrypted,
            &key,
            &context(),
            plaintext.len() as u64,
            1024
        )
        .unwrap_err(),
        ArtifactCryptoError::InvalidBounds,
    );
    encrypt_reader(
        Cursor::new(plaintext),
        &mut encrypted,
        &key,
        &context(),
        plaintext.len() as u64,
        16 * 1024,
    )
    .unwrap();
    assert!(decrypt_bytes(&encrypted, &wrong, &context(), 1024).is_err());
    assert!(decrypt_bytes(&encrypted, &key, &context(), 1).is_err());
}

fn lower_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
