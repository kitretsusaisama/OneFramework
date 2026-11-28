//! Atomic KF13.01 recovery-operation commit (PostgreSQL).
use super::*;
use crate::database::recovery_commit::{command_digest, prepare_mutation, receipt_payload};
use platform_services::workflows::{
    EventSequence, InstanceVersion, StepAttemptRecord, WorkflowCheckpointRecord, WorkflowEvent,
    WorkflowRecoveryExecutionOutcome, WorkflowRecoveryExecutionStatus,
    WorkflowRecoveryOperationCommitCommand, WorkflowRecoveryOperationCommitReceipt,
    WorkflowRecoveryOperationCommitStore,
};
use std::time::Duration;

fn receipt_from_payload(
    payload: serde_json::Value,
) -> Result<WorkflowRecoveryOperationCommitReceipt, WorkflowPortError> {
    let instance = serde_json::from_value(
        payload
            .get("instance")
            .cloned()
            .ok_or(WorkflowPortError::IdempotencyConflict)?,
    )
    .map_err(json_error)?;
    let execution = serde_json::from_value(
        payload
            .get("execution")
            .cloned()
            .ok_or(WorkflowPortError::IdempotencyConflict)?,
    )
    .map_err(json_error)?;
    let event_id = payload
        .get("event_id")
        .and_then(serde_json::Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or(WorkflowPortError::IdempotencyConflict)?;
    let resource_fence_epoch = payload
        .get("resource_fence_epoch")
        .and_then(serde_json::Value::as_u64)
        .ok_or(WorkflowPortError::IdempotencyConflict)?;
    Ok(WorkflowRecoveryOperationCommitReceipt {
        instance,
        execution,
        event_id,
        resource_fence_epoch,
    })
}

async fn load_attempt_for_update(
    tx: &mut Transaction<'_, Postgres>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    instance_id: Uuid,
    attempt_id: Uuid,
) -> Result<StepAttemptRecord, WorkflowPortError> {
    let payload: serde_json::Value = sqlx::query_scalar(
        "SELECT record_payload FROM platform_workflow_step_attempts
         WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND attempt_id=$4 FOR UPDATE",
    ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).bind(attempt_id)
     .fetch_optional(&mut **tx).await.map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery attempt lock: {e}")))?
     .ok_or(WorkflowPortError::NotFound)?;
    serde_json::from_value(payload).map_err(json_error)
}

async fn persist_attempt(
    tx: &mut Transaction<'_, Postgres>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    attempt_id: Uuid,
    attempt: &StepAttemptRecord,
    now: u64,
) -> Result<(), WorkflowPortError> {
    let payload = serde_json::to_value(attempt).map_err(json_error)?;
    let state = match attempt.state {
        platform_services::workflows::StepAttemptState::Intent => "intent",
        platform_services::workflows::StepAttemptState::Running => "running",
        platform_services::workflows::StepAttemptState::Succeeded => "succeeded",
        platform_services::workflows::StepAttemptState::RetryableFailure => "retryable_failure",
        platform_services::workflows::StepAttemptState::PermanentFailure => "permanent_failure",
        platform_services::workflows::StepAttemptState::Indeterminate => "indeterminate",
    };
    let result = sqlx::query(
        "UPDATE platform_workflow_step_attempts SET state=$1,record_payload=$2,
         finished_at=to_timestamp($3::double precision/1000.0)
         WHERE scope_kind=$4 AND tenant_scope_id=$5 AND instance_id=$6 AND attempt_id=$7",
    )
    .bind(state)
    .bind(payload)
    .bind(db_i64(now, "recovery attempt completion")?)
    .bind(cols.kind)
    .bind(cols.tenant_scope_id)
    .bind(attempt.intent.instance_id.0)
    .bind(attempt_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery attempt update: {e}")))?;
    if result.rows_affected() != 1 {
        return Err(WorkflowPortError::NotFound);
    }
    Ok(())
}

async fn persist_checkpoint(
    tx: &mut Transaction<'_, Postgres>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    checkpoint: &WorkflowCheckpointRecord,
) -> Result<(), WorkflowPortError> {
    let payload = serde_json::to_value(checkpoint).map_err(json_error)?;
    let result = sqlx::query(
        "INSERT INTO platform_workflow_checkpoints
         (scope_kind,tenant_id,tenant_scope_id,instance_id,run_generation,step_id,attempt_id,effect_id,output_payload,output_sha256,record_payload,completed_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,to_timestamp($12::double precision/1000.0))
         ON CONFLICT (scope_kind,tenant_scope_id,instance_id,run_generation,step_id) DO UPDATE
         SET attempt_id=EXCLUDED.attempt_id,effect_id=EXCLUDED.effect_id,output_payload=EXCLUDED.output_payload,
             output_sha256=EXCLUDED.output_sha256,record_payload=EXCLUDED.record_payload,completed_at=EXCLUDED.completed_at
         WHERE platform_workflow_checkpoints.effect_id=EXCLUDED.effect_id",
    ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(checkpoint.instance_id.0)
     .bind(db_i64(checkpoint.run_generation.get(),"checkpoint generation")?).bind(checkpoint.step_id.as_str())
     .bind(checkpoint.attempt_id.0).bind(checkpoint.effect_id.0).bind(&checkpoint.output)
     .bind(&checkpoint.output_sha256).bind(payload).bind(db_i64(checkpoint.completed_at_epoch_ms,"checkpoint time")?)
     .execute(&mut **tx).await.map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery checkpoint upsert: {e}")))?;
    if result.rows_affected() != 1 {
        return Err(WorkflowPortError::IdempotencyConflict);
    }
    Ok(())
}

impl WorkflowRecoveryOperationCommitStore for PgWorkflowStorage {
    fn get_receipt<'a>(
        &'a self,
        scope: &'a platform_services::workflows::WorkflowScope,
        execution_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowRecoveryOperationCommitReceipt>> {
        Box::pin(async move {
            if execution_id.is_nil() {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("PostgreSQL recovery receipt lookup begin: {e}"))
            })?;
            PgWorkflowStorage::set_tenant_context(&mut tx, scope).await?;
            let payload: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT receipt_payload FROM platform_workflow_recovery_operation_commits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND execution_id=$3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(execution_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("PostgreSQL recovery receipt lookup: {e}"))
            })?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "PostgreSQL recovery receipt lookup commit: {e}"
                ))
            })?;
            payload.map(receipt_from_payload).transpose()
        })
    }

    fn commit<'a>(
        &'a self,
        command: WorkflowRecoveryOperationCommitCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryOperationCommitReceipt> {
        Box::pin(async move {
            command.validate().map_err(|e| {
                WorkflowPortError::Adapter(format!("invalid recovery commit command: {e}"))
            })?;
            let digest = command_digest(&command)?;
            let cols = self.columns(&command.action.scope)?;
            let mut tx = self.pool.begin().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("PostgreSQL recovery commit begin: {e}"))
            })?;
            PgWorkflowStorage::set_tenant_context(&mut tx, &command.action.scope).await?;

            // Global lock order: workflow instance -> approved action -> execution projection ->
            // execution authority -> distinct operation-resource authority -> attempt/checkpoint.
            let instance_payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(command.action.instance_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("PostgreSQL recovery instance lock: {e}"))
            })?
            .ok_or(WorkflowPortError::NotFound)?;
            let instance: platform_services::workflows::WorkflowInstanceRecord =
                serde_json::from_value(instance_payload).map_err(json_error)?;
            let _locked_action = fetch_action_tx(
                &mut tx,
                cols,
                command.action.instance_id.0,
                Some(command.action.action_id.0),
                None,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
            let prior_execution = fetch_execution_tx(
                &mut tx,
                cols,
                command.action.instance_id.0,
                command.action.action_id,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;

            // Idempotent acknowledgement recovery is checked before live-claim validation: a client
            // that lost the COMMIT response can retrieve the exact receipt after the claim is closed.
            let prior: Option<(String, serde_json::Value)> = sqlx::query_as(
                "SELECT command_digest,receipt_payload FROM platform_workflow_recovery_operation_commits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND execution_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.execution.execution_id)
             .fetch_optional(&mut *tx).await.map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery commit idempotency read: {e}")))?;
            if let Some((prior_digest, payload)) = prior {
                if prior_digest != digest {
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                let receipt = receipt_from_payload(payload)?;
                if receipt.execution.execution_id != command.execution.execution_id
                    || receipt.execution.action_id != command.action.action_id
                    || receipt.instance.id != command.action.instance_id
                {
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                tx.commit().await.map_err(|e| {
                    WorkflowPortError::Adapter(format!(
                        "PostgreSQL recovery idempotent commit acknowledgement: {e}"
                    ))
                })?;
                return Ok(receipt);
            }

            let action = lock_and_validate_recovery_action_tx(
                &mut tx,
                cols,
                &command.action.scope,
                command.action.instance_id,
                command.action.action_id,
            )
            .await?;
            let current = fetch_execution_tx(
                &mut tx,
                cols,
                command.action.instance_id.0,
                command.action.action_id,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
            if current != command.execution
                || prior_execution != command.execution
                || current.status != WorkflowRecoveryExecutionStatus::Claimed
                || current.worker_principal != command.actor
                || current.scope != command.action.scope
                || current.action_id != action.action_id
                || current.instance_id != action.instance_id
                || current.policy_version != action.policy_version
                || instance != command.expected_instance
            {
                return Err(WorkflowPortError::LeaseLost);
            }
            let now = PgWorkflowStorage::db_now_ms(&mut tx).await?;
            if now >= current.lease_expires_at_epoch_ms {
                return Err(WorkflowPortError::LeaseLost);
            }

            let db_scope = recovery_coordination_scope(&command.action.scope)?;
            let execution_lock =
                recovery_execution_lock_id(current.instance_id.0, current.action_id);
            let execution_token = execution_token(current.fence_epoch)?;
            PgFencingAuthority::check_and_advance_resource_fence(
                &mut tx,
                &db_scope,
                &execution_lock,
                &execution_lock,
                execution_token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("PostgreSQL recovery execution fencing: {e}"))
            })?;
            let resource_key = command
                .mutation
                .resource_fence_subject()
                .lock_id(current.instance_id);
            let resource_lock = format!("operator-recovery-operation-resource:{}", resource_key);
            let remaining_ms = current.lease_expires_at_epoch_ms.saturating_sub(now);
            if remaining_ms < 1_000 {
                return Err(WorkflowPortError::LeaseLost);
            }
            let resource_token = PgFencingAuthority::allocate_in_transaction(
                &mut tx,
                &db_scope,
                &resource_lock,
                Duration::from_millis(remaining_ms.min(30_000)),
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "PostgreSQL recovery resource fence allocation: {e}"
                ))
            })?
            .ok_or(WorkflowPortError::LeaseHeld)?;
            PgFencingAuthority::check_and_advance_resource_fence(
                &mut tx,
                &db_scope,
                &resource_lock,
                &resource_key,
                resource_token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "PostgreSQL recovery resource fence validation: {e}"
                ))
            })?;

            // The source attempt is locked only after both fencing authorities are held.
            let source_attempt_id = match &command.mutation {
                platform_services::workflows::WorkflowRecoveryPreparedMutation::ReleaseQuarantine { target_attempt_id, .. } => Some(target_attempt_id.0),
                platform_services::workflows::WorkflowRecoveryPreparedMutation::ProviderIdempotentReplay { source_attempt_id, .. } => Some(source_attempt_id.0),
                _ => None,
            };
            let source_attempt = if let Some(attempt_id) = source_attempt_id {
                Some(
                    load_attempt_for_update(&mut tx, cols, current.instance_id.0, attempt_id)
                        .await?,
                )
            } else {
                None
            };
            let prepared = prepare_mutation(&command, instance, source_attempt, now)?;
            if let Some((attempt_id, attempt)) = &prepared.attempt {
                persist_attempt(&mut tx, cols, attempt_id.0, attempt, now).await?;
            }
            if let Some(checkpoint) = &prepared.checkpoint {
                persist_checkpoint(&mut tx, cols, checkpoint).await?;
            }

            let instance_payload = serde_json::to_value(&prepared.instance).map_err(json_error)?;
            let update = sqlx::query(
                "UPDATE platform_workflow_instances SET workflow_id=$1,definition_version=$2,definition_digest=$3,
                 state=$4,instance_version=$5,current_step_id=$6,record_payload=$7,updated_at=clock_timestamp()
                 WHERE scope_kind=$8 AND tenant_scope_id=$9 AND instance_id=$10 AND instance_version=$11 AND run_generation=$12",
            ).bind(prepared.instance.definition.workflow_id.as_str())
             .bind(db_i64(prepared.instance.definition.version.get(),"workflow definition version")?)
             .bind(prepared.instance.definition.digest.as_str())
             .bind(super::super::state_key(prepared.instance.state))
             .bind(db_i64(prepared.instance.version.get(),"workflow instance version")?)
             .bind(prepared.instance.current_step.as_ref().map(|step|step.as_str()))
             .bind(instance_payload).bind(cols.kind).bind(cols.tenant_scope_id).bind(prepared.instance.id.0)
             .bind(db_i64(command.expected_instance.version.get(),"expected workflow instance version")?)
             .bind(db_i64(command.expected_instance.run_generation.get(),"expected workflow generation")?)
             .execute(&mut *tx).await.map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery workflow projection update: {e}")))?;
            if update.rows_affected() != 1 {
                return Err(WorkflowPortError::VersionConflict);
            }

            let sequence: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(event_sequence),0)::bigint+1 FROM platform_workflow_events
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(prepared.instance.id.0)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("PostgreSQL recovery event sequence: {e}"))
            })?;
            let event = WorkflowEvent {
                event_id: command.event_id,
                scope: command.action.scope.clone(),
                instance_id: command.action.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "recovery event sequence")?)?,
                instance_version: InstanceVersion::new(prepared.instance.version.get())?,
                event_type: command.event_type.clone(),
                actor: Some(command.actor),
                correlation_id: None,
                causation_id: Some(command.action.action_id.0),
                payload: command.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            PgWorkflowStorage::insert_event(&mut tx, cols, &event).await?;
            let event_payload = serde_json::to_value(&event).map_err(json_error)?;
            sqlx::query(
                "INSERT INTO platform_outbox
                 (id,tenant_id,tenant_scope_id,idempotency_key,event_type,aggregate_type,aggregate_id,aggregate_version,event_sequence,
                  payload,delivery_status,attempt_count,available_at_epoch_ms,created_at_epoch_ms)
                 VALUES ($1,$2,$3,$4,$5,'workflow',$6,$7,$8,$9,'pending',0,$10,$10)",
            ).bind(command.event_id).bind(cols.tenant_id).bind(cols.tenant_scope_id)
             .bind(&command.outbox_idempotency_key).bind(command.event_type.as_str())
             .bind(command.action.instance_id.0.to_string())
             .bind(db_i64(prepared.instance.version.get(),"outbox aggregate version")?)
             .bind(db_i64(event.sequence.get(),"outbox event sequence")?).bind(event_payload)
             .bind(db_i64(now,"outbox timestamp")?)
             .execute(&mut *tx).await.map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery KF04 outbox insert: {e}")))?;

            let evidence = command.mutation_evidence_reference();
            let mut completed = current.clone();
            completed.status = WorkflowRecoveryExecutionStatus::Completed;
            completed.last_outcome = Some(WorkflowRecoveryExecutionOutcome::Succeeded);
            completed.outcome_evidence = Some(evidence.clone());
            completed.updated_at_epoch_ms = now;
            completed.finished_at_epoch_ms = Some(now);
            completed.lease_expires_at_epoch_ms = now;
            completed.validate()?;
            persist_execution_tx(&mut tx, cols, &completed).await?;
            persist_execution_attempt_tx(&mut tx, cols, &completed).await?;
            let mut audit_action = action;
            let audit_reason = audit_action.reason_code.clone();
            append_audit(&mut tx,cols,&mut audit_action,"operation_committed",Some(command.actor),
                Some(audit_reason),Some(evidence),serde_json::json!({
                    "execution_id":completed.execution_id,"attempt":completed.attempt_number,
                    "fence_epoch":completed.fence_epoch,"resource_fence_epoch":resource_token.epoch(),
                    "event_id":command.event_id,"event_sequence":event.sequence.get(),"command_digest":digest,
                })).await?;
            if !PgFencingAuthority::release_in_transaction(
                &mut tx,
                &db_scope,
                &execution_lock,
                execution_token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "PostgreSQL recovery execution fence release: {e}"
                ))
            })? {
                return Err(WorkflowPortError::LeaseLost);
            }
            if !PgFencingAuthority::release_in_transaction(
                &mut tx,
                &db_scope,
                &resource_lock,
                resource_token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "PostgreSQL recovery resource fence release: {e}"
                ))
            })? {
                return Err(WorkflowPortError::LeaseLost);
            }
            let receipt = WorkflowRecoveryOperationCommitReceipt {
                instance: prepared.instance,
                execution: completed,
                event_id: command.event_id,
                resource_fence_epoch: resource_token.epoch(),
            };
            let receipt_json = receipt_payload(
                &receipt.instance,
                &receipt.execution,
                receipt.event_id,
                receipt.resource_fence_epoch,
            )?;
            sqlx::query(
                "INSERT INTO platform_workflow_recovery_operation_commits
                 (scope_kind,tenant_id,tenant_scope_id,instance_id,action_id,execution_id,command_digest,event_id,receipt_payload)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(command.action.instance_id.0)
             .bind(command.action.action_id.0).bind(command.execution.execution_id).bind(&digest)
             .bind(command.event_id).bind(receipt_json)
             .execute(&mut *tx).await.map_err(|e| WorkflowPortError::Adapter(format!("PostgreSQL recovery commit receipt insert: {e}")))?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "PostgreSQL atomic recovery operation commit: {e}"
                ))
            })?;
            Ok(receipt)
        })
    }
}

trait MutationEvidence {
    fn mutation_evidence_reference(
        &self,
    ) -> platform_services::workflows::RecoveryEvidenceReference;
}
impl MutationEvidence for WorkflowRecoveryOperationCommitCommand {
    fn mutation_evidence_reference(
        &self,
    ) -> platform_services::workflows::RecoveryEvidenceReference {
        match &self.mutation {
            platform_services::workflows::WorkflowRecoveryPreparedMutation::ReleaseQuarantine { evidence_reference, .. }
            | platform_services::workflows::WorkflowRecoveryPreparedMutation::DeterministicProjectionReplay { evidence_reference, .. }
            | platform_services::workflows::WorkflowRecoveryPreparedMutation::ProviderIdempotentReplay { evidence_reference, .. }
            | platform_services::workflows::WorkflowRecoveryPreparedMutation::MigrateDefinition { evidence_reference, .. } => evidence_reference.clone(),
        }
    }
}
