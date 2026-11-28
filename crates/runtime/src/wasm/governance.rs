//! Extension & Component Governance for WebAssembly modules (Phase 7 - P7.4).
//!
//! Enforces:
//! - EXT-001: Cryptographic publisher identity and signature verification.
//! - EXT-002: Key revocation lists and emergency extension quarantine.
//! - EXT-003: Strict declared-vs-granted capability enforcement (default-zero).
//! - EXT-004: ABI version compatibility validation.
//! - EXT-005: Content-digest integrity match between manifest and binary bytes.

use crate::wasm::sandbox::WasmGuestContext;
use kernel::digest::ContentDigest;
use kernel::error::AppError;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

/// The current host WebAssembly ABI generation supported by this runtime.
pub const CURRENT_HOST_ABI_VERSION: u32 = 1;

/// Specific errors for extension governance and verification.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ExtensionGovernanceError {
    #[error("EXT-001: Unknown or untrusted publisher '{0}'")]
    UntrustedPublisher(String),

    #[error("EXT-001: Invalid cryptographic signature for publisher '{0}'")]
    InvalidSignature(String),

    #[error("EXT-002: Publisher '{0}' has been revoked: {1}")]
    PublisherRevoked(String, String),

    #[error("EXT-002: Extension '{0}' is quarantined: {1}")]
    ExtensionQuarantined(String, String),

    #[error("EXT-004: Incompatible ABI version {extension_abi} (host supports {host_abi})")]
    IncompatibleAbiVersion {
        extension_abi: u32,
        host_abi: u32,
    },

    #[error("EXT-005: Binary digest mismatch: manifest expected {expected}, actual binary was {actual}")]
    BinaryDigestMismatch {
        expected: String,
        actual: String,
    },

    #[error("EXT-003: Undeclared capability '{capability}' requested by extension '{extension_id}'")]
    UndeclaredCapabilityRequested {
        extension_id: String,
        capability: String,
    },

    #[error("EXT-003: Extension '{extension_id}' denied capability '{capability}' by tenant policy")]
    CapabilityDeniedByPolicy {
        extension_id: String,
        capability: String,
    },
}

impl From<ExtensionGovernanceError> for AppError {
    fn from(err: ExtensionGovernanceError) -> Self {
        AppError::unauthorized(err.to_string())
    }
}

/// Declared manifest for an external extension or component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub extension_id: String,
    pub name: String,
    pub version: String,
    pub publisher_id: String,
    pub target_abi_version: u32,
    pub declared_capabilities: Vec<String>,
    pub binary_digest: ContentDigest,
}

impl ExtensionManifest {
    pub fn new(
        extension_id: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        publisher_id: impl Into<String>,
        target_abi_version: u32,
        declared_capabilities: Vec<String>,
        wasm_bytes: &[u8],
    ) -> Self {
        Self {
            extension_id: extension_id.into(),
            name: name.into(),
            version: version.into(),
            publisher_id: publisher_id.into(),
            target_abi_version,
            declared_capabilities,
            binary_digest: ContentDigest::of_bytes(wasm_bytes),
        }
    }
}

/// Validated extension metadata guaranteed to satisfy cryptographic and ABI invariants.
#[derive(Debug, Clone)]
pub struct ValidatedExtension {
    pub manifest: ExtensionManifest,
    pub verified_at_abi: u32,
}

/// Central governance engine managing publisher identity, revocation, and capability boundaries.
#[derive(Debug, Default)]
pub struct ExtensionGovernanceEngine {
    trusted_publishers: HashMap<String, String>, // publisher_id -> public_key_or_cert
    revoked_publishers: HashMap<String, String>, // publisher_id -> revocation_reason
    quarantined_extensions: HashMap<String, String>, // extension_id -> quarantine_reason
}

impl ExtensionGovernanceEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a trusted publisher identity with its public key.
    pub fn register_publisher(
        &mut self,
        publisher_id: impl Into<String>,
        public_key: impl Into<String>,
    ) {
        self.trusted_publishers
            .insert(publisher_id.into(), public_key.into());
    }

    /// Revokes a publisher identity across the entire cluster.
    pub fn revoke_publisher(
        &mut self,
        publisher_id: impl Into<String>,
        reason: impl Into<String>,
    ) {
        let pub_id = publisher_id.into();
        self.revoked_publishers.insert(pub_id, reason.into());
    }

    /// Quarantines an extension immediately in response to a vulnerability or incident.
    pub fn quarantine_extension(
        &mut self,
        extension_id: impl Into<String>,
        reason: impl Into<String>,
    ) {
        self.quarantined_extensions
            .insert(extension_id.into(), reason.into());
    }

    /// Lifts quarantine for an extension after remediation.
    pub fn unquarantine_extension(&mut self, extension_id: &str) {
        self.quarantined_extensions.remove(extension_id);
    }

    /// Verifies the cryptographic integrity, ABI compatibility, and revocation state of an extension.
    pub fn validate_extension(
        &self,
        manifest: &ExtensionManifest,
        wasm_bytes: &[u8],
        is_signature_valid: bool,
    ) -> Result<ValidatedExtension, ExtensionGovernanceError> {
        // 1. Check publisher revocation
        if let Some(reason) = self.revoked_publishers.get(&manifest.publisher_id) {
            return Err(ExtensionGovernanceError::PublisherRevoked(
                manifest.publisher_id.clone(),
                reason.clone(),
            ));
        }

        // 2. Check extension quarantine
        if let Some(reason) = self.quarantined_extensions.get(&manifest.extension_id) {
            return Err(ExtensionGovernanceError::ExtensionQuarantined(
                manifest.extension_id.clone(),
                reason.clone(),
            ));
        }

        // 3. Verify publisher is in trusted registry
        if !self.trusted_publishers.contains_key(&manifest.publisher_id) {
            return Err(ExtensionGovernanceError::UntrustedPublisher(
                manifest.publisher_id.clone(),
            ));
        }

        // 4. Verify cryptographic signature
        if !is_signature_valid {
            return Err(ExtensionGovernanceError::InvalidSignature(
                manifest.publisher_id.clone(),
            ));
        }

        // 5. Verify binary content digest
        let actual_digest = ContentDigest::of_bytes(wasm_bytes);
        if actual_digest != manifest.binary_digest {
            return Err(ExtensionGovernanceError::BinaryDigestMismatch {
                expected: manifest.binary_digest.to_hex(),
                actual: actual_digest.to_hex(),
            });
        }

        // 6. Verify ABI compatibility
        if manifest.target_abi_version != CURRENT_HOST_ABI_VERSION {
            return Err(ExtensionGovernanceError::IncompatibleAbiVersion {
                extension_abi: manifest.target_abi_version,
                host_abi: CURRENT_HOST_ABI_VERSION,
            });
        }

        Ok(ValidatedExtension {
            manifest: manifest.clone(),
            verified_at_abi: CURRENT_HOST_ABI_VERSION,
        })
    }

    /// Authorizes and provisions a `WasmGuestContext` enforcing default-zero capability restrictions.
    pub fn prepare_guest_context(
        &self,
        validated: &ValidatedExtension,
        tenant_id: TenantId,
        tenant_granted_capabilities: &HashSet<String>,
    ) -> Result<WasmGuestContext, ExtensionGovernanceError> {
        let mut ctx = WasmGuestContext::new(tenant_id);

        for cap in &validated.manifest.declared_capabilities {
            if !tenant_granted_capabilities.contains(cap) {
                return Err(ExtensionGovernanceError::CapabilityDeniedByPolicy {
                    extension_id: validated.manifest.extension_id.clone(),
                    capability: cap.clone(),
                });
            }
            ctx = ctx.with_capability(cap);
        }

        Ok(ctx)
    }
}
