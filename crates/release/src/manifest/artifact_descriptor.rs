use eghil_integrity::artifact::ArtifactEncryptionManifestV1;
use serde::{Deserialize, Serialize};

/// One immutable release payload. `target_triple` and `architecture` are
/// optional only for schema-v1 manifests written before KF15.01.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactDescriptor {
    pub name: String,
    pub relative_path: String,
    pub sha256_hex: String,
    pub size_bytes: u64,
    pub media_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_triple: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
    /// Present only for schema-v3 encrypted artifacts. The containing release
    /// signature binds this metadata, including the wrapped DEK reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption: Option<ArtifactEncryptionManifestV1>,
}

impl ArtifactDescriptor {
    pub fn new(
        name: impl Into<String>,
        relative_path: impl Into<String>,
        sha256_hex: impl Into<String>,
        size_bytes: u64,
        media_type: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            relative_path: relative_path.into(),
            sha256_hex: sha256_hex.into(),
            size_bytes,
            media_type: media_type.into(),
            target_triple: None,
            architecture: None,
            encryption: None,
        }
    }

    pub fn for_target(
        mut self,
        target_triple: impl Into<String>,
        architecture: impl Into<String>,
    ) -> Self {
        self.target_triple = Some(target_triple.into());
        self.architecture = Some(architecture.into());
        self
    }

    pub fn with_encryption(mut self, manifest: ArtifactEncryptionManifestV1) -> Self {
        self.encryption = Some(manifest);
        self
    }
}
