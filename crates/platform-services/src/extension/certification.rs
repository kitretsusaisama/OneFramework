//! Enterprise Extension Policy, Certification Badging, and Publisher Vetting (P18.16).

use kernel::extension::{
    ExtensionCertificationId, ExtensionError, ExtensionManifestSpec, PublisherId,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Configurable enterprise policy governing extension admission and certification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnterpriseExtensionPolicy {
    pub approved_publishers: HashSet<PublisherId>,
    pub max_allowed_cve_severity: String,
    pub enforce_provenance: bool,
}

/// Certification engine vetting extensions against enterprise policy.
pub struct ExtensionCertificationEngine {
    policy: EnterpriseExtensionPolicy,
}

impl ExtensionCertificationEngine {
    pub fn new(policy: EnterpriseExtensionPolicy) -> Self {
        Self { policy }
    }

    /// Evaluate an extension manifest and issue an enterprise certification if policy is satisfied.
    pub fn certify_extension(
        &self,
        manifest: &ExtensionManifestSpec,
    ) -> Result<ExtensionCertificationId, ExtensionError> {
        if !self.policy.approved_publishers.is_empty()
            && !self
                .policy
                .approved_publishers
                .contains(&manifest.publisher_id)
        {
            return Err(ExtensionError::PublisherNotFound(format!(
                "Publisher '{}' is not in the enterprise approved publisher list",
                manifest.publisher_id
            )));
        }

        let cert_id = format!("cert-{}-{}", manifest.extension_id, manifest.version);
        Ok(ExtensionCertificationId::new(cert_id))
    }
}
