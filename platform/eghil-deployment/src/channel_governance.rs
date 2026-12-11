//! KF15.07 signed release-channel promotion, quorum approvals and evidence retention.
//!
//! A promotion request is immutable and content-addressed. Approval signatures
//! cover the same canonical bytes and must come from distinct actors and
//! distinct trusted keys in each required role. Channel sequence is monotonic;
//! a same-sequence retry is accepted only when the complete pointer digest is
//! identical. The store adapter is responsible for durable CAS publication.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use eghil_foundation::AppError;
use eghil_integrity::signature::{SignatureEnvelope, TrustRoot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::channels::ChannelKind;
use crate::fs_guard::FileOperationGuard;
use crate::ports::BoxFuture;

const CHANNEL_PROMOTION_DOMAIN: &[u8] = b"KELSON-CHANNEL-PROMOTION-V1\0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelPromotionRequest {
    pub schema: u32,
    pub channel: String,
    pub version: String,
    pub sequence: u64,
    pub artifact_sha256: String,
    pub manifest_sha256: String,
    pub sbom_sha256: String,
    pub provenance_sha256: String,
    pub compatibility_sha256: String,
    pub requested_by: String,
    pub requested_at_epoch: i64,
}

impl ChannelPromotionRequest {
    pub fn signing_bytes(&self) -> Result<Vec<u8>, AppError> {
        self.validate()?;
        let mut bytes = CHANNEL_PROMOTION_DOMAIN.to_vec();
        bytes.extend(
            serde_json::to_vec(self)
                .map_err(|e| AppError::internal(format!("serialize channel promotion: {e}")))?,
        );
        Ok(bytes)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.schema != 1
            || self.sequence == 0
            || self.version.trim().is_empty()
            || self.requested_by.trim().is_empty()
        {
            return Err(AppError::validation(
                "channel promotion schema, sequence, version or requester is invalid",
            ));
        }
        crate::install::compare_versions(&self.version, &self.version).map_err(|e| {
            AppError::validation(format!(
                "channel promotion version is invalid: {}",
                e.public_message
            ))
        })?;
        ChannelKind::parse(&self.channel).map_err(AppError::validation)?;
        for (label, digest) in [
            ("artifact", &self.artifact_sha256),
            ("manifest", &self.manifest_sha256),
            ("SBOM", &self.sbom_sha256),
            ("provenance", &self.provenance_sha256),
            ("compatibility", &self.compatibility_sha256),
        ] {
            if !is_canonical_sha256(digest) {
                return Err(AppError::validation(format!(
                    "{label} digest must be 64 lowercase hexadecimal characters"
                )));
            }
        }
        if self.requested_at_epoch <= 0 {
            return Err(AppError::validation("requested_at_epoch must be positive"));
        }
        Ok(())
    }

    pub fn digest(&self) -> Result<String, AppError> {
        Ok(sha256(&self.signing_bytes()?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelApproval {
    pub actor_id: String,
    pub role: String,
    pub key_id: String,
    pub approved_at_epoch: i64,
    pub signature: SignatureEnvelope,
}

impl ChannelApproval {
    /// Bind the approval identity, role, key and timestamp to the exact
    /// promotion request. Signing only the request would allow an attacker to
    /// rewrite who approved it or which role the approval claims.
    pub fn signing_bytes(&self, request: &ChannelPromotionRequest) -> Result<Vec<u8>, AppError> {
        if self.actor_id.trim().is_empty()
            || self.role.trim().is_empty()
            || self.key_id.trim().is_empty()
            || self.approved_at_epoch <= 0
        {
            return Err(AppError::validation(
                "channel approval identity, role, key and timestamp are required",
            ));
        }
        #[derive(Serialize)]
        struct ApprovalPayload<'a> {
            request_digest: String,
            actor_id: &'a str,
            role: &'a str,
            key_id: &'a str,
            approved_at_epoch: i64,
        }
        let payload = ApprovalPayload {
            request_digest: request.digest()?,
            actor_id: &self.actor_id,
            role: &self.role,
            key_id: &self.key_id,
            approved_at_epoch: self.approved_at_epoch,
        };
        let mut bytes = b"KELSON-CHANNEL-APPROVAL-V1\0".to_vec();
        bytes.extend(
            serde_json::to_vec(&payload)
                .map_err(|e| AppError::internal(format!("serialize channel approval: {e}")))?,
        );
        Ok(bytes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedChannelPromotion {
    pub request: ChannelPromotionRequest,
    pub approvals: Vec<ChannelApproval>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelApprovalPolicy {
    /// Required approval count per role.
    pub role_quorum: BTreeMap<String, usize>,
    /// Only keys explicitly assigned to a role can satisfy that role.
    pub role_keys: BTreeMap<String, BTreeSet<String>>,
    pub require_distinct_actors: bool,
    pub require_distinct_keys: bool,
    pub maximum_approval_age_seconds: u64,
}

impl ChannelApprovalPolicy {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.role_quorum.is_empty() {
            return Err(AppError::validation(
                "channel promotion policy requires at least one approval role",
            ));
        }
        if self.maximum_approval_age_seconds == 0
            || self.maximum_approval_age_seconds > i64::MAX as u64
        {
            return Err(AppError::validation(
                "maximum approval age must be positive and fit a signed timestamp",
            ));
        }
        for (role, quorum) in &self.role_quorum {
            if role.trim().is_empty() || *quorum == 0 {
                return Err(AppError::validation(
                    "approval role and quorum must be non-empty and positive",
                ));
            }
            let keys = self.role_keys.get(role).ok_or_else(|| {
                AppError::validation(format!("no trusted key set configured for role {role:?}"))
            })?;
            if keys.len() < *quorum {
                return Err(AppError::validation(format!(
                    "role {role:?} has fewer trusted keys than its quorum"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelHead {
    pub schema: u32,
    pub channel: String,
    pub sequence: u64,
    pub version: String,
    pub request_digest: String,
    pub promoted_at_epoch: i64,
    pub evidence_bundle_sha256: String,
}

pub trait ChannelHeadStore: Send + Sync {
    fn load(&self, channel: &str) -> BoxFuture<'_, Result<Option<ChannelHead>, AppError>>;
    fn compare_and_swap(
        &self,
        channel: &str,
        expected_sequence: Option<u64>,
        next: ChannelHead,
    ) -> BoxFuture<'_, Result<(), AppError>>;
}

pub struct ChannelGovernance {
    trust: TrustRoot,
    policy: ChannelApprovalPolicy,
    store: std::sync::Arc<dyn ChannelHeadStore>,
    evidence: std::sync::Arc<dyn ChannelEvidenceStore>,
}

impl ChannelGovernance {
    pub fn new(
        trust: TrustRoot,
        policy: ChannelApprovalPolicy,
        store: std::sync::Arc<dyn ChannelHeadStore>,
        evidence: std::sync::Arc<dyn ChannelEvidenceStore>,
    ) -> Result<Self, AppError> {
        policy.validate()?;
        if trust.policy_mode() != eghil_integrity::signature::TrustPolicyMode::Enforce {
            return Err(AppError::validation(
                "channel promotion requires trust policy mode=enforce",
            ));
        }
        Ok(Self {
            trust,
            policy,
            store,
            evidence,
        })
    }

    pub fn verify_approvals(
        &self,
        promotion: &ApprovedChannelPromotion,
        now_epoch: i64,
    ) -> Result<String, AppError> {
        if now_epoch <= 0 {
            return Err(AppError::validation(
                "current approval verification time must be a positive epoch",
            ));
        }
        promotion.request.signing_bytes()?;
        if promotion.request.requested_at_epoch <= 0
            || promotion.request.requested_at_epoch > now_epoch.saturating_add(300)
            || now_epoch.saturating_sub(promotion.request.requested_at_epoch)
                > self.policy.maximum_approval_age_seconds as i64
        {
            return Err(AppError::validation(
                "promotion request is outside the allowed age window",
            ));
        }
        let mut actors = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for approval in &promotion.approvals {
            if approval.actor_id.trim().is_empty()
                || approval.key_id.trim().is_empty()
                || approval.role.trim().is_empty()
            {
                return Err(AppError::validation(
                    "approval actor, role and key id are required",
                ));
            }
            if approval.approved_at_epoch <= 0
                || approval.approved_at_epoch > now_epoch.saturating_add(300)
                || now_epoch.saturating_sub(approval.approved_at_epoch)
                    > self.policy.maximum_approval_age_seconds as i64
            {
                return Err(AppError::validation(format!(
                    "approval from actor {:?} is outside the allowed time window",
                    approval.actor_id
                )));
            }
            let allowed = self.policy.role_keys.get(&approval.role).ok_or_else(|| {
                AppError::validation(format!(
                    "approval role {:?} is not configured",
                    approval.role
                ))
            })?;
            if !allowed.contains(&approval.key_id) || approval.signature.key_id != approval.key_id {
                return Err(AppError::validation(format!(
                    "key {:?} is not authorized for role {:?}",
                    approval.key_id, approval.role
                )));
            }
            if self.policy.require_distinct_actors && !actors.insert(approval.actor_id.clone()) {
                return Err(AppError::validation(format!(
                    "approval actor {:?} was counted more than once",
                    approval.actor_id
                )));
            }
            if self.policy.require_distinct_keys && !keys.insert(approval.key_id.clone()) {
                return Err(AppError::validation(format!(
                    "approval key {:?} was counted more than once",
                    approval.key_id
                )));
            }
            if !self
                .trust
                .is_authorized_for_role(&approval.role, &approval.key_id)
            {
                return Err(AppError::validation(format!(
                    "key {:?} is not assigned to trust-root role {:?}",
                    approval.key_id, approval.role
                )));
            }
            let approval_bytes = approval.signing_bytes(&promotion.request)?;
            approval
                .signature
                .verify(&self.trust, &approval_bytes)
                .map_err(|e| {
                    AppError::validation(format!(
                        "approval signature rejected for {:?}: {e}",
                        approval.key_id
                    ))
                })?;
            *counts.entry(approval.role.clone()).or_default() += 1;
        }
        for (role, quorum) in &self.policy.role_quorum {
            if counts.get(role).copied().unwrap_or(0) < *quorum {
                return Err(AppError::validation(format!(
                    "approval quorum not met for role {role:?}: have {}, need {quorum}",
                    counts.get(role).copied().unwrap_or(0)
                )));
            }
        }
        promotion.request.digest()
    }

    pub async fn promote(
        &self,
        promotion: ApprovedChannelPromotion,
        now_epoch: i64,
    ) -> Result<ChannelHead, AppError> {
        let request_digest = self.verify_approvals(&promotion, now_epoch)?;
        let channel = promotion.request.channel.clone();
        let prior = self.store.load(&channel).await?;
        let expected_sequence = prior.as_ref().map(|head| head.sequence);
        if let Some(current) = &prior {
            if promotion.request.sequence < current.sequence {
                return Err(AppError::conflict(format!(
                    "channel rollback refused: requested sequence {}, current {}",
                    promotion.request.sequence, current.sequence
                )));
            }
            if promotion.request.sequence == current.sequence {
                if current.request_digest == request_digest {
                    return Ok(current.clone());
                }
                return Err(AppError::conflict(
                    "channel sequence was already used for a different release request",
                ));
            }
            let next_sequence = current.sequence.checked_add(1).ok_or_else(|| {
                AppError::conflict("channel sequence space is exhausted; create a new channel")
            })?;
            if promotion.request.sequence != next_sequence {
                return Err(AppError::conflict(format!(
                    "channel sequence must be contiguous: expected {next_sequence}, requested {}",
                    promotion.request.sequence
                )));
            }
            match crate::install::compare_versions(&promotion.request.version, &current.version) {
                Ok(std::cmp::Ordering::Less) => {
                    return Err(AppError::conflict(format!(
                        "channel version rollback refused: requested {}, current {}",
                        promotion.request.version, current.version
                    )))
                }
                Err(error) => {
                    return Err(AppError::validation(format!(
                        "invalid channel version comparison: {}",
                        error.public_message
                    )))
                }
                _ => {}
            }
            if promotion.request.version == current.version
                && request_digest != current.request_digest
            {
                return Err(AppError::conflict("same release version cannot be rebound to different immutable release evidence"));
            }
        } else if promotion.request.sequence != 1 {
            return Err(AppError::conflict("initial channel sequence must be 1"));
        }

        // Retain the exact approval package before moving the channel head.
        // Its content hash is included in the head and can be independently
        // verified after publication.
        let bundle = serde_json::to_vec(&promotion)
            .map_err(|e| AppError::internal(format!("serialize approval evidence: {e}")))?;
        let evidence_digest = self.evidence.retain(&bundle).await?;
        let next = ChannelHead {
            schema: 1,
            channel: channel.clone(),
            sequence: promotion.request.sequence,
            version: promotion.request.version.clone(),
            request_digest,
            promoted_at_epoch: now_epoch,
            evidence_bundle_sha256: evidence_digest,
        };
        self.store
            .compare_and_swap(&channel, expected_sequence, next.clone())
            .await?;
        Ok(next)
    }
}

pub trait ChannelEvidenceStore: Send + Sync {
    fn retain(&self, bytes: &[u8]) -> BoxFuture<'_, Result<String, AppError>>;
}

/// Content-addressed evidence store. Existing objects are never overwritten;
/// the bytes are re-hashed on read/duplicate detection. For regulated WORM
/// retention, back this port with an object-lock/retention-policy service.
pub struct FileChannelEvidenceStore {
    root: PathBuf,
}
impl FileChannelEvidenceStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, AppError> {
        fs::create_dir_all(root.as_ref())
            .map_err(|e| AppError::persistence(format!("create channel evidence store: {e}")))?;
        let metadata = fs::symlink_metadata(root.as_ref())
            .map_err(|e| AppError::persistence(format!("inspect channel evidence store: {e}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(AppError::validation(
                "channel evidence root must be a real directory, not a symlink",
            ));
        }
        Ok(Self {
            root: root.as_ref().to_path_buf(),
        })
    }
}
impl ChannelEvidenceStore for FileChannelEvidenceStore {
    fn retain(&self, bytes: &[u8]) -> BoxFuture<'_, Result<String, AppError>> {
        let digest = sha256(bytes);
        let path = self.root.join(format!("{digest}.json"));
        let result = (|| {
            // Publish complete bytes atomically without ever exposing a
            // partially written digest object. Hard-link creation is
            // create-if-absent on the same filesystem.
            let temp = self.root.join(format!(".{digest}.{}.tmp", Uuid::new_v4()));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| {
                    AppError::persistence(format!("create channel evidence temporary file: {e}"))
                })?;
            if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                let _ = fs::remove_file(&temp);
                return Err(AppError::persistence(format!(
                    "write channel evidence temporary file: {error}"
                )));
            }
            drop(file);
            match fs::hard_link(&temp, &path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let metadata = fs::symlink_metadata(&path).map_err(|e| {
                        AppError::persistence(format!("inspect retained evidence: {e}"))
                    })?;
                    if metadata.file_type().is_symlink() || !metadata.is_file() {
                        let _ = fs::remove_file(&temp);
                        return Err(AppError::validation(
                            "retained evidence object is not a regular file",
                        ));
                    }
                    let existing = fs::read(&path).map_err(|e| {
                        AppError::persistence(format!("read retained channel evidence: {e}"))
                    })?;
                    if sha256(&existing) != digest || existing != bytes {
                        let _ = fs::remove_file(&temp);
                        return Err(AppError::conflict(
                            "content-addressed channel evidence path contains different bytes",
                        ));
                    }
                }
                Err(error) => {
                    let _ = fs::remove_file(&temp);
                    return Err(AppError::persistence(format!(
                        "publish channel evidence object: {error}"
                    )));
                }
            }
            fs::remove_file(&temp).map_err(|e| {
                AppError::persistence(format!("remove channel evidence temporary file: {e}"))
            })?;
            #[cfg(unix)]
            OpenOptions::new()
                .read(true)
                .open(&self.root)
                .and_then(|dir| dir.sync_all())
                .map_err(|e| {
                    AppError::persistence(format!("sync channel evidence directory: {e}"))
                })?;
            Ok(digest)
        })();
        Box::pin(async move { result })
    }
}

/// File-backed channel head with compare-and-swap under a create-new guard.
pub struct FileChannelHeadStore {
    root: PathBuf,
}
impl FileChannelHeadStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, AppError> {
        fs::create_dir_all(root.as_ref())
            .map_err(|e| AppError::persistence(format!("create channel head store: {e}")))?;
        let metadata = fs::symlink_metadata(root.as_ref())
            .map_err(|e| AppError::persistence(format!("inspect channel head store: {e}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(AppError::validation(
                "channel head root must be a real directory, not a symlink",
            ));
        }
        Ok(Self {
            root: root.as_ref().to_path_buf(),
        })
    }
    fn path(&self, channel: &str) -> Result<PathBuf, AppError> {
        ChannelKind::parse(channel).map_err(AppError::validation)?;
        Ok(self
            .root
            .join(format!("{}.json", channel.replace('-', "_"))))
    }
}
impl ChannelHeadStore for FileChannelHeadStore {
    fn load(&self, channel: &str) -> BoxFuture<'_, Result<Option<ChannelHead>, AppError>> {
        let result = (|| {
            let path = self.path(channel)?;
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                    return Err(AppError::persistence(
                        "channel head must be a regular file, not a symlink",
                    ));
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => {
                    return Err(AppError::persistence(format!(
                        "inspect channel head: {error}"
                    )))
                }
            }
            match fs::read(path) {
                Ok(bytes) => {
                    let head: ChannelHead = serde_json::from_slice(&bytes)
                        .map_err(|e| AppError::persistence(format!("channel head corrupt: {e}")))?;
                    if head.schema != 1
                        || head.channel != channel
                        || head.sequence == 0
                        || head.promoted_at_epoch <= 0
                        || !valid_sha256(&head.request_digest)
                        || !valid_sha256(&head.evidence_bundle_sha256)
                    {
                        return Err(AppError::persistence(
                            "channel head schema/identity/digest invalid",
                        ));
                    }
                    crate::install::compare_versions(&head.version, &head.version).map_err(
                        |e| {
                            AppError::persistence(format!(
                                "channel head version invalid: {}",
                                e.public_message
                            ))
                        },
                    )?;
                    Ok(Some(head))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(AppError::persistence(format!("read channel head: {e}"))),
            }
        })();
        Box::pin(async move { result })
    }
    fn compare_and_swap(
        &self,
        channel: &str,
        expected_sequence: Option<u64>,
        next: ChannelHead,
    ) -> BoxFuture<'_, Result<(), AppError>> {
        let result = (|| {
            if next.channel != channel
                || next.schema != 1
                || next.sequence == 0
                || next.promoted_at_epoch <= 0
                || !valid_sha256(&next.request_digest)
                || !valid_sha256(&next.evidence_bundle_sha256)
            {
                return Err(AppError::validation(
                    "next channel head identity/schema/timestamp/digest invalid",
                ));
            }
            crate::install::compare_versions(&next.version, &next.version).map_err(|e| {
                AppError::validation(format!(
                    "next channel head version invalid: {}",
                    e.public_message
                ))
            })?;
            let path = self.path(channel)?;
            let guard_path = self.root.join("channel-heads.guard");
            let _guard = FileOperationGuard::acquire(&guard_path)?;
            let current = match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                    return Err(AppError::persistence(
                        "channel head must be a regular file, not a symlink",
                    ));
                }
                Ok(_) => {
                    let bytes = fs::read(&path)
                        .map_err(|e| AppError::persistence(format!("read channel head: {e}")))?;
                    let head: ChannelHead = serde_json::from_slice(&bytes).map_err(|e| {
                        AppError::persistence(format!("channel head is corrupt: {e}"))
                    })?;
                    if head.schema != 1
                        || head.channel != channel
                        || head.sequence == 0
                        || head.promoted_at_epoch <= 0
                        || !valid_sha256(&head.request_digest)
                        || !valid_sha256(&head.evidence_bundle_sha256)
                    {
                        return Err(AppError::persistence(
                            "existing channel head schema/identity/digest invalid",
                        ));
                    }
                    crate::install::compare_versions(&head.version, &head.version).map_err(
                        |e| {
                            AppError::persistence(format!(
                                "existing channel head version invalid: {}",
                                e.public_message
                            ))
                        },
                    )?;
                    Some(head)
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(AppError::persistence(format!(
                        "inspect channel head: {error}"
                    )))
                }
            };
            if current.as_ref().map(|h| h.sequence) != expected_sequence {
                return Err(AppError::conflict(format!("channel head compare-and-swap failed: expected {expected_sequence:?}, actual {:?}", current.as_ref().map(|h| h.sequence))));
            }
            if let Some(old) = &current {
                let expected_next = old.sequence.checked_add(1).ok_or_else(|| {
                    AppError::conflict("channel sequence space is exhausted; create a new channel")
                })?;
                if next.sequence != expected_next {
                    return Err(AppError::conflict(format!(
                        "channel head sequence must be contiguous: expected {expected_next}, got {}",
                        next.sequence
                    )));
                }
                match crate::install::compare_versions(&next.version, &old.version) {
                    Ok(std::cmp::Ordering::Less) => {
                        return Err(AppError::conflict(
                            "channel head store refuses semantic-version rollback",
                        ));
                    }
                    Err(error) => {
                        return Err(AppError::validation(format!(
                            "next channel head version invalid: {}",
                            error.public_message
                        )));
                    }
                    _ => {}
                }
                if next.version == old.version && next.request_digest != old.request_digest {
                    return Err(AppError::conflict("channel head store refuses to rebind an existing version to different release evidence"));
                }
            } else if next.sequence != 1 {
                return Err(AppError::conflict("initial channel sequence must be 1"));
            }
            let temp = self.root.join(format!(
                ".{}.{}.tmp",
                channel.replace('-', "_"),
                Uuid::new_v4()
            ));
            let bytes =
                serde_json::to_vec_pretty(&next).map_err(|e| AppError::internal(e.to_string()))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| AppError::persistence(e.to_string()))?;
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(|e| AppError::persistence(e.to_string()))?;
            fs::rename(&temp, &path)
                .map_err(|e| AppError::persistence(format!("commit channel head: {e}")))?;
            #[cfg(unix)]
            OpenOptions::new()
                .read(true)
                .open(&self.root)
                .and_then(|dir| dir.sync_all())
                .map_err(|e| AppError::persistence(format!("sync channel head directory: {e}")))?;
            Ok(())
        })();
        Box::pin(async move { result })
    }
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn is_canonical_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_sha256(value: &str) -> bool {
    is_canonical_sha256(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_integrity::signature::SigningKey;

    fn trust_and_key() -> (TrustRoot, SigningKey) {
        let key = SigningKey::from_seed(&[7u8; 32]).unwrap();
        let raw = format!("[policy]\nmode = \"enforce\"\n\n[roles]\nrelease-security = [\"security-1\"]\n\n[[key]]\nid = \"security-1\"\npublic_key = \"{}\"\n", key.public_key_hex());
        (TrustRoot::from_toml(&raw).unwrap(), key)
    }

    #[test]
    fn approvals_require_distinct_actors_and_trusted_role_keys() {
        let (trust, key) = trust_and_key();
        let policy = ChannelApprovalPolicy {
            role_quorum: BTreeMap::from([("release-security".into(), 1)]),
            role_keys: BTreeMap::from([(
                "release-security".into(),
                BTreeSet::from(["security-1".into()]),
            )]),
            require_distinct_actors: true,
            require_distinct_keys: true,
            maximum_approval_age_seconds: 3600,
        };
        let request = ChannelPromotionRequest {
            schema: 1,
            channel: "stable".into(),
            version: "1.2.3".into(),
            sequence: 1,
            artifact_sha256: "a".repeat(64),
            manifest_sha256: "b".repeat(64),
            sbom_sha256: "c".repeat(64),
            provenance_sha256: "d".repeat(64),
            compatibility_sha256: "e".repeat(64),
            requested_by: "release-manager".into(),
            requested_at_epoch: 10_000,
        };
        let mut approval = ChannelApproval {
            actor_id: "security-reviewer".into(),
            role: "release-security".into(),
            key_id: "security-1".into(),
            approved_at_epoch: 10_010,
            signature: key.sign("security-1", b"placeholder"),
        };
        approval.signature = key.sign("security-1", &approval.signing_bytes(&request).unwrap());
        let promotion = ApprovedChannelPromotion {
            request,
            approvals: vec![approval.clone(), approval],
        };
        let store = std::sync::Arc::new(
            FileChannelHeadStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string()))
                .unwrap(),
        );
        let evidence = std::sync::Arc::new(
            FileChannelEvidenceStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string()))
                .unwrap(),
        );
        let governance = ChannelGovernance::new(trust, policy, store, evidence).unwrap();
        assert!(governance.verify_approvals(&promotion, 10_020).is_err());
    }
    #[test]
    fn approval_signature_binds_actor_role_and_timestamp() {
        let (trust, key) = trust_and_key();
        let policy = ChannelApprovalPolicy {
            role_quorum: BTreeMap::from([("release-security".into(), 1)]),
            role_keys: BTreeMap::from([(
                "release-security".into(),
                BTreeSet::from(["security-1".into()]),
            )]),
            require_distinct_actors: true,
            require_distinct_keys: true,
            maximum_approval_age_seconds: 3600,
        };
        let request = ChannelPromotionRequest {
            schema: 1,
            channel: "stable".into(),
            version: "1.2.3".into(),
            sequence: 1,
            artifact_sha256: "a".repeat(64),
            manifest_sha256: "b".repeat(64),
            sbom_sha256: "c".repeat(64),
            provenance_sha256: "d".repeat(64),
            compatibility_sha256: "e".repeat(64),
            requested_by: "release-manager".into(),
            requested_at_epoch: 10_000,
        };
        let mut approval = ChannelApproval {
            actor_id: "security-reviewer".into(),
            role: "release-security".into(),
            key_id: "security-1".into(),
            approved_at_epoch: 10_010,
            signature: key.sign("security-1", b"placeholder"),
        };
        approval.signature = key.sign("security-1", &approval.signing_bytes(&request).unwrap());
        approval.actor_id = "different-actor".into();
        let promotion = ApprovedChannelPromotion {
            request,
            approvals: vec![approval],
        };
        let store = std::sync::Arc::new(
            FileChannelHeadStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string()))
                .unwrap(),
        );
        let evidence = std::sync::Arc::new(
            FileChannelEvidenceStore::new(std::env::temp_dir().join(Uuid::new_v4().to_string()))
                .unwrap(),
        );
        let governance = ChannelGovernance::new(trust, policy, store, evidence).unwrap();
        assert!(governance.verify_approvals(&promotion, 10_020).is_err());
    }

    #[test]
    fn channel_request_rejects_non_canonical_uppercase_digest() {
        let mut request = ChannelPromotionRequest {
            schema: 1,
            channel: "stable".into(),
            version: "1.2.3".into(),
            sequence: 1,
            artifact_sha256: "a".repeat(64),
            manifest_sha256: "b".repeat(64),
            sbom_sha256: "c".repeat(64),
            provenance_sha256: "d".repeat(64),
            compatibility_sha256: "e".repeat(64),
            requested_by: "release-manager".into(),
            requested_at_epoch: 10_000,
        };
        request.artifact_sha256 = "A".repeat(64);
        assert!(request.validate().is_err());
    }

    #[tokio::test]
    async fn channel_head_store_rejects_sequence_gaps_and_accepts_only_next_sequence() {
        let root = std::env::temp_dir().join(format!("kelson-channel-head-{}", Uuid::new_v4()));
        let store = FileChannelHeadStore::new(&root).unwrap();
        let first = ChannelHead {
            schema: 1,
            channel: "stable".into(),
            sequence: 1,
            version: "1.0.0".into(),
            request_digest: "a".repeat(64),
            promoted_at_epoch: 10,
            evidence_bundle_sha256: "b".repeat(64),
        };
        store
            .compare_and_swap("stable", None, first.clone())
            .await
            .unwrap();
        let gap = ChannelHead {
            sequence: 3,
            version: "1.2.0".into(),
            request_digest: "c".repeat(64),
            ..first.clone()
        };
        assert!(store
            .compare_and_swap("stable", Some(1), gap)
            .await
            .is_err());
        let rollback = ChannelHead {
            sequence: 2,
            version: "0.9.9".into(),
            request_digest: "d".repeat(64),
            ..first.clone()
        };
        assert!(store
            .compare_and_swap("stable", Some(1), rollback)
            .await
            .is_err());
        let next = ChannelHead {
            sequence: 2,
            version: "1.1.0".into(),
            request_digest: "d".repeat(64),
            ..first
        };
        store
            .compare_and_swap("stable", Some(1), next.clone())
            .await
            .unwrap();
        assert_eq!(store.load("stable").await.unwrap().unwrap(), next);
        fs::remove_dir_all(root).ok();
    }
}
