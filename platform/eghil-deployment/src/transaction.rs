//! KF15.05 transactional installation coordinator.
//!
//! The coordinator owns ordering and durable intent; an OS-specific backend
//! owns privilege separation, archive extraction, atomic symlink/service swap,
//! and health checks. The coordinator never treats a successful write call as
//! proof that activation happened: `recover()` reconciles the journal against
//! the backend's observed active release after a crash/uncertain acknowledgement.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::fs_guard::FileOperationGuard;
use crate::ports::{BoxFuture, PromotionLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallPhase {
    Created,
    PreflightPassed,
    Staged,
    Verified,
    ActivationIntent,
    Activated,
    HealthVerified,
    Committed,
    RollingBack,
    RolledBack,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallJournal {
    pub schema: u32,
    pub transaction_id: String,
    pub target_release: String,
    pub previous_release: Option<String>,
    pub phase: InstallPhase,
    pub revision: u64,
    pub updated_at_epoch: i64,
    pub failure: Option<String>,
}

impl InstallJournal {
    fn new(
        transaction_id: String,
        target_release: String,
        previous_release: Option<String>,
    ) -> Self {
        Self {
            schema: 1,
            transaction_id,
            target_release,
            previous_release,
            phase: InstallPhase::Created,
            revision: 0,
            updated_at_epoch: time::OffsetDateTime::now_utc().unix_timestamp(),
            failure: None,
        }
    }

    fn validate(&self) -> Result<(), AppError> {
        Uuid::parse_str(&self.transaction_id)
            .map_err(|_| AppError::validation("install journal transaction_id must be a UUID"))?;
        if self.schema != 1 || self.target_release.trim().is_empty() {
            return Err(AppError::validation(
                "install journal schema or target release is invalid",
            ));
        }
        if self.previous_release.as_deref() == Some(self.target_release.as_str()) {
            return Err(AppError::validation(
                "target release is already the active release",
            ));
        }
        Ok(())
    }
}

/// Durable CAS journal. `expected_revision=None` means create-only; `Some(n)`
/// means update only if the currently persisted revision is exactly `n`.
pub trait InstallJournalStore: Send + Sync {
    fn load(&self, transaction_id: &str)
        -> BoxFuture<'_, Result<Option<InstallJournal>, AppError>>;
    fn save(
        &self,
        journal: InstallJournal,
        expected_revision: Option<u64>,
    ) -> BoxFuture<'_, Result<InstallJournal, AppError>>;
}

/// Platform adapter. Implementations must provide atomic activation with a
/// compare-and-swap against `expected_active`; they must not overwrite an
/// unexpected release observed after recovery.
pub trait InstallRuntime: Send + Sync {
    fn preflight(&self, target_release: &str) -> BoxFuture<'_, Result<(), AppError>>;
    fn stage(&self, target_release: &str) -> BoxFuture<'_, Result<(), AppError>>;
    fn verify_staged(&self, target_release: &str) -> BoxFuture<'_, Result<(), AppError>>;
    fn active_release(&self) -> BoxFuture<'_, Result<Option<String>, AppError>>;
    fn activate(
        &self,
        expected_active: Option<&str>,
        target_release: &str,
    ) -> BoxFuture<'_, Result<(), AppError>>;
    fn health_check(&self, target_release: &str) -> BoxFuture<'_, Result<(), AppError>>;
    fn rollback(
        &self,
        expected_active: &str,
        previous_release: Option<&str>,
    ) -> BoxFuture<'_, Result<(), AppError>>;
}

pub struct TransactionalInstaller {
    runtime: Arc<dyn InstallRuntime>,
    journal: Arc<dyn InstallJournalStore>,
    lock: Arc<dyn PromotionLock>,
}

impl TransactionalInstaller {
    pub fn new(
        runtime: Arc<dyn InstallRuntime>,
        journal: Arc<dyn InstallJournalStore>,
        lock: Arc<dyn PromotionLock>,
    ) -> Self {
        Self {
            runtime,
            journal,
            lock,
        }
    }

    pub async fn install(&self, target_release: &str) -> Result<InstallJournal, AppError> {
        if target_release.trim().is_empty() {
            return Err(AppError::validation("target release must not be empty"));
        }
        let transaction_id = Uuid::new_v4().to_string();
        let _lease = self
            .lock
            .try_acquire(&format!("install:{transaction_id}"))
            .await?;
        let previous = self.runtime.active_release().await?;
        if previous.as_deref() == Some(target_release) {
            return Err(AppError::conflict("target release is already active"));
        }
        let mut journal = InstallJournal::new(transaction_id, target_release.to_string(), previous);
        journal = self.journal.save(journal, None).await?;

        self.runtime.preflight(target_release).await?;
        journal = self.advance(journal, InstallPhase::PreflightPassed).await?;
        self.runtime.stage(target_release).await?;
        journal = self.advance(journal, InstallPhase::Staged).await?;
        self.runtime.verify_staged(target_release).await?;
        journal = self.advance(journal, InstallPhase::Verified).await?;
        journal = self
            .advance(journal, InstallPhase::ActivationIntent)
            .await?;

        // If this call returns an error after activation, recovery observes the
        // active release and resolves the uncertain acknowledgement.
        self.runtime
            .activate(journal.previous_release.as_deref(), target_release)
            .await?;
        journal = self.advance(journal, InstallPhase::Activated).await?;
        match self.runtime.health_check(target_release).await {
            Ok(()) => {
                journal = self.advance(journal, InstallPhase::HealthVerified).await?;
                self.advance(journal, InstallPhase::Committed).await
            }
            Err(error) => self.rollback_failed(journal, error.public_message).await,
        }
    }

    /// Reconcile an interrupted transaction. This is safe to run repeatedly.
    /// It never reissues activation merely because an acknowledgement was lost.
    pub async fn recover(&self, transaction_id: &str) -> Result<InstallJournal, AppError> {
        Uuid::parse_str(transaction_id)
            .map_err(|_| AppError::validation("transaction_id must be a UUID"))?;
        let _lease = self
            .lock
            .try_acquire(&format!("install-recovery:{transaction_id}"))
            .await?;
        let mut journal = self
            .journal
            .load(transaction_id)
            .await?
            .ok_or_else(|| AppError::validation("install recovery journal was not found"))?;
        if matches!(
            journal.phase,
            InstallPhase::Committed | InstallPhase::RolledBack | InstallPhase::Failed
        ) {
            return Ok(journal);
        }
        let active = self.runtime.active_release().await?;
        match (journal.phase, active.as_deref()) {
            (InstallPhase::ActivationIntent, Some(active)) if active == journal.target_release => {
                journal = self.advance(journal, InstallPhase::Activated).await?;
                self.recover_health_or_rollback(journal).await
            }
            (InstallPhase::Activated | InstallPhase::HealthVerified, Some(active)) if active == journal.target_release => {
                self.recover_health_or_rollback(journal).await
            }
            // A crash can happen after the durable RollingBack intent and
            // before or during the platform rollback acknowledgement. Retry
            // only when the observed active release is still the target.
            (InstallPhase::RollingBack, Some(active)) if active == journal.target_release => {
                self.runtime.rollback(&journal.target_release, journal.previous_release.as_deref()).await?;
                self.advance(journal, InstallPhase::RolledBack).await
            }
            (InstallPhase::RollingBack, active) if active == journal.previous_release.as_deref() => {
                self.advance(journal, InstallPhase::RolledBack).await
            }
            (InstallPhase::ActivationIntent, active) if active == journal.previous_release.as_deref() => {
                self.advance(journal, InstallPhase::Failed).await
            }
            (_, active) if active == journal.previous_release.as_deref() => {
                self.advance(journal, InstallPhase::Failed).await
            }
            (_, active) => Err(AppError::conflict(format!(
                "install recovery refused to overwrite unexpected active release {:?}; target {:?}, previous {:?}",
                active, journal.target_release, journal.previous_release
            ))),
        }
    }

    async fn recover_health_or_rollback(
        &self,
        journal: InstallJournal,
    ) -> Result<InstallJournal, AppError> {
        match self.runtime.health_check(&journal.target_release).await {
            Ok(()) => {
                let journal = if journal.phase == InstallPhase::Activated {
                    self.advance(journal, InstallPhase::HealthVerified).await?
                } else {
                    journal
                };
                self.advance(journal, InstallPhase::Committed).await
            }
            Err(error) => self.rollback_failed(journal, error.public_message).await,
        }
    }

    async fn rollback_failed(
        &self,
        journal: InstallJournal,
        reason: String,
    ) -> Result<InstallJournal, AppError> {
        let mut journal = self
            .advance_with_failure(journal, InstallPhase::RollingBack, Some(reason.clone()))
            .await?;
        self.runtime
            .rollback(&journal.target_release, journal.previous_release.as_deref())
            .await?;
        journal = self
            .advance_with_failure(journal, InstallPhase::RolledBack, Some(reason))
            .await?;
        Ok(journal)
    }

    async fn advance(
        &self,
        mut journal: InstallJournal,
        phase: InstallPhase,
    ) -> Result<InstallJournal, AppError> {
        journal.phase = phase;
        journal.updated_at_epoch = time::OffsetDateTime::now_utc().unix_timestamp();
        self.journal
            .save(journal.clone(), Some(journal.revision))
            .await
    }

    async fn advance_with_failure(
        &self,
        mut journal: InstallJournal,
        phase: InstallPhase,
        failure: Option<String>,
    ) -> Result<InstallJournal, AppError> {
        journal.phase = phase;
        journal.failure = failure;
        journal.updated_at_epoch = time::OffsetDateTime::now_utc().unix_timestamp();
        self.journal
            .save(journal.clone(), Some(journal.revision))
            .await
    }
}

/// Filesystem journal adapter. A create-new operation guard serializes CAS
/// updates across processes. Atomic rename + fsync makes a committed revision
/// durable on supported local filesystems. A crash leaving `.guard` behind is
/// a fail-closed operator-recovery condition.
pub struct FileInstallJournalStore {
    root: PathBuf,
}
impl FileInstallJournalStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, AppError> {
        fs::create_dir_all(root.as_ref())
            .map_err(|e| AppError::persistence(format!("create install journal root: {e}")))?;
        Ok(Self {
            root: root.as_ref().to_path_buf(),
        })
    }
    fn path(&self, tx: &str) -> Result<PathBuf, AppError> {
        Uuid::parse_str(tx).map_err(|_| AppError::validation("transaction_id must be a UUID"))?;
        Ok(self.root.join(format!("{tx}.json")))
    }
}
impl InstallJournalStore for FileInstallJournalStore {
    fn load(
        &self,
        transaction_id: &str,
    ) -> BoxFuture<'_, Result<Option<InstallJournal>, AppError>> {
        let result = (|| {
            let path = self.path(transaction_id)?;
            match fs::read(&path) {
                Ok(bytes) => {
                    let journal: InstallJournal = serde_json::from_slice(&bytes).map_err(|e| {
                        AppError::persistence(format!("install journal is corrupt: {e}"))
                    })?;
                    journal.validate()?;
                    if journal.transaction_id != transaction_id {
                        return Err(AppError::persistence(
                            "install journal transaction identity mismatch",
                        ));
                    }
                    Ok(Some(journal))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(AppError::persistence(format!("read install journal: {e}"))),
            }
        })();
        Box::pin(async move { result })
    }

    fn save(
        &self,
        mut journal: InstallJournal,
        expected_revision: Option<u64>,
    ) -> BoxFuture<'_, Result<InstallJournal, AppError>> {
        let result = (|| {
            journal.validate()?;
            let path = self.path(&journal.transaction_id)?;
            let guard_path = self.root.join("install-journal.store.guard");
            let _guard = FileOperationGuard::acquire(&guard_path)?;
            let current = if path.exists() {
                let bytes = fs::read(&path).map_err(|e| {
                    AppError::persistence(format!("read current install journal: {e}"))
                })?;
                Some(
                    serde_json::from_slice::<InstallJournal>(&bytes).map_err(|e| {
                        AppError::persistence(format!("current install journal is corrupt: {e}"))
                    })?,
                )
            } else {
                None
            };
            match (expected_revision, current.as_ref()) {
                (None, None) => journal.revision = 1,
                (Some(expected), Some(current)) if current.revision == expected => {
                    journal.revision = expected
                        .checked_add(1)
                        .ok_or_else(|| AppError::conflict("install journal revision exhausted"))?;
                }
                (None, Some(_)) => {
                    return Err(AppError::conflict("install journal already exists"))
                }
                (Some(_), None) => {
                    return Err(AppError::conflict(
                        "install journal disappeared during update",
                    ))
                }
                (Some(expected), Some(current)) => {
                    return Err(AppError::conflict(format!(
                        "install journal revision conflict: expected {expected}, current {}",
                        current.revision
                    )))
                }
            }
            let bytes = serde_json::to_vec_pretty(&journal)
                .map_err(|e| AppError::internal(format!("serialize install journal: {e}")))?;
            let temp = self.root.join(format!(
                ".{}.{}.tmp",
                journal.transaction_id,
                Uuid::new_v4()
            ));
            let write_result: Result<(), AppError> = (|| {
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&temp)
                    .map_err(|e| {
                        AppError::persistence(format!("create install journal temp: {e}"))
                    })?;
                file.write_all(&bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(|e| AppError::persistence(format!("write install journal: {e}")))?;
                fs::rename(&temp, &path)
                    .map_err(|e| AppError::persistence(format!("commit install journal: {e}")))?;
                if let Ok(dir) = OpenOptions::new().read(true).open(&self.root) {
                    let _ = dir.sync_all();
                }
                Ok(())
            })();
            if write_result.is_err() {
                let _ = fs::remove_file(&temp);
            }
            write_result?;
            Ok(journal)
        })();
        Box::pin(async move { result })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{PromotionLease, PromotionLock};
    use std::sync::Mutex;

    struct TestLock;
    impl PromotionLock for TestLock {
        fn try_acquire(&self, _owner: &str) -> BoxFuture<'_, Result<PromotionLease, AppError>> {
            Box::pin(async { Ok(PromotionLease::new(Box::new(TestLease))) })
        }
    }
    struct TestLease;
    impl crate::ports::PromotionLockHolder for TestLease {
        fn release(&self) {}
    }

    struct MemoryRuntime {
        active: Mutex<Option<String>>,
        fail_health: bool,
    }
    impl InstallRuntime for MemoryRuntime {
        fn preflight(&self, _: &str) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async { Ok(()) })
        }
        fn stage(&self, _: &str) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async { Ok(()) })
        }
        fn verify_staged(&self, _: &str) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async { Ok(()) })
        }
        fn active_release(&self) -> BoxFuture<'_, Result<Option<String>, AppError>> {
            Box::pin(async { Ok(self.active.lock().unwrap().clone()) })
        }
        fn activate(
            &self,
            expected: Option<&str>,
            target: &str,
        ) -> BoxFuture<'_, Result<(), AppError>> {
            let expected = expected.map(str::to_string);
            let target = target.to_string();
            Box::pin(async move {
                let mut active = self.active.lock().unwrap();
                if *active != expected {
                    return Err(AppError::conflict("active release changed"));
                }
                *active = Some(target);
                Ok(())
            })
        }
        fn health_check(&self, _: &str) -> BoxFuture<'_, Result<(), AppError>> {
            Box::pin(async move {
                if self.fail_health {
                    Err(AppError::internal("health failed"))
                } else {
                    Ok(())
                }
            })
        }
        fn rollback(
            &self,
            expected: &str,
            previous: Option<&str>,
        ) -> BoxFuture<'_, Result<(), AppError>> {
            let expected = expected.to_string();
            let previous = previous.map(str::to_string);
            Box::pin(async move {
                let mut active = self.active.lock().unwrap();
                if active.as_deref() != Some(expected.as_str()) {
                    return Err(AppError::conflict(
                        "unexpected active release during rollback",
                    ));
                }
                *active = previous;
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn install_commits_after_activation_and_health_check() {
        let root = std::env::temp_dir().join(format!("kelson-install-journal-{}", Uuid::new_v4()));
        let journal = Arc::new(FileInstallJournalStore::new(&root).unwrap());
        let runtime = Arc::new(MemoryRuntime {
            active: Mutex::new(Some("v1".into())),
            fail_health: false,
        });
        let installer = TransactionalInstaller::new(runtime.clone(), journal, Arc::new(TestLock));
        let result = installer.install("v2").await.unwrap();
        assert_eq!(result.phase, InstallPhase::Committed);
        assert_eq!(
            runtime.active_release().await.unwrap().as_deref(),
            Some("v2")
        );
        fs::remove_dir_all(root).ok();
    }

    #[tokio::test]
    async fn recovery_resumes_durable_rolling_back_intent() {
        let root = std::env::temp_dir().join(format!("kelson-install-journal-{}", Uuid::new_v4()));
        let journal = Arc::new(FileInstallJournalStore::new(&root).unwrap());
        let runtime = Arc::new(MemoryRuntime {
            active: Mutex::new(Some("v2".into())),
            fail_health: false,
        });
        let mut interrupted =
            InstallJournal::new(Uuid::new_v4().to_string(), "v2".into(), Some("v1".into()));
        interrupted.phase = InstallPhase::RollingBack;
        let persisted = journal.save(interrupted, None).await.unwrap();
        let installer = TransactionalInstaller::new(runtime.clone(), journal, Arc::new(TestLock));
        let result = installer.recover(&persisted.transaction_id).await.unwrap();
        assert_eq!(result.phase, InstallPhase::RolledBack);
        assert_eq!(
            runtime.active_release().await.unwrap().as_deref(),
            Some("v1")
        );
        fs::remove_dir_all(root).ok();
    }

    #[tokio::test]
    async fn unhealthy_activation_rolls_back_to_previous_release() {
        let root = std::env::temp_dir().join(format!("kelson-install-journal-{}", Uuid::new_v4()));
        let journal = Arc::new(FileInstallJournalStore::new(&root).unwrap());
        let runtime = Arc::new(MemoryRuntime {
            active: Mutex::new(Some("v1".into())),
            fail_health: true,
        });
        let installer = TransactionalInstaller::new(runtime.clone(), journal, Arc::new(TestLock));
        let result = installer.install("v2").await.unwrap();
        assert_eq!(result.phase, InstallPhase::RolledBack);
        assert_eq!(
            runtime.active_release().await.unwrap().as_deref(),
            Some("v1")
        );
        fs::remove_dir_all(root).ok();
    }
}
