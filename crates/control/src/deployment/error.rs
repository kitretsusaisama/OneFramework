//! Deployment domain and orchestration errors.

use thiserror::Error;
use uuid::Uuid;

/// Errors arising within deployment planning, approval, promotion, and rollback.
#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum DeploymentError {
    #[error("Deployment {0} was not found")]
    NotFound(Uuid),

    #[error("Illegal deployment lifecycle transition from '{from}' to '{to}'")]
    InvalidTransition { from: String, to: String },

    #[error("Missing required deployment approval for deployment {0}")]
    ApprovalMissing(Uuid),

    #[error("Approval plan digest mismatch: plan digest '{plan_digest}', approved digest '{approved_digest}'")]
    ApprovalDigestMismatch {
        plan_digest: String,
        approved_digest: String,
    },

    #[error(
        "Deployment approval for {deployment_id} expired at {expired_at}; current time is {now}"
    )]
    ApprovalExpired {
        deployment_id: Uuid,
        expired_at: i64,
        now: i64,
    },

    #[error(
        "Separation of duties violated: principal {principal} requested and approved deployment {deployment_id}"
    )]
    SelfApproval {
        deployment_id: Uuid,
        principal: Uuid,
    },

    #[error("Health gate failed during verification: {reason}")]
    HealthGateFailed { reason: String },

    #[error("Rollback unavailable for deployment {0}: {1}")]
    RollbackUnavailable(Uuid, String),

    #[error(
        "Target generation sequence {target_seq} is not ahead of active sequence {active_seq}"
    )]
    StaleGenerationPromotion { target_seq: u64, active_seq: u64 },

    #[error("Storage error: {0}")]
    Storage(String),
}
