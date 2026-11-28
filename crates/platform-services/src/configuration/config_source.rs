//! Configuration sources and raw data providers.

use kernel::error::AppError;

pub enum ConfigSource {
    File(std::path::PathBuf),
    Environment,
    InMemory(String),
}

impl ConfigSource {
    pub fn read_to_string(&self) -> Result<String, AppError> {
        match self {
            Self::File(path) => std::fs::read_to_string(path).map_err(|e| {
                AppError::internal(format!("Cannot read config file {}: {e}", path.display()))
            }),
            Self::Environment => Ok(String::new()),
            Self::InMemory(s) => Ok(s.clone()),
        }
    }
}
