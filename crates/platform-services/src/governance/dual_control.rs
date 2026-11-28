//! Enterprise dual-control and 4-eyes command approval state machine (MNC-054).
//!
//! Enforces:
//! - PROPOSAL-001: Strict self-approval prevention (Approver != Proposer).
//! - PROPOSAL-002: Single-use execution token; replaying executed proposals is rejected.
//! - PROPOSAL-003: Strict proposal TTL expiration (<= 24 hours).

use kernel::digest::ContentDigest;
use kernel::error::{AppError, ErrorCategory};
use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

/// Lifecycle state for command proposals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalState {
    Draft,
    Proposed,
    UnderReview,
    Approved,
    Rejected { reason: String },
    Executed,
    Expired,
}

/// Cryptographic / non-repudiation signature recorded upon approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalSignature {
    pub approver_id: PrincipalId,
    pub approved_at: SystemTime,
    pub signature_token: String,
}

/// A high-privilege command proposal requiring dual-control authorization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandProposal {
    pub proposal_id: Uuid,
    pub tenant_id: TenantId,
    pub proposer_id: PrincipalId,
    pub action: String,
    pub payload_hash: String,
    pub state: ProposalState,
    pub approvals: Vec<ApprovalSignature>,
    pub required_approvals: usize,
    pub created_at: SystemTime,
    pub expires_at: SystemTime,
}

/// Specific errors for dual-control governance.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum GovernanceError {
    #[error(
        "PROPOSAL-001: Self-approval is strictly forbidden (proposer cannot approve own proposal)"
    )]
    SelfApprovalDenied,

    #[error("PROPOSAL-002: Proposal {0} has already been executed")]
    ProposalAlreadyExecuted(Uuid),

    #[error("PROPOSAL-003: Proposal {0} has expired")]
    ProposalExpired(Uuid),

    #[error("Proposal {0} not found")]
    ProposalNotFound(Uuid),

    #[error("Principal {0} has already approved this proposal")]
    DuplicateApproval(PrincipalId),

    #[error("Insufficient approvals: have {current}, need {required}")]
    InsufficientApprovals { current: usize, required: usize },

    #[error("Invalid state transition from {from} to {to}")]
    InvalidStateTransition { from: String, to: String },

    #[error("Payload hash mismatch: expected {expected}, actual {actual}")]
    PayloadMismatch { expected: String, actual: String },

    #[error("Tenant mismatch for proposal {0}")]
    TenantMismatch(Uuid),

    #[error("Invalid configuration: {0}")]
    InvalidConfiguration(String),
}

impl From<GovernanceError> for AppError {
    fn from(err: GovernanceError) -> Self {
        match err {
            GovernanceError::SelfApprovalDenied => AppError::new(
                "GOV_SELF_APPROVAL_DENIED",
                err.to_string(),
                ErrorCategory::Authorization,
            ),
            GovernanceError::ProposalAlreadyExecuted(_) => AppError::new(
                "GOV_PROPOSAL_ALREADY_EXECUTED",
                err.to_string(),
                ErrorCategory::Conflict,
            ),
            GovernanceError::ProposalExpired(_) => AppError::new(
                "GOV_PROPOSAL_EXPIRED",
                err.to_string(),
                ErrorCategory::Workflow,
            ),
            GovernanceError::ProposalNotFound(_) => AppError::new(
                "GOV_PROPOSAL_NOT_FOUND",
                err.to_string(),
                ErrorCategory::NotFound,
            ),
            GovernanceError::DuplicateApproval(_) => AppError::new(
                "GOV_DUPLICATE_APPROVAL",
                err.to_string(),
                ErrorCategory::Conflict,
            ),
            GovernanceError::InsufficientApprovals { .. } => AppError::new(
                "GOV_INSUFFICIENT_APPROVALS",
                err.to_string(),
                ErrorCategory::Authorization,
            ),
            GovernanceError::InvalidStateTransition { .. } => AppError::new(
                "GOV_INVALID_TRANSITION",
                err.to_string(),
                ErrorCategory::Workflow,
            ),
            GovernanceError::PayloadMismatch { .. } => AppError::new(
                "GOV_PAYLOAD_MISMATCH",
                err.to_string(),
                ErrorCategory::Validation,
            ),
            GovernanceError::TenantMismatch(_) => AppError::new(
                "GOV_TENANT_MISMATCH",
                err.to_string(),
                ErrorCategory::Authorization,
            ),
            GovernanceError::InvalidConfiguration(_) => AppError::new(
                "GOV_INVALID_CONFIG",
                err.to_string(),
                ErrorCategory::Validation,
            ),
        }
    }
}

/// Dual-control engine managing the lifecycle of sensitive operational commands.
#[derive(Clone, Default)]
pub struct DualControlEngine {
    proposals: Arc<RwLock<HashMap<Uuid, CommandProposal>>>,
}

impl DualControlEngine {
    pub fn new() -> Self {
        Self {
            proposals: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Computes the canonical SHA-256 hash string of raw payload bytes.
    pub fn hash_payload(payload: &[u8]) -> String {
        ContentDigest::of_bytes(payload).to_hex()
    }

    /// Proposes a high-privilege command requiring dual-control approval.
    ///
    /// Maximum allowed TTL is 24 hours (86,400 seconds) per PROPOSAL-003.
    pub async fn propose(
        &self,
        tenant_id: TenantId,
        proposer_id: PrincipalId,
        action: impl Into<String>,
        payload_bytes: &[u8],
        required_approvals: usize,
        requested_ttl: Duration,
    ) -> Result<Uuid, GovernanceError> {
        if required_approvals == 0 {
            return Err(GovernanceError::InvalidConfiguration(
                "Required approvals must be at least 1".to_string(),
            ));
        }

        // Cap TTL at 24 hours (PROPOSAL-003)
        let max_ttl = Duration::from_secs(86_400);
        let effective_ttl = if requested_ttl > max_ttl {
            max_ttl
        } else {
            requested_ttl
        };

        let now = SystemTime::now();
        let expires_at = now + effective_ttl;
        let proposal_id = Uuid::new_v4();
        let payload_hash = Self::hash_payload(payload_bytes);

        let proposal = CommandProposal {
            proposal_id,
            tenant_id,
            proposer_id,
            action: action.into(),
            payload_hash,
            state: ProposalState::Proposed,
            approvals: Vec::new(),
            required_approvals,
            created_at: now,
            expires_at,
        };

        let mut lock = self.proposals.write().await;
        lock.insert(proposal_id, proposal);
        Ok(proposal_id)
    }

    /// Records an approval by a distinct authorized approver.
    pub async fn approve(
        &self,
        proposal_id: Uuid,
        approver_id: PrincipalId,
        signature_token: impl Into<String>,
    ) -> Result<ProposalState, GovernanceError> {
        let mut lock = self.proposals.write().await;
        let proposal = lock
            .get_mut(&proposal_id)
            .ok_or(GovernanceError::ProposalNotFound(proposal_id))?;

        let now = SystemTime::now();

        // Check expiration
        if now >= proposal.expires_at {
            proposal.state = ProposalState::Expired;
            return Err(GovernanceError::ProposalExpired(proposal_id));
        }

        // Enforce PROPOSAL-001: Strict self-approval prevention
        if approver_id == proposal.proposer_id {
            return Err(GovernanceError::SelfApprovalDenied);
        }

        // Check if already executed or rejected
        match &proposal.state {
            ProposalState::Executed => {
                return Err(GovernanceError::ProposalAlreadyExecuted(proposal_id));
            }
            ProposalState::Rejected { .. } => {
                return Err(GovernanceError::InvalidStateTransition {
                    from: "Rejected".into(),
                    to: "Approved".into(),
                });
            }
            ProposalState::Expired => {
                return Err(GovernanceError::ProposalExpired(proposal_id));
            }
            ProposalState::Draft => {
                return Err(GovernanceError::InvalidStateTransition {
                    from: "Draft".into(),
                    to: "UnderReview".into(),
                });
            }
            ProposalState::Proposed | ProposalState::UnderReview | ProposalState::Approved => {}
        }

        // Check duplicate approval
        if proposal
            .approvals
            .iter()
            .any(|a| a.approver_id == approver_id)
        {
            return Err(GovernanceError::DuplicateApproval(approver_id));
        }

        // Record approval
        proposal.approvals.push(ApprovalSignature {
            approver_id,
            approved_at: now,
            signature_token: signature_token.into(),
        });

        if proposal.approvals.len() >= proposal.required_approvals {
            proposal.state = ProposalState::Approved;
        } else {
            proposal.state = ProposalState::UnderReview;
        }

        Ok(proposal.state.clone())
    }

    /// Rejects a command proposal.
    pub async fn reject(
        &self,
        proposal_id: Uuid,
        _rejector_id: PrincipalId,
        reason: impl Into<String>,
    ) -> Result<ProposalState, GovernanceError> {
        let mut lock = self.proposals.write().await;
        let proposal = lock
            .get_mut(&proposal_id)
            .ok_or(GovernanceError::ProposalNotFound(proposal_id))?;

        if proposal.state == ProposalState::Executed {
            return Err(GovernanceError::ProposalAlreadyExecuted(proposal_id));
        }

        let new_state = ProposalState::Rejected {
            reason: reason.into(),
        };
        proposal.state = new_state.clone();
        Ok(new_state)
    }

    /// Executes an approved command proposal atomically.
    ///
    /// Validates:
    /// 1. Proposal exists.
    /// 2. Not expired (PROPOSAL-003).
    /// 3. Not already executed (PROPOSAL-002: single-use execution).
    /// 4. State is Approved.
    /// 5. Payload hash matches proposal payload hash.
    pub async fn execute<F, R>(
        &self,
        proposal_id: Uuid,
        _executor_id: PrincipalId,
        payload_bytes: &[u8],
        operation: F,
    ) -> Result<R, GovernanceError>
    where
        F: FnOnce() -> Result<R, GovernanceError>,
    {
        let mut lock = self.proposals.write().await;
        let proposal = lock
            .get_mut(&proposal_id)
            .ok_or(GovernanceError::ProposalNotFound(proposal_id))?;

        let now = SystemTime::now();

        if now >= proposal.expires_at {
            proposal.state = ProposalState::Expired;
            return Err(GovernanceError::ProposalExpired(proposal_id));
        }

        if proposal.state == ProposalState::Executed {
            return Err(GovernanceError::ProposalAlreadyExecuted(proposal_id));
        }

        if proposal.state != ProposalState::Approved {
            return Err(GovernanceError::InsufficientApprovals {
                current: proposal.approvals.len(),
                required: proposal.required_approvals,
            });
        }

        // Verify payload integrity
        let actual_hash = Self::hash_payload(payload_bytes);
        if actual_hash != proposal.payload_hash {
            return Err(GovernanceError::PayloadMismatch {
                expected: proposal.payload_hash.clone(),
                actual: actual_hash,
            });
        }

        // Execute operation
        let result = operation()?;

        // Transition to Executed (single-use guarantee)
        proposal.state = ProposalState::Executed;

        Ok(result)
    }

    /// Retrieves an immutable copy of a proposal by ID.
    pub async fn get_proposal(
        &self,
        proposal_id: Uuid,
    ) -> Result<CommandProposal, GovernanceError> {
        let lock = self.proposals.read().await;
        lock.get(&proposal_id)
            .cloned()
            .ok_or(GovernanceError::ProposalNotFound(proposal_id))
    }

    /// Lists all proposals associated with a given tenant.
    pub async fn list_proposals_by_tenant(&self, tenant_id: TenantId) -> Vec<CommandProposal> {
        let lock = self.proposals.read().await;
        lock.values()
            .filter(|p| p.tenant_id == tenant_id)
            .cloned()
            .collect()
    }
}
