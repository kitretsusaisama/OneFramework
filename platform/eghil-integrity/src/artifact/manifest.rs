//! Signed release metadata for one encrypted artifact.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactEncryptionManifestV1 {
    pub format: String,
    pub profile_id: String,
    pub artifact_id: String,
    pub tenant_id: String,
    pub release_id: String,
    pub plaintext_sha256: String,
    pub ciphertext_sha256: String,
    pub plaintext_size: u64,
    pub ciphertext_size: u64,
    pub chunk_size: u32,
    pub wrapping_key_id: String,
    pub wrapping_key_version: String,
    /// Base64-encoded wrapped DEK. Never a plaintext data key.
    pub wrapped_dek_base64: String,
}

impl ArtifactEncryptionManifestV1 {
    pub fn validate(&self) -> Result<(), String> {
        if self.format != "KELSA-v1" || self.profile_id != "eghil.aes-256-gcm.chunked.v1" {
            return Err("unsupported encrypted artifact format or profile".into());
        }
        for (label, value) in [
            ("artifact_id", self.artifact_id.as_str()),
            ("tenant_id", self.tenant_id.as_str()),
            ("release_id", self.release_id.as_str()),
            ("wrapping_key_id", self.wrapping_key_id.as_str()),
            ("wrapping_key_version", self.wrapping_key_version.as_str()),
            ("wrapped_dek_base64", self.wrapped_dek_base64.as_str()),
        ] {
            if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
                return Err(format!("encrypted artifact {label} is invalid"));
            }
        }
        for (label, value) in [
            ("plaintext_sha256", &self.plaintext_sha256),
            ("ciphertext_sha256", &self.ciphertext_sha256),
        ] {
            if value.len() != 64
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(format!("{label} must be lowercase SHA-256 hex"));
            }
        }
        if self.plaintext_size == 0
            || self.plaintext_size > 512 * 1024 * 1024
            || self.chunk_size < 16 * 1024
            || self.chunk_size > 4 * 1024 * 1024
        {
            return Err("encrypted artifact sizes or chunk bounds are invalid".into());
        }
        let chunks = self.plaintext_size.div_ceil(self.chunk_size as u64);
        let expected_ciphertext = 28u64
            .checked_add(self.plaintext_size)
            .and_then(|n| n.checked_add(chunks.checked_mul(20)?))
            .ok_or_else(|| "encrypted artifact size arithmetic overflow".to_string())?;
        if self.ciphertext_size != expected_ciphertext {
            return Err("ciphertext_size does not match KELSA v1 framing".into());
        }
        validate_wrapped_key_base64(&self.wrapped_dek_base64)?;
        Ok(())
    }
}

fn validate_wrapped_key_base64(value: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > 24 * 1024 || !value.len().is_multiple_of(4) {
        return Err("wrapped DEK must be bounded standard base64".into());
    }
    let bytes = value.as_bytes();
    let padding = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if padding > 2 {
        return Err("wrapped DEK has invalid base64 padding".into());
    }
    let body = &bytes[..bytes.len() - padding];
    if body
        .iter()
        .any(|byte| !(byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/')))
        || bytes[..bytes.len() - padding].contains(&b'=')
    {
        return Err("wrapped DEK must use standard base64 encoding".into());
    }
    let decoded_len = (bytes.len() / 4) * 3 - padding;
    if !(16..=16 * 1024).contains(&decoded_len) {
        return Err("wrapped DEK decoded length is outside supported bounds".into());
    }
    // Canonical Base64 has exact padding for the decoded byte length.
    let expected_padding = match decoded_len % 3 {
        0 => 0,
        1 => 2,
        _ => 1,
    };
    if padding != expected_padding {
        return Err("wrapped DEK base64 padding is not canonical".into());
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
impl ArtifactEncryptionManifestV1 {
    /// Verify the exact bytes produced/consumed by the KELSA crypto engine.
    /// This check is required before a staging sink is committed or a module
    /// is handed to a runtime compiler.
    pub fn verify_crypto_summary(
        &self,
        summary: &super::chunked_aead::ArtifactCryptoSummary,
    ) -> Result<(), super::error::ArtifactCryptoError> {
        self.validate()
            .map_err(|_| super::error::ArtifactCryptoError::InvalidFormat)?;
        let plaintext_hash = lower_hex(&summary.plaintext_sha256);
        let ciphertext_hash = lower_hex(&summary.ciphertext_sha256);
        if self.plaintext_sha256 != plaintext_hash
            || self.ciphertext_sha256 != ciphertext_hash
            || self.plaintext_size != summary.plaintext_size
            || self.ciphertext_size != summary.ciphertext_size
            || self.chunk_size != summary.chunk_size
        {
            return Err(super::error::ArtifactCryptoError::AuthenticationFailed);
        }
        Ok(())
    }
}

fn lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}
