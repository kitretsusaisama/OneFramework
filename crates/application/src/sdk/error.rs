//! Error types for the Kelson external developer SDK (P10.13).

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SdkError {
    #[error("Network error communicating with Kelson fleet: {0}")]
    Network(String),

    #[error("Authentication failed: {0}")]
    AuthenticationFailed(String),

    #[error("Rate limited: retry after {retry_after_ms}ms")]
    RateLimited { retry_after_ms: u64 },

    #[error("Tenant {0} not found or inactive")]
    TenantNotFound(String),

    #[error("Resource '{resource}' with identifier '{id}' not found")]
    ResourceNotFound { resource: String, id: String },

    #[error("Server returned error {status_code}: {message}")]
    ServerError { status_code: u16, message: String },

    #[error("Invalid request parameters: {0}")]
    InvalidRequest(String),
}
