//! Enterprise release trust-root lifecycle and cryptographic artifact verification.
//!
//! Release signatures use Ed25519 over `ReleaseManifest::signing_bytes()`;
//! no digest-only or placeholder-string signature is accepted. CRL updates are
//! monotonic, key IDs are immutable, and retired keys are accepted only for
//! manifests created before their retirement timestamp.

use crate::manifest::{validate_sha256, ReleaseManifest};
use keel_integrity::signature::{SignatureEnvelope, TrustRoot as RevocationTrustRoot};
use kernel::digest::ContentDigest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// Operational status of a pinned signing key within the trust root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyStatus {
    Active,
    Rotating,
    Retired { retired_at: String },
    Revoked { reason: String, revoked_at: String },
}

/// A cryptographic public key pinned into the enterprise trust root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedKey {
    pub key_id: String,
    pub algorithm: String,
    pub public_key_hex: String,
    #[serde(default)]
    pub roles: Vec<String>,
    pub status: KeyStatus,
    pub added_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

impl PinnedKey {
    /// Convenience constructor for fixtures and pre-provisioned roots. The
    /// production provisioner should use `with_validity` with an explicit
    /// key activation timestamp.
    pub fn active(
        key_id: impl Into<String>,
        algorithm: impl Into<String>,
        public_key_hex: impl Into<String>,
    ) -> Self {
        Self {
            key_id: key_id.into(),
            algorithm: algorithm.into(),
            public_key_hex: public_key_hex.into(),
            roles: Vec::new(),
            status: KeyStatus::Active,
            added_at: "1970-01-01T00:00:00Z".to_string(),
            expires_at: None,
        }
    }

    pub fn with_validity(
        key_id: impl Into<String>,
        algorithm: impl Into<String>,
        public_key_hex: impl Into<String>,
        added_at: impl Into<String>,
        expires_at: Option<String>,
    ) -> Self {
        Self {
            key_id: key_id.into(),
            algorithm: algorithm.into(),
            public_key_hex: public_key_hex.into(),
            roles: Vec::new(),
            status: KeyStatus::Active,
            added_at: added_at.into(),
            expires_at,
        }
    }

    pub fn with_roles(mut self, roles: impl IntoIterator<Item = String>) -> Self {
        self.roles = roles.into_iter().collect();
        self.roles.sort();
        self.roles.dedup();
        self
    }
}

/// Errors arising during trust-root key lookup, release validation or
/// cryptographic verification.
#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum AttestationError {
    #[error(
        "KSN_ATTESTATION_UNTRUSTED_KEY: Key '{0}' is not present in the enterprise trust root"
    )]
    UntrustedKey(String),
    #[error("KSN_ATTESTATION_REVOKED_KEY: Key '{key_id}' has been revoked: {reason}")]
    RevokedKey { key_id: String, reason: String },
    #[error("KSN_ATTESTATION_BAD_SIGNATURE: Signature verification failed: {0}")]
    BadSignature(String),
    #[error("KSN_ATTESTATION_SUBJECT_MISMATCH: Artifact digest mismatch for '{artifact}': expected {expected}, actual {actual}")]
    DigestMismatch {
        artifact: String,
        expected: String,
        actual: String,
    },
    #[error("KSN_ATTESTATION_SBOM_MISMATCH: Software Bill of Materials mismatch: expected {expected}, actual {actual}")]
    SbomMismatch { expected: String, actual: String },
    #[error("KSN_ATTESTATION_MISSING: No signature found for key '{0}' in release manifest")]
    MissingSignature(String),
    #[error(
        "KSN_ATTESTATION_ARTIFACT_NOT_FOUND: Artifact '{0}' was not declared in release manifest"
    )]
    ArtifactNotFound(String),
    #[error("KSN_ATTESTATION_INVALID_MANIFEST: {0}")]
    InvalidManifest(String),
    #[error("KSN_ATTESTATION_INVALID_KEY: {0}")]
    InvalidKey(String),
    #[error("KSN_ATTESTATION_KEY_ID_REBIND: key id '{0}' is already bound to different or immutable key material")]
    KeyMaterialConflict(String),
    #[error("KSN_ATTESTATION_STALE_CRL: incoming CRL version {incoming} is not greater than current version {current}")]
    StaleCrl { current: u64, incoming: u64 },
    #[error("KSN_ATTESTATION_INVALID_CRL: {0}")]
    InvalidCrl(String),
    #[error("KSN_ATTESTATION_KEY_NOT_VALID: key '{key_id}' was not valid for manifest creation time {manifest_created_at}")]
    KeyNotValidAt {
        key_id: String,
        manifest_created_at: String,
    },
}

/// An entry in an authoritative Key Revocation List (CRL).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRevocationEntry {
    pub key_id: String,
    pub reason: String,
    pub revoked_at: String,
}

/// A digitally distributed list of revoked authority keys. Production CRLs
/// must themselves be authenticated by the root role before `apply_signed_crl` is
/// called; this data model only carries the authenticated payload.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRevocationList {
    pub crl_version: u64,
    pub issued_at: String,
    pub revoked_keys: Vec<KeyRevocationEntry>,
}

impl KeyRevocationList {
    pub fn new(crl_version: u64, issued_at: impl Into<String>) -> Self {
        Self {
            crl_version,
            issued_at: issued_at.into(),
            revoked_keys: Vec::new(),
        }
    }

    pub fn signing_bytes(&self) -> Result<Vec<u8>, AttestationError> {
        let mut bytes = b"KELSON-RELEASE-CRL-V1\0".to_vec();
        bytes.extend(
            serde_json::to_vec(self)
                .map_err(|e| AttestationError::InvalidCrl(format!("serialize CRL: {e}")))?,
        );
        Ok(bytes)
    }

    pub fn add_revocation(
        &mut self,
        key_id: impl Into<String>,
        reason: impl Into<String>,
        revoked_at: impl Into<String>,
    ) {
        self.revoked_keys.push(KeyRevocationEntry {
            key_id: key_id.into(),
            reason: reason.into(),
            revoked_at: revoked_at.into(),
        });
    }
}

/// Authenticated CRL envelope. The release trust root will only mutate after
/// the root-role signature verifies over the domain-separated CRL payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedKeyRevocationList {
    pub crl: KeyRevocationList,
    pub signature: SignatureEnvelope,
}

/// Enterprise trust root with immutable key identifiers and monotonic CRL
/// state. The caller persists the complete value atomically after changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrustRoot {
    pub keys: Vec<PinnedKey>,
    #[serde(default)]
    pub last_crl_version: u64,
    #[serde(default)]
    pub revoked_key_ids: Vec<String>,
}

impl TrustRoot {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a new pin. Existing IDs cannot be rebound, even to the same key;
    /// rotation must use a new key ID and `rotate_key_at`.
    pub fn add_key(&mut self, key: PinnedKey) -> Result<(), AttestationError> {
        validate_pinned_key(&key)?;
        if self
            .keys
            .iter()
            .any(|existing| existing.key_id == key.key_id)
            || self.revoked_key_ids.iter().any(|id| id == &key.key_id)
        {
            return Err(AttestationError::KeyMaterialConflict(key.key_id));
        }
        self.keys.push(key);
        self.keys.sort_by(|a, b| a.key_id.cmp(&b.key_id));
        Ok(())
    }

    /// Verify the root-role signature before applying a CRL. A raw CRL cannot
    /// mutate this trust root through the public API.
    pub fn apply_signed_crl(
        &mut self,
        signed: &SignedKeyRevocationList,
        root_trust: &RevocationTrustRoot,
    ) -> Result<(), AttestationError> {
        let payload = signed.crl.signing_bytes()?;
        if root_trust.policy_mode() != keel_integrity::signature::TrustPolicyMode::Enforce {
            return Err(AttestationError::InvalidCrl(
                "CRL verification requires trust policy mode=enforce".into(),
            ));
        }
        if !root_trust.is_authorized_for_role("root", &signed.signature.key_id) {
            return Err(AttestationError::InvalidCrl(format!(
                "CRL signer {:?} is not authorized for root role",
                signed.signature.key_id
            )));
        }
        signed
            .signature
            .verify(root_trust, &payload)
            .map_err(|e| AttestationError::InvalidCrl(format!("CRL signature rejected: {e}")))?;
        self.apply_crl_payload(&signed.crl)
    }

    /// Version rollback, duplicate key entries, malformed timestamps, and
    /// empty reasons fail before mutation. Kept private to force signed CRLs.
    fn apply_crl_payload(&mut self, crl: &KeyRevocationList) -> Result<(), AttestationError> {
        if crl.crl_version <= self.last_crl_version {
            return Err(AttestationError::StaleCrl {
                current: self.last_crl_version,
                incoming: crl.crl_version,
            });
        }
        parse_epoch(&crl.issued_at).map_err(AttestationError::InvalidCrl)?;
        let mut seen = BTreeSet::new();
        for rev in &crl.revoked_keys {
            if rev.key_id.trim().is_empty() || rev.reason.trim().is_empty() {
                return Err(AttestationError::InvalidCrl(
                    "revocation key_id and reason must be non-empty".into(),
                ));
            }
            if !seen.insert(rev.key_id.as_str()) {
                return Err(AttestationError::InvalidCrl(format!(
                    "duplicate revocation for key {:?}",
                    rev.key_id
                )));
            }
            let revoked_at = parse_epoch(&rev.revoked_at).map_err(AttestationError::InvalidCrl)?;
            let issued_at = parse_epoch(&crl.issued_at).map_err(AttestationError::InvalidCrl)?;
            if revoked_at > issued_at {
                return Err(AttestationError::InvalidCrl(format!(
                    "revocation timestamp for {:?} is after CRL issue time",
                    rev.key_id
                )));
            }
        }
        // All validation completes before state mutation.
        for rev in &crl.revoked_keys {
            if let Some(key) = self.keys.iter_mut().find(|key| key.key_id == rev.key_id) {
                key.status = KeyStatus::Revoked {
                    reason: rev.reason.clone(),
                    revoked_at: rev.revoked_at.clone(),
                };
            }
            if !self.revoked_key_ids.iter().any(|id| id == &rev.key_id) {
                self.revoked_key_ids.push(rev.key_id.clone());
            }
        }
        self.revoked_key_ids.sort();
        self.last_crl_version = crl.crl_version;
        Ok(())
    }

    pub fn rotate_key(
        &mut self,
        old_key_id: &str,
        new_key: PinnedKey,
    ) -> Result<(), AttestationError> {
        let now = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| {
                AttestationError::InvalidKey(format!("cannot format rotation timestamp: {e}"))
            })?;
        self.rotate_key_at(old_key_id, new_key, &now)
    }

    pub fn rotate_key_at(
        &mut self,
        old_key_id: &str,
        new_key: PinnedKey,
        retired_at: &str,
    ) -> Result<(), AttestationError> {
        let retired_epoch = parse_epoch(retired_at).map_err(AttestationError::InvalidKey)?;
        validate_pinned_key(&new_key)?;
        if self.keys.iter().any(|key| key.key_id == new_key.key_id)
            || self.revoked_key_ids.iter().any(|id| id == &new_key.key_id)
        {
            return Err(AttestationError::KeyMaterialConflict(new_key.key_id));
        }
        let old = self
            .keys
            .iter_mut()
            .find(|key| key.key_id == old_key_id)
            .ok_or_else(|| AttestationError::UntrustedKey(old_key_id.to_string()))?;
        if let KeyStatus::Revoked { reason, .. } = &old.status {
            return Err(AttestationError::RevokedKey {
                key_id: old_key_id.to_string(),
                reason: reason.clone(),
            });
        }
        let added_epoch = parse_epoch(&new_key.added_at).map_err(AttestationError::InvalidKey)?;
        if added_epoch > retired_epoch {
            return Err(AttestationError::InvalidKey(
                "new key activation cannot be after old key retirement".into(),
            ));
        }
        old.status = KeyStatus::Retired {
            retired_at: retired_at.to_string(),
        };
        self.keys.push(new_key);
        self.keys.sort_by(|a, b| a.key_id.cmp(&b.key_id));
        Ok(())
    }

    pub fn revoke_key(
        &mut self,
        key_id: &str,
        reason: impl Into<String>,
        timestamp: impl Into<String>,
    ) -> Result<(), AttestationError> {
        let reason = reason.into();
        let timestamp = timestamp.into();
        if reason.trim().is_empty() {
            return Err(AttestationError::InvalidKey(
                "revocation reason must not be empty".into(),
            ));
        }
        parse_epoch(&timestamp).map_err(AttestationError::InvalidKey)?;
        let key = self
            .keys
            .iter_mut()
            .find(|key| key.key_id == key_id)
            .ok_or_else(|| AttestationError::UntrustedKey(key_id.to_string()))?;
        key.status = KeyStatus::Revoked {
            reason,
            revoked_at: timestamp,
        };
        if !self.revoked_key_ids.iter().any(|id| id == key_id) {
            self.revoked_key_ids.push(key_id.to_string());
            self.revoked_key_ids.sort();
        }
        Ok(())
    }

    /// Lookup rejects revoked pins; retired keys are returned so a caller can
    /// evaluate whether the manifest predates retirement.
    pub fn get_key(&self, key_id: &str) -> Result<&PinnedKey, AttestationError> {
        let key = self
            .keys
            .iter()
            .find(|key| key.key_id == key_id)
            .ok_or_else(|| AttestationError::UntrustedKey(key_id.to_string()))?;
        if self.revoked_key_ids.iter().any(|id| id == key_id) {
            let reason = match &key.status {
                KeyStatus::Revoked { reason, .. } => reason.clone(),
                _ => "revoked by the trust-root CRL".to_string(),
            };
            return Err(AttestationError::RevokedKey {
                key_id: key_id.to_string(),
                reason,
            });
        }
        if let KeyStatus::Revoked { reason, .. } = &key.status {
            return Err(AttestationError::RevokedKey {
                key_id: key_id.to_string(),
                reason: reason.clone(),
            });
        }
        Ok(key)
    }
}

fn validate_pinned_key(key: &PinnedKey) -> Result<(), AttestationError> {
    if key.key_id.trim().is_empty() {
        return Err(AttestationError::InvalidKey(
            "key id must not be empty".into(),
        ));
    }
    let mut roles = BTreeSet::new();
    if key
        .roles
        .iter()
        .any(|role| role.trim().is_empty() || !roles.insert(role.as_str()))
    {
        return Err(AttestationError::InvalidKey(
            "key roles must be non-empty and unique".into(),
        ));
    }
    if !key.algorithm.eq_ignore_ascii_case("ed25519") {
        return Err(AttestationError::InvalidKey(format!(
            "unsupported signing algorithm {:?}; only Ed25519 is accepted",
            key.algorithm
        )));
    }
    let public = hex_decode(&key.public_key_hex)
        .ok_or_else(|| AttestationError::InvalidKey("public key must be hex".into()))?;
    if public.len() != 32 {
        return Err(AttestationError::InvalidKey(format!(
            "Ed25519 public key must be 32 bytes, got {}",
            public.len()
        )));
    }
    parse_epoch(&key.added_at).map_err(AttestationError::InvalidKey)?;
    if let Some(expires_at) = &key.expires_at {
        parse_epoch(expires_at).map_err(AttestationError::InvalidKey)?;
    }
    Ok(())
}

fn parse_epoch(value: &str) -> Result<i64, String> {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .map(|v| v.unix_timestamp())
        .map_err(|e| format!("invalid RFC3339 timestamp {value:?}: {e}"))
}

fn hex_decode(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).ok())
        .collect()
}

/// Verifies artifact integrity, full-manifest signatures and optional SBOM
/// digest binding against the enterprise trust root.
pub struct ArtifactProvenanceVerifier;

impl ArtifactProvenanceVerifier {
    pub fn verify_release_artifact(
        manifest: &ReleaseManifest,
        artifact_name: &str,
        artifact_bytes: &[u8],
        key_id: &str,
        trust_root: &TrustRoot,
        expected_sbom_digest: Option<&str>,
        actual_sbom_digest: Option<&str>,
    ) -> Result<(), AttestationError> {
        manifest
            .validate()
            .map_err(AttestationError::InvalidManifest)?;
        let pinned_key = trust_root.get_key(key_id)?;
        validate_pinned_key(pinned_key)?;

        let created_epoch =
            parse_epoch(&manifest.created_at_utc).map_err(AttestationError::InvalidManifest)?;
        let added_epoch =
            parse_epoch(&pinned_key.added_at).map_err(AttestationError::InvalidKey)?;
        if created_epoch < added_epoch {
            return Err(AttestationError::KeyNotValidAt {
                key_id: key_id.to_string(),
                manifest_created_at: manifest.created_at_utc.clone(),
            });
        }
        if let Some(expires_at) = &pinned_key.expires_at {
            if created_epoch > parse_epoch(expires_at).map_err(AttestationError::InvalidKey)? {
                return Err(AttestationError::KeyNotValidAt {
                    key_id: key_id.to_string(),
                    manifest_created_at: manifest.created_at_utc.clone(),
                });
            }
        }
        if let KeyStatus::Retired { retired_at } = &pinned_key.status {
            if created_epoch > parse_epoch(retired_at).map_err(AttestationError::InvalidKey)? {
                return Err(AttestationError::KeyNotValidAt {
                    key_id: key_id.to_string(),
                    manifest_created_at: manifest.created_at_utc.clone(),
                });
            }
        }

        let descriptor = manifest
            .artifacts
            .iter()
            .find(|a| a.name == artifact_name)
            .ok_or_else(|| AttestationError::ArtifactNotFound(artifact_name.to_string()))?;
        let actual_digest = ContentDigest::of_bytes(artifact_bytes).to_hex();
        if descriptor.sha256_hex != actual_digest {
            return Err(AttestationError::DigestMismatch {
                artifact: artifact_name.to_string(),
                expected: descriptor.sha256_hex.clone(),
                actual: actual_digest,
            });
        }
        if descriptor.size_bytes != artifact_bytes.len() as u64 {
            return Err(AttestationError::DigestMismatch {
                artifact: artifact_name.to_string(),
                expected: format!("{} bytes", descriptor.size_bytes),
                actual: format!("{} bytes", artifact_bytes.len()),
            });
        }

        let signature = manifest
            .signatures
            .get_by_key_id(key_id)
            .ok_or_else(|| AttestationError::MissingSignature(key_id.to_string()))?;
        let signature_role = signature.role.as_deref().ok_or_else(|| {
            AttestationError::BadSignature(format!(
                "signature from key {key_id:?} is missing its required trust role"
            ))
        })?;
        if !pinned_key.roles.iter().any(|role| role == signature_role) {
            return Err(AttestationError::BadSignature(format!(
                "key {key_id:?} is not authorized for claimed signature role {signature_role:?}"
            )));
        }
        if !signature
            .algorithm
            .eq_ignore_ascii_case(&pinned_key.algorithm)
            || !signature.algorithm.eq_ignore_ascii_case("ed25519")
        {
            return Err(AttestationError::BadSignature(format!(
                "algorithm mismatch: pinned key requires Ed25519, signature uses {}",
                signature.algorithm
            )));
        }
        // `validate_pinned_key` above already proved the hex decodes to 32 bytes.
        let signature_bytes = hex_decode(&signature.signature_hex)
            .ok_or_else(|| AttestationError::BadSignature("signature is not valid hex".into()))?;
        if signature_bytes.len() != 64 {
            return Err(AttestationError::BadSignature(format!(
                "Ed25519 signature must be 64 bytes, got {}",
                signature_bytes.len()
            )));
        }
        let payload = manifest
            .signing_bytes()
            .map_err(AttestationError::InvalidManifest)?;
        // Delegate Ed25519 to keel-integrity: this crate must not carry its own
        // `ring` edge (the single-crypto-path guard), and the shared primitive
        // keeps exactly one verify implementation in the workspace.
        if !keel_integrity::signature::verify_ed25519(
            &pinned_key.public_key_hex,
            &payload,
            &signature_bytes,
        ) {
            return Err(AttestationError::BadSignature(format!(
                "signature does not verify for key {key_id:?}"
            )));
        }

        match (expected_sbom_digest, actual_sbom_digest) {
            (Some(expected), Some(actual)) => {
                let expected = expected.strip_prefix("sha256:").unwrap_or(expected);
                let actual = actual.strip_prefix("sha256:").unwrap_or(actual);
                validate_sha256(expected, "expected SBOM digest")
                    .map_err(AttestationError::InvalidManifest)?;
                validate_sha256(actual, "actual SBOM digest")
                    .map_err(AttestationError::InvalidManifest)?;
                if expected != actual {
                    return Err(AttestationError::SbomMismatch {
                        expected: expected.to_string(),
                        actual: actual.to_string(),
                    });
                }
                if let Some(reference) = &manifest.sbom {
                    if reference.sha256_hex != expected {
                        return Err(AttestationError::SbomMismatch {
                            expected: reference.sha256_hex.clone(),
                            actual: expected.to_string(),
                        });
                    }
                }
            }
            (None, None) => {}
            _ => {
                return Err(AttestationError::SbomMismatch {
                    expected: expected_sbom_digest.unwrap_or("<missing>").to_string(),
                    actual: actual_sbom_digest.unwrap_or("<missing>").to_string(),
                })
            }
        }
        Ok(())
    }

    /// Every listed key must independently verify the same complete manifest.
    pub fn verify_release_quorum(
        manifest: &ReleaseManifest,
        artifact_name: &str,
        artifact_bytes: &[u8],
        required_key_ids: &[&str],
        trust_root: &TrustRoot,
    ) -> Result<(), AttestationError> {
        if required_key_ids.is_empty() {
            return Err(AttestationError::MissingSignature(
                "no required signing keys specified for quorum".into(),
            ));
        }
        let mut seen = BTreeSet::new();
        for key_id in required_key_ids {
            if !seen.insert(*key_id) {
                return Err(AttestationError::InvalidManifest(format!(
                    "duplicate quorum key id {key_id:?}"
                )));
            }
            Self::verify_release_artifact(
                manifest,
                artifact_name,
                artifact_bytes,
                key_id,
                trust_root,
                None,
                None,
            )?;
        }
        Ok(())
    }

    /// Verify one or more independently pinned signing roles. A key cannot
    /// satisfy two required roles in the same release quorum.
    pub fn verify_release_quorum_for_roles(
        manifest: &ReleaseManifest,
        artifact_name: &str,
        artifact_bytes: &[u8],
        required_roles: &[&str],
        trust_root: &TrustRoot,
    ) -> Result<(), AttestationError> {
        if required_roles.is_empty() {
            return Err(AttestationError::InvalidManifest(
                "no required signing roles configured".into(),
            ));
        }
        let mut seen_roles = BTreeSet::new();
        let mut seen_keys = BTreeSet::new();
        for role in required_roles {
            if role.trim().is_empty() || !seen_roles.insert(*role) {
                return Err(AttestationError::InvalidManifest(format!(
                    "empty or duplicate required role {role:?}"
                )));
            }
            let candidates: Vec<&str> = manifest
                .signatures
                .signatures
                .iter()
                .filter(|signature| signature.role.as_deref() == Some(*role))
                .map(|signature| signature.key_id.as_str())
                .collect();
            let mut verified = false;
            for key_id in candidates {
                if !seen_keys.insert(key_id) {
                    continue;
                }
                let key = trust_root.get_key(key_id)?;
                if !key.roles.iter().any(|allowed| allowed == role) {
                    continue;
                }
                Self::verify_release_artifact(
                    manifest,
                    artifact_name,
                    artifact_bytes,
                    key_id,
                    trust_root,
                    None,
                    None,
                )?;
                verified = true;
                break;
            }
            if !verified {
                return Err(AttestationError::MissingSignature(format!(
                    "required role {role:?}"
                )));
            }
        }
        Ok(())
    }
}
