//! Strongly typed tenant identifier — the isolation anchor of Kelson.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Strongly typed tenant identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TenantId(pub Uuid);

impl TenantId {
    /// Generates a new tenant identifier with UUID v7 ordering.
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Wraps an existing UUID as a tenant identifier.
    pub fn from_uuid(u: Uuid) -> Self {
        Self(u)
    }

    /// Returns a reference to the inner UUID.
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }

    /// Parses a tenant identifier from a string slice.
    pub fn parse(s: &str) -> Result<Self, AppError> {
        Uuid::parse_str(s)
            .map(Self)
            .map_err(|e| AppError::validation(format!("Invalid tenant identifier '{s}': {e}")))
    }

    /// Constructs a tenant identifier from raw 16-byte array.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(Uuid::from_bytes(bytes))
    }

    /// Returns the 16-byte representation.
    pub fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }

    /// Returns the reserved system tenant identifier.
    pub const fn system() -> Self {
        Self(Uuid::nil())
    }

    /// Checks if this identifier is the system tenant.
    pub fn is_system(&self) -> bool {
        self.0.is_nil()
    }
}

impl Default for TenantId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for TenantId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
