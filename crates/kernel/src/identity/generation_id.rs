//! Runtime generation identifier.

use crate::digest::ContentDigest;
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Unique identifier for an immutable runtime generation activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GenerationId(pub Uuid);

impl GenerationId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    pub fn from_uuid(u: Uuid) -> Self {
        Self(u)
    }

    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }

    pub fn parse(s: &str) -> Result<Self, AppError> {
        Uuid::parse_str(s)
            .map(Self)
            .map_err(|e| AppError::validation(format!("Invalid generation identifier '{s}': {e}")))
    }

    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(Uuid::from_bytes(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }

    /// Derives a deterministic generation ID from a content digest.
    pub fn from_digest(digest: &ContentDigest) -> Self {
        let bytes = digest.as_bytes();
        let mut uuid_bytes = [0u8; 16];
        uuid_bytes.copy_from_slice(&bytes[0..16]);
        Self(Uuid::from_bytes(uuid_bytes))
    }

    /// Derives a generation ID from a monotonic revision number.
    pub fn from_revision(rev: u64) -> Self {
        let mut bytes = [0u8; 16];
        bytes[8..16].copy_from_slice(&rev.to_be_bytes());
        Self(Uuid::from_bytes(bytes))
    }
}

impl Default for GenerationId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for GenerationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
