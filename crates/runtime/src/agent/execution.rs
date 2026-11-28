//! Governed Autonomous Agent Execution State Machine & Lifecycle (P13.3).

use kernel::agent::{AgentIdentity, DelegationError, DelegationGrant, DelegationGrantResolver};
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The 15 explicit states of an autonomous agent execution lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentExecutionState {
    Created,
    Validating,
    Authorized,
    Scheduled,
    Running,
    AwaitingTool { tool_name: String },
    AwaitingApproval { action_digest: String },
    Checkpointing,
    Suspended,
    Resuming,
    Completed { summary: String },
    Failed { reason: String },
    Cancelled,
    Expired,
    Quarantined { reason: String },
}

impl AgentExecutionState {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed { .. }
                | Self::Failed { .. }
                | Self::Cancelled
                | Self::Expired
                | Self::Quarantined { .. }
        )
    }
}

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum AgentExecutionError {
    #[error("AGENT_TERMINATED: Execution '{0}' is already in terminal state {1:?}")]
    ExecutionTerminated(String, AgentExecutionState),

    #[error("AGENT_INVALID_TRANSITION: Cannot transition execution from {0:?} to {1:?}")]
    InvalidTransition(AgentExecutionState, AgentExecutionState),

    #[error("AGENT_UNAUTHORIZED_TOOL: Tool '{tool}' unauthorized: {details}")]
    UnauthorizedTool { tool: String, details: String },

    #[error("AGENT_MAX_STEPS_EXCEEDED: Step budget of {limit} exceeded at step {current}")]
    MaxStepsExceeded { limit: u32, current: u32 },

    #[error("AGENT_QUARANTINED: Agent quarantined: {0}")]
    AgentQuarantined(String),

    #[error(
        "AGENT_DELEGATION_CONTEXT_MISMATCH: Delegation grant does not match execution agent/tenant"
    )]
    DelegationContextMismatch,

    #[error("AGENT_INVALID_SUMMARY: Completion summary exceeds 4096 bytes or contains control characters")]
    InvalidSummary,
}

/// A governed agent execution context bound to an attenuating delegation grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentExecution {
    pub execution_id: String,
    pub agent_id: AgentIdentity,
    pub tenant_id: TenantId,
    grant: DelegationGrant,
    pub state: AgentExecutionState,
    pub current_step: u32,
    pub max_steps: u32,
    pub fencing_token: u64,
}

impl AgentExecution {
    pub fn new(
        execution_id: impl Into<String>,
        agent_id: AgentIdentity,
        tenant_id: TenantId,
        grant: DelegationGrant,
        max_steps: u32,
        initial_fencing_token: u64,
    ) -> Self {
        Self {
            execution_id: execution_id.into(),
            agent_id,
            tenant_id,
            grant,
            state: AgentExecutionState::Created,
            current_step: 0,
            max_steps,
            fencing_token: initial_fencing_token,
        }
    }

    pub fn grant(&self) -> &DelegationGrant {
        &self.grant
    }

    fn validate_delegation_context(
        &self,
        resolver: &dyn DelegationGrantResolver,
    ) -> Result<(), AgentExecutionError> {
        let now = time::OffsetDateTime::now_utc();
        if self.grant.target_agent != self.agent_id || self.grant.tenant_id != self.tenant_id {
            return Err(AgentExecutionError::DelegationContextMismatch);
        }
        self.grant
            .validate_at(now)
            .map_err(|error| AgentExecutionError::AgentQuarantined(error.to_string()))?;
        let current = resolver
            .resolve_live_grant(self.tenant_id, &self.grant.grant_id)
            .map_err(|error| AgentExecutionError::AgentQuarantined(error.to_string()))?
            .ok_or_else(|| {
                AgentExecutionError::AgentQuarantined(
                    "delegation grant is missing, revoked, expired, or has a revoked ancestor"
                        .into(),
                )
            })?;
        if current != self.grant {
            return Err(AgentExecutionError::DelegationContextMismatch);
        }
        current
            .validate_at(now)
            .map_err(|error| AgentExecutionError::AgentQuarantined(error.to_string()))
    }

    /// Transitions to Authorized only after resolving the durable grant and
    /// validating its complete parent chain.
    pub fn authorize(
        &mut self,
        resolver: &dyn DelegationGrantResolver,
    ) -> Result<(), AgentExecutionError> {
        if self.state != AgentExecutionState::Created
            && self.state != AgentExecutionState::Validating
        {
            return Err(AgentExecutionError::InvalidTransition(
                self.state.clone(),
                AgentExecutionState::Authorized,
            ));
        }
        if let Err(error) = self.validate_delegation_context(resolver) {
            self.state = AgentExecutionState::Quarantined {
                reason: format!("Delegation grant is not valid for this execution: {error}"),
            };
            return Err(error);
        }
        self.state = AgentExecutionState::Authorized;
        Ok(())
    }

    /// Transitions to Running.
    pub fn start(
        &mut self,
        resolver: &dyn DelegationGrantResolver,
    ) -> Result<(), AgentExecutionError> {
        if self.state != AgentExecutionState::Authorized
            && self.state != AgentExecutionState::Scheduled
        {
            return Err(AgentExecutionError::InvalidTransition(
                self.state.clone(),
                AgentExecutionState::Running,
            ));
        }
        if let Err(error) = self.validate_delegation_context(resolver) {
            self.state = AgentExecutionState::Quarantined {
                reason: format!("Delegation grant is not valid at start: {error}"),
            };
            return Err(error);
        }
        self.state = AgentExecutionState::Running;
        Ok(())
    }

    /// Authorizes and accounts for one tool step with default-deny capability checks.
    /// This does not invoke the external tool; the caller must not perform an
    /// effect unless this gate succeeds and the effect adapter applies its own
    /// resource-scoped fence/idempotency contract.
    pub fn execute_tool_step(
        &mut self,
        resolver: &dyn DelegationGrantResolver,
        tool_name: &str,
        required_capability: &str,
    ) -> Result<(), AgentExecutionError> {
        if self.state.is_terminal() {
            return Err(AgentExecutionError::ExecutionTerminated(
                self.execution_id.clone(),
                self.state.clone(),
            ));
        }
        if self.state != AgentExecutionState::Running {
            return Err(AgentExecutionError::InvalidTransition(
                self.state.clone(),
                AgentExecutionState::AwaitingTool {
                    tool_name: tool_name.to_string(),
                },
            ));
        }

        // 1. Resolve authoritative durable state at every side-effect boundary.
        // Storage errors and revoked ancestors quarantine the execution.
        if let Err(error) = self.validate_delegation_context(resolver) {
            self.state = AgentExecutionState::Quarantined {
                reason: format!("Delegation grant no longer valid: {error}"),
            };
            return Err(error);
        }

        // 2. Default-deny tool authorization check
        match self.grant.authorizes_tool(tool_name) {
            Ok(()) => {}
            Err(DelegationError::AuthorityEscalationAttempt { requested, granted }) => {
                self.state = AgentExecutionState::Failed {
                    reason: format!("Unauthorized tool '{requested}' (allowed: {granted:?})"),
                };
                return Err(AgentExecutionError::UnauthorizedTool {
                    tool: tool_name.to_string(),
                    details: format!("Tool not permitted in delegation grant: allowed {granted:?}"),
                });
            }
            Err(error) => {
                self.state = AgentExecutionState::Quarantined {
                    reason: error.to_string(),
                };
                return Err(AgentExecutionError::AgentQuarantined(error.to_string()));
            }
        }

        // 3. Default-deny capability authorization check
        match self.grant.authorizes_capability(required_capability) {
            Ok(()) => {}
            Err(DelegationError::AuthorityEscalationAttempt { requested, granted }) => {
                self.state = AgentExecutionState::Failed {
                    reason: format!("Unauthorized capability '{requested}' (allowed: {granted:?})"),
                };
                return Err(AgentExecutionError::UnauthorizedTool {
                    tool: tool_name.to_string(),
                    details: format!(
                        "Capability not permitted in delegation grant: allowed {granted:?}"
                    ),
                });
            }
            Err(error) => {
                self.state = AgentExecutionState::Quarantined {
                    reason: error.to_string(),
                };
                return Err(AgentExecutionError::AgentQuarantined(error.to_string()));
            }
        }

        // 4. Step budget enforcement
        self.current_step = self.current_step.saturating_add(1);
        if self.current_step > self.max_steps {
            self.state = AgentExecutionState::Failed {
                reason: format!("Exceeded max step budget of {}", self.max_steps),
            };
            return Err(AgentExecutionError::MaxStepsExceeded {
                limit: self.max_steps,
                current: self.current_step,
            });
        }

        // 5. Successful tool step transition
        self.state = AgentExecutionState::Running;
        Ok(())
    }

    /// Completes the execution successfully.
    pub fn complete(&mut self, summary: impl Into<String>) -> Result<(), AgentExecutionError> {
        if self.state.is_terminal() {
            return Err(AgentExecutionError::ExecutionTerminated(
                self.execution_id.clone(),
                self.state.clone(),
            ));
        }
        if self.state != AgentExecutionState::Running {
            return Err(AgentExecutionError::InvalidTransition(
                self.state.clone(),
                AgentExecutionState::Completed {
                    summary: "<redacted>".into(),
                },
            ));
        }
        let summary = summary.into();
        if summary.len() > 4_096 || summary.chars().any(char::is_control) {
            return Err(AgentExecutionError::InvalidSummary);
        }
        self.state = AgentExecutionState::Completed { summary };
        Ok(())
    }
}
