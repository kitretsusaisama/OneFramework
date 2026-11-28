//! Authenticated approval decisions and database-clock approval expiry operations (KF06 CONT-05-03-01).
//!
//! Authentication is deliberately an injected host capability: HTTP/body fields must never be
//! used to construct the actor. The storage adapter remains the final authority for gate expiry,
//! policy-version pinning, quorum, distinct principals, idempotency and atomic state/event writes.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use super::contracts::{
    ApprovalDecision, ApprovalDecisionCommit, ApprovalDecisionCommitResult, ApprovalDecisionRecord,
    ApprovalGateExpiryRecord, ApprovalGateSnapshot, ApprovalOperationsStore, PolicyVersion,
    PrincipalId, WakeupReason, WorkflowEventType, WorkflowInstanceId, WorkflowPortError,
    WorkflowPortFuture, WorkflowRepository, WorkflowScope, WorkflowState, WorkflowWakeup,
};

/// Implement this only for an identity produced by the host's verified authentication layer.
/// The workflow scope and principal are not accepted from request JSON or arbitrary headers.
pub trait AuthenticatedWorkflowActor: Send + Sync {
    fn workflow_scope(&self) -> &WorkflowScope;
    fn principal_id(&self) -> PrincipalId;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalAuthorizationRequest {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub gate_id: super::contracts::StepId,
    pub principal_id: PrincipalId,
    pub persisted_policy_version: PolicyVersion,
    pub approved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalAuthorizationGrant {
    /// Must equal the policy version pinned when the durable gate was created.
    pub policy_version: PolicyVersion,
    pub allowed: bool,
}

/// The implementation must consult the authoritative authorization/policy system. A policy
/// rollout does not silently rewrite an in-flight gate: the returned version must still match
/// the version pinned in the durable gate snapshot.
pub trait WorkflowApprovalAuthorizer: Send + Sync {
    fn authorize<'a>(
        &'a self,
        request: ApprovalAuthorizationRequest,
    ) -> WorkflowPortFuture<'a, ApprovalAuthorizationGrant>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalDecisionRequest {
    pub gate_id: super::contracts::StepId,
    pub idempotency_id: Uuid,
    pub approved: bool,
    pub evidence_reference: Option<String>,
}

#[derive(Debug, Error)]
pub enum WorkflowApprovalError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("authenticated actor scope does not match requested workflow scope")]
    ScopeMismatch,
    #[error("the authenticated principal is not authorized to decide this gate")]
    Unauthorized,
    #[error("live authorization policy version differs from the immutable gate policy version")]
    PolicyVersionMismatch,
    #[error("approval gate has expired according to the database clock")]
    GateExpired,
    #[error("approval gate is already resolved")]
    GateResolved,
    #[error("workflow is not waiting for this approval gate")]
    WorkflowNotWaiting,
    #[error("approval decision could not commit after bounded optimistic retries")]
    ConcurrentUpdate,
}

/// Bounded application service over the durable approval ledger. Each decision is audited as a
/// workflow event and the final quorum decision emits one KF04 outbox wake-up in the same commit.
pub struct WorkflowApprovalService {
    repository: Arc<dyn WorkflowRepository>,
    approvals: Arc<dyn ApprovalOperationsStore>,
    authorizer: Arc<dyn WorkflowApprovalAuthorizer>,
    max_optimistic_retries: usize,
}

impl WorkflowApprovalService {
    pub fn new(
        repository: Arc<dyn WorkflowRepository>,
        approvals: Arc<dyn ApprovalOperationsStore>,
        authorizer: Arc<dyn WorkflowApprovalAuthorizer>,
    ) -> Self {
        Self {
            repository,
            approvals,
            authorizer,
            max_optimistic_retries: 4,
        }
    }

    pub async fn decide(
        &self,
        actor: &dyn AuthenticatedWorkflowActor,
        instance_id: WorkflowInstanceId,
        request: ApprovalDecisionRequest,
    ) -> Result<ApprovalDecisionCommitResult, WorkflowApprovalError> {
        let scope = actor.workflow_scope().clone();
        let principal_id = actor.principal_id();
        scope
            .validate()
            .map_err(|_| WorkflowApprovalError::ScopeMismatch)?;
        if principal_id.0.is_nil() {
            return Err(WorkflowApprovalError::Unauthorized);
        }
        if instance_id.0.is_nil() || request.idempotency_id.is_nil() {
            return Err(WorkflowApprovalError::Port(
                WorkflowPortError::IllegalTransition,
            ));
        }

        // Resolve idempotent retries before checking whether the gate remains open. A retry of
        // an already committed vote must return that durable decision, not create a new vote.
        if let Some(prior) = self
            .approvals
            .get_decision(
                &scope,
                instance_id,
                &request.gate_id,
                request.idempotency_id,
            )
            .await?
        {
            return self
                .return_prior(prior, &scope, instance_id, &request, &principal_id)
                .await;
        }

        for _attempt in 0..self.max_optimistic_retries {
            let gate = self
                .approvals
                .get_gate(&scope, instance_id, &request.gate_id)
                .await?;
            gate.validate().map_err(|error| {
                WorkflowApprovalError::Port(WorkflowPortError::Adapter(error.to_string()))
            })?;
            if gate.scope != scope
                || gate.instance_id != instance_id
                || gate.gate_id != request.gate_id
            {
                return Err(WorkflowApprovalError::ScopeMismatch);
            }
            if gate.resolved {
                return Err(WorkflowApprovalError::GateResolved);
            }
            if gate.expires_at_epoch_ms <= gate.observed_at_epoch_ms {
                return Err(WorkflowApprovalError::GateExpired);
            }

            let grant = self
                .authorizer
                .authorize(ApprovalAuthorizationRequest {
                    scope: scope.clone(),
                    instance_id,
                    gate_id: request.gate_id.clone(),
                    principal_id: principal_id.clone(),
                    persisted_policy_version: gate.policy_version.clone(),
                    approved: request.approved,
                })
                .await?;
            if !grant.allowed {
                return Err(WorkflowApprovalError::Unauthorized);
            }
            if grant.policy_version != gate.policy_version {
                return Err(WorkflowApprovalError::PolicyVersionMismatch);
            }

            let instance = self
                .repository
                .get(&scope, instance_id)
                .await?
                .ok_or(WorkflowApprovalError::Port(WorkflowPortError::NotFound))?;
            if instance.scope != scope {
                return Err(WorkflowApprovalError::ScopeMismatch);
            }
            if instance.state != WorkflowState::WaitingForApproval {
                return Err(WorkflowApprovalError::WorkflowNotWaiting);
            }

            let next_state = approval_target_state(&gate, request.approved);
            let event_id = Uuid::now_v7();
            let wakeup = if next_state != WorkflowState::WaitingForApproval {
                Some(WorkflowWakeup {
                    event_id,
                    scope: scope.clone(),
                    instance_id,
                    reason: WakeupReason::parse("approval-resolved").map_err(|error| {
                        WorkflowApprovalError::Port(WorkflowPortError::Adapter(error.to_string()))
                    })?,
                    not_before_delay_ms: 0,
                })
            } else {
                None
            };
            let decision = ApprovalDecision {
                scope: scope.clone(),
                instance_id,
                gate_id: request.gate_id.clone(),
                idempotency_id: request.idempotency_id,
                principal: principal_id.clone(),
                policy_version: grant.policy_version.clone(),
                approved: request.approved,
                evidence_reference: request.evidence_reference.clone(),
            };
            let command = ApprovalDecisionCommit {
                decision,
                expected_instance_version: instance.version,
                next_state,
                next_step: if next_state == WorkflowState::Resuming {
                    instance.current_step.clone()
                } else {
                    None
                },
                event_id,
                event_type: WorkflowEventType::parse("workflow.approval.decided").map_err(
                    |error| {
                        WorkflowApprovalError::Port(WorkflowPortError::Adapter(error.to_string()))
                    },
                )?,
                event_payload: serde_json::json!({
                    "schema": "kelson.workflow.approval-decision.v1",
                    "gate_id": request.gate_id.as_str(),
                    "idempotency_id": request.idempotency_id,
                    "policy_version": gate.policy_version.as_str(),
                    "principal_id": principal_id.0,
                    "approved": request.approved,
                }),
                wakeup,
            };
            command.validate().map_err(|error| {
                WorkflowApprovalError::Port(WorkflowPortError::Adapter(error.to_string()))
            })?;

            match self.approvals.decide(command).await {
                Ok(result) => return Ok(result),
                Err(WorkflowPortError::VersionConflict) => {
                    if let Some(prior) = self
                        .approvals
                        .get_decision(
                            &scope,
                            instance_id,
                            &request.gate_id,
                            request.idempotency_id,
                        )
                        .await?
                    {
                        return self
                            .return_prior(prior, &scope, instance_id, &request, &principal_id)
                            .await;
                    }
                    // The approval count or instance version changed between the snapshot and
                    // commit. Re-read both; the SQL adapter remains the serialization authority.
                }
                Err(WorkflowPortError::IllegalTransition) => {
                    // A gate can expire or be resolved after the optimistic snapshot but before
                    // the adapter obtains its instance/gate locks. Translate that race into a
                    // stable domain error; preserve unrelated illegal-transition failures.
                    let latest = self
                        .approvals
                        .get_gate(&scope, instance_id, &request.gate_id)
                        .await?;
                    latest.validate().map_err(|error| {
                        WorkflowApprovalError::Port(WorkflowPortError::Adapter(error.to_string()))
                    })?;
                    if latest.resolved {
                        return Err(WorkflowApprovalError::GateResolved);
                    }
                    if latest.expires_at_epoch_ms <= latest.observed_at_epoch_ms {
                        return Err(WorkflowApprovalError::GateExpired);
                    }
                    if grant.policy_version != latest.policy_version {
                        return Err(WorkflowApprovalError::PolicyVersionMismatch);
                    }
                    return Err(WorkflowApprovalError::Port(
                        WorkflowPortError::IllegalTransition,
                    ));
                }
                Err(error) => return Err(WorkflowApprovalError::Port(error)),
            }
        }
        Err(WorkflowApprovalError::ConcurrentUpdate)
    }

    async fn return_prior(
        &self,
        prior: ApprovalDecisionRecord,
        scope: &WorkflowScope,
        instance_id: WorkflowInstanceId,
        request: &ApprovalDecisionRequest,
        principal_id: &PrincipalId,
    ) -> Result<ApprovalDecisionCommitResult, WorkflowApprovalError> {
        let decision = &prior.decision;
        if decision.scope != *scope
            || decision.instance_id != instance_id
            || decision.gate_id != request.gate_id
            || decision.idempotency_id != request.idempotency_id
            || decision.principal != *principal_id
            || decision.approved != request.approved
            || decision.evidence_reference != request.evidence_reference
        {
            return Err(WorkflowApprovalError::Port(
                WorkflowPortError::IdempotencyConflict,
            ));
        }

        // An idempotent retry is still an authenticated read. Do not return the prior approval
        // record or workflow input/output to a principal whose access has since been revoked.
        // The gate policy is immutable, so re-authorize against that exact pinned version even
        // when the gate is already resolved or expired.
        let gate = self
            .approvals
            .get_gate(scope, instance_id, &request.gate_id)
            .await?;
        gate.validate().map_err(|error| {
            WorkflowApprovalError::Port(WorkflowPortError::Adapter(error.to_string()))
        })?;
        if gate.scope != *scope
            || gate.instance_id != instance_id
            || gate.gate_id != request.gate_id
        {
            return Err(WorkflowApprovalError::ScopeMismatch);
        }
        if decision.policy_version != gate.policy_version {
            return Err(WorkflowApprovalError::PolicyVersionMismatch);
        }
        if prior.expires_at_epoch_ms != Some(gate.expires_at_epoch_ms) {
            return Err(WorkflowApprovalError::Port(WorkflowPortError::Adapter(
                "persisted approval decision expiry does not match its immutable gate".into(),
            )));
        }
        let grant = self
            .authorizer
            .authorize(ApprovalAuthorizationRequest {
                scope: scope.clone(),
                instance_id,
                gate_id: request.gate_id.clone(),
                principal_id: principal_id.clone(),
                persisted_policy_version: gate.policy_version.clone(),
                approved: request.approved,
            })
            .await?;
        if !grant.allowed {
            return Err(WorkflowApprovalError::Unauthorized);
        }
        if grant.policy_version != gate.policy_version {
            return Err(WorkflowApprovalError::PolicyVersionMismatch);
        }

        let instance = self
            .repository
            .get(scope, instance_id)
            .await?
            .ok_or(WorkflowApprovalError::Port(WorkflowPortError::NotFound))?;
        if instance.scope != *scope {
            return Err(WorkflowApprovalError::ScopeMismatch);
        }
        Ok(ApprovalDecisionCommitResult {
            decision: prior,
            instance,
        })
    }
}

fn approval_target_state(gate: &ApprovalGateSnapshot, approved: bool) -> WorkflowState {
    if !approved {
        WorkflowState::Failed
    } else if u16::from(gate.approved_count) + 1 >= u16::from(gate.required_approvals) {
        WorkflowState::Resuming
    } else {
        WorkflowState::WaitingForApproval
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalExpirySweepReport {
    pub examined_and_expired: Vec<ApprovalGateExpiryRecord>,
}

/// Runs one bounded, tenant/platform-scoped database-clock approval expiry sweep.
pub struct WorkflowApprovalExpirySweeper {
    approvals: Arc<dyn ApprovalOperationsStore>,
    max_batch_size: usize,
}

impl WorkflowApprovalExpirySweeper {
    pub fn new(
        approvals: Arc<dyn ApprovalOperationsStore>,
        max_batch_size: usize,
    ) -> Result<Self, WorkflowPortError> {
        super::contracts::validate_page_size(max_batch_size)?;
        Ok(Self {
            approvals,
            max_batch_size,
        })
    }

    pub async fn sweep(
        &self,
        scope: &WorkflowScope,
        requested_limit: usize,
    ) -> Result<ApprovalExpirySweepReport, WorkflowPortError> {
        super::contracts::validate_page_size(requested_limit)?;
        let limit = requested_limit.min(self.max_batch_size);
        let expired = self.approvals.expire_due(scope, limit).await?;
        Ok(ApprovalExpirySweepReport {
            examined_and_expired: expired,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate(
        approved_count: u8,
        required_approvals: u8,
        dual_control: bool,
    ) -> ApprovalGateSnapshot {
        ApprovalGateSnapshot {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId(Uuid::from_u128(7)),
            gate_id: super::super::contracts::StepId::parse("approval.gate").unwrap(),
            policy_version: PolicyVersion::parse("policy.v1").unwrap(),
            required_approvals,
            approved_count,
            require_distinct_approvers: dual_control,
            dual_control,
            expires_at_epoch_ms: 2_000,
            resolved: false,
            observed_at_epoch_ms: 1_000,
        }
    }

    #[test]
    fn approval_quorum_resumes_only_after_required_votes() {
        assert_eq!(
            approval_target_state(&gate(0, 2, true), true),
            WorkflowState::WaitingForApproval
        );
        assert_eq!(
            approval_target_state(&gate(1, 2, true), true),
            WorkflowState::Resuming
        );
        assert_eq!(
            approval_target_state(&gate(0, 2, true), false),
            WorkflowState::Failed
        );
    }

    #[test]
    fn dual_control_gate_requires_multiple_distinct_approvers() {
        assert!(gate(0, 2, true).validate().is_ok());
        let invalid = gate(0, 1, true);
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn approval_snapshot_rejects_votes_above_the_persisted_quorum() {
        let invalid = gate(3, 2, false);
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn expired_gate_is_detected_from_database_snapshot_not_local_clock() {
        let mut snapshot = gate(0, 1, false);
        snapshot.expires_at_epoch_ms = 999;
        assert!(snapshot.validate().is_ok());
        assert!(snapshot.expires_at_epoch_ms <= snapshot.observed_at_epoch_ms);
    }
}
