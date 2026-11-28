//! Strongly typed regional identifier for multi-region fleet governance.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Strongly typed region identifier (e.g., "us-east-1", "eu-central-1").
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RegionId(pub String);

impl RegionId {
    /// Constructs and validates a region identifier from a slug.
    pub fn new(slug: impl Into<String>) -> Result<Self, AppError> {
        let s = slug.into();
        let trimmed = s.trim().to_lowercase();
        if trimmed.is_empty() {
            return Err(AppError::validation("Region identifier cannot be empty"));
        }
        if !trimmed
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            return Err(AppError::validation(format!(
                "Invalid characters in region identifier '{trimmed}'"
            )));
        }
        Ok(Self(trimmed))
    }

    /// Constructs a region from a trusted static literal. The value is still
    /// validated: a malformed literal must fail immediately, never become an
    /// empty or invalid identifier. This is not `const` because validation is
    /// shared with the runtime constructor.
    pub fn from_static(slug: &'static str) -> Self {
        Self::new(slug).expect("static region identifier must be valid")
    }

    /// Returns a string slice of the region identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Standard global default region.
    pub fn default_global() -> Self {
        Self("global".into())
    }
}

impl Default for RegionId {
    fn default() -> Self {
        Self::default_global()
    }
}

impl fmt::Display for RegionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for RegionId {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_region_id_validation() {
        let reg = RegionId::new("us-east-1").unwrap();
        assert_eq!(reg.as_str(), "us-east-1");
        assert_eq!(reg.to_string(), "us-east-1");

        assert!(RegionId::new("   ").is_err());
        assert!(RegionId::new("invalid region!").is_err());

        let parsed: RegionId = "eu-west-1".parse().unwrap();
        assert_eq!(parsed.as_str(), "eu-west-1");

        let static_region = RegionId::from_static("ap-south-1");
        assert_eq!(static_region.as_str(), "ap-south-1");
    }
}
