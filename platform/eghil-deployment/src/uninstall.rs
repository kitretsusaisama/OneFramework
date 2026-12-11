//! KF15.06 ownership-manifest-driven uninstall and repair planning.
//!
//! Only paths explicitly owned by the release manifest are eligible for
//! deletion. User-data paths are protected, path traversal and symlink/reparse
//! points are rejected, file digests can be pinned, and every completed action
//! is persisted so a restart can resume without repeating completed removals.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use eghil_foundation::AppError;
use eghil_integrity::signature::{SignatureEnvelope, TrustRoot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::fs_guard::FileOperationGuard;
use crate::ports::{BoxFuture, PromotionLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnedPathKind {
    File,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedPath {
    pub relative_path: String,
    pub kind: OwnedPathKind,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallOwnershipManifest {
    pub schema: u32,
    pub product_id: String,
    pub installation_root: String,
    pub owned_paths: Vec<OwnedPath>,
    #[serde(default)]
    pub preserved_paths: Vec<String>,
    #[serde(default)]
    pub owned_services: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedUninstallOwnershipManifest {
    pub manifest: UninstallOwnershipManifest,
    pub signature: SignatureEnvelope,
}

impl SignedUninstallOwnershipManifest {
    pub fn signing_bytes(&self) -> Result<Vec<u8>, AppError> {
        self.manifest.validate()?;
        let mut bytes = b"KELSON-UNINSTALL-OWNERSHIP-V1\0".to_vec();
        bytes.extend(serde_json::to_vec(&self.manifest).map_err(|e| {
            AppError::internal(format!("serialize uninstall ownership manifest: {e}"))
        })?);
        Ok(bytes)
    }
    pub fn verify(&self, trust: &TrustRoot) -> Result<(), AppError> {
        if trust.policy_mode() != eghil_integrity::signature::TrustPolicyMode::Enforce {
            return Err(AppError::validation(
                "uninstall authorization requires trust policy mode=enforce",
            ));
        }
        if !trust.is_authorized_for_role("uninstall", &self.signature.key_id) {
            return Err(AppError::validation(format!(
                "key {:?} is not authorized for uninstall",
                self.signature.key_id
            )));
        }
        self.signature
            .verify(trust, &self.signing_bytes()?)
            .map_err(|e| {
                AppError::validation(format!("uninstall ownership signature rejected: {e}"))
            })
    }
}

impl UninstallOwnershipManifest {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.schema != 1
            || self.product_id.trim().is_empty()
            || self.installation_root.trim().is_empty()
        {
            return Err(AppError::validation(
                "uninstall ownership manifest schema, product id or root is invalid",
            ));
        }
        let mut paths = BTreeSet::new();
        let preserved: BTreeSet<&str> = self.preserved_paths.iter().map(String::as_str).collect();
        for preserved_path in &self.preserved_paths {
            validate_relative_path(preserved_path)?;
        }
        for path in &self.owned_paths {
            validate_relative_path(&path.relative_path)?;
            if !paths.insert(path.relative_path.as_str()) {
                return Err(AppError::validation(format!(
                    "duplicate owned path {:?}",
                    path.relative_path
                )));
            }
            if preserved.iter().any(|protected| {
                path.relative_path == *protected
                    || path.relative_path.starts_with(&format!("{protected}/"))
                    || protected.starts_with(&format!("{}/", path.relative_path))
            }) {
                return Err(AppError::validation(format!(
                    "owned path {:?} overlaps protected user data",
                    path.relative_path
                )));
            }
            if let Some(digest) = &path.sha256 {
                validate_sha256(digest)?;
            }
            if path.kind == OwnedPathKind::Directory && path.sha256.is_some() {
                return Err(AppError::validation(
                    "directory ownership entries must not carry file digests",
                ));
            }
        }
        for path in &self.preserved_paths {
            validate_relative_path(path)?;
        }
        let mut services = BTreeSet::new();
        if self
            .owned_services
            .iter()
            .any(|s| s.trim().is_empty() || !services.insert(s.as_str()))
        {
            return Err(AppError::validation(
                "owned service names must be non-empty and unique",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallPlan {
    pub files: Vec<String>,
    pub directories: Vec<String>,
    pub services: Vec<String>,
    pub preserved: Vec<String>,
}

pub fn build_uninstall_plan(
    manifest: &UninstallOwnershipManifest,
) -> Result<UninstallPlan, AppError> {
    manifest.validate()?;
    let mut files = Vec::new();
    let mut directories = Vec::new();
    for entry in &manifest.owned_paths {
        match entry.kind {
            OwnedPathKind::File => files.push(entry.relative_path.clone()),
            OwnedPathKind::Directory => directories.push(entry.relative_path.clone()),
        }
    }
    // Remove descendants before parents, without relying on manifest order.
    files.sort();
    directories.sort_by_key(|p| std::cmp::Reverse(p.matches('/').count()));
    Ok(UninstallPlan {
        files,
        directories,
        services: manifest.owned_services.clone(),
        preserved: manifest.preserved_paths.clone(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallJournal {
    pub schema: u32,
    pub transaction_id: String,
    pub manifest_sha256: String,
    pub completed_actions: BTreeSet<String>,
    pub services_stopped: bool,
    pub services_removed: bool,
    pub completed: bool,
    pub revision: u64,
}

pub trait UninstallJournalStore: Send + Sync {
    fn load(
        &self,
        transaction_id: &str,
    ) -> BoxFuture<'_, Result<Option<UninstallJournal>, AppError>>;
    fn save(
        &self,
        journal: UninstallJournal,
        expected_revision: Option<u64>,
    ) -> BoxFuture<'_, Result<UninstallJournal, AppError>>;
}

pub trait UninstallServicePort: Send + Sync {
    fn stop(&self, service: &str) -> BoxFuture<'_, Result<(), AppError>>;
    fn remove(&self, service: &str) -> BoxFuture<'_, Result<(), AppError>>;
}

pub struct FilesystemUninstaller {
    root: PathBuf,
    journal: Arc<dyn UninstallJournalStore>,
    services: Arc<dyn UninstallServicePort>,
    lock: Arc<dyn PromotionLock>,
}

impl FilesystemUninstaller {
    pub fn new(
        root: impl AsRef<Path>,
        journal: Arc<dyn UninstallJournalStore>,
        services: Arc<dyn UninstallServicePort>,
        lock: Arc<dyn PromotionLock>,
    ) -> Result<Self, AppError> {
        let meta = fs::symlink_metadata(root.as_ref())
            .map_err(|e| AppError::validation(format!("installation root is unavailable: {e}")))?;
        if is_link_or_reparse(&meta) || !meta.is_dir() {
            return Err(AppError::validation(
                "installation root must be a real directory, not a symlink/reparse point",
            ));
        }
        let root = fs::canonicalize(root.as_ref())
            .map_err(|e| AppError::validation(format!("canonicalize installation root: {e}")))?;
        Ok(Self {
            root,
            journal,
            services,
            lock,
        })
    }

    pub async fn execute_verified(
        &self,
        signed: &SignedUninstallOwnershipManifest,
        trust: &TrustRoot,
    ) -> Result<UninstallJournal, AppError> {
        signed.verify(trust)?;
        self.execute_inner(&signed.manifest).await
    }

    async fn execute_inner(
        &self,
        manifest: &UninstallOwnershipManifest,
    ) -> Result<UninstallJournal, AppError> {
        manifest.validate()?;
        let manifest_digest =
            sha256(&serde_json::to_vec(manifest).map_err(|e| AppError::internal(e.to_string()))?);
        let tx = Uuid::new_v4().to_string();
        let _lease = self.lock.try_acquire(&format!("uninstall:{tx}")).await?;
        let journal = UninstallJournal {
            schema: 1,
            transaction_id: tx,
            manifest_sha256: manifest_digest,
            completed_actions: BTreeSet::new(),
            services_stopped: false,
            services_removed: false,
            completed: false,
            revision: 0,
        };
        let journal = self.journal.save(journal, None).await?;
        self.resume_inner(manifest, journal).await
    }

    pub async fn resume_verified(
        &self,
        signed: &SignedUninstallOwnershipManifest,
        trust: &TrustRoot,
        transaction_id: &str,
    ) -> Result<UninstallJournal, AppError> {
        signed.verify(trust)?;
        self.resume_inner_verified(&signed.manifest, transaction_id)
            .await
    }

    async fn resume_inner_verified(
        &self,
        manifest: &UninstallOwnershipManifest,
        transaction_id: &str,
    ) -> Result<UninstallJournal, AppError> {
        manifest.validate()?;
        Uuid::parse_str(transaction_id)
            .map_err(|_| AppError::validation("uninstall transaction id must be a UUID"))?;
        let _lease = self
            .lock
            .try_acquire(&format!("uninstall-resume:{transaction_id}"))
            .await?;
        let journal = self
            .journal
            .load(transaction_id)
            .await?
            .ok_or_else(|| AppError::validation("uninstall journal not found"))?;
        let digest =
            sha256(&serde_json::to_vec(manifest).map_err(|e| AppError::internal(e.to_string()))?);
        if journal.manifest_sha256 != digest {
            return Err(AppError::conflict(
                "uninstall ownership manifest changed since transaction began",
            ));
        }
        if journal.completed {
            return Ok(journal);
        }
        self.resume_inner(manifest, journal).await
    }

    async fn resume_inner(
        &self,
        manifest: &UninstallOwnershipManifest,
        mut journal: UninstallJournal,
    ) -> Result<UninstallJournal, AppError> {
        let plan = build_uninstall_plan(manifest)?;
        if !journal.services_stopped {
            for service in &plan.services {
                self.services.stop(service).await?;
            }
            journal.services_stopped = true;
            journal = self.persist(journal).await?;
        }
        for relative in plan.files.iter().chain(plan.directories.iter()) {
            let action = format!("path:{relative}");
            if journal.completed_actions.contains(&action) {
                continue;
            }
            let entry = manifest
                .owned_paths
                .iter()
                .find(|e| e.relative_path == *relative)
                .ok_or_else(|| {
                    AppError::internal("uninstall plan referenced an unknown ownership entry")
                })?;
            self.remove_owned_path(entry)?;
            journal.completed_actions.insert(action);
            journal = self.persist(journal).await?;
        }
        if !journal.services_removed {
            for service in &plan.services {
                self.services.remove(service).await?;
            }
            journal.services_removed = true;
            journal = self.persist(journal).await?;
        }
        journal.completed = true;
        self.persist(journal).await
    }

    fn remove_owned_path(&self, entry: &OwnedPath) -> Result<(), AppError> {
        let path = self.safe_existing_path(&entry.relative_path)?;
        let metadata = fs::symlink_metadata(&path).map_err(|e| {
            AppError::persistence(format!("inspect owned path {}: {e}", path.display()))
        })?;
        if is_link_or_reparse(&metadata) {
            return Err(AppError::validation(format!(
                "refusing to remove symlink/reparse point {}",
                path.display()
            )));
        }
        match entry.kind {
            OwnedPathKind::File => {
                if !metadata.is_file() {
                    return Err(AppError::conflict(format!(
                        "owned file changed type: {}",
                        path.display()
                    )));
                }
                if let Some(expected) = &entry.sha256 {
                    let bytes = fs::read(&path)
                        .map_err(|e| AppError::persistence(format!("read owned file: {e}")))?;
                    let actual = sha256(&bytes);
                    if actual != *expected {
                        return Err(AppError::conflict(format!(
                            "owned file digest mismatch; refusing to delete {}",
                            path.display()
                        )));
                    }
                }
                fs::remove_file(&path).map_err(|e| {
                    AppError::persistence(format!("remove owned file {}: {e}", path.display()))
                })?;
            }
            OwnedPathKind::Directory => {
                if !metadata.is_dir() {
                    return Err(AppError::conflict(format!(
                        "owned directory changed type: {}",
                        path.display()
                    )));
                }
                fs::remove_dir(&path).map_err(|e| {
                    AppError::conflict(format!(
                        "owned directory is not empty or cannot be removed {}: {e}",
                        path.display()
                    ))
                })?;
            }
        }
        Ok(())
    }

    fn safe_existing_path(&self, relative: &str) -> Result<PathBuf, AppError> {
        let rel = validate_relative_path(relative)?;
        let mut current = self.root.clone();
        for component in rel.components() {
            match component {
                Component::Normal(part) => current.push(part),
                _ => {
                    return Err(AppError::validation(
                        "uninstall path contains a non-normal component",
                    ))
                }
            }
            let metadata = fs::symlink_metadata(&current).map_err(|e| {
                AppError::persistence(format!(
                    "owned path component {} is unavailable: {e}",
                    current.display()
                ))
            })?;
            if is_link_or_reparse(&metadata) {
                return Err(AppError::validation(format!(
                    "uninstall path traverses symlink/reparse point {}",
                    current.display()
                )));
            }
        }
        if !current.starts_with(&self.root) {
            return Err(AppError::validation(
                "uninstall path escaped installation root",
            ));
        }
        Ok(current)
    }

    async fn persist(&self, mut journal: UninstallJournal) -> Result<UninstallJournal, AppError> {
        self.journal
            .save(journal.clone(), Some(journal.revision))
            .await
    }
}

pub struct FileUninstallJournalStore {
    root: PathBuf,
}
impl FileUninstallJournalStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, AppError> {
        fs::create_dir_all(root.as_ref())
            .map_err(|e| AppError::persistence(format!("create uninstall journal root: {e}")))?;
        Ok(Self {
            root: root.as_ref().to_path_buf(),
        })
    }
    fn path(&self, id: &str) -> Result<PathBuf, AppError> {
        Uuid::parse_str(id)
            .map_err(|_| AppError::validation("uninstall transaction id must be a UUID"))?;
        Ok(self.root.join(format!("{id}.json")))
    }
}
impl UninstallJournalStore for FileUninstallJournalStore {
    fn load(
        &self,
        transaction_id: &str,
    ) -> BoxFuture<'_, Result<Option<UninstallJournal>, AppError>> {
        let result = (|| {
            let path = self.path(transaction_id)?;
            match fs::read(path) {
                Ok(bytes) => {
                    let j: UninstallJournal = serde_json::from_slice(&bytes).map_err(|e| {
                        AppError::persistence(format!("uninstall journal corrupt: {e}"))
                    })?;
                    if j.schema != 1
                        || j.transaction_id != transaction_id
                        || (j.manifest_sha256.len() != 64
                            || !j
                                .manifest_sha256
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
                    {
                        return Err(AppError::persistence(
                            "uninstall journal identity/schema invalid",
                        ));
                    }
                    Ok(Some(j))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(AppError::persistence(format!(
                    "read uninstall journal: {e}"
                ))),
            }
        })();
        Box::pin(async move { result })
    }
    fn save(
        &self,
        mut journal: UninstallJournal,
        expected_revision: Option<u64>,
    ) -> BoxFuture<'_, Result<UninstallJournal, AppError>> {
        let result = (|| {
            Uuid::parse_str(&journal.transaction_id)
                .map_err(|_| AppError::validation("uninstall transaction id must be a UUID"))?;
            let path = self.path(&journal.transaction_id)?;
            let guard_path = self.root.join("uninstall-journal.store.guard");
            let _guard = FileOperationGuard::acquire(&guard_path)?;
            let current = if path.exists() {
                Some(
                    serde_json::from_slice::<UninstallJournal>(
                        &fs::read(&path).map_err(|e| AppError::persistence(e.to_string()))?,
                    )
                    .map_err(|e| AppError::persistence(e.to_string()))?,
                )
            } else {
                None
            };
            match (expected_revision, current.as_ref()) {
                (None, None) => journal.revision = 1,
                (Some(n), Some(old)) if old.revision == n => {
                    journal.revision = n
                        .checked_add(1)
                        .ok_or_else(|| AppError::conflict("uninstall journal revision exhausted"))?
                }
                (None, Some(_)) => {
                    return Err(AppError::conflict("uninstall journal already exists"))
                }
                (Some(_), None) => return Err(AppError::conflict("uninstall journal disappeared")),
                (Some(n), Some(old)) => {
                    return Err(AppError::conflict(format!(
                        "uninstall journal revision conflict: expected {n}, current {}",
                        old.revision
                    )))
                }
            }
            let temp = self.root.join(format!(
                ".{}.{}.tmp",
                journal.transaction_id,
                Uuid::new_v4()
            ));
            let bytes = serde_json::to_vec_pretty(&journal)
                .map_err(|e| AppError::internal(e.to_string()))?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| AppError::persistence(e.to_string()))?;
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(|e| AppError::persistence(e.to_string()))?;
            fs::rename(&temp, &path)
                .map_err(|e| AppError::persistence(format!("commit uninstall journal: {e}")))?;
            Ok(journal)
        })();
        Box::pin(async move { result })
    }
}

fn validate_relative_path(value: &str) -> Result<PathBuf, AppError> {
    if value.is_empty()
        || value.contains('\\')
        || value.starts_with('/')
        || value.contains('\0')
        || value.as_bytes().get(1) == Some(&b':')
    {
        return Err(AppError::validation(format!(
            "unsafe uninstall path {value:?}"
        )));
    }
    let path = Path::new(value);
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(AppError::validation(format!(
            "uninstall path contains traversal or root: {value:?}"
        )));
    }
    Ok(path.to_path_buf())
}
fn validate_sha256(value: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(AppError::validation(
            "uninstall file digest must be 64 lowercase hexadecimal characters",
        ));
    }
    Ok(())
}
fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        return metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ownership_manifest_rejects_traversal_and_preserve_conflict() {
        let mut manifest = UninstallOwnershipManifest {
            schema: 1,
            product_id: "kelson".into(),
            installation_root: "/opt/kelson".into(),
            owned_paths: vec![OwnedPath {
                relative_path: "../etc/passwd".into(),
                kind: OwnedPathKind::File,
                sha256: None,
            }],
            preserved_paths: vec![],
            owned_services: vec![],
        };
        assert!(manifest.validate().is_err());
        manifest.owned_paths[0].relative_path = "data/user.db".into();
        manifest.preserved_paths.push("data/user.db".into());
        assert!(manifest.validate().is_err());
        manifest.owned_paths[0].relative_path = "data".into();
        manifest.owned_paths[0].kind = OwnedPathKind::Directory;
        manifest.preserved_paths = vec!["data/user.db".into()];
        assert!(
            manifest.validate().is_err(),
            "owned parent cannot overlap preserved user data"
        );
    }
    #[test]
    fn plan_removes_nested_directories_before_parent() {
        let manifest = UninstallOwnershipManifest {
            schema: 1,
            product_id: "kelson".into(),
            installation_root: "/opt/kelson".into(),
            owned_paths: vec![
                OwnedPath {
                    relative_path: "lib/nested".into(),
                    kind: OwnedPathKind::Directory,
                    sha256: None,
                },
                OwnedPath {
                    relative_path: "lib".into(),
                    kind: OwnedPathKind::Directory,
                    sha256: None,
                },
            ],
            preserved_paths: vec!["data".into()],
            owned_services: vec![],
        };
        let plan = build_uninstall_plan(&manifest).unwrap();
        assert_eq!(plan.directories, vec!["lib/nested", "lib"]);
    }

    #[test]
    fn uninstall_digest_validation_requires_lowercase_canonical_hex() {
        assert!(validate_sha256(&"a".repeat(64)).is_ok());
        assert!(validate_sha256(&"A".repeat(64)).is_err());
    }
}
