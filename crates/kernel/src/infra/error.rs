//! Typed infrastructure errors with retryability and failure classification (P16.1).

use super::placement::Jurisdiction;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured infrastructure execution and placement errors.
#[derive(Debug, Error, PartialEq, Eq, Clone, Serialize, Deserialize)]
pub enum InfrastructureError {
    #[error("KSN_INFRA_PROVIDER_UNAVAILABLE: Provider '{provider}' is unreachable: {reason}")]
    ProviderUnavailable { provider: String, reason: String },

    #[error("KSN_INFRA_UNSUPPORTED_CAPABILITY: Provider '{provider}' does not support operation '{operation}'")]
    UnsupportedCapability { provider: String, operation: String },

    #[error("KSN_INFRA_PERMISSION_DENIED: Access denied to infrastructure resource: {reason}")]
    PermissionDenied { reason: String },

    #[error("KSN_INFRA_RESOURCE_NOT_FOUND: Infrastructure resource '{resource_id}' was not found")]
    ResourceNotFound { resource_id: String },

    #[error("KSN_INFRA_RESOURCE_CONFLICT: Resource conflict: {reason}")]
    ResourceConflict { reason: String },

    #[error("KSN_INFRA_QUOTA_EXCEEDED: Infrastructure quota exceeded: {reason}")]
    QuotaExceeded { reason: String },

    #[error("KSN_INFRA_RESIDENCY_VIOLATION: Sovereign data residency violated for workload '{workload_id}': required {required:?}, attempted {attempted:?}")]
    ResidencyViolation {
        workload_id: String,
        required: Jurisdiction,
        attempted: Jurisdiction,
    },

    #[error("KSN_INFRA_STALE_EDGE_AUTHORITY: Edge node '{edge_node_id}' offline authorization lease expired at epoch {lease_expired_at}")]
    StaleEdgeAuthority {
        edge_node_id: String,
        lease_expired_at: u64,
    },

    #[error(
        "KSN_INFRA_RECONCILIATION_REQUIRED: State divergence requires reconciliation: {reason}"
    )]
    ReconciliationRequired { reason: String },

    #[error("KSN_INFRA_PROVISIONING_FAILED: Provisioning failed: {reason}")]
    ProvisioningFailed { reason: String },
}
