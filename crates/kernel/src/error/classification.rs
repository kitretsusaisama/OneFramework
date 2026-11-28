//! Error classifications: categories, severity levels, and retryability.

use serde::{Deserialize, Serialize};

/// High-level categorization of the failure domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCategory {
    Validation,
    Authentication,
    Authorization,
    NotFound,
    Conflict,
    Domain,
    Workflow,
    Persistence,
    External,
    ResourceExhausted,
    Internal,
}

/// Operational severity indicating the alert tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

/// Retryability classification for dispatchers and background jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Retryability {
    Retryable,
    NotRetryable,
    IdempotentOnly,
}
