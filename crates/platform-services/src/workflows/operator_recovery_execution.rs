//! Fenced execution-claim lifecycle for governed operator recovery (KF06 CONT-05-04-02-01).
//!
//! This module establishes durable ownership and outcome certainty. It does not run recovery
//! handlers or mutate business resources; those operations belong to CONT-05-04-02-02 and must
//! use a resource-specific KF05 fence in the same transaction as each protected mutation.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use super::approval_ops::AuthenticatedWorkflowActor;
use super::contracts::{
    validate_lease_ttl, validate_page_size, PolicyVersion, PrincipalId, WorkerId,
    WorkflowInstanceId, WorkflowPortError, WorkflowPortFuture, WorkflowScope,
};
use super::operator_recovery_ops::{
    RecoveryEvidenceReference, WorkflowOperatorRecoveryStore, WorkflowRecoveryActionId,
    WorkflowRecoveryActionRecord, WorkflowRecoveryActionStatus, WorkflowRecoveryOperation,
};

pub const MAX_RECOVERY_EXECUTION_ATTEMPTS: u8 = 5;
pub const MAX_RECOVERY_EXECUTION_SWEEP_BATCH: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRecoveryExecutionStatus {
    Claimed,
    Retryable,
    Completed,
    Indeterminate,
    Failed,
}

impl WorkflowRecoveryExecutionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claimed => "claimed",
            Self::Retryable => "retryable",
            Self::Completed => "completed",
            Self::Indeterminate => "indeterminate",
            Self::Failed => "failed",
        }
    }
}

/// An outcome is deliberately certainty-oriented. Only `RetryableNotAccepted` can create
/// another automatic claim. A timeout, panic, cancellation or lost acknowledgement is
/// `Indeterminate` and must be reconciled by an operation-specific handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRecoveryExecutionOutcome {
    Succeeded,
    RetryableNotAccepted,
    Indeterminate,
    PermanentFailure,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRecoveryExecutionRecord {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub action_id: WorkflowRecoveryActionId,
    /// New UUID for each proven-not-accepted retry attempt.
    pub execution_id: Uuid,
    /// Host-authenticated worker principal, not a caller-supplied display identity.
    pub worker_principal: PrincipalId,
    pub worker_id: WorkerId,
    pub policy_version: PolicyVersion,
    pub attempt_number: u8,
    pub claim_token: Uuid,
    /// KF05 durable fencing epoch for `operator-recovery-execution:{instance_id}:{action_id}`.
    /// It fences this execution projection only, not arbitrary business resources.
    pub fence_epoch: u64,
    pub status: WorkflowRecoveryExecutionStatus,
    pub lease_expires_at_epoch_ms: u64,
    pub created_at_epoch_ms: u64,
    pub claimed_at_epoch_ms: u64,
    pub updated_at_epoch_ms: u64,
    pub finished_at_epoch_ms: Option<u64>,
    pub last_outcome: Option<WorkflowRecoveryExecutionOutcome>,
    pub outcome_evidence: Option<RecoveryEvidenceReference>,
}

impl WorkflowRecoveryExecutionRecord {
    pub fn validate(&self) -> Result<(), WorkflowPortError> {
        self.scope
            .validate()
            .map_err(|_| WorkflowPortError::ScopeMismatch)?;
        if self.instance_id.0.is_nil()
            || self.action_id.0.is_nil()
            || self.execution_id.is_nil()
            || self.worker_principal.0.is_nil()
            || self.worker_id.as_str().is_empty()
            || self.claim_token.is_nil()
            || self.fence_epoch == 0
            || self.attempt_number == 0
            || self.attempt_number > MAX_RECOVERY_EXECUTION_ATTEMPTS
            || self.created_at_epoch_ms == 0
            || self.claimed_at_epoch_ms == 0
            || self.created_at_epoch_ms > self.claimed_at_epoch_ms
            || self.updated_at_epoch_ms < self.claimed_at_epoch_ms
            || self.lease_expires_at_epoch_ms < self.claimed_at_epoch_ms
        {
            return Err(WorkflowPortError::IllegalTransition);
        }
        if self.status == WorkflowRecoveryExecutionStatus::Claimed {
            if self.finished_at_epoch_ms.is_some()
                || self.last_outcome.is_some()
                || self.outcome_evidence.is_some()
                || self.lease_expires_at_epoch_ms <= self.updated_at_epoch_ms
            {
                return Err(WorkflowPortError::IllegalTransition);
            }
        } else {
            if self.finished_at_epoch_ms.is_none()
                || self.last_outcome.is_none()
                || self.outcome_evidence.is_none()
            {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let compatible = matches!(
                (self.status, self.last_outcome),
                (
                    WorkflowRecoveryExecutionStatus::Completed,
                    Some(WorkflowRecoveryExecutionOutcome::Succeeded)
                ) | (
                    WorkflowRecoveryExecutionStatus::Retryable,
                    Some(WorkflowRecoveryExecutionOutcome::RetryableNotAccepted)
                ) | (
                    WorkflowRecoveryExecutionStatus::Indeterminate,
                    Some(WorkflowRecoveryExecutionOutcome::Indeterminate)
                ) | (
                    WorkflowRecoveryExecutionStatus::Failed,
                    Some(WorkflowRecoveryExecutionOutcome::PermanentFailure)
                ) | (
                    WorkflowRecoveryExecutionStatus::Failed,
                    Some(WorkflowRecoveryExecutionOutcome::RetryableNotAccepted)
                ) | (
                    WorkflowRecoveryExecutionStatus::Indeterminate,
                    Some(WorkflowRecoveryExecutionOutcome::RetryableNotAccepted)
                )
            );
            if !compatible
                || self.finished_at_epoch_ms != Some(self.updated_at_epoch_ms)
                || self.lease_expires_at_epoch_ms != self.updated_at_epoch_ms
            {
                return Err(WorkflowPortError::IllegalTransition);
            }
        }
        Ok(())
    }
}

/// Only host-authenticated worker contexts should implement this capability.
/// Do not derive it from queue payloads or HTTP request fields.
pub trait AuthenticatedWorkflowRecoveryWorker: AuthenticatedWorkflowActor {
    fn worker_id(&self) -> &WorkerId;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryExecutionAuthorizationRequest {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub action_id: WorkflowRecoveryActionId,
    pub principal: PrincipalId,
    pub worker_id: WorkerId,
    pub requested_by: PrincipalId,
    pub policy_version: PolicyVersion,
    pub operation: WorkflowRecoveryOperation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryExecutionAuthorizationGrant {
    pub allowed: bool,
    pub policy_version: PolicyVersion,
}

pub trait WorkflowRecoveryExecutionAuthorizer: Send + Sync {
    /// Resolve host identity and current entitlement against the action's exact pinned policy
    /// version on every claim, heartbeat and outcome report.
    fn authorize<'a>(
        &'a self,
        request: WorkflowRecoveryExecutionAuthorizationRequest,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionAuthorizationGrant>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryExecutionClaimCommand {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub action_id: WorkflowRecoveryActionId,
    pub principal: PrincipalId,
    pub worker_id: WorkerId,
    pub execution_id: Uuid,
    pub claim_token: Uuid,
    pub policy_version: PolicyVersion,
    pub ttl_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryExecutionRenewCommand {
    pub execution: WorkflowRecoveryExecutionRecord,
    pub principal: PrincipalId,
    pub ttl_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryExecutionFinishCommand {
    pub execution: WorkflowRecoveryExecutionRecord,
    pub principal: PrincipalId,
    pub outcome: WorkflowRecoveryExecutionOutcome,
    pub evidence: Option<RecoveryEvidenceReference>,
}

pub trait WorkflowOperatorRecoveryExecutionStore: Send + Sync {
    fn claim<'a>(
        &'a self,
        command: WorkflowRecoveryExecutionClaimCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionRecord>;

    fn renew<'a>(
        &'a self,
        command: WorkflowRecoveryExecutionRenewCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionRecord>;

    fn finish<'a>(
        &'a self,
        command: WorkflowRecoveryExecutionFinishCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionRecord>;

    /// Expired claims become Indeterminate. The store MUST NOT make them claimable again.
    fn expire_claims<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowRecoveryExecutionRecord>>;
}

#[derive(Debug, Error)]
pub enum WorkflowRecoveryExecutionError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("authenticated worker context does not match execution scope or lease owner")]
    WorkerContextMismatch,
    #[error("recovery action is not approved, has expired, or no longer matches its workflow")]
    ActionNotExecutable,
    #[error("worker is not authorized under the action's pinned recovery policy")]
    Unauthorized,
    #[error("authoritative policy version differs from the version pinned to the action")]
    PolicyVersionMismatch,
}

pub struct WorkflowRecoveryExecutionService {
    governance: Arc<dyn WorkflowOperatorRecoveryStore>,
    store: Arc<dyn WorkflowOperatorRecoveryExecutionStore>,
    authorizer: Arc<dyn WorkflowRecoveryExecutionAuthorizer>,
    max_sweep_batch: usize,
}

impl WorkflowRecoveryExecutionService {
    pub fn new(
        governance: Arc<dyn WorkflowOperatorRecoveryStore>,
        store: Arc<dyn WorkflowOperatorRecoveryExecutionStore>,
        authorizer: Arc<dyn WorkflowRecoveryExecutionAuthorizer>,
    ) -> Self {
        Self {
            governance,
            store,
            authorizer,
            max_sweep_batch: MAX_RECOVERY_EXECUTION_SWEEP_BATCH,
        }
    }

    async fn authorize(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        action: &WorkflowRecoveryActionRecord,
    ) -> Result<(), WorkflowRecoveryExecutionError> {
        if actor.workflow_scope() != &action.scope
            || actor.principal_id().0.is_nil()
            || actor.worker_id().as_str().is_empty()
        {
            return Err(WorkflowRecoveryExecutionError::WorkerContextMismatch);
        }
        let grant = self
            .authorizer
            .authorize(WorkflowRecoveryExecutionAuthorizationRequest {
                scope: action.scope.clone(),
                instance_id: action.instance_id,
                action_id: action.action_id,
                principal: actor.principal_id(),
                worker_id: actor.worker_id().clone(),
                requested_by: action.requested_by,
                policy_version: action.policy_version.clone(),
                operation: action.operation.clone(),
            })
            .await?;
        if !grant.allowed {
            return Err(WorkflowRecoveryExecutionError::Unauthorized);
        }
        if grant.policy_version != action.policy_version {
            return Err(WorkflowRecoveryExecutionError::PolicyVersionMismatch);
        }
        // Eligibility is checked by the durable store under the instance/action row locks.
        // This policy check also permits a read-only idempotent claim retry after the action
        // expires or advances state, without granting new execution authority.
        Ok(())
    }

    pub async fn claim(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        instance_id: WorkflowInstanceId,
        action_id: WorkflowRecoveryActionId,
        execution_id: Uuid,
        ttl_ms: u64,
    ) -> Result<WorkflowRecoveryExecutionRecord, WorkflowRecoveryExecutionError> {
        validate_lease_ttl(ttl_ms)?;
        if execution_id.is_nil() {
            return Err(WorkflowPortError::IllegalTransition.into());
        }
        let scope = actor.workflow_scope().clone();
        scope
            .validate()
            .map_err(|_| WorkflowRecoveryExecutionError::WorkerContextMismatch)?;
        let action = self
            .governance
            .get_action(&scope, instance_id, action_id)
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
        action.validate()?;
        self.authorize(actor, &action).await?;
        let record = self
            .store
            .claim(WorkflowRecoveryExecutionClaimCommand {
                scope,
                instance_id,
                action_id,
                principal: actor.principal_id(),
                worker_id: actor.worker_id().clone(),
                // Stable host-generated request identity makes a lost claim response retryable.
                // The claim token is generated here and is never caller-selectable.
                execution_id,
                claim_token: Uuid::now_v7(),
                policy_version: action.policy_version,
                ttl_ms,
            })
            .await?;
        record.validate()?;
        if record.scope != *actor.workflow_scope()
            || record.instance_id != instance_id
            || record.action_id != action_id
            || record.worker_principal != actor.principal_id()
            || record.worker_id != *actor.worker_id()
        {
            return Err(WorkflowRecoveryExecutionError::WorkerContextMismatch);
        }
        Ok(record)
    }

    async fn load_and_authorize(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        execution: &WorkflowRecoveryExecutionRecord,
    ) -> Result<WorkflowRecoveryActionRecord, WorkflowRecoveryExecutionError> {
        execution.validate()?;
        if execution.scope != *actor.workflow_scope()
            || execution.worker_principal != actor.principal_id()
            || execution.worker_id != *actor.worker_id()
        {
            return Err(WorkflowRecoveryExecutionError::WorkerContextMismatch);
        }
        let action = self
            .governance
            .get_action(&execution.scope, execution.instance_id, execution.action_id)
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
        action.validate()?;
        if action.policy_version != execution.policy_version {
            return Err(WorkflowRecoveryExecutionError::PolicyVersionMismatch);
        }
        self.authorize(actor, &action).await?;
        Ok(action)
    }

    /// Re-authorize an already-claimed execution before dispatching an operation-specific
    /// handler. The durable commit store must still recheck approval, expiry, lease and fences
    /// in its own transaction; this method is a preflight, never the final write authority.
    pub async fn authorize_existing(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        execution: &WorkflowRecoveryExecutionRecord,
    ) -> Result<WorkflowRecoveryActionRecord, WorkflowRecoveryExecutionError> {
        self.load_and_authorize(actor, execution).await
    }

    pub async fn heartbeat(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        execution: WorkflowRecoveryExecutionRecord,
        ttl_ms: u64,
    ) -> Result<WorkflowRecoveryExecutionRecord, WorkflowRecoveryExecutionError> {
        validate_lease_ttl(ttl_ms)?;
        self.load_and_authorize(actor, &execution).await?;
        if execution.status != WorkflowRecoveryExecutionStatus::Claimed {
            return Err(WorkflowPortError::LeaseLost.into());
        }
        let renewed = self
            .store
            .renew(WorkflowRecoveryExecutionRenewCommand {
                execution,
                principal: actor.principal_id(),
                ttl_ms,
            })
            .await?;
        renewed.validate()?;
        Ok(renewed)
    }

    pub async fn finish(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        execution: WorkflowRecoveryExecutionRecord,
        outcome: WorkflowRecoveryExecutionOutcome,
        evidence: Option<RecoveryEvidenceReference>,
    ) -> Result<WorkflowRecoveryExecutionRecord, WorkflowRecoveryExecutionError> {
        self.load_and_authorize(actor, &execution).await?;
        if execution.status != WorkflowRecoveryExecutionStatus::Claimed {
            return Err(WorkflowPortError::LeaseLost.into());
        }
        if evidence.is_none() {
            return Err(WorkflowPortError::IllegalTransition.into());
        }
        let finished = self
            .store
            .finish(WorkflowRecoveryExecutionFinishCommand {
                execution,
                principal: actor.principal_id(),
                outcome,
                evidence,
            })
            .await?;
        finished.validate()?;
        Ok(finished)
    }

    pub async fn expire_claims(
        &self,
        scope: &WorkflowScope,
        requested_limit: usize,
    ) -> Result<Vec<WorkflowRecoveryExecutionRecord>, WorkflowPortError> {
        validate_page_size(requested_limit)?;
        let limit = requested_limit.min(self.max_sweep_batch);
        self.store.expire_claims(scope, limit).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn execution(
        status: WorkflowRecoveryExecutionStatus,
        outcome: Option<WorkflowRecoveryExecutionOutcome>,
    ) -> WorkflowRecoveryExecutionRecord {
        WorkflowRecoveryExecutionRecord {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId(Uuid::from_u128(1)),
            action_id: WorkflowRecoveryActionId(Uuid::from_u128(2)),
            execution_id: Uuid::from_u128(3),
            worker_principal: PrincipalId(Uuid::from_u128(4)),
            worker_id: WorkerId::parse("worker-a").unwrap(),
            policy_version: PolicyVersion::parse("policy.v1").unwrap(),
            attempt_number: 1,
            claim_token: Uuid::from_u128(5),
            fence_epoch: 1,
            status,
            lease_expires_at_epoch_ms: 2_000,
            created_at_epoch_ms: 1_000,
            claimed_at_epoch_ms: 1_000,
            updated_at_epoch_ms: if status == WorkflowRecoveryExecutionStatus::Claimed {
                1_000
            } else {
                2_000
            },
            finished_at_epoch_ms: outcome.map(|_| 2_000),
            last_outcome: outcome,
            outcome_evidence: outcome.map(|_| {
                RecoveryEvidenceReference::parse("evidence://tests/recovery-outcome").unwrap()
            }),
        }
    }

    #[test]
    fn only_proven_not_accepted_outcome_is_retryable() {
        assert!(execution(
            WorkflowRecoveryExecutionStatus::Retryable,
            Some(WorkflowRecoveryExecutionOutcome::RetryableNotAccepted)
        )
        .validate()
        .is_ok());
        assert!(execution(
            WorkflowRecoveryExecutionStatus::Indeterminate,
            Some(WorkflowRecoveryExecutionOutcome::Indeterminate)
        )
        .validate()
        .is_ok());
        assert!(execution(
            WorkflowRecoveryExecutionStatus::Retryable,
            Some(WorkflowRecoveryExecutionOutcome::Indeterminate)
        )
        .validate()
        .is_err());
    }

    #[test]
    fn claimed_execution_requires_live_lease_and_no_terminal_metadata() {
        assert!(execution(WorkflowRecoveryExecutionStatus::Claimed, None)
            .validate()
            .is_ok());
        let mut expired = execution(WorkflowRecoveryExecutionStatus::Claimed, None);
        expired.lease_expires_at_epoch_ms = expired.updated_at_epoch_ms;
        assert!(expired.validate().is_err());
        let mut forged_evidence = execution(WorkflowRecoveryExecutionStatus::Claimed, None);
        forged_evidence.outcome_evidence =
            Some(RecoveryEvidenceReference::parse("evidence://tests/forged").unwrap());
        assert!(forged_evidence.validate().is_err());
    }

    #[test]
    fn terminal_record_timestamps_must_be_atomic() {
        let mut completed = execution(
            WorkflowRecoveryExecutionStatus::Completed,
            Some(WorkflowRecoveryExecutionOutcome::Succeeded),
        );
        assert!(completed.validate().is_ok());
        completed.finished_at_epoch_ms = Some(completed.updated_at_epoch_ms + 1);
        assert!(completed.validate().is_err());
    }
}
