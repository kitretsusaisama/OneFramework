//! 14-state durable workflow execution state machine and lifecycle invariants (P14.3).

use serde::{Deserialize, Serialize};

/// 14 explicit states for durable enterprise workflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowState {
    Created,
    Validating,
    Authorized,
    Scheduled,
    Running,
    Waiting,
    WaitingForApproval,
    Compensating,
    Suspended,
    Resuming,
    Completed,
    Failed,
    Cancelled,
    Quarantined,
}

impl WorkflowState {
    /// Returns true if the state represents an irreversible final outcome.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            WorkflowState::Completed
                | WorkflowState::Failed
                | WorkflowState::Cancelled
                | WorkflowState::Quarantined
        )
    }

    /// Evaluates whether a transition from `self` to `target` is legally permitted.
    pub fn can_transition_to(&self, target: WorkflowState) -> bool {
        if self == &target {
            return true;
        }
        if self.is_terminal() {
            return false;
        }

        match self {
            WorkflowState::Created => matches!(
                target,
                WorkflowState::Validating
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Validating => matches!(
                target,
                WorkflowState::Authorized
                    | WorkflowState::Failed
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Authorized => matches!(
                target,
                WorkflowState::Scheduled
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Scheduled => matches!(
                target,
                WorkflowState::Running
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Running => matches!(
                target,
                WorkflowState::Waiting
                    | WorkflowState::WaitingForApproval
                    | WorkflowState::Suspended
                    | WorkflowState::Compensating
                    | WorkflowState::Completed
                    | WorkflowState::Failed
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Waiting => matches!(
                target,
                WorkflowState::Resuming
                    | WorkflowState::Suspended
                    | WorkflowState::Compensating
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::WaitingForApproval => matches!(
                target,
                WorkflowState::Running
                    | WorkflowState::Resuming
                    | WorkflowState::Cancelled
                    | WorkflowState::Failed
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Suspended => matches!(
                target,
                WorkflowState::Resuming
                    | WorkflowState::Compensating
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Resuming => matches!(
                target,
                WorkflowState::Running
                    | WorkflowState::Compensating
                    | WorkflowState::Failed
                    | WorkflowState::Quarantined
            ),
            WorkflowState::Compensating => matches!(
                target,
                WorkflowState::Failed | WorkflowState::Quarantined
            ),
            _ => false,
        }
    }
}
