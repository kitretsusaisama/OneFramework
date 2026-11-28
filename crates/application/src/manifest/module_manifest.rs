//! Parses and validates `module.toml`.

use super::dependency_manifest::DependencyManifest;
use kernel::error::AppError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleManifest {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    #[serde(default)]
    pub dependencies: Vec<DependencyManifest>,
    #[serde(default)]
    pub exported_capabilities: Vec<String>,
}

impl ModuleManifest {
    pub fn parse_toml(raw: &str) -> Result<Self, AppError> {
        let manifest: Self = toml::from_str(raw)
            .map_err(|e| AppError::validation(format!("Invalid module.toml: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.name.is_empty() {
            return Err(AppError::validation("Module name cannot be empty"));
        }
        Ok(())
    }
}
