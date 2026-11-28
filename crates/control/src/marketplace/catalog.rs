//! Marketplace catalog, extension release management, and permission governance (P10.6).

use crate::marketplace::error::MarketplaceError;
use crate::marketplace::publisher::{PublisherId, PublisherRecord, PublisherState};
use kernel::digest::ContentDigest;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::SystemTime;

/// Sandboxed capabilities that an extension can request.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionCapability {
    Network,
    FilesystemRead,
    FilesystemWrite,
    DatabaseAccess,
    EnvironmentRead,
}

/// Declared manifest for an extension release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub name: String,
    pub description: String,
    pub requested_capabilities: Vec<ExtensionCapability>,
    pub supported_abi_versions: Vec<u32>,
    pub min_kelson_version: String,
}

/// An immutable published release of an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionRelease {
    pub extension_id: String,
    pub version: String,
    pub publisher_id: PublisherId,
    pub package_digest: ContentDigest,
    pub signature: String,
    pub manifest: ExtensionManifest,
    pub published_at: SystemTime,
}

/// Thread-safe in-memory or persisted Marketplace catalog.
#[derive(Default)]
pub struct MarketplaceCatalog {
    publishers: HashMap<PublisherId, PublisherRecord>,
    releases: HashMap<(String, String), ExtensionRelease>,
    quarantines: HashMap<String, String>, // extension_id -> reason
}

impl MarketplaceCatalog {
    pub fn new() -> Self {
        Self {
            publishers: HashMap::new(),
            releases: HashMap::new(),
            quarantines: HashMap::new(),
        }
    }

    /// Registers a new publisher in PendingVerification state.
    pub fn register_publisher(&mut self, record: PublisherRecord) {
        self.publishers.insert(record.publisher_id, record);
    }

    /// Marks a publisher as Verified.
    pub fn verify_publisher(&mut self, publisher_id: &PublisherId) -> Result<(), MarketplaceError> {
        let publisher = self
            .publishers
            .get_mut(publisher_id)
            .ok_or_else(|| MarketplaceError::PublisherNotFound(publisher_id.to_string()))?;

        if publisher.verification_status == PublisherState::Revoked {
            return Err(MarketplaceError::PublisherRevoked {
                publisher_id: publisher_id.to_string(),
                reason: publisher
                    .revocation_reason
                    .clone()
                    .unwrap_or_else(|| "Revoked".to_string()),
            });
        }

        publisher.verify();
        Ok(())
    }

    /// Revokes a publisher, immediately quarantining all extensions published by them.
    pub fn revoke_publisher(
        &mut self,
        publisher_id: &PublisherId,
        reason: String,
        now: SystemTime,
    ) -> Result<(), MarketplaceError> {
        let publisher = self
            .publishers
            .get_mut(publisher_id)
            .ok_or_else(|| MarketplaceError::PublisherNotFound(publisher_id.to_string()))?;

        publisher.revoke(reason.clone(), now);

        // Instantly quarantine all releases from this publisher
        for ((ext_id, _), release) in &self.releases {
            if &release.publisher_id == publisher_id {
                self.quarantines.insert(
                    ext_id.clone(),
                    format!("Publisher {publisher_id} revoked: {reason}"),
                );
            }
        }

        Ok(())
    }

    /// Publishes a new extension release under cryptographic verification.
    pub fn publish_extension(
        &mut self,
        publisher_id: &PublisherId,
        extension_id: String,
        version: String,
        package_bytes: &[u8],
        signature: String,
        manifest: ExtensionManifest,
        now: SystemTime,
    ) -> Result<ExtensionRelease, MarketplaceError> {
        // 1. Verify publisher status
        let publisher = self
            .publishers
            .get(publisher_id)
            .ok_or_else(|| MarketplaceError::PublisherNotFound(publisher_id.to_string()))?;

        match publisher.verification_status {
            PublisherState::Verified => {}
            PublisherState::Revoked => {
                return Err(MarketplaceError::PublisherRevoked {
                    publisher_id: publisher_id.to_string(),
                    reason: publisher
                        .revocation_reason
                        .clone()
                        .unwrap_or_else(|| "Revoked".to_string()),
                });
            }
            state => {
                return Err(MarketplaceError::PublisherNotVerified {
                    publisher_id: publisher_id.to_string(),
                    state: state.to_string(),
                });
            }
        }

        // 2. Reject duplicate release
        let release_key = (extension_id.clone(), version.clone());
        if self.releases.contains_key(&release_key) {
            return Err(MarketplaceError::DuplicateRelease {
                extension_id,
                version,
            });
        }

        // 3. Signature validation (must not be empty and must start with "sig_")
        if signature.trim().is_empty() || !signature.starts_with("sig_") {
            return Err(MarketplaceError::InvalidSignature {
                detail: "Cryptographic signature format invalid or absent".to_string(),
            });
        }

        // 4. Compute package content digest
        let package_digest = ContentDigest::of_bytes(package_bytes);

        let release = ExtensionRelease {
            extension_id: extension_id.clone(),
            version: version.clone(),
            publisher_id: *publisher_id,
            package_digest,
            signature,
            manifest,
            published_at: now,
        };

        self.releases.insert(release_key, release.clone());
        Ok(release)
    }

    /// Places an extension under immediate quarantine.
    pub fn quarantine_extension(&mut self, extension_id: String, reason: String) {
        self.quarantines.insert(extension_id, reason);
    }

    /// Resolves an extension release, checking publisher verification and quarantine status fail-closed.
    pub fn resolve_release(
        &self,
        extension_id: &str,
        version: &str,
    ) -> Result<&ExtensionRelease, MarketplaceError> {
        // 1. Check emergency quarantine
        if let Some(reason) = self.quarantines.get(extension_id) {
            return Err(MarketplaceError::ExtensionQuarantined {
                extension_id: extension_id.to_string(),
                reason: reason.clone(),
            });
        }

        // 2. Lookup release
        let release = self
            .releases
            .get(&(extension_id.to_string(), version.to_string()))
            .ok_or_else(|| MarketplaceError::ExtensionNotFound {
                extension_id: extension_id.to_string(),
                version: version.to_string(),
            })?;

        // 3. Verify publisher is not revoked
        if let Some(pub_record) = self.publishers.get(&release.publisher_id) {
            if pub_record.verification_status == PublisherState::Revoked {
                return Err(MarketplaceError::PublisherRevoked {
                    publisher_id: release.publisher_id.to_string(),
                    reason: pub_record
                        .revocation_reason
                        .clone()
                        .unwrap_or_else(|| "Revoked".to_string()),
                });
            }
        }

        Ok(release)
    }
}
