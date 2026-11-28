//! Shared deterministic domain-mutation preparation for KF13.01 recovery commits.
//!
//! SQL adapters call this only after locking and validating the authoritative rows.  It does
//! not perform I/O; all returned records must be persisted in the caller's transaction.
use platform_services::workflows::{
    AttemptId, EffectId, EffectRequestDigest, OutcomeCertainty, StepAttemptRecord,
    StepAttemptState, WorkflowCheckpointRecord, WorkflowInstanceRecord,
    WorkflowRecoveryOperationCommitCommand, WorkflowRecoveryPreparedMutation,
    WorkflowRecoveryTargetState,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug)]
pub(crate) struct PreparedRecoveryMutation {
    pub instance: WorkflowInstanceRecord,
    pub attempt: Option<(AttemptId, StepAttemptRecord)>,
    pub checkpoint: Option<WorkflowCheckpointRecord>,
}

pub(crate) fn command_digest(
    command: &WorkflowRecoveryOperationCommitCommand,
) -> Result<String, platform_services::workflows::WorkflowPortError> {
    let mutation = match &command.mutation {
        WorkflowRecoveryPreparedMutation::ReleaseQuarantine {
            target_attempt_id,
            effect_id,
            request_digest,
            resolution,
            verified_output,
            evidence_reference,
            target_state,
        } => serde_json::json!({
            "kind":"release_quarantine","target_attempt_id":target_attempt_id,"effect_id":effect_id,
            "request_digest":request_digest,"resolution":resolution,"verified_output":verified_output,
            "evidence_reference":evidence_reference,"target_state":target_state,
        }),
        WorkflowRecoveryPreparedMutation::DeterministicProjectionReplay {
            step_id,
            source_event_id,
            projection_handler,
            output,
            output_digest,
            evidence_reference,
            target_state,
        } => serde_json::json!({
            "kind":"deterministic_projection_replay","step_id":step_id,"source_event_id":source_event_id,
            "projection_handler":projection_handler,"output":output,"output_digest":output_digest,
            "evidence_reference":evidence_reference,"target_state":target_state,
        }),
        WorkflowRecoveryPreparedMutation::ProviderIdempotentReplay {
            step_id,
            source_attempt_id,
            effect_id,
            request_digest,
            provider_idempotency_key,
            output,
            evidence_reference,
            target_state,
        } => serde_json::json!({
            "kind":"provider_idempotent_replay","step_id":step_id,"source_attempt_id":source_attempt_id,
            "effect_id":effect_id,"request_digest":request_digest,"provider_idempotency_key":provider_idempotency_key.as_str(),
            "output":output,"evidence_reference":evidence_reference,"target_state":target_state,
        }),
        WorkflowRecoveryPreparedMutation::MigrateDefinition {
            from,
            to,
            migration_handler,
            mapping_digest,
            dry_run_digest,
            migrated_input,
            migrated_output,
            evidence_reference,
            target_state,
        } => serde_json::json!({
            "kind":"migrate_definition","from":from,"to":to,"migration_handler":migration_handler,
            "mapping_digest":mapping_digest,"dry_run_digest":dry_run_digest,"migrated_input":migrated_input,
            "migrated_output":migrated_output,"evidence_reference":evidence_reference,"target_state":target_state,
        }),
    };
    let stable = serde_json::json!({
        "schema": "kelson.workflow.recovery.commit-command.v1",
        "action": &command.action,
        "execution": &command.execution,
        "actor": &command.actor,
        "expected_instance": &command.expected_instance,
        "mutation": mutation,
        "event_id": &command.event_id,
        "event_type": &command.event_type,
        "event_payload": &command.event_payload,
        "outbox_idempotency_key": &command.outbox_idempotency_key,
    });
    let bytes = serde_json::to_vec(&stable).map_err(|error| {
        platform_services::workflows::WorkflowPortError::Adapter(format!(
            "recovery command digest serialization: {error}"
        ))
    })?;
    let digest = Sha256::digest(bytes);
    let mut result = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        write!(&mut result, "{byte:02x}").map_err(|error| {
            platform_services::workflows::WorkflowPortError::Adapter(format!(
                "recovery command digest formatting: {error}"
            ))
        })?;
    }
    Ok(result)
}

pub(crate) fn prepare_mutation(
    command: &WorkflowRecoveryOperationCommitCommand,
    mut instance: WorkflowInstanceRecord,
    source_attempt: Option<StepAttemptRecord>,
    now_ms: u64,
) -> Result<PreparedRecoveryMutation, platform_services::workflows::WorkflowPortError> {
    let mut updated_attempt = None;
    let mut checkpoint = None;
    match &command.mutation {
        WorkflowRecoveryPreparedMutation::ReleaseQuarantine {
            target_attempt_id,
            effect_id,
            request_digest,
            resolution,
            verified_output,
            ..
        } => {
            let mut attempt =
                source_attempt.ok_or(platform_services::workflows::WorkflowPortError::NotFound)?;
            if attempt.intent.attempt_id != *target_attempt_id
                || attempt.intent.effect_id != *effect_id
                || attempt.intent.request_digest != *request_digest
                || attempt.intent.scope != command.action.scope
                || attempt.intent.instance_id != command.action.instance_id
                || attempt.intent.run_generation != instance.run_generation
                || attempt.state != StepAttemptState::Indeterminate
            {
                return Err(platform_services::workflows::WorkflowPortError::VersionConflict);
            }
            match resolution {
                platform_services::workflows::QuarantineResolution::ConfirmedSucceeded => {
                    let output = verified_output.clone().ok_or(
                        platform_services::workflows::WorkflowPortError::IllegalTransition,
                    )?;
                    attempt.state = StepAttemptState::Succeeded;
                    attempt.certainty = Some(OutcomeCertainty::Accepted);
                    attempt.output = Some(output.clone());
                    instance.current_output = output.clone();
                    instance.current_step = Some(attempt.intent.step_id.clone());
                    checkpoint = Some(WorkflowCheckpointRecord {
                        scope: instance.scope.clone(),
                        instance_id: instance.id,
                        run_generation: instance.run_generation,
                        step_id: attempt.intent.step_id.clone(),
                        attempt_id: attempt.intent.attempt_id,
                        effect_id: attempt.intent.effect_id,
                        output_sha256: EffectRequestDigest::for_payload(&output)
                            .map_err(|e| {
                                platform_services::workflows::WorkflowPortError::Adapter(
                                    e.to_string(),
                                )
                            })?
                            .as_str()
                            .to_owned(),
                        output,
                        completed_at_epoch_ms: now_ms,
                    });
                }
                platform_services::workflows::QuarantineResolution::ConfirmedNotAccepted => {
                    if verified_output.is_some() {
                        return Err(
                            platform_services::workflows::WorkflowPortError::IllegalTransition,
                        );
                    }
                    attempt.state = StepAttemptState::RetryableFailure;
                    attempt.certainty = Some(OutcomeCertainty::NotAccepted);
                    attempt.output = None;
                }
                platform_services::workflows::QuarantineResolution::PermanentlyAbandoned => {
                    if verified_output.is_some() {
                        return Err(
                            platform_services::workflows::WorkflowPortError::IllegalTransition,
                        );
                    }
                    attempt.state = StepAttemptState::PermanentFailure;
                    attempt.certainty = Some(OutcomeCertainty::NotAccepted);
                    attempt.output = None;
                }
            }
            attempt.finished_at_epoch_ms = Some(now_ms);
            updated_attempt = Some((*target_attempt_id, attempt));
        }
        WorkflowRecoveryPreparedMutation::DeterministicProjectionReplay {
            step_id,
            output,
            output_digest,
            ..
        } => {
            let actual = EffectRequestDigest::for_payload(output).map_err(|e| {
                platform_services::workflows::WorkflowPortError::Adapter(e.to_string())
            })?;
            if actual != *output_digest {
                return Err(platform_services::workflows::WorkflowPortError::IdempotencyConflict);
            }
            let bytes = format!(
                "kf13.projection-replay.v1|{}|{}|{}|{}",
                instance.id.0,
                instance.run_generation.get(),
                step_id.as_str(),
                command.execution.execution_id
            );
            let attempt_id = AttemptId(Uuid::new_v5(&Uuid::NAMESPACE_OID, bytes.as_bytes()));
            let effect_id = EffectId(Uuid::new_v5(
                &Uuid::NAMESPACE_OID,
                format!("{bytes}|effect").as_bytes(),
            ));
            checkpoint = Some(WorkflowCheckpointRecord {
                scope: instance.scope.clone(),
                instance_id: instance.id,
                run_generation: instance.run_generation,
                step_id: step_id.clone(),
                attempt_id,
                effect_id,
                output: output.clone(),
                output_sha256: output_digest.as_str().to_owned(),
                completed_at_epoch_ms: now_ms,
            });
            instance.current_output = output.clone();
            instance.current_step = Some(step_id.clone());
        }
        WorkflowRecoveryPreparedMutation::ProviderIdempotentReplay {
            step_id,
            source_attempt_id,
            effect_id,
            request_digest,
            output,
            ..
        } => {
            let mut attempt =
                source_attempt.ok_or(platform_services::workflows::WorkflowPortError::NotFound)?;
            if attempt.intent.attempt_id != *source_attempt_id
                || attempt.intent.effect_id != *effect_id
                || attempt.intent.request_digest != *request_digest
                || attempt.intent.step_id != *step_id
                || attempt.intent.scope != command.action.scope
                || attempt.intent.instance_id != command.action.instance_id
                || attempt.intent.run_generation != instance.run_generation
            {
                return Err(platform_services::workflows::WorkflowPortError::IdempotencyConflict);
            }
            if !matches!(
                attempt.state,
                StepAttemptState::Indeterminate | StepAttemptState::RetryableFailure
            ) {
                return Err(platform_services::workflows::WorkflowPortError::IllegalTransition);
            }
            attempt.state = StepAttemptState::Succeeded;
            attempt.certainty = Some(OutcomeCertainty::Accepted);
            attempt.output = Some(output.clone());
            attempt.finished_at_epoch_ms = Some(now_ms);
            checkpoint = Some(WorkflowCheckpointRecord {
                scope: instance.scope.clone(),
                instance_id: instance.id,
                run_generation: instance.run_generation,
                step_id: step_id.clone(),
                attempt_id: attempt.intent.attempt_id,
                effect_id: attempt.intent.effect_id,
                output: output.clone(),
                output_sha256: EffectRequestDigest::for_payload(output)
                    .map_err(|e| {
                        platform_services::workflows::WorkflowPortError::Adapter(e.to_string())
                    })?
                    .as_str()
                    .to_owned(),
                completed_at_epoch_ms: now_ms,
            });
            instance.current_output = output.clone();
            instance.current_step = Some(step_id.clone());
            updated_attempt = Some((*source_attempt_id, attempt));
        }
        WorkflowRecoveryPreparedMutation::MigrateDefinition {
            to,
            migrated_input,
            migrated_output,
            ..
        } => {
            if instance.definition != command.expected_instance.definition {
                return Err(platform_services::workflows::WorkflowPortError::VersionConflict);
            }
            to.validate().map_err(|e| {
                platform_services::workflows::WorkflowPortError::Adapter(e.to_string())
            })?;
            if to.scope != instance.scope {
                return Err(platform_services::workflows::WorkflowPortError::ScopeMismatch);
            }
            instance.definition = to.clone();
            instance.input = migrated_input.clone();
            instance.current_output = migrated_output.clone();
        }
    }
    let target_state: WorkflowRecoveryTargetState = command.mutation.target_state();
    instance.state = target_state.state();
    instance.version = instance.version.next().ok_or_else(|| {
        platform_services::workflows::WorkflowPortError::Adapter(
            "workflow instance version overflow".into(),
        )
    })?;
    instance.updated_at_epoch_ms = now_ms;
    Ok(PreparedRecoveryMutation {
        instance,
        attempt: updated_attempt,
        checkpoint,
    })
}

pub(crate) fn receipt_payload(
    instance: &WorkflowInstanceRecord,
    execution: &platform_services::workflows::WorkflowRecoveryExecutionRecord,
    event_id: Uuid,
    resource_fence_epoch: u64,
) -> Result<serde_json::Value, platform_services::workflows::WorkflowPortError> {
    serde_json::to_value(serde_json::json!({
        "instance": instance,
        "execution": execution,
        "event_id": event_id,
        "resource_fence_epoch": resource_fence_epoch,
    }))
    .map_err(|e| {
        platform_services::workflows::WorkflowPortError::Adapter(format!(
            "recovery receipt serialization: {e}"
        ))
    })
}
