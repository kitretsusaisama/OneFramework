//! P9b.3: Static TUF-style signed update metadata & client verification (`MNC-P9b-2`).
//!
//! Reuses `eghil_integrity::signature` Ed25519 trust roots. Never TOFU; verifies
//! expiration, monotonic version (anti-rollback), snapshot/targets consistency
//! (anti-mix-and-match), and compromised-release revocation.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use eghil_integrity::signature::{SignatureEnvelope, TrustRoot};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::fs_guard::FileOperationGuard;
use crate::ports::BoxFuture;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TufRole {
    Root,
    Targets,
    Snapshot,
    Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufSigned<T> {
    pub signed: T,
    pub signature: SignatureEnvelope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetEntry {
    pub version: String,
    pub sha256: String,
    pub length: u64,
    #[serde(default)]
    pub revoked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetsMetadata {
    pub role: TufRole,
    pub version: u64,
    pub expires_epoch_secs: u64,
    pub targets: BTreeMap<String, TargetEntry>,
    #[serde(default)]
    pub advisories: Vec<AdvisoryNotice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvisoryNotice {
    pub id: String,
    pub affected_version: String,
    pub severity: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotMetadata {
    pub role: TufRole,
    pub version: u64,
    pub expires_epoch_secs: u64,
    pub targets_version: u64,
    pub targets_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimestampMetadata {
    pub role: TufRole,
    pub version: u64,
    pub expires_epoch_secs: u64,
    pub snapshot_version: u64,
    pub snapshot_sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TufState {
    pub targets_version: u64,
    pub snapshot_version: u64,
    pub timestamp_version: u64,
    #[serde(default)]
    pub targets_sha256: Option<String>,
    #[serde(default)]
    pub snapshot_sha256: Option<String>,
    #[serde(default)]
    pub timestamp_sha256: Option<String>,
}

/// Durable anti-rollback state. Implementations must atomically compare the
/// previously observed state before advancing metadata versions and digests.
pub trait TufStateStore: Send + Sync {
    fn load(&self) -> BoxFuture<'_, Result<Option<TufState>, TufError>>;
    fn compare_and_swap(
        &self,
        expected: Option<TufState>,
        next: TufState,
    ) -> BoxFuture<'_, Result<(), TufError>>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedTufState {
    schema: u32,
    state: TufState,
}

/// Local-host durable state adapter. Multi-host clients should use a shared
/// transactional store with the same CAS contract rather than a shared NFS lock.
pub struct FileTufStateStore {
    path: PathBuf,
    guard_path: PathBuf,
}

impl FileTufStateStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, TufError> {
        fs::create_dir_all(root.as_ref())
            .map_err(|e| TufError::Untrusted(format!("create TUF state directory: {e}")))?;
        let metadata = fs::symlink_metadata(root.as_ref())
            .map_err(|e| TufError::Untrusted(format!("inspect TUF state directory: {e}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(TufError::Untrusted(
                "TUF state root must be a real directory, not a symlink".into(),
            ));
        }
        let path = root.as_ref().join("tuf-client-state.json");
        let guard_path = root.as_ref().join("tuf-client-state.guard");
        Ok(Self { path, guard_path })
    }

    fn read(&self) -> Result<Option<TufState>, TufError> {
        match fs::symlink_metadata(&self.path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(TufError::Untrusted(
                    "TUF state path must be a regular file, not a symlink".into(),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(TufError::Untrusted(format!(
                    "inspect TUF state path: {error}"
                )))
            }
        }
        match fs::read(&self.path) {
            Ok(bytes) => {
                let persisted: PersistedTufState = serde_json::from_slice(&bytes)
                    .map_err(|e| TufError::Untrusted(format!("TUF state is corrupt: {e}")))?;
                if persisted.schema != 1 {
                    return Err(TufError::Untrusted("unsupported TUF state schema".into()));
                }
                validate_persisted_tuf_state(&persisted.state)?;
                Ok(Some(persisted.state))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(TufError::Untrusted(format!(
                "read TUF client state: {error}"
            ))),
        }
    }
}

impl TufStateStore for FileTufStateStore {
    fn load(&self) -> BoxFuture<'_, Result<Option<TufState>, TufError>> {
        let result = self.read();
        Box::pin(async move { result })
    }

    fn compare_and_swap(
        &self,
        expected: Option<TufState>,
        next: TufState,
    ) -> BoxFuture<'_, Result<(), TufError>> {
        let result = (|| {
            validate_persisted_tuf_state(&next)?;
            let _guard = FileOperationGuard::acquire(&self.guard_path).map_err(|e| {
                TufError::Untrusted(format!("acquire TUF state guard: {}", e.public_message))
            })?;
            let current = self.read()?;
            if current != expected {
                return Err(TufError::Untrusted(
                    "TUF state compare-and-swap conflict".into(),
                ));
            }
            if let Some(previous) = &current {
                for (role, old, new) in [
                    ("targets", previous.targets_version, next.targets_version),
                    ("snapshot", previous.snapshot_version, next.snapshot_version),
                    (
                        "timestamp",
                        previous.timestamp_version,
                        next.timestamp_version,
                    ),
                ] {
                    if new < old {
                        return Err(TufError::Rollback {
                            role,
                            expected_min: old,
                            got: new,
                        });
                    }
                    if new == old && old != 0 {
                        let digest_pair = match role {
                            "targets" => (&previous.targets_sha256, &next.targets_sha256),
                            "snapshot" => (&previous.snapshot_sha256, &next.snapshot_sha256),
                            _ => (&previous.timestamp_sha256, &next.timestamp_sha256),
                        };
                        if digest_pair.0 != digest_pair.1 {
                            return Err(TufError::MixAndMatch(format!(
                                "{role} metadata digest changed without a version increase"
                            )));
                        }
                    }
                }
            }
            let payload = PersistedTufState {
                schema: 1,
                state: next,
            };
            let temp = self.path.with_extension(format!("{}.tmp", Uuid::new_v4()));
            let bytes = serde_json::to_vec_pretty(&payload)
                .map_err(|e| TufError::Untrusted(e.to_string()))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| {
                    TufError::Untrusted(format!("create TUF state temporary file: {e}"))
                })?;
            if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                let _ = fs::remove_file(&temp);
                return Err(TufError::Untrusted(format!("write TUF state: {error}")));
            }
            if let Err(error) = fs::rename(&temp, &self.path) {
                let _ = fs::remove_file(&temp);
                return Err(TufError::Untrusted(format!("commit TUF state: {error}")));
            }
            #[cfg(unix)]
            if let Some(parent) = self.path.parent() {
                OpenOptions::new()
                    .read(true)
                    .open(parent)
                    .and_then(|dir| dir.sync_all())
                    .map_err(|e| TufError::Untrusted(format!("sync TUF state directory: {e}")))?;
            }
            Ok(())
        })();
        Box::pin(async move { result })
    }
}

fn validate_persisted_tuf_state(state: &TufState) -> Result<(), TufError> {
    for (label, version, digest) in [
        ("targets", state.targets_version, &state.targets_sha256),
        ("snapshot", state.snapshot_version, &state.snapshot_sha256),
        (
            "timestamp",
            state.timestamp_version,
            &state.timestamp_sha256,
        ),
    ] {
        if (version == 0) != digest.is_none() {
            return Err(TufError::Untrusted(format!(
                "persisted TUF {label} version/digest state is inconsistent"
            )));
        }
        if let Some(digest) = digest {
            validate_sha256(digest, &format!("persisted {label} digest"))?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TufError {
    Untrusted(String),
    Expired {
        role: &'static str,
        expires: u64,
        now: u64,
    },
    Rollback {
        role: &'static str,
        expected_min: u64,
        got: u64,
    },
    MixAndMatch(String),
    RevokedRelease(String),
    StaleAdvisoryDb {
        age_secs: u64,
        max_age_secs: u64,
    },
}

impl std::fmt::Display for TufError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Untrusted(m) => write!(f, "TUF untrusted: {m}"),
            Self::Expired { role, expires, now } => {
                write!(
                    f,
                    "TUF freeze/expired {role}: expired at {expires}, now {now}"
                )
            }
            Self::Rollback {
                role,
                expected_min,
                got,
            } => {
                write!(
                    f,
                    "TUF rollback on {role}: got v{got}, expected >= v{expected_min}"
                )
            }
            Self::MixAndMatch(m) => write!(f, "TUF mix-and-match: {m}"),
            Self::RevokedRelease(id) => write!(f, "TUF revoked release: {id}"),
            Self::StaleAdvisoryDb {
                age_secs,
                max_age_secs,
            } => {
                write!(
                    f,
                    "advisory DB stale: age {age_secs}s exceeds max {max_age_secs}s"
                )
            }
        }
    }
}

impl std::error::Error for TufError {}

/// Verify TUF Timestamp -> Snapshot -> Targets chain without TOFU (`MNC-P9b-2`).
pub fn verify_tuf_bundle(
    trust: &TrustRoot,
    prev: &TufState,
    now_epoch_secs: u64,
    timestamp: &TufSigned<TimestampMetadata>,
    snapshot: &TufSigned<SnapshotMetadata>,
    targets: &TufSigned<TargetsMetadata>,
) -> Result<(), TufError> {
    if trust.policy_mode() != eghil_integrity::signature::TrustPolicyMode::Enforce {
        return Err(TufError::Untrusted(
            "TUF verification requires trust policy mode=enforce".into(),
        ));
    }
    // Role substitution is rejected even when the signature itself is valid.
    if timestamp.signed.role != TufRole::Timestamp
        || snapshot.signed.role != TufRole::Snapshot
        || targets.signed.role != TufRole::Targets
    {
        return Err(TufError::Untrusted(
            "TUF metadata role does not match its envelope position".into(),
        ));
    }
    verify_signed(trust, &timestamp.signed, &timestamp.signature, "timestamp")?;
    verify_signed(trust, &snapshot.signed, &snapshot.signature, "snapshot")?;
    verify_signed(trust, &targets.signed, &targets.signature, "targets")?;

    // Expiration is exclusive: metadata expiring at `now` is already expired.
    for (role, expires) in [
        ("timestamp", timestamp.signed.expires_epoch_secs),
        ("snapshot", snapshot.signed.expires_epoch_secs),
        ("targets", targets.signed.expires_epoch_secs),
    ] {
        if expires <= now_epoch_secs {
            return Err(TufError::Expired {
                role,
                expires,
                now: now_epoch_secs,
            });
        }
    }

    // A version may be reused only for byte-identical metadata. This permits
    // TUF's unchanged Snapshot/Targets metadata while preventing same-version
    // content substitution or rollback.
    let timestamp_digest = sha256_serialized(&timestamp.signed)?;
    let snapshot_digest = sha256_serialized(&snapshot.signed)?;
    let targets_digest = sha256_serialized(&targets.signed)?;
    for (role, previous, got, previous_digest, got_digest) in [
        (
            "timestamp",
            prev.timestamp_version,
            timestamp.signed.version,
            prev.timestamp_sha256.as_deref(),
            timestamp_digest.as_str(),
        ),
        (
            "snapshot",
            prev.snapshot_version,
            snapshot.signed.version,
            prev.snapshot_sha256.as_deref(),
            snapshot_digest.as_str(),
        ),
        (
            "targets",
            prev.targets_version,
            targets.signed.version,
            prev.targets_sha256.as_deref(),
            targets_digest.as_str(),
        ),
    ] {
        if got < previous {
            return Err(TufError::Rollback {
                role,
                expected_min: previous,
                got,
            });
        }
        if got == 0 {
            return Err(TufError::Untrusted(format!(
                "TUF {role} metadata version must be positive"
            )));
        }
        if got == previous && previous != 0 && previous_digest != Some(got_digest) {
            return Err(TufError::MixAndMatch(format!(
                "TUF {role} metadata changed without a version increase"
            )));
        }
    }

    validate_sha256(
        &timestamp.signed.snapshot_sha256,
        "timestamp.snapshot_sha256",
    )?;
    validate_sha256(&snapshot.signed.targets_sha256, "snapshot.targets_sha256")?;
    if timestamp.signed.snapshot_version != snapshot.signed.version
        || timestamp.signed.snapshot_sha256 != sha256_serialized(&snapshot.signed)?
    {
        return Err(TufError::MixAndMatch(
            "timestamp does not match snapshot version/sha256".into(),
        ));
    }
    if snapshot.signed.targets_version != targets.signed.version
        || snapshot.signed.targets_sha256 != sha256_serialized(&targets.signed)?
    {
        return Err(TufError::MixAndMatch(
            "snapshot does not match targets version/sha256".into(),
        ));
    }
    for (name, target) in &targets.signed.targets {
        if name.trim().is_empty() || target.version.trim().is_empty() || target.length == 0 {
            return Err(TufError::Untrusted(format!(
                "target entry {name:?} has missing version or zero length"
            )));
        }
        validate_sha256(&target.sha256, &format!("target {name:?} sha256"))?;
    }
    Ok(())
}

/// Verify a complete bundle and atomically persist its anti-rollback state.
/// The caller must retry from a fresh load after a CAS conflict; it must never
/// force-write a state observed before another client advanced the metadata.
pub async fn verify_tuf_bundle_and_persist(
    trust: &TrustRoot,
    store: &dyn TufStateStore,
    now_epoch_secs: u64,
    timestamp: &TufSigned<TimestampMetadata>,
    snapshot: &TufSigned<SnapshotMetadata>,
    targets: &TufSigned<TargetsMetadata>,
) -> Result<TufState, TufError> {
    let previous = store.load().await?;
    let previous_state = previous.clone().unwrap_or_default();
    verify_tuf_bundle(
        trust,
        &previous_state,
        now_epoch_secs,
        timestamp,
        snapshot,
        targets,
    )?;
    let next = TufState {
        targets_version: targets.signed.version,
        snapshot_version: snapshot.signed.version,
        timestamp_version: timestamp.signed.version,
        targets_sha256: Some(sha256_serialized(&targets.signed)?),
        snapshot_sha256: Some(sha256_serialized(&snapshot.signed)?),
        timestamp_sha256: Some(sha256_serialized(&timestamp.signed)?),
    };
    store.compare_and_swap(previous, next.clone()).await?;
    Ok(next)
}

fn sha256_serialized<T: Serialize>(value: &T) -> Result<String, TufError> {
    let bytes = serde_json::to_vec(value).map_err(|e| TufError::Untrusted(e.to_string()))?;
    Ok(crate::sha256_hex(&bytes))
}

fn validate_sha256(value: &str, label: &str) -> Result<(), TufError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(TufError::Untrusted(format!(
            "{label} must be a 64-character lowercase SHA-256 digest"
        )));
    }
    Ok(())
}

pub fn verify_target_release<'a>(
    targets: &'a TargetsMetadata,
    release_id: &str,
) -> Result<&'a TargetEntry, TufError> {
    let entry = targets
        .targets
        .get(release_id)
        .ok_or_else(|| TufError::Untrusted(format!("unknown target {release_id:?}")))?;
    if entry.revoked {
        return Err(TufError::RevokedRelease(release_id.to_string()));
    }
    if entry.version.trim().is_empty() || entry.length == 0 {
        return Err(TufError::Untrusted(format!(
            "target {release_id:?} has invalid version or length"
        )));
    }
    validate_sha256(&entry.sha256, "target sha256")?;
    Ok(entry)
}

fn verify_signed<T: Serialize>(
    trust: &TrustRoot,
    signed: &T,
    sig: &SignatureEnvelope,
    role: &str,
) -> Result<(), TufError> {
    if !trust.is_authorized_for_role(role, &sig.key_id) {
        return Err(TufError::Untrusted(format!(
            "key {:?} is not authorized for TUF role {role:?}",
            sig.key_id
        )));
    }
    let bytes = serde_json::to_vec(signed).map_err(|e| TufError::Untrusted(e.to_string()))?;
    sig.verify(trust, &bytes)
        .map_err(|e| TufError::Untrusted(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_integrity::signature::SigningKey;

    fn sign_obj<T: Serialize>(key: &SigningKey, key_id: &str, obj: T) -> TufSigned<T> {
        let bytes = serde_json::to_vec(&obj).unwrap();
        let sig = key.sign(key_id, &bytes);
        TufSigned {
            signed: obj,
            signature: sig,
        }
    }

    #[tokio::test]
    async fn tuf_state_store_persists_and_cas_blocks_stale_writers() {
        let root = std::env::temp_dir().join(format!("kelson-tuf-state-{}", Uuid::new_v4()));
        let store = FileTufStateStore::new(&root).unwrap();
        let initial = TufState::default();
        let state = TufState {
            targets_version: 1,
            snapshot_version: 1,
            timestamp_version: 1,
            targets_sha256: Some("a".repeat(64)),
            snapshot_sha256: Some("b".repeat(64)),
            timestamp_sha256: Some("c".repeat(64)),
        };
        store.compare_and_swap(None, state.clone()).await.unwrap();
        assert_eq!(store.load().await.unwrap(), Some(state.clone()));
        assert!(store.compare_and_swap(None, initial).await.is_err());
        let mut replay = state.clone();
        replay.targets_sha256 = Some("d".repeat(64));
        assert!(store.compare_and_swap(Some(state), replay).await.is_err());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn tuf_verifies_chain_and_blocks_rollback_freeze_mix_and_match_and_revocation() {
        let kp = SigningKey::from_seed(&[9u8; 32]).unwrap();
        let trust = TrustRoot::from_toml(&format!(
            "[roles]\ntimestamp = [\"k1\"]\nsnapshot = [\"k1\"]\ntargets = [\"k1\"]\n\n[[key]]\nid = \"k1\"\npublic_key = \"{}\"\n",
            kp.public_key_hex()
        ))
        .unwrap();

        let targets = TargetsMetadata {
            role: TufRole::Targets,
            version: 2,
            expires_epoch_secs: 2000,
            targets: BTreeMap::from([
                (
                    "kelson-0.1.0".into(),
                    TargetEntry {
                        version: "0.1.0".into(),
                        sha256: "a".repeat(64),
                        length: 10,
                        revoked: false,
                    },
                ),
                (
                    "kelson-0.0.9".into(),
                    TargetEntry {
                        version: "0.0.9".into(),
                        sha256: "b".repeat(64),
                        length: 10,
                        revoked: true,
                    },
                ),
            ]),
            advisories: vec![],
        };
        let tgt_hash = crate::sha256_hex(&serde_json::to_vec(&targets).unwrap());
        let snapshot = SnapshotMetadata {
            role: TufRole::Snapshot,
            version: 2,
            expires_epoch_secs: 2000,
            targets_version: 2,
            targets_sha256: tgt_hash,
        };
        let snap_hash = crate::sha256_hex(&serde_json::to_vec(&snapshot).unwrap());
        let timestamp = TimestampMetadata {
            role: TufRole::Timestamp,
            version: 2,
            expires_epoch_secs: 2000,
            snapshot_version: 2,
            snapshot_sha256: snap_hash,
        };

        let ts = sign_obj(&kp, "k1", timestamp);
        let sn = sign_obj(&kp, "k1", snapshot);
        let tg = sign_obj(&kp, "k1", targets);
        let state = TufState {
            targets_version: 1,
            snapshot_version: 1,
            timestamp_version: 1,
            targets_sha256: None,
            snapshot_sha256: None,
            timestamp_sha256: None,
        };

        verify_tuf_bundle(&trust, &state, 1500, &ts, &sn, &tg).expect("valid TUF bundle");
        let accepted_state = TufState {
            targets_version: tg.signed.version,
            snapshot_version: sn.signed.version,
            timestamp_version: ts.signed.version,
            targets_sha256: Some(sha256_serialized(&tg.signed).unwrap()),
            snapshot_sha256: Some(sha256_serialized(&sn.signed).unwrap()),
            timestamp_sha256: Some(sha256_serialized(&ts.signed).unwrap()),
        };
        verify_tuf_bundle(&trust, &accepted_state, 1500, &ts, &sn, &tg)
            .expect("byte-identical metadata may retain its TUF version");

        // Freeze / expired
        assert!(matches!(
            verify_tuf_bundle(&trust, &state, 2500, &ts, &sn, &tg),
            Err(TufError::Expired {
                role: "timestamp",
                ..
            })
        ));

        // Rollback
        let newer_state = TufState {
            targets_version: 5,
            snapshot_version: 5,
            timestamp_version: 5,
            targets_sha256: None,
            snapshot_sha256: None,
            timestamp_sha256: None,
        };
        assert!(matches!(
            verify_tuf_bundle(&trust, &newer_state, 1500, &ts, &sn, &tg),
            Err(TufError::Rollback {
                role: "timestamp",
                ..
            })
        ));

        // Mix-and-match
        let mut bad_sn = sn.signed.clone();
        bad_sn.targets_sha256 = "0".repeat(64);
        let bad_sn_signed = sign_obj(&kp, "k1", bad_sn);
        let bad_snap_hash = crate::sha256_hex(&serde_json::to_vec(&bad_sn_signed.signed).unwrap());
        let mut ts2 = ts.signed.clone();
        ts2.snapshot_sha256 = bad_snap_hash;
        let ts2_signed = sign_obj(&kp, "k1", ts2);
        assert!(matches!(
            verify_tuf_bundle(
                &trust,
                &accepted_state,
                1500,
                &ts2_signed,
                &bad_sn_signed,
                &tg
            ),
            Err(TufError::MixAndMatch(_))
        ));

        // Revoked release
        assert!(matches!(
            verify_target_release(&tg.signed, "kelson-0.0.9"),
            Err(TufError::RevokedRelease(_))
        ));
    }

    #[test]
    fn tuf_digest_validation_requires_lowercase_canonical_hex() {
        assert!(validate_sha256(&"a".repeat(64), "test").is_ok());
        assert!(validate_sha256(&"A".repeat(64), "test").is_err());
        assert!(validate_sha256(&"g".repeat(64), "test").is_err());
    }
}
