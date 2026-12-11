//! Asynchronous, provider-neutral envelope-key-management contract.
//!
//! A production adapter implements these operations with a remote KMS/HSM
//! (for example, GenerateDataKey/Decrypt). This module intentionally contains
//! no local fallback key, environment-variable master key, or software KMS.

use std::fmt;

use eghil_foundation::BoxFuture;

use super::error::ArtifactCryptoError;
use super::secure_buffer::ArtifactKey;

const MAX_WRAPPED_KEY_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactKeyContext {
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub profile_id: String,
}

impl ArtifactKeyContext {
    pub fn validate(&self) -> Result<(), ArtifactCryptoError> {
        let fields = [
            &self.tenant_id,
            &self.artifact_id,
            &self.release_id,
            &self.profile_id,
        ];
        if fields.iter().any(|value| {
            value.is_empty() || value.len() > 512 || value.chars().any(char::is_control)
        }) {
            return Err(ArtifactCryptoError::InvalidFormat);
        }
        Ok(())
    }

    pub fn aad(&self) -> Result<Vec<u8>, ArtifactCryptoError> {
        self.validate()?;
        super::aad::encode_aad(
            &self.tenant_id,
            &self.artifact_id,
            &self.release_id,
            &self.profile_id,
        )
    }
}

/// Ciphertext returned by the KMS/HSM when wrapping a freshly generated DEK.
/// It is not the plaintext data key and is safe to persist in a signed manifest.
#[derive(Clone, PartialEq, Eq)]
pub struct WrappedDataKey {
    pub key_id: String,
    pub key_version: String,
    pub ciphertext: Vec<u8>,
}

impl WrappedDataKey {
    pub fn validate(&self) -> Result<(), ArtifactCryptoError> {
        if self.key_id.is_empty()
            || self.key_id.len() > 512
            || self.key_id.chars().any(char::is_control)
            || self.key_version.is_empty()
            || self.key_version.len() > 128
            || self.key_version.chars().any(char::is_control)
            || !(16..=MAX_WRAPPED_KEY_BYTES).contains(&self.ciphertext.len())
        {
            return Err(ArtifactCryptoError::InvalidFormat);
        }
        Ok(())
    }
}

impl fmt::Debug for WrappedDataKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WrappedDataKey")
            .field("key_id", &self.key_id)
            .field("key_version", &self.key_version)
            .field("ciphertext_bytes", &self.ciphertext.len())
            .field("ciphertext", &"[REDACTED]")
            .finish()
    }
}

pub struct GeneratedArtifactKey {
    pub plaintext: ArtifactKey,
    pub wrapped: WrappedDataKey,
}

impl fmt::Debug for GeneratedArtifactKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeneratedArtifactKey")
            .field("plaintext", &"[REDACTED]")
            .field("wrapped", &self.wrapped)
            .finish()
    }
}

/// The key broker must use a fresh DEK for every artifact encryption and bind
/// every operation to the complete tenant/artifact/release/profile context.
/// Implementations must not log key bytes, wrapped blobs, credentials or raw
/// provider responses. Provider outages are fail-closed; there is no local
/// fallback mode in this contract.
pub trait ArtifactKeyProvider: Send + Sync {
    fn generate_and_wrap<'a>(
        &'a self,
        wrapping_key_id: &'a str,
        context: &'a ArtifactKeyContext,
    ) -> BoxFuture<'a, Result<GeneratedArtifactKey, ArtifactCryptoError>>;

    fn unwrap_data_key<'a>(
        &'a self,
        wrapped: &'a WrappedDataKey,
        context: &'a ArtifactKeyContext,
    ) -> BoxFuture<'a, Result<ArtifactKey, ArtifactCryptoError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_context_rejects_controls_and_empty_identity() {
        let good = ArtifactKeyContext {
            tenant_id: "tenant-1".into(),
            artifact_id: "artifact-1".into(),
            release_id: "release-1".into(),
            profile_id: "kelson.aes-256-gcm.chunked.v1".into(),
        };
        assert!(good.aad().is_ok());
        let mut invalid = good;
        invalid.tenant_id = "tenant\nadmin".into();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn wrapped_key_debug_never_emits_ciphertext() {
        let wrapped = WrappedDataKey {
            key_id: "kms/key/1".into(),
            key_version: "3".into(),
            ciphertext: vec![0xA5; 64],
        };
        let debug = format!("{wrapped:?}");
        assert!(!debug.contains("A5"));
        assert!(debug.contains("REDACTED"));
        assert!(wrapped.validate().is_ok());
    }
}
