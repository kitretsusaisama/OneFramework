//! Error types for enterprise disaster recovery and restore operations.

use thiserror::Error;

/// Errors arising during backup, restore, and disaster recovery drills.
#[derive(Debug, Error)]
pub enum RecoveryError {
    #[error("Manifest digest mismatch: expected {expected}, actual {actual}")]
    ManifestDigestMismatch { expected: String, actual: String },

    #[error("Component checksum mismatch for {component}: expected {expected}, actual {actual}")]
    ComponentChecksumMismatch {
        component: String,
        expected: String,
        actual: String,
    },

    #[error("Backup manifest {manifest_id} expired at {expired_at}")]
    BackupExpired {
        manifest_id: String,
        expired_at: String,
    },

    #[error("Tenant boundary violation: manifest belongs to tenant {manifest_tenant}, target is {target_tenant}")]
    TenantBoundaryViolation {
        manifest_tenant: String,
        target_tenant: String,
    },

    #[error("Incompatible restore scope: {reason}")]
    IncompatibleRestoreScope { reason: String },

    #[error("Tampered backup detected: {detail}")]
    TamperedBackupDetected { detail: String },

    #[error("RTO objective breached: target was {target_seconds}s, actual execution was {elapsed_seconds}s")]
    RtoObjectiveBreached {
        target_seconds: u32,
        elapsed_seconds: u64,
    },

    #[error("Cross-tenant contamination detected: {detail}")]
    CrossTenantContamination { detail: String },

    #[error("Invalid state transition in restore plan: from {from} to {to}")]
    InvalidStateTransition { from: String, to: String },

    #[error("Backup component not found: {component}")]
    ComponentNotFound { component: String },
}
