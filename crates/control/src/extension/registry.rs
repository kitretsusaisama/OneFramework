//! Enterprise Extension Registry and Artifact Distribution (P18.7).

use kernel::extension::{ExtensionError, ExtensionId, ExtensionManifestSpec, ExtensionVersion};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// An immutable published extension package in the registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionPackage {
    pub manifest: ExtensionManifestSpec,
    pub signature_hex: String,
    pub signing_key_id: String,
    pub published_at_epoch_s: u64,
    pub certified: bool,
}

impl ExtensionPackage {
    pub fn new(
        manifest: ExtensionManifestSpec,
        signature_hex: impl Into<String>,
        signing_key_id: impl Into<String>,
    ) -> Self {
        Self {
            manifest,
            signature_hex: signature_hex.into(),
            signing_key_id: signing_key_id.into(),
            published_at_epoch_s: 0,
            certified: false,
        }
    }

    pub fn with_certified(mut self, certified: bool) -> Self {
        self.certified = certified;
        self
    }
}

/// Enterprise extension registry managing immutable packages and verification.
pub struct EnterpriseExtensionRegistry {
    packages: HashMap<(ExtensionId, ExtensionVersion), ExtensionPackage>,
    revoked_publishers: HashMap<String, String>, // publisher_id -> reason
}

impl EnterpriseExtensionRegistry {
    pub fn new() -> Self {
        Self {
            packages: HashMap::new(),
            revoked_publishers: HashMap::new(),
        }
    }

    pub fn revoke_publisher(&mut self, publisher_id: impl Into<String>, reason: impl Into<String>) {
        self.revoked_publishers
            .insert(publisher_id.into(), reason.into());
    }

    /// Ingest and publish an extension package.
    /// Invariant: Rejects revoked publishers and prevents overwriting versions with conflicting digests.
    pub fn publish_package(&mut self, package: ExtensionPackage) -> Result<(), ExtensionError> {
        let pub_id = package.manifest.publisher_id.as_str();
        if let Some(reason) = self.revoked_publishers.get(pub_id) {
            return Err(ExtensionError::PublisherRevoked(format!(
                "Publisher '{}' has been revoked: {}",
                pub_id, reason
            )));
        }

        let key = (
            package.manifest.extension_id.clone(),
            package.manifest.version,
        );
        if let Some(existing) = self.packages.get(&key) {
            if existing.manifest.package_digest != package.manifest.package_digest {
                return Err(ExtensionError::SignatureVerificationFailed(format!(
                    "Package immutability violation: version {} for '{}' already published with different digest",
                    package.manifest.version, package.manifest.extension_id
                )));
            }
        }

        self.packages.insert(key, package);
        Ok(())
    }

    pub fn get_package(
        &self,
        id: &ExtensionId,
        version: &ExtensionVersion,
    ) -> Result<&ExtensionPackage, ExtensionError> {
        let key = (id.clone(), *version);
        self.packages
            .get(&key)
            .ok_or_else(|| ExtensionError::ExtensionNotFound(format!("{}@{}", id, version)))
    }

    pub fn list_packages(&self) -> Vec<&ExtensionPackage> {
        self.packages.values().collect()
    }
}

impl Default for EnterpriseExtensionRegistry {
    fn default() -> Self {
        Self::new()
    }
}
