//! Parses and validates `application.toml`.

use kernel::error::AppError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationManifest {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    #[serde(default)]
    pub modules: Vec<String>,
}

impl ApplicationManifest {
    pub fn parse_toml(raw: &str) -> Result<Self, AppError> {
        let manifest: Self = toml::from_str(raw)
            .map_err(|e| AppError::validation(format!("Invalid application.toml: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.name.is_empty() {
            return Err(AppError::validation("Application name cannot be empty"));
        }
        Ok(())
    }
}
