//! Cross-process promotion/deployment lock with explicit lease recovery.
//!
//! Lock creation uses `create_new` (atomic across cooperating processes).
//! A short-lived operation guard serializes acquire/release/explicit-break
//! transitions. The guard is fail-closed: after a process crash an operator
//! must inspect and remove the guard file after confirming no operation is
//! active. A stale holder can never delete a replacement lock because release
//! compares the immutable ownership token before unlinking.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::fs_guard::FileOperationGuard;
use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ports::{BoxFuture, PromotionLease, PromotionLock, PromotionLockHolder};

pub const DEFAULT_LEASE_SECS: i64 = 900;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LockRecord {
    schema: u32,
    owner: String,
    token: String,
    acquired_epoch: i64,
    expires_epoch: i64,
}

#[derive(Debug, Clone)]
pub struct LockHolderInfo {
    pub owner: String,
    pub epoch: i64,
    pub expires_epoch: i64,
}

pub struct FilePromotionLock {
    path: PathBuf,
    guard_path: PathBuf,
    lease_secs: i64,
}

impl FilePromotionLock {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self::with_lease(root, DEFAULT_LEASE_SECS)
    }

    pub fn with_lease(root: impl AsRef<Path>, lease_secs: i64) -> Self {
        let path = root.as_ref().join("promotion.lock");
        Self {
            guard_path: path.with_extension("lock.guard"),
            path,
            lease_secs: lease_secs.max(1),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn holder(&self) -> Option<LockHolderInfo> {
        let record = read_record(&self.path).ok().flatten()?;
        Some(LockHolderInfo {
            owner: record.owner,
            epoch: record.acquired_epoch,
            expires_epoch: record.expires_epoch,
        })
    }

    /// Explicitly break only a lease whose expiry is strictly before `now`.
    /// The operation guard prevents an acquire/break TOCTOU race.
    pub fn break_expired(&self, now_epoch: i64) -> Result<bool, AppError> {
        let _guard = self.operation_guard()?;
        let Some(record) = read_record(&self.path)? else {
            return Ok(false);
        };
        if record.expires_epoch >= now_epoch {
            return Ok(false);
        }
        // Re-read under the guard immediately before unlinking. All lock-file
        // mutations are required to hold this same guard.
        let current = read_record(&self.path)?;
        if current.as_ref().map(|r| r.token.as_str()) != Some(record.token.as_str()) {
            return Err(AppError::conflict(
                "promotion lock changed during explicit lease break",
            ));
        }
        fs::remove_file(&self.path).map_err(|e| {
            AppError::persistence(format!("cannot break expired promotion lock: {e}"))
        })?;
        Ok(true)
    }

    fn operation_guard(&self) -> Result<FileOperationGuard, AppError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::persistence(format!("cannot create lock directory: {e}")))?;
        }
        FileOperationGuard::acquire(&self.guard_path)
    }
}

struct FileHolder {
    path: PathBuf,
    guard_path: PathBuf,
    token: String,
}
impl PromotionLockHolder for FileHolder {
    fn release(&self) {
        // Best effort, but ownership is checked under the cross-process guard.
        let guard = FileOperationGuard::acquire(&self.guard_path);
        let Ok(_guard) = guard else {
            return;
        };
        let Ok(Some(record)) = read_record(&self.path) else {
            return;
        };
        if record.token == self.token {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn read_record(path: &Path) -> Result<Option<LockRecord>, AppError> {
    let mut file = match OpenOptions::new().read(true).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(AppError::persistence(format!(
                "cannot read promotion lock: {e}"
            )))
        }
    };
    let mut raw = String::new();
    file.read_to_string(&mut raw)
        .map_err(|e| AppError::persistence(format!("cannot read promotion lock: {e}")))?;
    let record: LockRecord = serde_json::from_str(&raw).map_err(|e| {
        AppError::persistence(format!(
            "promotion lock is malformed and requires operator recovery: {e}"
        ))
    })?;
    if record.schema != 1
        || record.owner.trim().is_empty()
        || record.token.trim().is_empty()
        || record.expires_epoch < record.acquired_epoch
    {
        return Err(AppError::persistence(
            "promotion lock record is invalid and requires operator recovery",
        ));
    }
    Ok(Some(record))
}

impl PromotionLock for FilePromotionLock {
    fn try_acquire(&self, owner: &str) -> BoxFuture<'_, Result<PromotionLease, AppError>> {
        let owner = owner.to_string();
        Box::pin(async move {
            if owner.trim().is_empty() {
                return Err(AppError::validation(
                    "promotion lock owner must not be empty",
                ));
            }
            let _guard = self.operation_guard()?;
            if let Some(existing) = read_record(&self.path)? {
                let now = time::OffsetDateTime::now_utc().unix_timestamp();
                return Err(AppError::conflict(if existing.expires_epoch >= now {
                    format!(
                        "a promotion is already running (held by {} until {})",
                        existing.owner, existing.expires_epoch
                    )
                } else {
                    format!("promotion lease held by {} expired at {}; an operator must explicitly break it", existing.owner, existing.expires_epoch)
                }));
            }
            let now = time::OffsetDateTime::now_utc().unix_timestamp();
            let record = LockRecord {
                schema: 1,
                owner,
                token: Uuid::new_v4().to_string(),
                acquired_epoch: now,
                expires_epoch: now.saturating_add(self.lease_secs),
            };
            let bytes = serde_json::to_vec(&record)
                .map_err(|e| AppError::internal(format!("serialize promotion lock: {e}")))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.path)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        AppError::conflict("a promotion is already running")
                    } else {
                        AppError::persistence(format!("cannot create promotion lock: {e}"))
                    }
                })?;
            if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                let _ = fs::remove_file(&self.path);
                return Err(AppError::persistence(format!(
                    "cannot persist promotion lock: {error}"
                )));
            }
            Ok(PromotionLease::new(Box::new(FileHolder {
                path: self.path.clone(),
                guard_path: self.guard_path.clone(),
                token: record.token,
            })))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn scratch() -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "kelson-promotion-lock-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    #[tokio::test]
    async fn lock_is_cross_operation_exclusive_and_releases_on_drop() {
        let dir = scratch();
        let lock = FilePromotionLock::new(&dir);
        let lease = lock.try_acquire("release-a").await.unwrap();
        assert_eq!(lock.holder().unwrap().owner, "release-a");
        assert!(lock.try_acquire("release-b").await.is_err());
        drop(lease);
        assert!(lock.holder().is_none());
        let next = lock.try_acquire("release-b").await.unwrap();
        drop(next);
        fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn explicit_break_is_required_for_expired_lease() {
        let dir = scratch();
        let lock = FilePromotionLock::with_lease(&dir, 1);
        let lease = lock.try_acquire("release-a").await.unwrap();
        let expiry = lock.holder().unwrap().expires_epoch;
        assert!(
            !lock.break_expired(expiry).unwrap(),
            "expiry boundary is not yet expired"
        );
        assert!(lock.break_expired(expiry + 1).unwrap());
        drop(lease);
        fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn stale_holder_cannot_remove_replacement_lock() {
        let dir = scratch();
        let lock = FilePromotionLock::with_lease(&dir, 1);
        let old = lock.try_acquire("old-release").await.unwrap();
        let expiry = lock.holder().unwrap().expires_epoch;
        assert!(lock.break_expired(expiry + 1).unwrap());
        let current = lock.try_acquire("new-release").await.unwrap();
        drop(old);
        assert_eq!(lock.holder().unwrap().owner, "new-release");
        drop(current);
        fs::remove_dir_all(dir).ok();
    }
}
