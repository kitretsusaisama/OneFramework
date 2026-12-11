//! Small cross-process operation guard based on atomic file creation.
//! A crash leaves the guard behind intentionally: callers fail closed and an
//! operator must verify the crashed operation is gone before removing it.
use eghil_foundation::AppError;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) struct FileOperationGuard {
    path: PathBuf,
    token: String,
}
impl FileOperationGuard {
    pub(crate) fn acquire(path: impl AsRef<Path>) -> Result<Self, AppError> {
        let path = path.as_ref();
        let token = Uuid::new_v4().to_string();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    AppError::conflict(format!(
                        "operation guard {} is held or requires operator recovery",
                        path.display()
                    ))
                } else {
                    AppError::persistence(format!("create operation guard {}: {e}", path.display()))
                }
            })?;
        if let Err(error) = file
            .write_all(token.as_bytes())
            .and_then(|_| file.sync_all())
        {
            let _ = fs::remove_file(path);
            return Err(AppError::persistence(format!(
                "persist operation guard {}: {error}",
                path.display()
            )));
        }
        Ok(Self {
            path: path.to_path_buf(),
            token,
        })
    }
}
impl Drop for FileOperationGuard {
    fn drop(&mut self) {
        if fs::read_to_string(&self.path).ok().as_deref() == Some(self.token.as_str()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
