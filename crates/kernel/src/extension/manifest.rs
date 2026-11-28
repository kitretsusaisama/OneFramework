//! Canonical Manifest Specification and Validation Engine (P18.2).

use crate::extension::capability::{ExtensionCapability, ExtensionDependency};
use crate::extension::error::ExtensionError;
use crate::extension::identity::{
    AbiVersion, ExtensionId, ExtensionVersion, ManifestVersion, PackageDigest, PublisherId,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Formal specification for an extension package manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifestSpec {
    pub extension_id: ExtensionId,
    pub name: String,
    pub version: ExtensionVersion,
    pub publisher_id: PublisherId,
    pub manifest_version: ManifestVersion,
    pub target_abi: AbiVersion,
    pub capabilities: Vec<ExtensionCapability>,
    pub dependencies: Vec<ExtensionDependency>,
    pub package_digest: PackageDigest,
    pub network_egress_allowlist: Vec<String>,
}

impl ExtensionManifestSpec {
    pub fn new(
        extension_id: ExtensionId,
        name: impl Into<String>,
        version: ExtensionVersion,
        publisher_id: PublisherId,
        package_digest: PackageDigest,
    ) -> Self {
        Self {
            extension_id,
            name: name.into(),
            version,
            publisher_id,
            manifest_version: ManifestVersion(1),
            target_abi: AbiVersion(1),
            capabilities: Vec::new(),
            dependencies: Vec::new(),
            package_digest,
            network_egress_allowlist: Vec::new(),
        }
    }

    pub fn with_capability(mut self, cap: ExtensionCapability) -> Self {
        self.capabilities.push(cap);
        self
    }

    pub fn with_dependency(mut self, dep: ExtensionDependency) -> Self {
        self.dependencies.push(dep);
        self
    }

    pub fn with_network_egress(mut self, host: impl Into<String>) -> Self {
        self.network_egress_allowlist.push(host.into());
        self
    }
}

/// Validation engine evaluating manifest syntax, duplicate fields, and compatibility invariants.
pub struct ManifestValidator;

impl ManifestValidator {
    pub fn validate(spec: &ExtensionManifestSpec) -> Result<(), ExtensionError> {
        if spec.name.trim().is_empty() {
            return Err(ExtensionError::InvalidManifest(
                "Extension name cannot be empty".to_string(),
            ));
        }

        // Check for duplicate capabilities
        let mut seen_caps = HashSet::new();
        for cap in &spec.capabilities {
            if !seen_caps.insert(cap) {
                return Err(ExtensionError::InvalidManifest(format!(
                    "Duplicate capability declaration: {:?}",
                    cap
                )));
            }
        }

        // ABI version check
        if spec.target_abi.0 != 1 {
            return Err(ExtensionError::IncompatibleAbi {
                expected: 1,
                actual: spec.target_abi.0,
            });
        }

        // Network egress validation: if network egress declared, must have allowlist entries
        for cap in &spec.capabilities {
            if let ExtensionCapability::NetworkEgress { hosts } = cap {
                if hosts.is_empty() && spec.network_egress_allowlist.is_empty() {
                    return Err(ExtensionError::InvalidManifest(
                        "NetworkEgress capability declared without explicit host allowlist"
                            .to_string(),
                    ));
                }
            }
        }

        Ok(())
    }
}
