//! Resolves modules from directory trees.

use crate::manifest::ModuleManifest;
use kernel::error::AppError;
use std::path::Path;

pub struct ModuleResolver;

impl ModuleResolver {
    pub fn discover_from_dir(dir: &Path) -> Result<Vec<ModuleManifest>, AppError> {
        let mut manifests = Vec::new();
        if !dir.is_dir() {
            return Ok(manifests);
        }

        let entries = std::fs::read_dir(dir).map_err(|e| {
            AppError::internal(format!("Cannot read modules dir {}: {e}", dir.display()))
        })?;

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let manifest_file = path.join("module.toml");
                if manifest_file.is_file() {
                    let content = std::fs::read_to_string(&manifest_file).map_err(|e| {
                        AppError::internal(format!("Cannot read {}: {e}", manifest_file.display()))
                    })?;
                    let manifest = ModuleManifest::parse_toml(&content)?;
                    manifests.push(manifest);
                }
            }
        }

        Ok(manifests)
    }
}
