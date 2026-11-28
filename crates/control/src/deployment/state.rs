//! Formal deployment lifecycle state machine and transition validation.

use super::approval::DeploymentApproval;
use super::error::DeploymentError;
use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Deployment lifecycle states according to Phase 10 Section 7.2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DeploymentState {
    Created,
    Validated,
    Approved {
        approval: DeploymentApproval,
    },
    Scheduled {
        scheduled_for: OffsetDateTime,
    },
    Deploying {
        current_step: String,
        percentage: u8,
    },
    Verifying {
        health_gate: String,
    },
    Succeeded {
        finished_at: OffsetDateTime,
    },
    RollbackRequired {
        reason: String,
    },
    RolledBack {
        previous_generation: GenerationId,
        at: OffsetDateTime,
    },
    Paused {
        reason: String,
    },
    Cancelled {
        reason: String,
    },
    Failed {
        error: String,
    },
}

impl DeploymentState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Created => "Created",
            Self::Validated => "Validated",
            Self::Approved { .. } => "Approved",
            Self::Scheduled { .. } => "Scheduled",
            Self::Deploying { .. } => "Deploying",
            Self::Verifying { .. } => "Verifying",
            Self::Succeeded { .. } => "Succeeded",
            Self::RollbackRequired { .. } => "RollbackRequired",
            Self::RolledBack { .. } => "RolledBack",
            Self::Paused { .. } => "Paused",
            Self::Cancelled { .. } => "Cancelled",
            Self::Failed { .. } => "Failed",
        }
    }

    /// Returns true if this state is terminal (no further transitions permitted).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded { .. }
                | Self::RolledBack { .. }
                | Self::Cancelled { .. }
                | Self::Failed { .. }
        )
    }

    /// Validates whether transitioning from self to target is legal.
    pub fn validate_transition(&self, target: &DeploymentState) -> Result<(), DeploymentError> {
        if self.is_terminal() {
            return Err(DeploymentError::InvalidTransition {
                from: self.label().to_string(),
                to: target.label().to_string(),
            });
        }

        let valid = match (self, target) {
            (Self::Created, Self::Validated) => true,
            (Self::Validated, Self::Approved { .. }) => true,
            (Self::Approved { .. }, Self::Scheduled { .. }) => true,
            (Self::Approved { .. }, Self::Deploying { .. }) => true,
            (Self::Scheduled { .. }, Self::Deploying { .. }) => true,
            (Self::Deploying { .. }, Self::Verifying { .. }) => true,
            (Self::Deploying { .. }, Self::Deploying { .. }) => true, // step advance
            (Self::Deploying { .. }, Self::Succeeded { .. }) => true,
            (Self::Deploying { .. }, Self::RollbackRequired { .. }) => true,
            (Self::Deploying { .. }, Self::Paused { .. }) => true,
            (Self::Deploying { .. }, Self::Failed { .. }) => true,
            (Self::Verifying { .. }, Self::Deploying { .. }) => true,
            (Self::Verifying { .. }, Self::Succeeded { .. }) => true,
            (Self::Verifying { .. }, Self::RollbackRequired { .. }) => true,
            (Self::Verifying { .. }, Self::Failed { .. }) => true,
            (Self::RollbackRequired { .. }, Self::RolledBack { .. }) => true,
            (Self::RollbackRequired { .. }, Self::Failed { .. }) => true,
            (Self::Paused { .. }, Self::Deploying { .. }) => true,
            (Self::Paused { .. }, Self::Cancelled { .. }) => true,
            _ => false,
        };

        if !valid {
            return Err(DeploymentError::InvalidTransition {
                from: self.label().to_string(),
                to: target.label().to_string(),
            });
        }

        Ok(())
    }
}
