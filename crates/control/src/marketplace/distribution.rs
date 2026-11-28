//! Extension distribution packaging, channels, and fleet-wide revocation lists (P10.7).

use crate::marketplace::catalog::{ExtensionManifest, ExtensionRelease};
use crate::marketplace::error::MarketplaceError;
use crate::marketplace::publisher::PublisherId;
use kernel::digest::ContentDigest;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Distribution release channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DistributionChannel {
    Stable,
    Beta,
    Nightly,
}

/// A sealed package prepared for fleet distribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DistributionPackage {
    pub extension_id: String,
    pub version: String,
    pub channel: DistributionChannel,
    pub manifest: ExtensionManifest,
    pub package_digest: ContentDigest,
    pub binary_bytes: Vec<u8>,
    pub signature: String,
}

impl DistributionPackage {
    /// Validates package integrity against digest and binary bytes.
    pub fn verify_integrity(&self) -> Result<(), MarketplaceError> {
        let actual = ContentDigest::of_bytes(&self.binary_bytes);
        if actual != self.package_digest {
            return Err(MarketplaceError::PackageDigestMismatch {
                expected: self.package_digest.to_hex(),
                actual: actual.to_hex(),
            });
        }
        Ok(())
    }
}

/// Dynamic fleet-wide revocation list ensuring emergency containment of compromised extensions.
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionRevocationList {
    pub revoked_publishers: HashMap<PublisherId, String>,
    pub quarantined_extensions: HashMap<String, String>,
}

impl ExtensionRevocationList {
    pub fn new() -> Self {
        Self {
            revoked_publishers: HashMap::new(),
            quarantined_extensions: HashMap::new(),
        }
    }

    pub fn revoke_publisher(&mut self, publisher_id: PublisherId, reason: String) {
        self.revoked_publishers.insert(publisher_id, reason);
    }

    pub fn quarantine_extension(&mut self, extension_id: String, reason: String) {
        self.quarantined_extensions.insert(extension_id, reason);
    }

    /// Checks if a publisher or extension is revoked/quarantined.
    pub fn check_revocation(
        &self,
        publisher_id: &PublisherId,
        extension_id: &str,
    ) -> Result<(), MarketplaceError> {
        if let Some(reason) = self.revoked_publishers.get(publisher_id) {
            return Err(MarketplaceError::PublisherRevoked {
                publisher_id: publisher_id.to_string(),
                reason: reason.clone(),
            });
        }

        if let Some(reason) = self.quarantined_extensions.get(extension_id) {
            return Err(MarketplaceError::ExtensionQuarantined {
                extension_id: extension_id.to_string(),
                reason: reason.clone(),
            });
        }

        Ok(())
    }
}

/// Coordinator for distributing extensions across fleet regions.
pub struct FleetExtensionDistributor {
    revocation_list: ExtensionRevocationList,
}

impl FleetExtensionDistributor {
    pub fn new(revocation_list: ExtensionRevocationList) -> Self {
        Self { revocation_list }
    }

    /// Prepares a distribution package for an approved extension release.
    pub fn prepare_package(
        &self,
        release: &ExtensionRelease,
        channel: DistributionChannel,
        binary_bytes: Vec<u8>,
        target_abi_version: u32,
    ) -> Result<DistributionPackage, MarketplaceError> {
        // 1. Check revocation list
        self.revocation_list
            .check_revocation(&release.publisher_id, &release.extension_id)?;

        // 2. Validate ABI compatibility
        if !release
            .manifest
            .supported_abi_versions
            .contains(&target_abi_version)
        {
            return Err(MarketplaceError::VersionIncompatible {
                requested: format!("ABI v{target_abi_version}"),
                supported: format!("{:?}", release.manifest.supported_abi_versions),
            });
        }

        let pkg = DistributionPackage {
            extension_id: release.extension_id.clone(),
            version: release.version.clone(),
            channel,
            manifest: release.manifest.clone(),
            package_digest: release.package_digest,
            binary_bytes,
            signature: release.signature.clone(),
        };

        // 3. Verify digest matches binary bytes
        pkg.verify_integrity()?;

        Ok(pkg)
    }

    pub fn revocation_list(&self) -> &ExtensionRevocationList {
        &self.revocation_list
    }

    pub fn revocation_list_mut(&mut self) -> &mut ExtensionRevocationList {
        &mut self.revocation_list
    }
}
