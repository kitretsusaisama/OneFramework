//! An active component instance.

use kernel::error::AppError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComponentKind {
    Native,
    WebAssembly,
}

/// Metadata and state of an active runtime component instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentInstance {
    pub name: String,
    pub kind: ComponentKind,
    pub version: String,
    pub memory_limit_bytes: Option<u64>,
}

impl ComponentInstance {
    pub fn new(name: impl Into<String>, kind: ComponentKind, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            version: version.into(),
            memory_limit_bytes: None,
        }
    }

    pub fn with_memory_limit(mut self, bytes: u64) -> Self {
        self.memory_limit_bytes = Some(bytes);
        self
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.name.is_empty() {
            return Err(AppError::validation("Component name cannot be empty"));
        }
        Ok(())
    }
}
