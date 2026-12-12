//! Governed operator recovery request and dual-control ledger (KF06 CONT-05-04-01).
//!
//! This module intentionally records and authorizes recovery intents; it does not execute them.
//! Execution belongs to a later fenced executor that must re-check the current workflow state,
//! run generation, KF05 resource fence and immutable effect identity immediately before mutation.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

use super::approval_ops::AuthenticatedWorkflowActor;
use super::contracts::{
    AttemptId, DefinitionReference, EffectId, EffectRequestDigest, HandlerKey, InstanceVersion,
    PolicyVersion, PrincipalId, RunGeneration, StepId, WorkflowInstanceId, WorkflowPortError,
    WorkflowPortFuture, WorkflowRepository, WorkflowScope,
};
use super::state_machine::WorkflowState;

pub const MIN_OPERATOR_RECOVERY_APPROVALS: u8 = 2;
pub const MAX_OPERATOR_RECOVERY_APPROVALS: u8 = 8;
pub const MIN_OPERATOR_RECOVERY_TTL_MS: u64 = 60_000;
pub const MAX_OPERATOR_RECOVERY_TTL_MS: u64 = 24 * 60 * 60 * 1_000;
/// Emergency security-incident containment is a break-glass path with a five-minute approval window.
pub const MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS: u64 = 5 * 60 * 1_000;
pub const MAX_OPERATOR_RECOVERY_EVIDENCE_BYTES: usize = 512;
pub const MAX_PROVIDER_IDEMPOTENCY_KEY_BYTES: usize = 256;
pub const OPERATOR_RECOVERY_ZERO_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkflowRecoveryActionId(pub Uuid);

impl Default for WorkflowRecoveryActionId {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkflowRecoveryActionId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkflowRecoveryApprovalId(pub Uuid);

impl Default for WorkflowRecoveryApprovalId {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkflowRecoveryApprovalId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRecoveryReasonCode {
    ExternalOutcomeReconciled,
    DataIntegrityRepair,
    OperatorErrorCorrection,
    DefinitionCompatibilityMigration,
    DuplicateEffectReconciliation,
    SecurityIncidentContainment,
}

impl WorkflowRecoveryReasonCode {
    /// Security incident containment is the sole break-glass reason. It does not bypass
    /// authorization, evidence, requester/approver separation, quorum or execution fencing.
    pub fn is_break_glass(&self) -> bool {
        matches!(self, Self::SecurityIncidentContainment)
    }

    pub fn validate_ttl(&self, ttl_ms: u64) -> Result<(), WorkflowPortError> {
        if !(MIN_OPERATOR_RECOVERY_TTL_MS..=MAX_OPERATOR_RECOVERY_TTL_MS).contains(&ttl_ms)
            || (self.is_break_glass() && ttl_ms > MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS)
        {
            return Err(WorkflowPortError::IllegalTransition);
        }
        Ok(())
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ExternalOutcomeReconciled => "external_outcome_reconciled",
            Self::DataIntegrityRepair => "data_integrity_repair",
            Self::OperatorErrorCorrection => "operator_error_correction",
            Self::DefinitionCompatibilityMigration => "definition_compatibility_migration",
            Self::DuplicateEffectReconciliation => "duplicate_effect_reconciliation",
            Self::SecurityIncidentContainment => "security_incident_containment",
        }
    }
}

/// Opaque reference into the governed evidence store. Free-form URLs and filesystem paths are
/// deliberately rejected; evidence bytes are fetched through a separate authorized evidence API.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RecoveryEvidenceReference(String);

impl RecoveryEvidenceReference {
    pub fn parse(value: impl Into<String>) -> Result<Self, WorkflowPortError> {
        let value = value.into();
        let valid = value.len() <= MAX_OPERATOR_RECOVERY_EVIDENCE_BYTES
            && value.starts_with("evidence://")
            && value[11..].split('/').count() >= 2
            && value[11..].split('/').all(|segment| !segment.is_empty())
            && value[11..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._/-".contains(&b))
            && !value[11..].contains("..")
            && !value.ends_with('/')
            && !value.chars().any(char::is_control);
        if !valid {
            return Err(WorkflowPortError::IllegalTransition);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RecoveryEvidenceReference {
    type Error = WorkflowPortError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}
impl From<RecoveryEvidenceReference> for String {
    fn from(value: RecoveryEvidenceReference) -> Self {
        value.0
    }
}

/// Provider key must be stable for the same external effect across every retry/recovery attempt.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProviderIdempotencyKey(String);

impl ProviderIdempotencyKey {
    pub fn parse(value: impl Into<String>) -> Result<Self, WorkflowPortError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= MAX_PROVIDER_IDEMPOTENCY_KEY_BYTES
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
        if !valid {
            return Err(WorkflowPortError::IllegalTransition);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for ProviderIdempotencyKey {
    type Error = WorkflowPortError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}
impl From<ProviderIdempotencyKey> for String {
    fn from(value: ProviderIdempotencyKey) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineResolution {
    ConfirmedSucceeded,
    ConfirmedNotAccepted,
    PermanentlyAbandoned,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplaySafetyContract {
    /// Rebuilds an internal projection and MUST NOT dispatch external adapters.
    DeterministicProjection {
        source_event_id: Uuid,
        projection_handler: HandlerKey,
    },
    /// Reuses the original effect identity and provider idempotency key. A changed request digest
    /// or key is a hard conflict and must never be treated as a new attempt.
    ProviderIdempotent {
        source_attempt_id: AttemptId,
        effect_id: EffectId,
        request_digest: EffectRequestDigest,
        provider_idempotency_key: ProviderIdempotencyKey,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum WorkflowRecoveryOperation {
    ReleaseQuarantine {
        target_attempt_id: AttemptId,
        effect_id: EffectId,
        request_digest: EffectRequestDigest,
        resolution: QuarantineResolution,
    },
    ReplayStep {
        step_id: StepId,
        safety: ReplaySafetyContract,
    },
    MigrateDefinition {
        from: DefinitionReference,
        to: DefinitionReference,
        migration_handler: HandlerKey,
        mapping_digest: EffectRequestDigest,
        dry_run_digest: EffectRequestDigest,
    },
}

impl WorkflowRecoveryOperation {
    pub fn kind_key(&self) -> &'static str {
        match self {
            Self::ReleaseQuarantine { .. } => "release_quarantine",
            Self::ReplayStep { .. } => "replay_step",
            Self::MigrateDefinition { .. } => "migrate_definition",
        }
    }

    pub fn allowed_source_state(&self, state: WorkflowState) -> bool {
        match self {
            Self::ReleaseQuarantine { .. } => state == WorkflowState::Quarantined,
            Self::ReplayStep { .. } => {
                matches!(state, WorkflowState::Quarantined | WorkflowState::Failed)
            }
            Self::MigrateDefinition { .. } => {
                matches!(state, WorkflowState::Quarantined | WorkflowState::Suspended)
            }
        }
    }

    pub fn validate(&self, scope: &WorkflowScope) -> Result<(), WorkflowPortError> {
        scope
            .validate()
            .map_err(|_| WorkflowPortError::ScopeMismatch)?;
        match self {
            Self::ReleaseQuarantine {
                target_attempt_id,
                effect_id,
                ..
            } => {
                if target_attempt_id.0.is_nil() || effect_id.0.is_nil() {
                    return Err(WorkflowPortError::IllegalTransition);
                }
            }
            Self::ReplayStep { safety, .. } => match safety {
                ReplaySafetyContract::DeterministicProjection {
                    source_event_id, ..
                } => {
                    if source_event_id.is_nil() {
                        return Err(WorkflowPortError::IllegalTransition);
                    }
                }
                ReplaySafetyContract::ProviderIdempotent {
                    source_attempt_id,
                    effect_id,
                    provider_idempotency_key,
                    ..
                } => {
                    if source_attempt_id.0.is_nil()
                        || effect_id.0.is_nil()
                        || provider_idempotency_key.as_str().is_empty()
                    {
                        return Err(WorkflowPortError::IllegalTransition);
                    }
                }
            },
            Self::MigrateDefinition {
                from,
                to,
                migration_handler: _,
                ..
            } => {
                from.validate()
                    .map_err(|_| WorkflowPortError::ScopeMismatch)?;
                to.validate()
                    .map_err(|_| WorkflowPortError::ScopeMismatch)?;
                if from.scope != *scope
                    || to.scope != *scope
                    || from.workflow_id != to.workflow_id
                    || to.version <= from.version
                {
                    return Err(WorkflowPortError::IllegalTransition);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRecoveryActionStatus {
    AwaitingApproval,
    Approved,
    Rejected,
    Expired,
    Stale,
}

impl WorkflowRecoveryActionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AwaitingApproval => "awaiting_approval",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
            Self::Stale => "stale",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRecoveryActionRecord {
    pub action_id: WorkflowRecoveryActionId,
    pub idempotency_id: Uuid,
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub expected_state: WorkflowState,
    pub expected_instance_version: InstanceVersion,
    pub expected_run_generation: RunGeneration,
    pub operation: WorkflowRecoveryOperation,
    pub requested_by: PrincipalId,
    pub reason_code: WorkflowRecoveryReasonCode,
    pub evidence_reference: RecoveryEvidenceReference,
    pub policy_version: PolicyVersion,
    pub required_approvals: u8,
    pub approved_count: u8,
    pub status: WorkflowRecoveryActionStatus,
    pub request_digest: String,
    pub expires_at_epoch_ms: u64,
    pub created_at_epoch_ms: u64,
    pub audit_sequence: u64,
    pub audit_head_hash: String,
    /// Set from the database clock on every read; never persisted from a caller clock.
    pub observed_at_epoch_ms: u64,
}

impl WorkflowRecoveryActionRecord {
    pub fn validate(&self) -> Result<(), WorkflowPortError> {
        self.scope
            .validate()
            .map_err(|_| WorkflowPortError::ScopeMismatch)?;
        self.operation.validate(&self.scope)?;
        if self.action_id.0.is_nil()
            || self.idempotency_id.is_nil()
            || self.instance_id.0.is_nil()
            || self.requested_by.0.is_nil()
            || self.required_approvals < MIN_OPERATOR_RECOVERY_APPROVALS
            || self.required_approvals > MAX_OPERATOR_RECOVERY_APPROVALS
            || self.approved_count > self.required_approvals
            || self.expires_at_epoch_ms == 0
            || self.created_at_epoch_ms == 0
            || self.observed_at_epoch_ms == 0
            || self.expires_at_epoch_ms <= self.created_at_epoch_ms
            || !self.operation.allowed_source_state(self.expected_state)
            || (self.status == WorkflowRecoveryActionStatus::Approved
                && self.approved_count < self.required_approvals)
            || (self.audit_sequence == 0 && self.audit_head_hash != OPERATOR_RECOVERY_ZERO_HASH)
            || (self.audit_sequence > 0 && self.audit_head_hash == OPERATOR_RECOVERY_ZERO_HASH)
            || !is_sha256_hex(&self.request_digest)
            || !is_sha256_hex(&self.audit_head_hash)
        {
            return Err(WorkflowPortError::IllegalTransition);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRecoveryAuditRecord {
    /// Tenant/platform binding is part of the hash, preventing cross-scope audit transplantation.
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub action_id: WorkflowRecoveryActionId,
    pub sequence: u64,
    pub event_id: Uuid,
    pub event_kind: String,
    pub actor: Option<PrincipalId>,
    pub reason_code: Option<WorkflowRecoveryReasonCode>,
    pub evidence_reference: Option<RecoveryEvidenceReference>,
    pub payload: serde_json::Value,
    pub occurred_at_epoch_ms: u64,
    pub previous_hash: String,
    pub entry_hash: String,
}

impl WorkflowRecoveryAuditRecord {
    pub fn expected_hash(&self) -> Result<String, WorkflowPortError> {
        recovery_audit_hash(
            &self.scope,
            self.instance_id,
            &self.previous_hash,
            self.action_id,
            self.sequence,
            self.event_id,
            &self.event_kind,
            self.actor.as_ref(),
            self.reason_code.as_ref(),
            self.evidence_reference.as_ref(),
            &self.payload,
            self.occurred_at_epoch_ms,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRecoveryDecisionRecord {
    pub approval_id: WorkflowRecoveryApprovalId,
    pub action_id: WorkflowRecoveryActionId,
    pub principal: PrincipalId,
    pub approved: bool,
    pub policy_version: PolicyVersion,
    pub reason_code: WorkflowRecoveryReasonCode,
    pub evidence_reference: RecoveryEvidenceReference,
    pub decision_digest: String,
    pub committed_at_epoch_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoverySubmissionRequest {
    pub idempotency_id: Uuid,
    pub expected_state: WorkflowState,
    pub expected_instance_version: InstanceVersion,
    pub expected_run_generation: RunGeneration,
    pub operation: WorkflowRecoveryOperation,
    pub reason_code: WorkflowRecoveryReasonCode,
    pub evidence_reference: RecoveryEvidenceReference,
    pub expires_after_ms: u64,
}

impl WorkflowRecoverySubmissionRequest {
    pub fn validate(
        &self,
        scope: &WorkflowScope,
        requester: &PrincipalId,
    ) -> Result<(), WorkflowPortError> {
        self.operation.validate(scope)?;
        self.reason_code.validate_ttl(self.expires_after_ms)?;
        if self.idempotency_id.is_nil()
            || requester.0.is_nil()
            || !self.operation.allowed_source_state(self.expected_state)
        {
            return Err(WorkflowPortError::IllegalTransition);
        }
        Ok(())
    }

    pub fn digest(
        &self,
        scope: &WorkflowScope,
        instance_id: WorkflowInstanceId,
        requester: &PrincipalId,
    ) -> Result<String, WorkflowPortError> {
        #[derive(Serialize)]
        struct Identity<'a> {
            contract: &'static str,
            scope: &'a WorkflowScope,
            instance_id: WorkflowInstanceId,
            idempotency_id: Uuid,
            expected_state: WorkflowState,
            expected_instance_version: u64,
            expected_run_generation: u64,
            operation: &'a WorkflowRecoveryOperation,
            requester: &'a PrincipalId,
            reason_code: &'a WorkflowRecoveryReasonCode,
            evidence_reference: &'a RecoveryEvidenceReference,
            expires_after_ms: u64,
        }
        let identity = Identity {
            contract: "eghil-workflow-operator-recovery-request-v1",
            scope,
            instance_id,
            idempotency_id: self.idempotency_id,
            expected_state: self.expected_state,
            expected_instance_version: self.expected_instance_version.get(),
            expected_run_generation: self.expected_run_generation.get(),
            operation: &self.operation,
            requester,
            reason_code: &self.reason_code,
            evidence_reference: &self.evidence_reference,
            expires_after_ms: self.expires_after_ms,
        };
        let bytes =
            serde_json::to_vec(&identity).map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
        Ok(hex_sha256(&bytes))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryDecisionRequest {
    pub approval_id: WorkflowRecoveryApprovalId,
    pub approved: bool,
    pub reason_code: WorkflowRecoveryReasonCode,
    pub evidence_reference: RecoveryEvidenceReference,
}

impl WorkflowRecoveryDecisionRequest {
    pub fn digest(
        &self,
        action_id: WorkflowRecoveryActionId,
        principal: &PrincipalId,
        policy_version: &PolicyVersion,
    ) -> Result<String, WorkflowPortError> {
        #[derive(Serialize)]
        struct Identity<'a> {
            contract: &'static str,
            approval_id: Uuid,
            action_id: Uuid,
            principal: &'a PrincipalId,
            approved: bool,
            policy_version: &'a PolicyVersion,
            reason_code: &'a WorkflowRecoveryReasonCode,
            evidence_reference: &'a RecoveryEvidenceReference,
        }
        let identity = Identity {
            contract: "eghil-workflow-operator-recovery-decision-v1",
            approval_id: self.approval_id.0,
            action_id: action_id.0,
            principal,
            approved: self.approved,
            policy_version,
            reason_code: &self.reason_code,
            evidence_reference: &self.evidence_reference,
        };
        let bytes =
            serde_json::to_vec(&identity).map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
        Ok(hex_sha256(&bytes))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoverySubmitCommand {
    pub action_id: WorkflowRecoveryActionId,
    pub idempotency_id: Uuid,
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub expected_state: WorkflowState,
    pub expected_instance_version: InstanceVersion,
    pub expected_run_generation: RunGeneration,
    pub operation: WorkflowRecoveryOperation,
    pub requested_by: PrincipalId,
    pub reason_code: WorkflowRecoveryReasonCode,
    pub evidence_reference: RecoveryEvidenceReference,
    pub policy_version: PolicyVersion,
    pub required_approvals: u8,
    pub expires_after_ms: u64,
    pub request_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryDecisionCommand {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub action_id: WorkflowRecoveryActionId,
    pub approval_id: WorkflowRecoveryApprovalId,
    pub principal: PrincipalId,
    pub approved: bool,
    pub policy_version: PolicyVersion,
    pub reason_code: WorkflowRecoveryReasonCode,
    pub evidence_reference: RecoveryEvidenceReference,
    pub decision_digest: String,
}

pub trait WorkflowOperatorRecoveryStore: Send + Sync {
    fn get_by_idempotency<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        idempotency_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowRecoveryActionRecord>>;

    fn get_action<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        action_id: WorkflowRecoveryActionId,
    ) -> WorkflowPortFuture<'a, Option<WorkflowRecoveryActionRecord>>;

    /// Rechecks expected workflow state/version/generation under the instance row lock and appends
    /// the request audit record in the same transaction. An idempotency collision is returned
    /// only when the immutable request digest is identical.
    fn submit<'a>(
        &'a self,
        command: WorkflowRecoverySubmitCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryActionRecord>;

    /// Rechecks action expiry, pinned policy, requester/approver separation and unique principal
    /// vote under the instance -> action lock order; audit and status update are atomic.
    fn decide<'a>(
        &'a self,
        command: WorkflowRecoveryDecisionCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryActionRecord>;

    /// Bounded database-clock expiry; each candidate follows instance -> action lock order.
    fn expire_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowRecoveryActionRecord>>;

    fn list_audit<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        action_id: WorkflowRecoveryActionId,
        after_sequence: u64,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowRecoveryAuditRecord>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryAuthorizationRequest {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub action_id: Option<WorkflowRecoveryActionId>,
    pub operation: WorkflowRecoveryOperation,
    pub requested_by: PrincipalId,
    pub principal: PrincipalId,
    pub persisted_policy_version: Option<PolicyVersion>,
    pub deciding_vote: Option<bool>,
    pub reason_code: WorkflowRecoveryReasonCode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRecoveryAuthorizationGrant {
    pub policy_version: PolicyVersion,
    pub allowed: bool,
    pub required_approvals: u8,
}

pub trait WorkflowOperatorRecoveryAuthorizer: Send + Sync {
    /// Must consult the authoritative policy/identity system on every request and retry. When
    /// `persisted_policy_version` is present, it must authorize against that exact pinned version.
    fn authorize<'a>(
        &'a self,
        request: WorkflowRecoveryAuthorizationRequest,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryAuthorizationGrant>;
}

#[derive(Debug, Error)]
pub enum WorkflowOperatorRecoveryError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error("authenticated actor scope does not match the recovery request")]
    ScopeMismatch,
    #[error("authenticated operator is not authorized for this recovery action")]
    Unauthorized,
    #[error("the current policy does not match the action's pinned policy version")]
    PolicyVersionMismatch,
    #[error("the requester cannot approve their own recovery action")]
    SelfApproval,
    #[error("recovery action no longer matches the workflow state or generation")]
    StaleWorkflow,
    #[error("recovery action requires between two and eight independent approvals")]
    InvalidQuorum,
}

pub struct WorkflowOperatorRecoveryService {
    repository: Arc<dyn WorkflowRepository>,
    store: Arc<dyn WorkflowOperatorRecoveryStore>,
    authorizer: Arc<dyn WorkflowOperatorRecoveryAuthorizer>,
}

impl WorkflowOperatorRecoveryService {
    pub fn new(
        repository: Arc<dyn WorkflowRepository>,
        store: Arc<dyn WorkflowOperatorRecoveryStore>,
        authorizer: Arc<dyn WorkflowOperatorRecoveryAuthorizer>,
    ) -> Self {
        Self {
            repository,
            store,
            authorizer,
        }
    }

    pub async fn request(
        &self,
        actor: &dyn AuthenticatedWorkflowActor,
        instance_id: WorkflowInstanceId,
        request: WorkflowRecoverySubmissionRequest,
    ) -> Result<WorkflowRecoveryActionRecord, WorkflowOperatorRecoveryError> {
        let scope = actor.workflow_scope().clone();
        let principal = actor.principal_id();
        request.validate(&scope, &principal)?;
        if instance_id.0.is_nil() {
            return Err(WorkflowOperatorRecoveryError::ScopeMismatch);
        }
        let request_digest = request.digest(&scope, instance_id, &principal)?;

        if let Some(prior) = self
            .store
            .get_by_idempotency(&scope, instance_id, request.idempotency_id)
            .await?
        {
            if prior.request_digest != request_digest || prior.requested_by != principal {
                return Err(WorkflowPortError::IdempotencyConflict.into());
            }
            let grant = self
                .authorizer
                .authorize(WorkflowRecoveryAuthorizationRequest {
                    scope: scope.clone(),
                    instance_id,
                    action_id: Some(prior.action_id),
                    operation: prior.operation.clone(),
                    requested_by: prior.requested_by,
                    principal,
                    persisted_policy_version: Some(prior.policy_version.clone()),
                    deciding_vote: None,
                    reason_code: prior.reason_code.clone(),
                })
                .await?;
            if !grant.allowed {
                return Err(WorkflowOperatorRecoveryError::Unauthorized);
            }
            if grant.policy_version != prior.policy_version {
                return Err(WorkflowOperatorRecoveryError::PolicyVersionMismatch);
            }
            if grant.required_approvals != prior.required_approvals {
                return Err(WorkflowOperatorRecoveryError::InvalidQuorum);
            }
            prior.validate()?;
            return Ok(prior);
        }

        let instance = self
            .repository
            .get(&scope, instance_id)
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
        if instance.scope != scope {
            return Err(WorkflowOperatorRecoveryError::ScopeMismatch);
        }
        if instance.version != request.expected_instance_version
            || instance.run_generation != request.expected_run_generation
            || instance.state != request.expected_state
            || !request.operation.allowed_source_state(instance.state)
        {
            return Err(WorkflowOperatorRecoveryError::StaleWorkflow);
        }

        let grant = self
            .authorizer
            .authorize(WorkflowRecoveryAuthorizationRequest {
                scope: scope.clone(),
                instance_id,
                action_id: None,
                operation: request.operation.clone(),
                requested_by: principal,
                principal,
                persisted_policy_version: None,
                deciding_vote: None,
                reason_code: request.reason_code.clone(),
            })
            .await?;
        if !grant.allowed {
            return Err(WorkflowOperatorRecoveryError::Unauthorized);
        }
        if !(MIN_OPERATOR_RECOVERY_APPROVALS..=MAX_OPERATOR_RECOVERY_APPROVALS)
            .contains(&grant.required_approvals)
        {
            return Err(WorkflowOperatorRecoveryError::InvalidQuorum);
        }
        let command = WorkflowRecoverySubmitCommand {
            action_id: WorkflowRecoveryActionId::new(),
            idempotency_id: request.idempotency_id,
            scope,
            instance_id,
            expected_state: request.expected_state,
            expected_instance_version: request.expected_instance_version,
            expected_run_generation: request.expected_run_generation,
            operation: request.operation,
            requested_by: principal,
            reason_code: request.reason_code,
            evidence_reference: request.evidence_reference,
            policy_version: grant.policy_version.clone(),
            required_approvals: grant.required_approvals,
            expires_after_ms: request.expires_after_ms,
            request_digest: request_digest.clone(),
        };
        let record = self.store.submit(command).await?;
        record.validate()?;
        if record.requested_by != principal || record.request_digest != request_digest {
            return Err(WorkflowPortError::IdempotencyConflict.into());
        }
        if record.policy_version != grant.policy_version {
            return Err(WorkflowOperatorRecoveryError::PolicyVersionMismatch);
        }
        if record.required_approvals != grant.required_approvals {
            return Err(WorkflowOperatorRecoveryError::InvalidQuorum);
        }
        Ok(record)
    }

    pub async fn decide(
        &self,
        actor: &dyn AuthenticatedWorkflowActor,
        instance_id: WorkflowInstanceId,
        action_id: WorkflowRecoveryActionId,
        request: WorkflowRecoveryDecisionRequest,
    ) -> Result<WorkflowRecoveryActionRecord, WorkflowOperatorRecoveryError> {
        let scope = actor.workflow_scope().clone();
        let principal = actor.principal_id();
        scope
            .validate()
            .map_err(|_| WorkflowOperatorRecoveryError::ScopeMismatch)?;
        if principal.0.is_nil()
            || instance_id.0.is_nil()
            || action_id.0.is_nil()
            || request.approval_id.0.is_nil()
        {
            return Err(WorkflowOperatorRecoveryError::ScopeMismatch);
        }
        let action = self
            .store
            .get_action(&scope, instance_id, action_id)
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
        if action.scope != scope || action.instance_id != instance_id {
            return Err(WorkflowOperatorRecoveryError::ScopeMismatch);
        }
        if action.requested_by == principal {
            return Err(WorkflowOperatorRecoveryError::SelfApproval);
        }
        let grant = self
            .authorizer
            .authorize(WorkflowRecoveryAuthorizationRequest {
                scope: scope.clone(),
                instance_id,
                action_id: Some(action_id),
                operation: action.operation.clone(),
                requested_by: action.requested_by,
                principal,
                persisted_policy_version: Some(action.policy_version.clone()),
                deciding_vote: Some(request.approved),
                reason_code: request.reason_code.clone(),
            })
            .await?;
        if !grant.allowed {
            return Err(WorkflowOperatorRecoveryError::Unauthorized);
        }
        if grant.policy_version != action.policy_version {
            return Err(WorkflowOperatorRecoveryError::PolicyVersionMismatch);
        }
        if grant.required_approvals != action.required_approvals {
            return Err(WorkflowOperatorRecoveryError::InvalidQuorum);
        }
        let decision_digest = request.digest(action_id, &principal, &action.policy_version)?;
        let record = self
            .store
            .decide(WorkflowRecoveryDecisionCommand {
                scope,
                instance_id,
                action_id,
                approval_id: request.approval_id,
                principal,
                approved: request.approved,
                policy_version: grant.policy_version,
                reason_code: request.reason_code,
                evidence_reference: request.evidence_reference,
                decision_digest,
            })
            .await?;
        record.validate()?;
        Ok(record)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRecoveryExpiryReport {
    pub expired_actions: Vec<WorkflowRecoveryActionRecord>,
}

pub struct WorkflowOperatorRecoveryExpirySweeper {
    store: Arc<dyn WorkflowOperatorRecoveryStore>,
    max_batch_size: usize,
}

impl WorkflowOperatorRecoveryExpirySweeper {
    pub fn new(
        store: Arc<dyn WorkflowOperatorRecoveryStore>,
        max_batch_size: usize,
    ) -> Result<Self, WorkflowPortError> {
        super::contracts::validate_page_size(max_batch_size)?;
        Ok(Self {
            store,
            max_batch_size,
        })
    }

    pub async fn sweep(
        &self,
        scope: &WorkflowScope,
        requested_limit: usize,
    ) -> Result<WorkflowRecoveryExpiryReport, WorkflowPortError> {
        super::contracts::validate_page_size(requested_limit)?;
        let limit = requested_limit.min(self.max_batch_size);
        Ok(WorkflowRecoveryExpiryReport {
            expired_actions: self.store.expire_due(scope, limit).await?,
        })
    }
}

pub fn verify_recovery_audit_chain(
    records: &[WorkflowRecoveryAuditRecord],
) -> Result<(), WorkflowPortError> {
    let mut previous = OPERATOR_RECOVERY_ZERO_HASH.to_owned();
    let mut expected_sequence = 1u64;
    let first_identity = records
        .first()
        .map(|record| (record.scope.clone(), record.instance_id, record.action_id));
    for record in records {
        if first_identity
            .as_ref()
            .is_some_and(|(scope, instance_id, action_id)| {
                scope != &record.scope
                    || *instance_id != record.instance_id
                    || *action_id != record.action_id
            })
            || record.sequence != expected_sequence
            || record.previous_hash != previous
            || !is_sha256_hex(&record.entry_hash)
            || record.expected_hash()? != record.entry_hash
        {
            return Err(WorkflowPortError::Adapter(
                "operator recovery audit hash chain is invalid".into(),
            ));
        }
        previous = record.entry_hash.clone();
        expected_sequence = expected_sequence.checked_add(1).ok_or_else(|| {
            WorkflowPortError::Adapter("operator recovery audit sequence overflow".into())
        })?;
    }
    Ok(())
}

pub fn recovery_audit_hash(
    scope: &WorkflowScope,
    instance_id: WorkflowInstanceId,
    previous_hash: &str,
    action_id: WorkflowRecoveryActionId,
    sequence: u64,
    event_id: Uuid,
    event_kind: &str,
    actor: Option<&PrincipalId>,
    reason_code: Option<&WorkflowRecoveryReasonCode>,
    evidence_reference: Option<&RecoveryEvidenceReference>,
    payload: &serde_json::Value,
    occurred_at_epoch_ms: u64,
) -> Result<String, WorkflowPortError> {
    if scope.validate().is_err()
        || instance_id.0.is_nil()
        || !is_sha256_hex(previous_hash)
        || action_id.0.is_nil()
        || sequence == 0
        || event_id.is_nil()
        || !matches!(
            event_kind,
            "requested"
                | "approved"
                | "rejected"
                | "expired"
                | "stale"
                | "execution_claimed"
                | "execution_completed"
                | "execution_retryable"
                | "execution_indeterminate"
                | "execution_failed"
                | "operation_committed"
        )
        || occurred_at_epoch_ms == 0
    {
        return Err(WorkflowPortError::IllegalTransition);
    }
    #[derive(Serialize)]
    struct AuditHashInput<'a> {
        contract: &'static str,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        previous_hash: &'a str,
        action_id: Uuid,
        sequence: u64,
        event_id: Uuid,
        event_kind: &'a str,
        actor: Option<&'a PrincipalId>,
        reason_code: Option<&'a WorkflowRecoveryReasonCode>,
        evidence_reference: Option<&'a RecoveryEvidenceReference>,
        payload: serde_json::Value,
        occurred_at_epoch_ms: u64,
    }
    let input = AuditHashInput {
        contract: "eghil-workflow-recovery-audit-v1",
        scope,
        instance_id,
        previous_hash,
        action_id: action_id.0,
        sequence,
        event_id,
        event_kind,
        actor,
        reason_code,
        evidence_reference,
        payload: canonicalize_json(payload.clone()),
        occurred_at_epoch_ms,
    };
    let bytes = serde_json::to_vec(&input)
        .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?;
    Ok(hex_sha256(&bytes))
}

fn canonicalize_json(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(canonicalize_json).collect())
        }
        serde_json::Value::Object(items) => {
            let sorted: std::collections::BTreeMap<_, _> = items.into_iter().collect();
            let mut result = serde_json::Map::new();
            for (key, value) in sorted {
                result.insert(key, canonicalize_json(value));
            }
            serde_json::Value::Object(result)
        }
        value => value,
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut result = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut result, "{byte:02x}");
    }
    result
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_reference_accepts_only_governed_opaque_identifiers() {
        assert!(RecoveryEvidenceReference::parse("evidence://incident/sha256-abc123").is_ok());
        assert!(RecoveryEvidenceReference::parse("https://example.invalid/proof").is_err());
        assert!(RecoveryEvidenceReference::parse("evidence://incident/../secret").is_err());
        assert!(RecoveryEvidenceReference::parse("evidence://incident//secret").is_err());
        assert!(RecoveryEvidenceReference::parse("evidence://incident/secret\nforged").is_err());
    }

    #[test]
    fn break_glass_security_containment_has_five_minute_ttl_ceiling() {
        let emergency = WorkflowRecoveryReasonCode::SecurityIncidentContainment;
        assert!(emergency.is_break_glass());
        assert!(emergency
            .validate_ttl(MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS)
            .is_ok());
        assert!(emergency
            .validate_ttl(MAX_OPERATOR_RECOVERY_BREAK_GLASS_TTL_MS + 1)
            .is_err());
        assert!(!WorkflowRecoveryReasonCode::DataIntegrityRepair.is_break_glass());
        assert!(WorkflowRecoveryReasonCode::DataIntegrityRepair
            .validate_ttl(MAX_OPERATOR_RECOVERY_TTL_MS)
            .is_ok());
    }

    #[test]
    fn provider_idempotency_key_rejects_whitespace_and_path_separators() {
        assert!(ProviderIdempotencyKey::parse("payment:effect-123").is_ok());
        assert!(ProviderIdempotencyKey::parse("payment key").is_err());
        assert!(ProviderIdempotencyKey::parse("../other").is_err());
    }

    #[test]
    fn action_kind_source_state_is_narrow_and_fail_closed() {
        let operation = WorkflowRecoveryOperation::ReleaseQuarantine {
            target_attempt_id: AttemptId(Uuid::from_u128(1)),
            effect_id: EffectId(Uuid::from_u128(2)),
            request_digest: EffectRequestDigest::parse("a".repeat(64)).unwrap(),
            resolution: QuarantineResolution::ConfirmedSucceeded,
        };
        assert!(operation.allowed_source_state(WorkflowState::Quarantined));
        assert!(!operation.allowed_source_state(WorkflowState::Running));
        assert!(!operation.allowed_source_state(WorkflowState::Completed));
    }

    #[test]
    fn definition_migration_must_be_forward_and_same_scope_and_workflow() {
        let from = DefinitionReference {
            scope: WorkflowScope::Platform,
            workflow_id: super::super::contracts::WorkflowId::parse("orders").unwrap(),
            version: super::super::contracts::DefinitionVersion::new(2).unwrap(),
            digest: super::super::contracts::DefinitionDigest::parse("a".repeat(64)).unwrap(),
        };
        let mut to = from.clone();
        to.version = super::super::contracts::DefinitionVersion::new(3).unwrap();
        let operation = WorkflowRecoveryOperation::MigrateDefinition {
            from: from.clone(),
            to,
            migration_handler: HandlerKey::parse("migrate.v2.v3").unwrap(),
            mapping_digest: EffectRequestDigest::parse("b".repeat(64)).unwrap(),
            dry_run_digest: EffectRequestDigest::parse("c".repeat(64)).unwrap(),
        };
        assert!(operation.validate(&WorkflowScope::Platform).is_ok());
    }

    #[test]
    fn operation_commit_event_kind_is_part_of_the_supported_audit_chain() {
        let hash = recovery_audit_hash(
            &WorkflowScope::Platform,
            WorkflowInstanceId(Uuid::from_u128(8)),
            OPERATOR_RECOVERY_ZERO_HASH,
            WorkflowRecoveryActionId(Uuid::from_u128(9)),
            1,
            Uuid::from_u128(10),
            "operation_committed",
            None,
            None,
            None,
            &serde_json::json!({"commit": "atomic"}),
            1_700_000_000_000,
        );
        assert!(hash.is_ok(), "atomic commit audit events must be hashable");
    }

    #[test]
    fn audit_hash_canonicalizes_json_object_key_order() {
        let scope = WorkflowScope::Platform;
        let instance_id = WorkflowInstanceId(Uuid::from_u128(8));
        let action_id = WorkflowRecoveryActionId(Uuid::from_u128(9));
        let event_id = Uuid::from_u128(10);
        let left = serde_json::json!({"outer": {"b": 2, "a": 1}, "items": [3, 4]});
        let right = serde_json::json!({"items": [3, 4], "outer": {"a": 1, "b": 2}});
        let left_hash = recovery_audit_hash(
            &scope,
            instance_id,
            OPERATOR_RECOVERY_ZERO_HASH,
            action_id,
            1,
            event_id,
            "requested",
            None,
            None,
            None,
            &left,
            1_700_000_000_000,
        )
        .unwrap();
        let right_hash = recovery_audit_hash(
            &scope,
            instance_id,
            OPERATOR_RECOVERY_ZERO_HASH,
            action_id,
            1,
            event_id,
            "requested",
            None,
            None,
            None,
            &right,
            1_700_000_000_000,
        )
        .unwrap();
        assert_eq!(left_hash, right_hash);
    }

    #[test]
    fn audit_hash_chain_detects_payload_tampering_and_reordering() {
        let action = WorkflowRecoveryActionId(Uuid::from_u128(9));
        let event_id = Uuid::from_u128(10);
        let payload = serde_json::json!({"approved": true, "count": 2});
        let entry_hash = recovery_audit_hash(
            &WorkflowScope::Platform,
            WorkflowInstanceId(Uuid::from_u128(8)),
            OPERATOR_RECOVERY_ZERO_HASH,
            action,
            1,
            event_id,
            "requested",
            None,
            None,
            None,
            &payload,
            1_700_000_000_000,
        )
        .unwrap();
        let record = WorkflowRecoveryAuditRecord {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId(Uuid::from_u128(8)),
            action_id: action,
            sequence: 1,
            event_id,
            event_kind: "requested".into(),
            actor: None,
            reason_code: None,
            evidence_reference: None,
            payload: payload.clone(),
            occurred_at_epoch_ms: 1_700_000_000_000,
            previous_hash: OPERATOR_RECOVERY_ZERO_HASH.into(),
            entry_hash,
        };
        assert!(verify_recovery_audit_chain(&[record.clone()]).is_ok());
        let mut tampered = record.clone();
        tampered.payload = serde_json::json!({"approved": false, "count": 2});
        assert!(verify_recovery_audit_chain(&[tampered]).is_err());

        let mut transplanted = record.clone();
        transplanted.instance_id = WorkflowInstanceId(Uuid::from_u128(99));
        assert!(verify_recovery_audit_chain(&[transplanted]).is_err());

        let mut cross_scope = record.clone();
        cross_scope.scope =
            WorkflowScope::Tenant(super::super::contracts::TenantId(Uuid::from_u128(77)));
        assert!(verify_recovery_audit_chain(&[cross_scope]).is_err());
    }
}
