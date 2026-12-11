//! Immutable encrypted-artifact storage boundary (KF23.18).
//!
//! This contract is deliberately separate from the general document/object
//! store. Implementations must use conditional create/immutable versioning,
//! persist ciphertext only, and make tenant/release identity part of the
//! physical object namespace. This crate does not own encryption keys or
//! parse the KELSA wire format.

use crate::ObjectRef;
use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};
use std::io::Read;

const MAX_ID_BYTES: usize = 128;
const MAX_KEY_BYTES: usize = 1024;

/// Immutable metadata describing one encrypted artifact object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncryptedArtifactDescriptor {
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub object: ObjectRef,
    pub ciphertext_sha256: String,
    pub ciphertext_size: u64,
    pub format_version: u16,
    pub wrapping_key_id: String,
    pub wrapping_key_version: String,
}

impl EncryptedArtifactDescriptor {
    /// Validates identity, namespace and immutable ciphertext metadata before
    /// the descriptor is accepted by a storage adapter or control plane.
    pub fn validate(&self) -> Result<(), AppError> {
        for (name, value) in [
            ("tenant", self.tenant_id.as_str()),
            ("artifact", self.artifact_id.as_str()),
            ("release", self.release_id.as_str()),
            ("bucket", self.object.bucket.as_str()),
            ("wrapping key", self.wrapping_key_id.as_str()),
            ("wrapping key version", self.wrapping_key_version.as_str()),
        ] {
            if value.is_empty() || value.len() > MAX_ID_BYTES || value.chars().any(char::is_control)
            {
                return Err(AppError::validation(format!(
                    "encrypted artifact {name} identifier is invalid"
                )));
            }
        }
        if self.object.key.is_empty()
            || self.object.key.len() > MAX_KEY_BYTES
            || self.object.key.starts_with('/')
            || self.object.key.contains('\\')
            || self.object.key.contains(':')
            || self
                .object
                .key
                .split('/')
                .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return Err(AppError::validation(
                "encrypted artifact object key is not canonical",
            ));
        }
        let expected_prefix = format!(
            "tenants/{}/artifacts/{}/{}/",
            self.tenant_id, self.artifact_id, self.release_id
        );
        if !self.object.key.starts_with(&expected_prefix) {
            return Err(AppError::denied(
                "encrypted artifact object is outside its tenant/release namespace",
            ));
        }
        if self.ciphertext_sha256.len() != 64
            || !self
                .ciphertext_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || self.ciphertext_size == 0
            || self.format_version != 1
        {
            return Err(AppError::validation(
                "encrypted artifact digest, size or format version is invalid",
            ));
        }
        Ok(())
    }
}

/// Durable encrypted-artifact repository port.
///
/// `publish_immutable` MUST be atomic and conditional: an existing object key
/// can never be overwritten. The implementation must verify the supplied
/// ciphertext size and SHA-256 before commit, commit descriptor and object as
/// one publish unit (or provide a recoverable manifest-last protocol), and
/// return success only after durable acknowledgement. A lost acknowledgement
/// must be resolved by `get_descriptor`, not by blindly overwriting.
pub trait EncryptedArtifactStorage: Send + Sync {
    fn publish_immutable(
        &self,
        descriptor: &EncryptedArtifactDescriptor,
        ciphertext: &mut dyn Read,
    ) -> Result<(), AppError>;

    fn get_descriptor(
        &self,
        tenant_id: &str,
        artifact_id: &str,
        release_id: &str,
    ) -> Result<EncryptedArtifactDescriptor, AppError>;

    /// Returns a streaming ciphertext reader. Implementations MUST enforce
    /// `max_bytes` while reading from the backend, not after unbounded
    /// buffering. The returned reader owns its backend stream and must not
    /// expose plaintext or a decryption-capable key.
    fn read_ciphertext(
        &self,
        descriptor: &EncryptedArtifactDescriptor,
        max_bytes: u64,
    ) -> Result<Box<dyn Read + Send>, AppError>;

    /// Deletion is reserved for unpublished/quarantined artifacts. Published
    /// releases are revoked through registry policy and retention lifecycle,
    /// not silently erased by a request handler.
    fn delete_unpublished(
        &self,
        tenant_id: &str,
        artifact_id: &str,
        release_id: &str,
    ) -> Result<(), AppError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor() -> EncryptedArtifactDescriptor {
        EncryptedArtifactDescriptor {
            tenant_id: "tenant-01".into(),
            artifact_id: "module-auth".into(),
            release_id: "release-0007".into(),
            object: ObjectRef {
                bucket: "kelson-artifacts".into(),
                key: "tenants/tenant-01/artifacts/module-auth/release-0007/module.kelsa".into(),
            },
            ciphertext_sha256: "a".repeat(64),
            ciphertext_size: 4096,
            format_version: 1,
            wrapping_key_id: "kms/kelson-artifacts".into(),
            wrapping_key_version: "7".into(),
        }
    }

    #[test]
    fn descriptor_is_bound_to_tenant_artifact_and_release_namespace() {
        assert!(descriptor().validate().is_ok());
        let mut forged = descriptor();
        forged.object.key = forged.object.key.replace("tenant-01", "tenant-02");
        assert!(forged.validate().is_err());
    }

    #[test]
    fn descriptor_rejects_traversal_and_noncanonical_digest() {
        let mut invalid = descriptor();
        invalid.object.key =
            "tenants/tenant-01/artifacts/module-auth/release-0007/../../secret".into();
        assert!(invalid.validate().is_err());
        let mut invalid = descriptor();
        invalid.ciphertext_sha256 = "A".repeat(64);
        assert!(invalid.validate().is_err());
    }
}
