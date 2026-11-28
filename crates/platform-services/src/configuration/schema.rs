//! Configuration schemas and validation.

use kernel::error::AppError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformConfigSchema {
    pub environment: String,
    pub service_name: String,
    pub http_port: u16,
}

impl Default for PlatformConfigSchema {
    fn default() -> Self {
        Self {
            environment: "development".into(),
            service_name: "app".into(),
            http_port: 8080,
        }
    }
}

impl PlatformConfigSchema {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.http_port == 0 {
            return Err(AppError::validation("HTTP port cannot be 0"));
        }
        Ok(())
    }
}
