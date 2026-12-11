//! # kelson-storage-local
//! Local-disk StoragePort adapter (S2 item 27, L38/L39). Objects live under
//! <root>/<bucket>/<key>. Every key is traversal-guarded: no absolute paths,
//! no backslashes, no dot-dot segments, and the resolved path must stay under
//! the root. Presigned URLs are not supported on a local disk.

use std::path::{Component, Path, PathBuf};

use eghil_foundation::AppError;
use eghil_storage::{ObjectRef, ObjectWriter, StoragePort};

/// Maximum object key length (defensive bound, not a storage limit).
pub const MAX_KEY_LEN: usize = 1024;

pub struct LocalDisk {
    root: PathBuf,
}

impl LocalDisk {
    /// Create/attach a local disk rooted at dir (created if missing).
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, AppError> {
        let root = root.into();
        std::fs::create_dir_all(&root).map_err(|e| {
            AppError::persistence(format!(
                "cannot create storage root {}: {e}",
                root.display()
            ))
        })?;
        Ok(Self {
            root: std::fs::canonicalize(&root).map_err(|e| {
                AppError::persistence(format!(
                    "cannot resolve storage root {}: {e}",
                    root.display()
                ))
            })?,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Validate + resolve an object path. The resolved path must stay inside
    /// the disk root (defense in depth on top of the component checks).
    ///
    /// **F-24**: the containment check above is **lexical** — it inspects the
    /// joined path, so a LINK under the root would point the read or the
    /// write outside the disk root. Two checks close that: a component that
    /// is a link is refused outright, and the path is re-checked against the
    /// **resolved** ancestor (which also catches a Windows junction, whose
    /// `is_symlink()` is false).
    fn resolve(&self, bucket: &str, key: &str) -> Result<PathBuf, AppError> {
        validate_segment("bucket", bucket)?;
        validate_key(key)?;
        for part in Path::new(key).components() {
            if !matches!(part, Component::Normal(_)) {
                return Err(AppError::validation("storage key must be a relative path"));
            }
        }
        let candidate = self.root.join(bucket).join(key);
        if !candidate.starts_with(&self.root) {
            return Err(AppError::validation("storage key escapes the disk root"));
        }
        self.refuse_link_components(&candidate)?;
        self.resolve_under_root(&candidate)
    }

    /// Refuse a path whose components under the root are LINKS. A link is
    /// refused even when it points inside the root: the disk under the
    /// driver's control has no reason to contain one, and "resolve the
    /// target" is never the driver's decision.
    fn refuse_link_components(&self, candidate: &Path) -> Result<(), AppError> {
        let relative = candidate
            .strip_prefix(&self.root)
            .map_err(|_| AppError::validation("storage key escapes the disk root"))?;
        let mut current = self.root.clone();
        for component in relative.components() {
            current.push(component);
            match std::fs::symlink_metadata(&current) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(AppError::validation(
                        "storage path must not traverse a link",
                    ));
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    // The rest of the path does not exist yet (a write) - there
                    // is nothing left to inspect.
                    return Ok(());
                }
                Err(e) => {
                    return Err(AppError::persistence(format!(
                        "cannot inspect {}: {e}",
                        current.display()
                    )));
                }
            }
        }
        Ok(())
    }

    /// The resolved path: the deepest EXISTING ancestor is canonicalized and
    /// must still be under the root, and the missing tail is appended. The
    /// target of a write does not exist yet, so the ancestor is what can be
    /// resolved.
    fn resolve_under_root(&self, candidate: &Path) -> Result<PathBuf, AppError> {
        let mut ancestor = candidate.to_path_buf();
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        loop {
            match std::fs::canonicalize(&ancestor) {
                Ok(real) => {
                    if !real.starts_with(&self.root) {
                        return Err(AppError::validation("storage path escapes the disk root"));
                    }
                    let mut out = real;
                    for part in tail.iter().rev() {
                        out.push(part);
                    }
                    return Ok(out);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let Some(name) = ancestor.file_name().map(|n| n.to_os_string()) else {
                        // Nothing left to strip: the root itself does not
                        // exist, which cannot happen (it was created).
                        return Err(AppError::persistence(format!(
                            "cannot resolve {}: {e}",
                            candidate.display()
                        )));
                    };
                    tail.push(name);
                    ancestor.pop();
                }
                Err(e) => {
                    return Err(AppError::persistence(format!(
                        "cannot resolve {}: {e}",
                        candidate.display()
                    )));
                }
            }
        }
    }

    /// Wave 6 P2: resolve a directory prefix under the root (shared guard +
    /// defense-in-depth containment, same posture as [`Self::resolve`]).
    fn dir_path(&self, prefix: &str) -> Result<PathBuf, AppError> {
        eghil_storage::validate_dir_prefix(prefix)?;
        let path = self.root.join(prefix.trim_end_matches('/'));
        if !path.starts_with(&self.root) {
            return Err(AppError::validation("storage prefix escapes the disk root"));
        }
        // **F-24**: the same link rule as an object path ✓.
        self.refuse_link_components(&path)?;
        self.resolve_under_root(&path)
    }
}

fn validate_segment(kind: &str, value: &str) -> Result<(), AppError> {
    let ok = !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok {
        return Err(AppError::validation(format!(
            "invalid {kind} {value:?}: expected [a-z0-9_-] (max 64)"
        )));
    }
    Ok(())
}

fn validate_key(key: &str) -> Result<(), AppError> {
    if key.is_empty() || key.len() > MAX_KEY_LEN {
        return Err(AppError::validation(format!(
            "storage key must be 1..={MAX_KEY_LEN} characters"
        )));
    }
    if key.contains('\\') || key.contains(':') {
        return Err(AppError::validation(
            "storage key must not contain backslashes or colons",
        ));
    }
    if key.starts_with('/') || key.starts_with('~') {
        return Err(AppError::validation("storage key must be relative"));
    }
    for segment in key.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(AppError::validation(
                "storage key has an empty or relative segment",
            ));
        }
    }
    Ok(())
}

impl StoragePort for LocalDisk {
    fn put(&self, bucket: &str, key: &str, bytes: Vec<u8>) -> Result<ObjectRef, AppError> {
        let path = self.resolve(bucket, key)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AppError::persistence(format!("cannot create {}: {e}", parent.display()))
            })?;
        }
        std::fs::write(&path, &bytes)
            .map_err(|e| AppError::persistence(format!("cannot write {}: {e}", path.display())))?;
        Ok(ObjectRef {
            bucket: bucket.to_string(),
            key: key.to_string(),
        })
    }

    fn get(&self, obj: &ObjectRef) -> Result<Vec<u8>, AppError> {
        let path = self.resolve(&obj.bucket, &obj.key)?;
        match std::fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(AppError::not_found(format!("{}/{}", obj.bucket, obj.key)))
            }
            Err(e) => Err(AppError::persistence(format!(
                "cannot read {}: {e}",
                path.display()
            ))),
        }
    }

    fn delete(&self, obj: &ObjectRef) -> Result<(), AppError> {
        let path = self.resolve(&obj.bucket, &obj.key)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(AppError::not_found(format!("{}/{}", obj.bucket, obj.key)))
            }
            Err(e) => Err(AppError::persistence(format!(
                "cannot delete {}: {e}",
                path.display()
            ))),
        }
    }

    fn presigned_url(&self, _obj: &ObjectRef, _ttl_secs: u64) -> Result<String, AppError> {
        Err(AppError::validation(
            "local disk does not support presigned URLs (use an S3-compatible adapter)",
        ))
    }

    /// Wave 6 P1: capped read that stops early — at most `max_bytes + 1`
    /// bytes are pulled from disk even when the object is far larger, then
    /// `CAP_LIMIT_EXCEEDED` is raised (no silent truncation).
    fn get_capped(&self, obj: &ObjectRef, max_bytes: u64) -> Result<Vec<u8>, AppError> {
        use std::io::Read;
        let path = self.resolve(&obj.bucket, &obj.key)?;
        let file = std::fs::File::open(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                AppError::not_found(format!("{}/{}", obj.bucket, obj.key))
            } else {
                AppError::persistence(format!("cannot read {}: {e}", path.display()))
            }
        })?;
        let mut buf = Vec::new();
        file.take(max_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| AppError::persistence(format!("cannot read {}: {e}", path.display())))?;
        if buf.len() as u64 > max_bytes {
            return Err(AppError::cap_limit(format!(
                "{}/{} exceeds the {max_bytes} byte cap",
                obj.bucket, obj.key
            )));
        }
        Ok(buf)
    }

    /// Wave 6 P2: walk the tree under the prefix and return the objects
    /// (`bucket/key` from the on-disk layout, `/`-separated on every
    /// platform, sorted). A missing directory lists as empty.
    fn list(&self, prefix: &str) -> Result<Vec<ObjectRef>, AppError> {
        let dir = self.dir_path(prefix)?;
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut stack = vec![dir];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir).map_err(|e| {
                AppError::persistence(format!("cannot list {}: {e}", dir.display()))
            })?;
            for entry in entries {
                let entry = entry.map_err(|e| {
                    AppError::persistence(format!("cannot list {}: {e}", dir.display()))
                })?;
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let rel = path
                    .strip_prefix(&self.root)
                    .expect("listed path is under the disk root");
                let key = rel.to_string_lossy().replace('\\', "/");
                let Some((bucket, key)) = key.split_once('/') else {
                    continue; // files directly under the root are not objects
                };
                if bucket.is_empty() || key.is_empty() {
                    continue;
                }
                out.push(ObjectRef {
                    bucket: bucket.to_string(),
                    key: key.to_string(),
                });
            }
        }
        out.sort_by(|a, b| (&a.bucket, &a.key).cmp(&(&b.bucket, &b.key)));
        Ok(out)
    }

    /// Wave 6 P2: create the directory (idempotent through
    /// `create_dir_all`).
    fn make_dir(&self, prefix: &str) -> Result<(), AppError> {
        let dir = self.dir_path(prefix)?;
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::persistence(format!("cannot create {}: {e}", dir.display())))?;
        Ok(())
    }

    /// Wave 6 P2: remove the tree under the prefix; a missing directory is
    /// success (idempotent).
    fn delete_dir(&self, prefix: &str) -> Result<(), AppError> {
        let dir = self.dir_path(prefix)?;
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::persistence(format!(
                "cannot delete {}: {e}",
                dir.display()
            ))),
        }
    }

    /// Wave 6 P10 (HTTP client sink): stream straight to the target file —
    /// chunks are written as they arrive (a large download never buffers in
    /// memory), and a session dropped before [`ObjectWriter::finish`]
    /// removes the partial file, so an aborted download never publishes a
    /// truncated object under the final key.
    fn writer<'a>(
        &'a self,
        bucket: &str,
        key: &str,
    ) -> Result<Box<dyn ObjectWriter + 'a>, AppError> {
        let path = self.resolve(bucket, key)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AppError::persistence(format!("cannot create {}: {e}", parent.display()))
            })?;
        }
        let file = std::fs::File::create(&path)
            .map_err(|e| AppError::persistence(format!("cannot create {}: {e}", path.display())))?;
        Ok(Box::new(FileWriter {
            file,
            path,
            bucket: bucket.to_string(),
            key: key.to_string(),
            committed: false,
        }))
    }
}

/// Wave 6 P10: streaming write session for [`LocalDisk`]. Chunks land on
/// the file immediately; `finish` commits the object, while a Drop without
/// finish removes the partial (write failures abort the same way).
struct FileWriter {
    file: std::fs::File,
    path: PathBuf,
    bucket: String,
    key: String,
    committed: bool,
}

impl ObjectWriter for FileWriter {
    fn write(&mut self, chunk: &[u8]) -> Result<(), AppError> {
        use std::io::Write as _;
        self.file.write_all(chunk).map_err(|e| {
            AppError::persistence(format!("cannot write {}: {e}", self.path.display()))
        })
    }

    fn finish(mut self: Box<Self>) -> Result<ObjectRef, AppError> {
        self.committed = true;
        Ok(ObjectRef {
            bucket: std::mem::take(&mut self.bucket),
            key: std::mem::take(&mut self.key),
        })
    }
}

impl Drop for FileWriter {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
