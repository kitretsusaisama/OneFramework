//! Database schema migration descriptor.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Migration {
    pub version: i64,
    pub description: String,
    pub checksum: String,
}

impl Migration {
    pub fn new(version: i64, description: impl Into<String>, checksum: impl Into<String>) -> Self {
        Self {
            version,
            description: description.into(),
            checksum: checksum.into(),
        }
    }
}
