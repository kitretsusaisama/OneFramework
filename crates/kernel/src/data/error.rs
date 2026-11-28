//! Typed domain error model for KELSON Enterprise Data Fabric (P17.1).

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataError {
    DatasetNotFound(String),
    DataProductNotFound(String),
    ContractNotFound(String),
    IncompatibleSchema {
        expected: String,
        actual: String,
        reason: String,
    },
    ContractViolation(String),
    AuthorizationDenied(String),
    ResourceLimitExceeded {
        resource: String,
        limit: u64,
        requested: u64,
    },
    QueryPlanningError(String),
    ExecutionError(String),
    AdapterError(String),
    SovereigntyViolation(String),
    QualityCheckFailed(String),
    InvalidIdentifier(String),
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DatasetNotFound(s) => write!(f, "Dataset not found: {}", s),
            Self::DataProductNotFound(s) => write!(f, "Data product not found: {}", s),
            Self::ContractNotFound(s) => write!(f, "Data contract not found: {}", s),
            Self::IncompatibleSchema {
                expected,
                actual,
                reason,
            } => {
                write!(
                    f,
                    "Incompatible schema (expected {}, got {}): {}",
                    expected, actual, reason
                )
            }
            Self::ContractViolation(s) => write!(f, "Contract violation: {}", s),
            Self::AuthorizationDenied(s) => write!(f, "Data access authorization denied: {}", s),
            Self::ResourceLimitExceeded {
                resource,
                limit,
                requested,
            } => {
                write!(
                    f,
                    "Resource limit exceeded for {}: limit={}, requested={}",
                    resource, limit, requested
                )
            }
            Self::QueryPlanningError(s) => write!(f, "Query planning error: {}", s),
            Self::ExecutionError(s) => write!(f, "Query execution error: {}", s),
            Self::AdapterError(s) => write!(f, "Data adapter error: {}", s),
            Self::SovereigntyViolation(s) => write!(f, "Data sovereignty violation: {}", s),
            Self::QualityCheckFailed(s) => write!(f, "Data quality check failed: {}", s),
            Self::InvalidIdentifier(s) => write!(f, "Invalid identifier: {}", s),
        }
    }
}

impl std::error::Error for DataError {}
