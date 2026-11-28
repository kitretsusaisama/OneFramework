//! Stable, validated operation names shared by manifests and dispatchers.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// Namespaced operation identifier such as `appointment.book`.
/// The representation is stable and serialized as a string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OperationId(String);

impl OperationId {
    /// Parses a fully-qualified lowercase operation name.
    pub fn parse(raw: impl Into<String>) -> Result<Self, AppError> {
        let raw = raw.into();
        let mut parts = raw.split('.');
        let valid = parts.clone().count() >= 2
            && parts.all(|segment| {
                !segment.is_empty()
                    && segment.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
                    })
            });
        if valid {
            Ok(Self(raw))
        } else {
            Err(AppError::validation(
                "Invalid operation identifier; expected lowercase module.operation syntax",
            ))
        }
    }

    /// Constructor for source-controlled literals. Validation remains enabled
    /// so a typo fails at startup rather than entering the registry.
    pub fn from_static(raw: &'static str) -> Self {
        Self::parse(raw).expect("static operation identifier must be valid")
    }

    pub fn module(&self) -> &str {
        self.0.split('.').next().unwrap_or_default()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Display for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for OperationId {
    type Err = AppError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_namespaced_operation_ids() {
        assert_eq!(
            OperationId::parse("appointment.book").unwrap().module(),
            "appointment"
        );
        assert!(OperationId::parse("no-dot").is_err());
        assert!(OperationId::parse("Upper.case").is_err());
        assert!(OperationId::parse("a..b").is_err());
        assert_eq!(
            OperationId::from_static("inventory.adjust-stock").as_str(),
            "inventory.adjust-stock"
        );
    }
}
