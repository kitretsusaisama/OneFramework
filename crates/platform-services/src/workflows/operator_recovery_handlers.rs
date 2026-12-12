//! Operation-specific, version-pinned handlers for governed recovery (KF06 CONT-05-04-02-02-01).
//!
//! Handlers prepare typed mutations outside database transactions. The only path that may
//! persist a prepared mutation is `WorkflowRecoveryOperationCommitStore`, whose SQL adapters
//! must recheck governance, execution ownership and a separate KF05 resource fence, then commit
//! domain state, workflow event, KF04 outbox intent, audit and execution terminal state together.
//! No handler is permitted to receive a SQL transaction or mutate workflow tables directly.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use super::contracts::{
    validate_payload, AttemptId, DefinitionReference, EffectId, EffectRequestDigest, HandlerKey,
    PrincipalId, StepAttemptRecord, StepId, WorkflowDefinitionManifest, WorkflowDefinitionRegistry,
    WorkflowEvent, WorkflowEventType, WorkflowInstanceId, WorkflowInstanceRecord,
    WorkflowPortError, WorkflowPortFuture, WorkflowRepository, WorkflowScope, WorkflowState,
    MAX_EVENT_PAYLOAD_BYTES, MAX_WORKFLOW_PAYLOAD_BYTES,
};
use super::operator_recovery_execution::{
    AuthenticatedWorkflowRecoveryWorker, WorkflowRecoveryExecutionError,
    WorkflowRecoveryExecutionOutcome, WorkflowRecoveryExecutionRecord,
    WorkflowRecoveryExecutionService, WorkflowRecoveryExecutionStatus,
};
use super::operator_recovery_ops::{
    ProviderIdempotencyKey, QuarantineResolution, RecoveryEvidenceReference, ReplaySafetyContract,
    WorkflowRecoveryActionRecord, WorkflowRecoveryActionStatus, WorkflowRecoveryOperation,
};

pub type WorkflowRecoveryHandlerFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, WorkflowRecoveryHandlerError>> + Send + 'a>>;

pub type WorkflowRecoveryProjectionFuture = Pin<
    Box<
        dyn Future<Output = Result<WorkflowRecoveryProjectionResult, WorkflowRecoveryHandlerError>>
            + Send
            + 'static,
    >,
>;
pub type WorkflowRecoveryProjectionHandler = Arc<
    dyn Fn(WorkflowRecoveryHandlerContext, WorkflowEvent) -> WorkflowRecoveryProjectionFuture
        + Send
        + Sync,
>;

pub type WorkflowRecoveryMigrationFuture = Pin<
    Box<
        dyn Future<Output = Result<WorkflowRecoveryMigrationResult, WorkflowRecoveryHandlerError>>
            + Send
            + 'static,
    >,
>;
pub type WorkflowRecoveryMigrationHandler = Arc<
    dyn Fn(
            WorkflowRecoveryHandlerContext,
            WorkflowDefinitionManifest,
            WorkflowDefinitionManifest,
            serde_json::Value,
            serde_json::Value,
        ) -> WorkflowRecoveryMigrationFuture
        + Send
        + Sync,
>;

#[derive(Clone, Debug)]
pub struct WorkflowRecoveryHandlerContext {
    pub action: WorkflowRecoveryActionRecord,
    pub execution: WorkflowRecoveryExecutionRecord,
    pub instance: WorkflowInstanceRecord,
    pub actor: PrincipalId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRecoveryProjectionResult {
    pub output: serde_json::Value,
    pub output_digest: EffectRequestDigest,
    pub evidence_reference: RecoveryEvidenceReference,
}

impl WorkflowRecoveryProjectionResult {
    pub fn validate(&self) -> Result<(), WorkflowRecoveryHandlerError> {
        validate_payload(&self.output, MAX_WORKFLOW_PAYLOAD_BYTES)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        let expected = EffectRequestDigest::for_payload(&self.output)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        if expected != self.output_digest {
            return Err(WorkflowRecoveryHandlerError::DigestMismatch);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRecoveryMigrationResult {
    pub input: serde_json::Value,
    pub output: serde_json::Value,
    /// Canonical mapping plan that was reviewed when the governed action was approved.
    pub mapping_proof: serde_json::Value,
    pub mapping_digest: EffectRequestDigest,
    /// Canonical per-instance dry-run report, including the resulting input/output digests.
    pub dry_run_proof: serde_json::Value,
    pub dry_run_digest: EffectRequestDigest,
    pub evidence_reference: RecoveryEvidenceReference,
}

impl WorkflowRecoveryMigrationResult {
    pub fn validate(
        &self,
        expected_mapping: &EffectRequestDigest,
        expected_dry_run: &EffectRequestDigest,
    ) -> Result<(), WorkflowRecoveryHandlerError> {
        validate_payload(&self.input, MAX_WORKFLOW_PAYLOAD_BYTES)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        validate_payload(&self.output, MAX_WORKFLOW_PAYLOAD_BYTES)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        validate_payload(&self.mapping_proof, MAX_WORKFLOW_PAYLOAD_BYTES)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        validate_payload(&self.dry_run_proof, MAX_WORKFLOW_PAYLOAD_BYTES)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        let actual_mapping = EffectRequestDigest::for_payload(&self.mapping_proof)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        let actual_dry_run = EffectRequestDigest::for_payload(&self.dry_run_proof)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        // The approved dry-run digest must bind the exact migrated data, not merely an
        // arbitrary report whose own digest happens to match the approval record.
        let expected_input = EffectRequestDigest::for_payload(&self.input)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        let expected_output = EffectRequestDigest::for_payload(&self.output)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        let proof_input = self
            .dry_run_proof
            .get("input_digest")
            .and_then(serde_json::Value::as_str);
        let proof_output = self
            .dry_run_proof
            .get("output_digest")
            .and_then(serde_json::Value::as_str);
        if &self.mapping_digest != expected_mapping
            || &self.dry_run_digest != expected_dry_run
            || &actual_mapping != expected_mapping
            || &actual_dry_run != expected_dry_run
            || proof_input != Some(expected_input.as_str())
            || proof_output != Some(expected_output.as_str())
        {
            return Err(WorkflowRecoveryHandlerError::DigestMismatch);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRecoveryQuarantineProof {
    pub resolution: QuarantineResolution,
    pub attempt_id: AttemptId,
    pub effect_id: EffectId,
    pub request_digest: EffectRequestDigest,
    pub evidence_reference: RecoveryEvidenceReference,
    pub output: Option<serde_json::Value>,
}

pub trait WorkflowRecoveryQuarantineVerifier: Send + Sync {
    /// Read/reconcile authoritative external evidence. This method must not mutate workflow
    /// state; the verified result is committed later in the same transaction as its audit.
    fn verify<'a>(
        &'a self,
        context: WorkflowRecoveryHandlerContext,
        attempt: StepAttemptRecord,
        resolution: QuarantineResolution,
    ) -> WorkflowRecoveryHandlerFuture<'a, WorkflowRecoveryQuarantineProof>;
}

#[derive(Clone, Debug)]
pub struct WorkflowRecoveryProviderReplayRequest {
    pub context: WorkflowRecoveryHandlerContext,
    pub source_attempt: StepAttemptRecord,
    pub effect_id: EffectId,
    pub request_digest: EffectRequestDigest,
    pub provider_idempotency_key: ProviderIdempotencyKey,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowRecoveryProviderReplayOutcome {
    Accepted {
        output: serde_json::Value,
        evidence_reference: RecoveryEvidenceReference,
    },
    RetryableNotAccepted {
        evidence_reference: RecoveryEvidenceReference,
    },
    PermanentNotAccepted {
        evidence_reference: RecoveryEvidenceReference,
    },
    Indeterminate {
        evidence_reference: RecoveryEvidenceReference,
    },
}

pub trait WorkflowRecoveryProviderReplayGateway: Send + Sync {
    /// The adapter must send the exact persisted provider idempotency key and request digest.
    /// It must return Indeterminate after timeout/lost acknowledgement unless non-acceptance is
    /// positively established. It must never silently mint a new effect identity.
    fn replay<'a>(
        &'a self,
        request: WorkflowRecoveryProviderReplayRequest,
    ) -> WorkflowRecoveryHandlerFuture<'a, WorkflowRecoveryProviderReplayOutcome>;
}

/// Narrow read port for the immutable source event and attempt records referenced by an action.
/// Adapters perform exact scope/instance predicates; callers never query by global UUID alone.
pub trait WorkflowRecoverySourceStore: Send + Sync {
    fn get_event<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        event_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowEvent>>;

    fn get_attempt<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        attempt_id: AttemptId,
    ) -> WorkflowPortFuture<'a, Option<StepAttemptRecord>>;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProjectionBindingKey {
    definition: DefinitionReference,
    handler_key: HandlerKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct MigrationBindingKey {
    from: DefinitionReference,
    to: DefinitionReference,
    handler_key: HandlerKey,
}

/// Immutable process-local executable registry. The binding key includes exact immutable
/// definition references and handler key; a deployment must refuse readiness when required
/// bindings are missing. Registration never replaces an existing binding.
#[derive(Default)]
pub struct InMemoryWorkflowRecoveryHandlerRegistry {
    projections: RwLock<HashMap<ProjectionBindingKey, WorkflowRecoveryProjectionHandler>>,
    migrations: RwLock<HashMap<MigrationBindingKey, WorkflowRecoveryMigrationHandler>>,
}

impl InMemoryWorkflowRecoveryHandlerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_projection(
        &self,
        definition: DefinitionReference,
        handler_key: HandlerKey,
        handler: WorkflowRecoveryProjectionHandler,
    ) -> Result<(), WorkflowRecoveryHandlerError> {
        definition
            .validate()
            .map_err(|_| WorkflowRecoveryHandlerError::DefinitionMismatch)?;
        let key = ProjectionBindingKey {
            definition,
            handler_key,
        };
        let mut registry = self
            .projections
            .write()
            .map_err(|_| WorkflowRecoveryHandlerError::RegistryUnavailable)?;
        if registry.contains_key(&key) {
            return Err(WorkflowRecoveryHandlerError::AlreadyRegistered);
        }
        registry.insert(key, handler);
        Ok(())
    }

    pub fn register_migration(
        &self,
        from: DefinitionReference,
        to: DefinitionReference,
        handler_key: HandlerKey,
        handler: WorkflowRecoveryMigrationHandler,
    ) -> Result<(), WorkflowRecoveryHandlerError> {
        from.validate()
            .map_err(|_| WorkflowRecoveryHandlerError::DefinitionMismatch)?;
        to.validate()
            .map_err(|_| WorkflowRecoveryHandlerError::DefinitionMismatch)?;
        if from.scope != to.scope
            || from.workflow_id != to.workflow_id
            || to.version <= from.version
        {
            return Err(WorkflowRecoveryHandlerError::DefinitionMismatch);
        }
        let key = MigrationBindingKey {
            from,
            to,
            handler_key,
        };
        let mut registry = self
            .migrations
            .write()
            .map_err(|_| WorkflowRecoveryHandlerError::RegistryUnavailable)?;
        if registry.contains_key(&key) {
            return Err(WorkflowRecoveryHandlerError::AlreadyRegistered);
        }
        registry.insert(key, handler);
        Ok(())
    }

    fn projection(
        &self,
        definition: &DefinitionReference,
        handler_key: &HandlerKey,
    ) -> Result<WorkflowRecoveryProjectionHandler, WorkflowRecoveryHandlerError> {
        self.projections
            .read()
            .map_err(|_| WorkflowRecoveryHandlerError::RegistryUnavailable)?
            .get(&ProjectionBindingKey {
                definition: definition.clone(),
                handler_key: handler_key.clone(),
            })
            .cloned()
            .ok_or(WorkflowRecoveryHandlerError::HandlerNotRegistered)
    }

    fn migration(
        &self,
        from: &DefinitionReference,
        to: &DefinitionReference,
        handler_key: &HandlerKey,
    ) -> Result<WorkflowRecoveryMigrationHandler, WorkflowRecoveryHandlerError> {
        self.migrations
            .read()
            .map_err(|_| WorkflowRecoveryHandlerError::RegistryUnavailable)?
            .get(&MigrationBindingKey {
                from: from.clone(),
                to: to.clone(),
                handler_key: handler_key.clone(),
            })
            .cloned()
            .ok_or(WorkflowRecoveryHandlerError::HandlerNotRegistered)
    }

    pub fn projection_count(&self) -> Result<usize, WorkflowRecoveryHandlerError> {
        self.projections
            .read()
            .map(|v| v.len())
            .map_err(|_| WorkflowRecoveryHandlerError::RegistryUnavailable)
    }

    pub fn migration_count(&self) -> Result<usize, WorkflowRecoveryHandlerError> {
        self.migrations
            .read()
            .map(|v| v.len())
            .map_err(|_| WorkflowRecoveryHandlerError::RegistryUnavailable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRecoveryTargetState {
    Resume,
    Fail,
}

impl WorkflowRecoveryTargetState {
    pub const fn state(self) -> WorkflowState {
        match self {
            Self::Resume => WorkflowState::Resuming,
            Self::Fail => WorkflowState::Failed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "resource", content = "identity", rename_all = "snake_case")]
pub enum WorkflowRecoveryResourceFenceSubject {
    QuarantinedAttempt(AttemptId),
    ReplayedStep(StepId),
    WorkflowDefinition,
}

impl WorkflowRecoveryResourceFenceSubject {
    /// Stable and canonical lock identity; adapters combine it with typed tenant/platform scope.
    pub fn lock_id(&self, instance_id: WorkflowInstanceId) -> String {
        match self {
            Self::QuarantinedAttempt(attempt_id) => format!(
                "operator-recovery/resource/quarantine/{}/{}",
                instance_id.0, attempt_id.0
            ),
            Self::ReplayedStep(step_id) => format!(
                "operator-recovery/resource/replay/{}/{}",
                instance_id.0,
                step_id.as_str()
            ),
            Self::WorkflowDefinition => {
                format!("operator-recovery/resource/definition/{}", instance_id.0)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowRecoveryPreparedMutation {
    ReleaseQuarantine {
        target_attempt_id: AttemptId,
        effect_id: EffectId,
        request_digest: EffectRequestDigest,
        resolution: QuarantineResolution,
        verified_output: Option<serde_json::Value>,
        evidence_reference: RecoveryEvidenceReference,
        target_state: WorkflowRecoveryTargetState,
    },
    DeterministicProjectionReplay {
        step_id: StepId,
        source_event_id: Uuid,
        projection_handler: HandlerKey,
        output: serde_json::Value,
        output_digest: EffectRequestDigest,
        evidence_reference: RecoveryEvidenceReference,
        target_state: WorkflowRecoveryTargetState,
    },
    ProviderIdempotentReplay {
        step_id: StepId,
        source_attempt_id: AttemptId,
        effect_id: EffectId,
        request_digest: EffectRequestDigest,
        provider_idempotency_key: ProviderIdempotencyKey,
        output: serde_json::Value,
        evidence_reference: RecoveryEvidenceReference,
        target_state: WorkflowRecoveryTargetState,
    },
    MigrateDefinition {
        from: DefinitionReference,
        to: DefinitionReference,
        migration_handler: HandlerKey,
        mapping_digest: EffectRequestDigest,
        dry_run_digest: EffectRequestDigest,
        migrated_input: serde_json::Value,
        migrated_output: serde_json::Value,
        evidence_reference: RecoveryEvidenceReference,
        target_state: WorkflowRecoveryTargetState,
    },
}

impl WorkflowRecoveryPreparedMutation {
    pub fn resource_fence_subject(&self) -> WorkflowRecoveryResourceFenceSubject {
        match self {
            Self::ReleaseQuarantine {
                target_attempt_id, ..
            } => WorkflowRecoveryResourceFenceSubject::QuarantinedAttempt(*target_attempt_id),
            Self::DeterministicProjectionReplay { step_id, .. }
            | Self::ProviderIdempotentReplay { step_id, .. } => {
                WorkflowRecoveryResourceFenceSubject::ReplayedStep(step_id.clone())
            }
            Self::MigrateDefinition { .. } => {
                WorkflowRecoveryResourceFenceSubject::WorkflowDefinition
            }
        }
    }

    pub fn target_state(&self) -> WorkflowRecoveryTargetState {
        match self {
            Self::ReleaseQuarantine { target_state, .. }
            | Self::DeterministicProjectionReplay { target_state, .. }
            | Self::ProviderIdempotentReplay { target_state, .. }
            | Self::MigrateDefinition { target_state, .. } => *target_state,
        }
    }

    fn event_suffix(&self) -> &'static str {
        match self {
            Self::ReleaseQuarantine { .. } => "quarantine_released",
            Self::DeterministicProjectionReplay { .. } => "projection_replayed",
            Self::ProviderIdempotentReplay { .. } => "provider_replay_accepted",
            Self::MigrateDefinition { .. } => "definition_migrated",
        }
    }

    fn evidence_reference(&self) -> &RecoveryEvidenceReference {
        match self {
            Self::ReleaseQuarantine {
                evidence_reference, ..
            }
            | Self::DeterministicProjectionReplay {
                evidence_reference, ..
            }
            | Self::ProviderIdempotentReplay {
                evidence_reference, ..
            }
            | Self::MigrateDefinition {
                evidence_reference, ..
            } => evidence_reference,
        }
    }

    fn validate_against(
        &self,
        action: &WorkflowRecoveryActionRecord,
        execution: &WorkflowRecoveryExecutionRecord,
        instance: &WorkflowInstanceRecord,
    ) -> Result<(), WorkflowRecoveryHandlerError> {
        if action.status != WorkflowRecoveryActionStatus::Approved
            || action.approved_count < action.required_approvals
            || action.observed_at_epoch_ms >= action.expires_at_epoch_ms
            || action.scope != execution.scope
            || action.instance_id != execution.instance_id
            || action.action_id != execution.action_id
            || action.policy_version != execution.policy_version
            || instance.scope != action.scope
            || instance.id != action.instance_id
            || instance.state != action.expected_state
            || instance.version != action.expected_instance_version
            || instance.run_generation != action.expected_run_generation
            || !action.operation.allowed_source_state(instance.state)
            || execution.status != WorkflowRecoveryExecutionStatus::Claimed
        {
            return Err(WorkflowRecoveryHandlerError::StaleOrUnapprovedAction);
        }
        match (&action.operation, self) {
            (
                WorkflowRecoveryOperation::ReleaseQuarantine {
                    target_attempt_id,
                    effect_id,
                    request_digest,
                    resolution,
                },
                Self::ReleaseQuarantine {
                    target_attempt_id: actual_attempt,
                    effect_id: actual_effect,
                    request_digest: actual_digest,
                    resolution: actual_resolution,
                    verified_output,
                    evidence_reference,
                    target_state,
                },
            ) if target_attempt_id == actual_attempt
                && effect_id == actual_effect
                && request_digest == actual_digest
                && resolution == actual_resolution =>
            {
                if let Some(output) = verified_output {
                    validate_payload(output, MAX_WORKFLOW_PAYLOAD_BYTES)
                        .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                }
                RecoveryEvidenceReference::parse(evidence_reference.as_str().to_owned())?;
                let expected_target = if *resolution == QuarantineResolution::PermanentlyAbandoned {
                    WorkflowRecoveryTargetState::Fail
                } else {
                    WorkflowRecoveryTargetState::Resume
                };
                if *target_state != expected_target {
                    return Err(WorkflowRecoveryHandlerError::OperationResultMismatch);
                }
            }
            (
                WorkflowRecoveryOperation::ReplayStep {
                    step_id: expected_step,
                    safety:
                        ReplaySafetyContract::DeterministicProjection {
                            source_event_id,
                            projection_handler,
                        },
                },
                Self::DeterministicProjectionReplay {
                    step_id,
                    source_event_id: actual_event,
                    projection_handler: actual_handler,
                    output,
                    output_digest,
                    evidence_reference,
                    target_state,
                    ..
                },
            ) if expected_step == step_id
                && source_event_id == actual_event
                && projection_handler == actual_handler =>
            {
                validate_payload(output, MAX_WORKFLOW_PAYLOAD_BYTES)
                    .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                if EffectRequestDigest::for_payload(output)
                    .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?
                    != *output_digest
                {
                    return Err(WorkflowRecoveryHandlerError::DigestMismatch);
                }
                RecoveryEvidenceReference::parse(evidence_reference.as_str().to_owned())?;
                if *target_state != WorkflowRecoveryTargetState::Resume {
                    return Err(WorkflowRecoveryHandlerError::OperationResultMismatch);
                }
            }
            (
                WorkflowRecoveryOperation::ReplayStep {
                    step_id: expected_step,
                    safety:
                        ReplaySafetyContract::ProviderIdempotent {
                            source_attempt_id,
                            effect_id,
                            request_digest,
                            provider_idempotency_key,
                        },
                },
                Self::ProviderIdempotentReplay {
                    step_id,
                    source_attempt_id: actual_attempt,
                    effect_id: actual_effect,
                    request_digest: actual_digest,
                    provider_idempotency_key: actual_key,
                    output,
                    evidence_reference,
                    target_state,
                    ..
                },
            ) if expected_step == step_id
                && source_attempt_id == actual_attempt
                && effect_id == actual_effect
                && request_digest == actual_digest
                && provider_idempotency_key == actual_key =>
            {
                validate_payload(output, MAX_WORKFLOW_PAYLOAD_BYTES)
                    .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                RecoveryEvidenceReference::parse(evidence_reference.as_str().to_owned())?;
                if *target_state != WorkflowRecoveryTargetState::Resume {
                    return Err(WorkflowRecoveryHandlerError::OperationResultMismatch);
                }
            }
            (
                WorkflowRecoveryOperation::MigrateDefinition {
                    from,
                    to,
                    migration_handler,
                    mapping_digest,
                    dry_run_digest,
                },
                Self::MigrateDefinition {
                    from: actual_from,
                    to: actual_to,
                    migration_handler: actual_handler,
                    mapping_digest: actual_mapping,
                    dry_run_digest: actual_dry_run,
                    migrated_input,
                    migrated_output,
                    evidence_reference,
                    target_state,
                    ..
                },
            ) if from == actual_from
                && to == actual_to
                && migration_handler == actual_handler
                && mapping_digest == actual_mapping
                && dry_run_digest == actual_dry_run
                && instance.definition == *from =>
            {
                validate_payload(migrated_input, MAX_WORKFLOW_PAYLOAD_BYTES)
                    .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                validate_payload(migrated_output, MAX_WORKFLOW_PAYLOAD_BYTES)
                    .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                RecoveryEvidenceReference::parse(evidence_reference.as_str().to_owned())?;
                if *target_state != WorkflowRecoveryTargetState::Resume {
                    return Err(WorkflowRecoveryHandlerError::OperationResultMismatch);
                }
            }
            _ => return Err(WorkflowRecoveryHandlerError::OperationResultMismatch),
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRecoveryOperationCommitCommand {
    pub action: WorkflowRecoveryActionRecord,
    pub execution: WorkflowRecoveryExecutionRecord,
    pub actor: PrincipalId,
    pub expected_instance: WorkflowInstanceRecord,
    pub mutation: WorkflowRecoveryPreparedMutation,
    pub event_id: Uuid,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    /// Stable idempotency identity for the KF04 outbox row, derived from the action+execution.
    pub outbox_idempotency_key: String,
}

impl WorkflowRecoveryOperationCommitCommand {
    pub fn validate(&self) -> Result<(), WorkflowRecoveryHandlerError> {
        self.action.validate()?;
        self.execution.validate()?;
        self.mutation
            .validate_against(&self.action, &self.execution, &self.expected_instance)?;
        let expected_outbox_key = format!(
            "workflow-recovery:{}:{}",
            self.action.action_id.0, self.execution.execution_id
        );
        let event_suffix = self.mutation.event_suffix();
        let expected_event_type = format!("workflow.recovery.{event_suffix}");
        let expected_event_payload = serde_json::json!({
            "schema": "eghil.workflow.recovery.operation.v1",
            "action_id": self.action.action_id.0,
            "execution_id": self.execution.execution_id,
            "attempt_number": self.execution.attempt_number,
            "operation": self.action.operation.kind_key(),
            "event": event_suffix,
            "resource_fence_subject": self.mutation.resource_fence_subject(),
            "target_state": self.mutation.target_state().state(),
            "evidence_reference": self.mutation.evidence_reference().as_str(),
        });
        if self.actor.0.is_nil()
            || self.actor != self.execution.worker_principal
            || self.execution.status != WorkflowRecoveryExecutionStatus::Claimed
            || self.event_id.is_nil()
            || self.event_type.as_str() != expected_event_type
            || self.event_payload != expected_event_payload
            || self.outbox_idempotency_key != expected_outbox_key
            || self.outbox_idempotency_key.len() > 512
            || !self.outbox_idempotency_key.is_ascii()
        {
            return Err(WorkflowRecoveryHandlerError::InvalidHandlerResult);
        }
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)
            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRecoveryOperationCommitReceipt {
    pub instance: WorkflowInstanceRecord,
    pub execution: WorkflowRecoveryExecutionRecord,
    pub event_id: Uuid,
    pub resource_fence_epoch: u64,
}

pub trait WorkflowRecoveryOperationCommitStore: Send + Sync {
    /// Read a previously committed receipt by its scoped execution identity. This is the
    /// recovery path when the SQL transaction committed but its acknowledgement was lost;
    /// callers must re-authenticate before disclosing the receipt.
    fn get_receipt<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        execution_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowRecoveryOperationCommitReceipt>>;

    /// This method is the sole persistence boundary for successful operations. Its PostgreSQL
    /// and MySQL implementations MUST in one SQL transaction: lock instance -> action -> current
    /// execution -> execution KF05 authority row -> resource-specific KF05 authority row -> domain
    /// attempt/projection; recheck action quorum/expiry, expected instance version/run generation,
    /// exact execution token and live execution fence; allocate/validate a distinct resource fence;
    /// mutate domain state;
    /// append workflow event; insert KF04 outbox intent; append the hash-chained recovery audit;
    /// and terminalize current execution + attempt-history rows. All rows commit or none do.
    /// No handler/network/provider call may run while this transaction is open.
    fn commit<'a>(
        &'a self,
        command: WorkflowRecoveryOperationCommitCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryOperationCommitReceipt>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowRecoveryOperationRunOutcome {
    /// Boxed: the commit receipt embeds a full instance record and an execution
    /// record, making this variant ~500 bytes against three pointer-sized
    /// siblings. Boxing keeps the enum cheap to move on the retry path, where it
    /// is returned by value.
    Committed(Box<WorkflowRecoveryOperationCommitReceipt>),
    RetryableNotAccepted(WorkflowRecoveryExecutionRecord),
    PermanentFailure(WorkflowRecoveryExecutionRecord),
    Indeterminate(WorkflowRecoveryExecutionRecord),
}

#[derive(Debug, Error)]
pub enum WorkflowRecoveryHandlerError {
    #[error(transparent)]
    Port(#[from] WorkflowPortError),
    #[error(transparent)]
    Execution(#[from] WorkflowRecoveryExecutionError),
    #[error("recovery action is not approved, has expired, or no longer matches the workflow")]
    StaleOrUnapprovedAction,
    #[error(
        "operation-specific recovery handler is not registered for the exact immutable definition"
    )]
    HandlerNotRegistered,
    #[error("recovery handler registry is unavailable")]
    RegistryUnavailable,
    #[error("recovery handler binding already exists and is immutable")]
    AlreadyRegistered,
    #[error("recovery handler result does not match the persisted operation")]
    OperationResultMismatch,
    #[error("recovery handler output is invalid or exceeds configured bounds")]
    InvalidHandlerResult,
    #[error("recovery output or migration digest differs from its approved digest")]
    DigestMismatch,
    #[error("recovery source record is missing or does not match its exact operation identity")]
    SourceRecordMismatch,
    #[error("immutable source or target workflow definition is missing or mismatched")]
    DefinitionMismatch,
}

pub struct WorkflowRecoveryOperationExecutor {
    execution: Arc<WorkflowRecoveryExecutionService>,
    instances: Arc<dyn WorkflowRepository>,
    definitions: Arc<dyn WorkflowDefinitionRegistry>,
    sources: Arc<dyn WorkflowRecoverySourceStore>,
    handlers: Arc<InMemoryWorkflowRecoveryHandlerRegistry>,
    quarantine: Arc<dyn WorkflowRecoveryQuarantineVerifier>,
    provider: Arc<dyn WorkflowRecoveryProviderReplayGateway>,
    commits: Arc<dyn WorkflowRecoveryOperationCommitStore>,
}

impl WorkflowRecoveryOperationExecutor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        execution: Arc<WorkflowRecoveryExecutionService>,
        instances: Arc<dyn WorkflowRepository>,
        definitions: Arc<dyn WorkflowDefinitionRegistry>,
        sources: Arc<dyn WorkflowRecoverySourceStore>,
        handlers: Arc<InMemoryWorkflowRecoveryHandlerRegistry>,
        quarantine: Arc<dyn WorkflowRecoveryQuarantineVerifier>,
        provider: Arc<dyn WorkflowRecoveryProviderReplayGateway>,
        commits: Arc<dyn WorkflowRecoveryOperationCommitStore>,
    ) -> Self {
        Self {
            execution,
            instances,
            definitions,
            sources,
            handlers,
            quarantine,
            provider,
            commits,
        }
    }

    /// Resolve an uncertain commit acknowledgement without re-running a provider or replay
    /// handler. The lookup is scope-qualified and the receipt is disclosed only to the exact
    /// authenticated principal/worker that owned the committed execution.
    pub async fn reconcile_commit_receipt(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        scope: &WorkflowScope,
        execution_id: Uuid,
    ) -> Result<Option<WorkflowRecoveryOperationCommitReceipt>, WorkflowRecoveryHandlerError> {
        if scope != actor.workflow_scope()
            || actor.principal_id().0.is_nil()
            || actor.worker_id().as_str().is_empty()
            || execution_id.is_nil()
        {
            return Err(WorkflowRecoveryExecutionError::WorkerContextMismatch.into());
        }
        let receipt = self.commits.get_receipt(scope, execution_id).await?;
        if let Some(receipt) = &receipt {
            if receipt.execution.scope != *scope
                || receipt.execution.execution_id != execution_id
                || receipt.execution.worker_principal != actor.principal_id()
                || receipt.execution.worker_id != *actor.worker_id()
                || receipt.execution.status != WorkflowRecoveryExecutionStatus::Completed
            {
                return Err(WorkflowRecoveryExecutionError::WorkerContextMismatch.into());
            }
        }
        Ok(receipt)
    }

    pub async fn execute(
        &self,
        actor: &dyn AuthenticatedWorkflowRecoveryWorker,
        execution: WorkflowRecoveryExecutionRecord,
    ) -> Result<WorkflowRecoveryOperationRunOutcome, WorkflowRecoveryHandlerError> {
        if execution.status != WorkflowRecoveryExecutionStatus::Claimed {
            return Err(WorkflowRecoveryHandlerError::StaleOrUnapprovedAction);
        }
        let action = self.execution.authorize_existing(actor, &execution).await?;
        action.validate()?;
        if action.status != WorkflowRecoveryActionStatus::Approved
            || action.approved_count < action.required_approvals
            || action.observed_at_epoch_ms >= action.expires_at_epoch_ms
        {
            return Err(WorkflowRecoveryHandlerError::StaleOrUnapprovedAction);
        }
        action.operation.validate(&action.scope)?;

        let instance = self
            .instances
            .get(&action.scope, action.instance_id)
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
        if instance.scope != action.scope
            || instance.id != action.instance_id
            || instance.state != action.expected_state
            || instance.version != action.expected_instance_version
            || instance.run_generation != action.expected_run_generation
        {
            return Err(WorkflowRecoveryHandlerError::StaleOrUnapprovedAction);
        }
        let context = WorkflowRecoveryHandlerContext {
            action: action.clone(),
            execution: execution.clone(),
            instance: instance.clone(),
            actor: actor.principal_id(),
        };

        let (mutation, event_suffix, evidence_reference) = match &action.operation {
            WorkflowRecoveryOperation::ReleaseQuarantine {
                target_attempt_id,
                effect_id,
                request_digest,
                resolution,
            } => {
                let attempt = self
                    .sources
                    .get_attempt(&action.scope, action.instance_id, *target_attempt_id)
                    .await?
                    .ok_or(WorkflowPortError::NotFound)?;
                validate_source_attempt(
                    &attempt,
                    &action.scope,
                    action.instance_id,
                    *target_attempt_id,
                    *effect_id,
                    request_digest,
                )?;
                if attempt.state != super::contracts::StepAttemptState::Indeterminate {
                    return Err(WorkflowRecoveryHandlerError::SourceRecordMismatch);
                }
                let proof = self
                    .quarantine
                    .verify(context.clone(), attempt, *resolution)
                    .await?;
                if proof.resolution != *resolution
                    || proof.attempt_id != *target_attempt_id
                    || proof.effect_id != *effect_id
                    || &proof.request_digest != request_digest
                {
                    return Err(WorkflowRecoveryHandlerError::SourceRecordMismatch);
                }
                if let Some(output) = &proof.output {
                    validate_payload(output, MAX_WORKFLOW_PAYLOAD_BYTES)
                        .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                }
                let target_state = if *resolution == QuarantineResolution::PermanentlyAbandoned {
                    WorkflowRecoveryTargetState::Fail
                } else {
                    WorkflowRecoveryTargetState::Resume
                };
                (
                    WorkflowRecoveryPreparedMutation::ReleaseQuarantine {
                        target_attempt_id: *target_attempt_id,
                        effect_id: *effect_id,
                        request_digest: request_digest.clone(),
                        resolution: *resolution,
                        verified_output: proof.output,
                        evidence_reference: proof.evidence_reference.clone(),
                        target_state,
                    },
                    "quarantine_released",
                    proof.evidence_reference,
                )
            }
            WorkflowRecoveryOperation::ReplayStep {
                step_id,
                safety:
                    ReplaySafetyContract::DeterministicProjection {
                        source_event_id,
                        projection_handler,
                    },
            } => {
                ensure_current_definition(&self.definitions, &instance.definition).await?;
                let source_event = self
                    .sources
                    .get_event(&action.scope, action.instance_id, *source_event_id)
                    .await?
                    .ok_or(WorkflowPortError::NotFound)?;
                if source_event.scope != action.scope
                    || source_event.instance_id != action.instance_id
                    || source_event.event_id != *source_event_id
                {
                    return Err(WorkflowRecoveryHandlerError::SourceRecordMismatch);
                }
                let handler = self
                    .handlers
                    .projection(&instance.definition, projection_handler)?;
                let result = handler(context.clone(), source_event).await?;
                result.validate()?;
                let evidence = result.evidence_reference.clone();
                (
                    WorkflowRecoveryPreparedMutation::DeterministicProjectionReplay {
                        step_id: step_id.clone(),
                        source_event_id: *source_event_id,
                        projection_handler: projection_handler.clone(),
                        output: result.output,
                        output_digest: result.output_digest,
                        evidence_reference: evidence.clone(),
                        target_state: WorkflowRecoveryTargetState::Resume,
                    },
                    "projection_replayed",
                    evidence,
                )
            }
            WorkflowRecoveryOperation::ReplayStep {
                step_id,
                safety:
                    ReplaySafetyContract::ProviderIdempotent {
                        source_attempt_id,
                        effect_id,
                        request_digest,
                        provider_idempotency_key,
                    },
            } => {
                let source_attempt = self
                    .sources
                    .get_attempt(&action.scope, action.instance_id, *source_attempt_id)
                    .await?
                    .ok_or(WorkflowPortError::NotFound)?;
                validate_source_attempt(
                    &source_attempt,
                    &action.scope,
                    action.instance_id,
                    *source_attempt_id,
                    *effect_id,
                    request_digest,
                )?;
                if source_attempt.intent.step_id != *step_id {
                    return Err(WorkflowRecoveryHandlerError::SourceRecordMismatch);
                }
                let result = self
                    .provider
                    .replay(WorkflowRecoveryProviderReplayRequest {
                        context: context.clone(),
                        source_attempt,
                        effect_id: *effect_id,
                        request_digest: request_digest.clone(),
                        provider_idempotency_key: provider_idempotency_key.clone(),
                    })
                    .await?;
                match result {
                    WorkflowRecoveryProviderReplayOutcome::Accepted {
                        output,
                        evidence_reference,
                    } => {
                        validate_payload(&output, MAX_WORKFLOW_PAYLOAD_BYTES)
                            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                        let evidence = evidence_reference.clone();
                        (
                            WorkflowRecoveryPreparedMutation::ProviderIdempotentReplay {
                                step_id: step_id.clone(),
                                source_attempt_id: *source_attempt_id,
                                effect_id: *effect_id,
                                request_digest: request_digest.clone(),
                                provider_idempotency_key: provider_idempotency_key.clone(),
                                output,
                                evidence_reference: evidence.clone(),
                                target_state: WorkflowRecoveryTargetState::Resume,
                            },
                            "provider_replay_accepted",
                            evidence,
                        )
                    }
                    WorkflowRecoveryProviderReplayOutcome::RetryableNotAccepted {
                        evidence_reference,
                    } => {
                        let updated = self
                            .execution
                            .finish(
                                actor,
                                execution,
                                WorkflowRecoveryExecutionOutcome::RetryableNotAccepted,
                                Some(evidence_reference),
                            )
                            .await?;
                        return Ok(WorkflowRecoveryOperationRunOutcome::RetryableNotAccepted(
                            updated,
                        ));
                    }
                    WorkflowRecoveryProviderReplayOutcome::PermanentNotAccepted {
                        evidence_reference,
                    } => {
                        let updated = self
                            .execution
                            .finish(
                                actor,
                                execution,
                                WorkflowRecoveryExecutionOutcome::PermanentFailure,
                                Some(evidence_reference),
                            )
                            .await?;
                        return Ok(WorkflowRecoveryOperationRunOutcome::PermanentFailure(
                            updated,
                        ));
                    }
                    WorkflowRecoveryProviderReplayOutcome::Indeterminate { evidence_reference } => {
                        let updated = self
                            .execution
                            .finish(
                                actor,
                                execution,
                                WorkflowRecoveryExecutionOutcome::Indeterminate,
                                Some(evidence_reference),
                            )
                            .await?;
                        return Ok(WorkflowRecoveryOperationRunOutcome::Indeterminate(updated));
                    }
                }
            }
            WorkflowRecoveryOperation::MigrateDefinition {
                from,
                to,
                migration_handler,
                mapping_digest,
                dry_run_digest,
            } => {
                if instance.definition != *from {
                    return Err(WorkflowRecoveryHandlerError::DefinitionMismatch);
                }
                let from_manifest = self
                    .definitions
                    .get(from)
                    .await?
                    .ok_or(WorkflowRecoveryHandlerError::DefinitionMismatch)?;
                let to_manifest = self
                    .definitions
                    .get(to)
                    .await?
                    .ok_or(WorkflowRecoveryHandlerError::DefinitionMismatch)?;
                validate_manifest_reference(from, &from_manifest)?;
                validate_manifest_reference(to, &to_manifest)?;
                let handler = self.handlers.migration(from, to, migration_handler)?;
                let result = handler(
                    context.clone(),
                    from_manifest,
                    to_manifest,
                    instance.input.clone(),
                    instance.current_output.clone(),
                )
                .await?;
                result.validate(mapping_digest, dry_run_digest)?;
                let evidence = result.evidence_reference.clone();
                (
                    WorkflowRecoveryPreparedMutation::MigrateDefinition {
                        from: from.clone(),
                        to: to.clone(),
                        migration_handler: migration_handler.clone(),
                        mapping_digest: result.mapping_digest,
                        dry_run_digest: result.dry_run_digest,
                        migrated_input: result.input,
                        migrated_output: result.output,
                        evidence_reference: evidence.clone(),
                        target_state: WorkflowRecoveryTargetState::Resume,
                    },
                    "definition_migrated",
                    evidence,
                )
            }
        };

        let mut event_payload = serde_json::json!({
            "schema": "eghil.workflow.recovery.operation.v1",
            "action_id": action.action_id.0,
            "execution_id": execution.execution_id,
            "attempt_number": execution.attempt_number,
            "operation": action.operation.kind_key(),
            "event": event_suffix,
            "resource_fence_subject": mutation.resource_fence_subject(),
            "target_state": mutation.target_state().state(),
        });
        if let Some(object) = event_payload.as_object_mut() {
            object.insert(
                "evidence_reference".into(),
                serde_json::Value::String(evidence_reference.as_str().to_owned()),
            );
        }
        let command = WorkflowRecoveryOperationCommitCommand {
            action: action.clone(),
            execution: execution.clone(),
            actor: actor.principal_id(),
            expected_instance: instance,
            mutation,
            event_id: Uuid::now_v7(),
            event_type: WorkflowEventType::parse(format!("workflow.recovery.{event_suffix}"))
                .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?,
            event_payload,
            outbox_idempotency_key: format!(
                "workflow-recovery:{}:{}",
                action.action_id.0, execution.execution_id
            ),
        };
        command.validate()?;
        let receipt = self.commits.commit(command).await?;
        Ok(WorkflowRecoveryOperationRunOutcome::Committed(Box::new(
            receipt,
        )))
    }
}

fn validate_source_attempt(
    attempt: &StepAttemptRecord,
    scope: &WorkflowScope,
    instance_id: WorkflowInstanceId,
    attempt_id: AttemptId,
    effect_id: EffectId,
    request_digest: &EffectRequestDigest,
) -> Result<(), WorkflowRecoveryHandlerError> {
    attempt
        .intent
        .validate()
        .map_err(|_| WorkflowRecoveryHandlerError::SourceRecordMismatch)?;
    if attempt.intent.scope != *scope
        || attempt.intent.instance_id != instance_id
        || attempt.intent.attempt_id != attempt_id
        || attempt.intent.effect_id != effect_id
        || &attempt.intent.request_digest != request_digest
    {
        return Err(WorkflowRecoveryHandlerError::SourceRecordMismatch);
    }
    Ok(())
}

async fn ensure_current_definition(
    definitions: &Arc<dyn WorkflowDefinitionRegistry>,
    reference: &DefinitionReference,
) -> Result<(), WorkflowRecoveryHandlerError> {
    let manifest = definitions
        .get(reference)
        .await?
        .ok_or(WorkflowRecoveryHandlerError::DefinitionMismatch)?;
    validate_manifest_reference(reference, &manifest)
}

fn validate_manifest_reference(
    reference: &DefinitionReference,
    manifest: &WorkflowDefinitionManifest,
) -> Result<(), WorkflowRecoveryHandlerError> {
    manifest
        .validate()
        .map_err(|_| WorkflowRecoveryHandlerError::DefinitionMismatch)?;
    if manifest.workflow_id != reference.workflow_id || manifest.version != reference.version {
        return Err(WorkflowRecoveryHandlerError::DefinitionMismatch);
    }
    let computed_reference = manifest
        .reference(reference.scope.clone())
        .map_err(|_| WorkflowRecoveryHandlerError::DefinitionMismatch)?;
    if computed_reference != *reference {
        return Err(WorkflowRecoveryHandlerError::DefinitionMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(version: u64, digest: &str) -> DefinitionReference {
        use super::super::contracts::{DefinitionDigest, DefinitionVersion, WorkflowId};
        DefinitionReference {
            scope: WorkflowScope::Platform,
            workflow_id: WorkflowId::parse("orders").unwrap(),
            version: DefinitionVersion::new(version).unwrap(),
            digest: DefinitionDigest::parse(digest).unwrap(),
        }
    }

    fn projection_handler() -> WorkflowRecoveryProjectionHandler {
        Arc::new(|_context, event| {
            Box::pin(async move {
                let output = serde_json::json!({"source_event": event.event_id});
                let output_digest = EffectRequestDigest::for_payload(&output)
                    .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                Ok(WorkflowRecoveryProjectionResult {
                    output,
                    output_digest,
                    evidence_reference: RecoveryEvidenceReference::parse(
                        "evidence://tests/projection-replay",
                    )?,
                })
            })
        })
    }

    #[test]
    fn projection_handler_is_bound_to_exact_immutable_definition() {
        let registry = InMemoryWorkflowRecoveryHandlerRegistry::new();
        let def_v1 = definition(1, &"a".repeat(64));
        let handler_key = HandlerKey::parse("projection.orders").unwrap();
        registry
            .register_projection(def_v1.clone(), handler_key.clone(), projection_handler())
            .unwrap();
        assert!(registry.projection(&def_v1, &handler_key).is_ok());
        assert!(matches!(
            registry.projection(&definition(2, &"b".repeat(64)), &handler_key),
            Err(WorkflowRecoveryHandlerError::HandlerNotRegistered)
        ));
        assert!(matches!(
            registry.register_projection(def_v1, handler_key, projection_handler()),
            Err(WorkflowRecoveryHandlerError::AlreadyRegistered)
        ));
    }

    #[test]
    fn migration_binding_requires_forward_same_workflow_versions() {
        let registry = InMemoryWorkflowRecoveryHandlerRegistry::new();
        let from = definition(2, &"a".repeat(64));
        let to = definition(3, &"b".repeat(64));
        let handler_key = HandlerKey::parse("migration.orders").unwrap();
        let handler: WorkflowRecoveryMigrationHandler =
            Arc::new(|_context, _from, _to, input, output| {
                Box::pin(async move {
                    let input_digest = EffectRequestDigest::for_payload(&input)
                        .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                    let output_digest = EffectRequestDigest::for_payload(&output)
                        .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?;
                    let dry_run_proof = serde_json::json!({
                        "input_digest": input_digest.as_str(),
                        "output_digest": output_digest.as_str(),
                    });
                    Ok(WorkflowRecoveryMigrationResult {
                        input,
                        output,
                        mapping_proof: serde_json::json!({"mapping":"v2"}),
                        mapping_digest: EffectRequestDigest::for_payload(
                            &serde_json::json!({"mapping":"v2"}),
                        )
                        .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?,
                        dry_run_digest: EffectRequestDigest::for_payload(&dry_run_proof)
                            .map_err(|_| WorkflowRecoveryHandlerError::InvalidHandlerResult)?,
                        dry_run_proof,
                        evidence_reference: RecoveryEvidenceReference::parse(
                            "evidence://tests/migration",
                        )?,
                    })
                })
            });
        registry
            .register_migration(from.clone(), to.clone(), handler_key.clone(), handler)
            .unwrap();
        assert!(registry.migration(&from, &to, &handler_key).is_ok());
        assert!(registry
            .register_migration(
                to,
                from,
                handler_key,
                Arc::new(|_, _, _, _, _| {
                    Box::pin(async { Err(WorkflowRecoveryHandlerError::DefinitionMismatch) })
                })
            )
            .is_err());
    }

    #[test]
    fn migration_result_must_match_the_approved_mapping_and_dry_run_proofs() {
        let mapping_proof = serde_json::json!({"from": 2, "to": 3, "fields": ["a", "b"]});
        let input = serde_json::json!({"a": 1});
        let output = serde_json::json!({"b": 1});
        let input_digest = EffectRequestDigest::for_payload(&input).unwrap();
        let output_digest = EffectRequestDigest::for_payload(&output).unwrap();
        let dry_run_proof = serde_json::json!({
            "input_digest": input_digest.as_str(),
            "output_digest": output_digest.as_str(),
        });
        let mapping_digest = EffectRequestDigest::for_payload(&mapping_proof).unwrap();
        let dry_run_digest = EffectRequestDigest::for_payload(&dry_run_proof).unwrap();
        let result = WorkflowRecoveryMigrationResult {
            input,
            output,
            mapping_proof: mapping_proof.clone(),
            mapping_digest: mapping_digest.clone(),
            dry_run_proof: dry_run_proof.clone(),
            dry_run_digest: dry_run_digest.clone(),
            evidence_reference: RecoveryEvidenceReference::parse(
                "evidence://tests/migration-proof",
            )
            .unwrap(),
        };
        assert!(result.validate(&mapping_digest, &dry_run_digest).is_ok());

        let mut tampered = result;
        tampered.mapping_proof = serde_json::json!({"from": 2, "to": 3, "fields": ["a", "c"]});
        assert!(matches!(
            tampered.validate(&mapping_digest, &dry_run_digest),
            Err(WorkflowRecoveryHandlerError::DigestMismatch)
        ));

        let mut data_tampered = WorkflowRecoveryMigrationResult {
            input: serde_json::json!({"a": 999}),
            output: serde_json::json!({"b": 1}),
            mapping_proof: serde_json::json!({"from": 2, "to": 3, "fields": ["a", "b"]}),
            mapping_digest: mapping_digest.clone(),
            dry_run_proof: dry_run_proof.clone(),
            dry_run_digest: dry_run_digest.clone(),
            evidence_reference: RecoveryEvidenceReference::parse(
                "evidence://tests/migration-proof",
            )
            .unwrap(),
        };
        assert!(matches!(
            data_tampered.validate(&mapping_digest, &dry_run_digest),
            Err(WorkflowRecoveryHandlerError::DigestMismatch)
        ));
        data_tampered.input = serde_json::json!({"a": 1});
        data_tampered.output = serde_json::json!({"b": 999});
        assert!(matches!(
            data_tampered.validate(&mapping_digest, &dry_run_digest),
            Err(WorkflowRecoveryHandlerError::DigestMismatch)
        ));
    }

    #[test]
    fn definition_manifest_is_verified_against_exact_content_digest() {
        use super::super::contracts::{
            DefinitionCompatibility, DefinitionVersion, RetryPolicy, WorkflowId,
            WorkflowStepManifest,
        };
        let manifest = WorkflowDefinitionManifest {
            workflow_id: WorkflowId::parse("orders").unwrap(),
            version: DefinitionVersion::new(4).unwrap(),
            schema_version: 1,
            canonicalization_version: 1,
            compatibility: DefinitionCompatibility::Isolated,
            max_runtime_ms: 60_000,
            max_parallel_steps: 1,
            input_schema: None,
            output_schema: None,
            steps: vec![WorkflowStepManifest {
                step_id: StepId::parse("recover").unwrap(),
                ordinal: 0,
                handler_key: HandlerKey::parse("orders.recover.v4").unwrap(),
                compensation_handler_key: None,
                dependencies: vec![],
                timeout_ms: 10_000,
                retry_policy: RetryPolicy::default(),
            }],
        };
        let reference = manifest.reference(WorkflowScope::Platform).unwrap();
        assert!(validate_manifest_reference(&reference, &manifest).is_ok());
        let mut tampered = reference;
        tampered.digest = super::super::contracts::DefinitionDigest::parse("0".repeat(64)).unwrap();
        assert!(matches!(
            validate_manifest_reference(&tampered, &manifest),
            Err(WorkflowRecoveryHandlerError::DefinitionMismatch)
        ));
    }

    #[test]
    fn resource_fence_subjects_are_stable_and_distinct() {
        let instance = WorkflowInstanceId(Uuid::from_u128(10));
        let attempt = WorkflowRecoveryResourceFenceSubject::QuarantinedAttempt(AttemptId(
            Uuid::from_u128(11),
        ));
        let step = WorkflowRecoveryResourceFenceSubject::ReplayedStep(
            StepId::parse("capture-payment").unwrap(),
        );
        let definition = WorkflowRecoveryResourceFenceSubject::WorkflowDefinition;
        assert_eq!(attempt.lock_id(instance), attempt.lock_id(instance));
        assert_ne!(attempt.lock_id(instance), step.lock_id(instance));
        assert_ne!(step.lock_id(instance), definition.lock_id(instance));
    }
}
