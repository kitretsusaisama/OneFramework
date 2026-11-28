//! MySQL durable operator recovery governance ledger (KF06 CONT-05-04-01).
use crate::database::workflow_scope::{db_i64, from_db_i64};
use platform_services::workflows::{
    PrincipalId, RecoveryEvidenceReference, WorkflowOperatorRecoveryStore, WorkflowPortError,
    WorkflowPortFuture, WorkflowRecoveryActionId, WorkflowRecoveryActionRecord,
    WorkflowRecoveryActionStatus, WorkflowRecoveryAuditRecord, WorkflowRecoveryDecisionCommand,
    WorkflowRecoveryDecisionRecord, WorkflowRecoveryReasonCode, WorkflowRecoverySubmitCommand,
    WorkflowScope, MAX_OPERATOR_RECOVERY_APPROVALS, MIN_OPERATOR_RECOVERY_APPROVALS,
    OPERATOR_RECOVERY_ZERO_HASH,
};
use sqlx::{MySql, Row, Transaction};
use uuid::Uuid;

use super::MySqlWorkflowStorage;

fn json_error(error: serde_json::Error) -> WorkflowPortError {
    WorkflowPortError::Adapter(format!("MySQL operator recovery JSON: {error}"))
}

async fn decode_action(
    row: sqlx::mysql::MySqlRow,
) -> Result<WorkflowRecoveryActionRecord, WorkflowPortError> {
    let payload: serde_json::Value = row
        .try_get("record_payload")
        .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery row: {e}")))?;
    let mut record: WorkflowRecoveryActionRecord =
        serde_json::from_value(payload).map_err(json_error)?;
    let observed: i64 = row
        .try_get("observed_at_epoch_ms")
        .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery clock: {e}")))?;
    record.observed_at_epoch_ms = from_db_i64(observed, "recovery observed_at")?;
    record.validate()?;
    Ok(record)
}

async fn fetch_action_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    instance_id: Uuid,
    action_id: Option<Uuid>,
    idempotency_id: Option<Uuid>,
    for_update: bool,
) -> Result<Option<WorkflowRecoveryActionRecord>, WorkflowPortError> {
    let row = match (action_id, idempotency_id, for_update) {
        (Some(action_id), _, true) => sqlx::query(
            "SELECT record_payload,CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01 00:00:00',UTC_TIMESTAMP(6))/1000 AS SIGNED) AS observed_at_epoch_ms
             FROM platform_workflow_recovery_actions WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=? FOR UPDATE",
        ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).bind(action_id).fetch_optional(&mut **tx).await,
        (Some(action_id), _, false) => sqlx::query(
            "SELECT record_payload,CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01 00:00:00',UTC_TIMESTAMP(6))/1000 AS SIGNED) AS observed_at_epoch_ms
             FROM platform_workflow_recovery_actions WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=?",
        ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).bind(action_id).fetch_optional(&mut **tx).await,
        (_, Some(idempotency_id), true) => sqlx::query(
            "SELECT record_payload,CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01 00:00:00',UTC_TIMESTAMP(6))/1000 AS SIGNED) AS observed_at_epoch_ms
             FROM platform_workflow_recovery_actions WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND idempotency_id=? FOR UPDATE",
        ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).bind(idempotency_id).fetch_optional(&mut **tx).await,
        (_, Some(idempotency_id), false) => sqlx::query(
            "SELECT record_payload,CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01 00:00:00',UTC_TIMESTAMP(6))/1000 AS SIGNED) AS observed_at_epoch_ms
             FROM platform_workflow_recovery_actions WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND idempotency_id=?",
        ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).bind(idempotency_id).fetch_optional(&mut **tx).await,
        _ => return Err(WorkflowPortError::IllegalTransition),
    }.map_err(|e| WorkflowPortError::Adapter(format!("MySQL operator recovery read: {e}")))?;
    match row {
        Some(row) => Ok(Some(decode_action(row).await?)),
        None => Ok(None),
    }
}

async fn append_audit(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    record: &mut WorkflowRecoveryActionRecord,
    event_kind: &str,
    actor: Option<PrincipalId>,
    reason_code: Option<WorkflowRecoveryReasonCode>,
    evidence_reference: Option<RecoveryEvidenceReference>,
    payload: serde_json::Value,
) -> Result<Uuid, WorkflowPortError> {
    let occurred_at = MySqlWorkflowStorage::db_now_ms(tx).await?;
    let sequence = record.audit_sequence.checked_add(1).ok_or_else(|| {
        WorkflowPortError::Adapter("operator recovery audit sequence overflow".into())
    })?;
    let event_id = Uuid::now_v7();
    let previous_hash = record.audit_head_hash.clone();
    let entry_hash = platform_services::workflows::recovery_audit_hash(
        &record.scope,
        record.instance_id,
        &previous_hash,
        record.action_id,
        sequence,
        event_id,
        event_kind,
        actor.as_ref(),
        reason_code.as_ref(),
        evidence_reference.as_ref(),
        &payload,
        occurred_at,
    )?;
    let audit = WorkflowRecoveryAuditRecord {
        scope: record.scope.clone(),
        instance_id: record.instance_id,
        action_id: record.action_id,
        sequence,
        event_id,
        event_kind: event_kind.to_owned(),
        actor,
        reason_code,
        evidence_reference,
        payload,
        occurred_at_epoch_ms: occurred_at,
        previous_hash,
        entry_hash: entry_hash.clone(),
    };
    let audit_payload = serde_json::to_value(&audit).map_err(json_error)?;
    let occurred_us = db_i64(occurred_at, "recovery audit time")?
        .checked_mul(1000)
        .ok_or_else(|| WorkflowPortError::Adapter("recovery audit timestamp overflow".into()))?;
    sqlx::query(
        "INSERT INTO platform_workflow_recovery_audit
         (scope_kind,tenant_id,tenant_scope_id,instance_id,action_id,audit_sequence,event_id,event_kind,actor_id,entry_hash,record_payload,occurred_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND))",
    ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(record.instance_id.0)
     .bind(record.action_id.0).bind(db_i64(sequence,"recovery audit sequence")?).bind(event_id)
     .bind(event_kind).bind(audit.actor.map(|p|p.0)).bind(&entry_hash).bind(audit_payload).bind(occurred_us)
     .execute(&mut **tx).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery audit append: {e}")))?;
    record.audit_sequence = sequence;
    record.audit_head_hash = entry_hash;
    record.observed_at_epoch_ms = occurred_at;
    let record_payload = serde_json::to_value(&*record).map_err(json_error)?;
    sqlx::query(
        "UPDATE platform_workflow_recovery_actions SET status=?,approved_count=?,audit_sequence=?,audit_head_hash=?,record_payload=?,updated_at=UTC_TIMESTAMP(6)
         WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=?",
    ).bind(record.status.as_str()).bind(i16::from(record.approved_count)).bind(db_i64(record.audit_sequence,"recovery audit sequence")?)
     .bind(&record.audit_head_hash).bind(record_payload).bind(cols.kind).bind(cols.tenant_scope_id)
     .bind(record.instance_id.0).bind(record.action_id.0)
     .execute(&mut **tx).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery action projection update: {e}")))?;
    Ok(event_id)
}

impl WorkflowOperatorRecoveryStore for MySqlWorkflowStorage {
    fn get_by_idempotency<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: platform_services::workflows::WorkflowInstanceId,
        idempotency_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowRecoveryActionRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx =
                self.pool.begin().await.map_err(|e| {
                    WorkflowPortError::Adapter(format!("MySQL recovery begin: {e}"))
                })?;
            let result = fetch_action_tx(
                &mut tx,
                cols,
                instance_id.0,
                None,
                Some(idempotency_id),
                false,
            )
            .await?;
            tx.commit()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            Ok(result)
        })
    }

    fn get_action<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: platform_services::workflows::WorkflowInstanceId,
        action_id: WorkflowRecoveryActionId,
    ) -> WorkflowPortFuture<'a, Option<WorkflowRecoveryActionRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx =
                self.pool.begin().await.map_err(|e| {
                    WorkflowPortError::Adapter(format!("MySQL recovery begin: {e}"))
                })?;
            let result =
                fetch_action_tx(&mut tx, cols, instance_id.0, Some(action_id.0), None, false)
                    .await?;
            tx.commit()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            Ok(result)
        })
    }

    fn submit<'a>(
        &'a self,
        command: WorkflowRecoverySubmitCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryActionRecord> {
        Box::pin(async move {
            command
                .scope
                .validate()
                .map_err(|_| WorkflowPortError::ScopeMismatch)?;
            command.operation.validate(&command.scope)?;
            if command.action_id.0.is_nil()
                || command.idempotency_id.is_nil()
                || command.requested_by.0.is_nil()
                || !(MIN_OPERATOR_RECOVERY_APPROVALS..=MAX_OPERATOR_RECOVERY_APPROVALS)
                    .contains(&command.required_approvals)
                || command
                    .reason_code
                    .validate_ttl(command.expires_after_ms)
                    .is_err()
                || command.request_digest.len() != 64
                || !command
                    .request_digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let cols = self.columns(&command.scope)?;
            let mut tx =
                self.pool.begin().await.map_err(|e| {
                    WorkflowPortError::Adapter(format!("MySQL recovery begin: {e}"))
                })?;
            let current=sqlx::query("SELECT state,run_generation,instance_version FROM platform_workflow_instances WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_optional(&mut *tx).await
                .map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery workflow lock: {e}")))?.ok_or(WorkflowPortError::NotFound)?;
            let state: String = current
                .try_get("state")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let generation: i64 = current
                .try_get("run_generation")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let version: i64 = current
                .try_get("instance_version")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            if state != super::state_key(command.expected_state)
                || u64::try_from(generation).ok() != Some(command.expected_run_generation.get())
                || u64::try_from(version).ok() != Some(command.expected_instance_version.get())
            {
                return Err(WorkflowPortError::VersionConflict);
            }
            let now = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
            let expires = now
                .checked_add(command.expires_after_ms)
                .ok_or_else(|| WorkflowPortError::Adapter("recovery expiry overflow".into()))?;
            let mut record = WorkflowRecoveryActionRecord {
                action_id: command.action_id,
                idempotency_id: command.idempotency_id,
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                expected_state: command.expected_state,
                expected_instance_version: command.expected_instance_version,
                expected_run_generation: command.expected_run_generation,
                operation: command.operation.clone(),
                requested_by: command.requested_by,
                reason_code: command.reason_code.clone(),
                evidence_reference: command.evidence_reference.clone(),
                policy_version: command.policy_version.clone(),
                required_approvals: command.required_approvals,
                approved_count: 0,
                status: WorkflowRecoveryActionStatus::AwaitingApproval,
                request_digest: command.request_digest.clone(),
                expires_at_epoch_ms: expires,
                created_at_epoch_ms: now,
                audit_sequence: 0,
                audit_head_hash: OPERATOR_RECOVERY_ZERO_HASH.to_owned(),
                observed_at_epoch_ms: now,
            };
            record.validate()?;
            let payload = serde_json::to_value(&record).map_err(json_error)?;
            let expires_us = db_i64(expires, "recovery expiry")?
                .checked_mul(1000)
                .ok_or_else(|| {
                    WorkflowPortError::Adapter("recovery expiry timestamp overflow".into())
                })?;
            sqlx::query(
                "INSERT INTO platform_workflow_recovery_actions
                 (scope_kind,tenant_id,tenant_scope_id,instance_id,action_id,idempotency_id,operation_kind,expected_state,
                  expected_instance_version,expected_run_generation,requested_by,policy_version,required_approvals,approved_count,
                  status,request_digest,expires_at,audit_sequence,audit_head_hash,record_payload,created_at,updated_at)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?, ?,?,0,'awaiting_approval',?,DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),0,?,?,UTC_TIMESTAMP(6),UTC_TIMESTAMP(6))
                 ON DUPLICATE KEY UPDATE action_id=action_id",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(command.instance_id.0)
             .bind(command.action_id.0).bind(command.idempotency_id).bind(command.operation.kind_key()).bind(super::state_key(command.expected_state))
             .bind(db_i64(command.expected_instance_version.get(),"instance version")?).bind(db_i64(command.expected_run_generation.get(),"run generation")?)
             .bind(command.requested_by.0).bind(command.policy_version.as_str()).bind(i16::from(command.required_approvals))
             .bind(&command.request_digest).bind(expires_us).bind(OPERATOR_RECOVERY_ZERO_HASH).bind(&payload)
             .execute(&mut *tx).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery insert: {e}")))?;
            let existing = fetch_action_tx(
                &mut tx,
                cols,
                command.instance_id.0,
                None,
                Some(command.idempotency_id),
                true,
            )
            .await?
            .ok_or(WorkflowPortError::IdempotencyConflict)?;
            if existing.request_digest != command.request_digest
                || existing.requested_by != command.requested_by
            {
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            if existing.audit_sequence == 0 {
                record = existing;
                let _audit_approved_count = record.approved_count;
                let _audit_required_approvals = record.required_approvals;
                append_audit(&mut tx,cols,&mut record,"requested",Some(command.requested_by),Some(command.reason_code),Some(command.evidence_reference),serde_json::json!({
                    "operation_kind":command.operation.kind_key(),"request_digest":command.request_digest,
                    "expected_state":super::state_key(command.expected_state),"expected_version":command.expected_instance_version.get(),
                    "expected_run_generation":command.expected_run_generation.get(),"required_approvals":command.required_approvals,
                    "policy_version":command.policy_version.as_str(),
                })).await?;
            } else {
                record = existing;
            }
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery submit commit: {e}"))
            })?;
            Ok(record)
        })
    }

    fn decide<'a>(
        &'a self,
        command: WorkflowRecoveryDecisionCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryActionRecord> {
        Box::pin(async move {
            if command.approval_id.0.is_nil()
                || command.principal.0.is_nil()
                || command.scope.validate().is_err()
                || command.decision_digest.len() != 64
                || !command
                    .decision_digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let cols = self.columns(&command.scope)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let current=sqlx::query("SELECT state,run_generation,instance_version FROM platform_workflow_instances WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_optional(&mut *tx).await
                .map_err(|e|WorkflowPortError::Adapter(e.to_string()))?.ok_or(WorkflowPortError::NotFound)?;
            let mut record = fetch_action_tx(
                &mut tx,
                cols,
                command.instance_id.0,
                Some(command.action_id.0),
                None,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
            let prior=sqlx::query("SELECT approval_id,record_payload FROM platform_workflow_recovery_approvals WHERE scope_kind=? AND tenant_scope_id=? AND action_id=? AND (approval_id=? OR principal_id=?) LIMIT 1")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.action_id.0).bind(command.approval_id.0).bind(command.principal.0)
                .fetch_optional(&mut *tx).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery prior vote: {e}")))?;
            if let Some(row) = prior {
                let stored_approval_id: Uuid = row
                    .try_get("approval_id")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let payload: serde_json::Value = row
                    .try_get("record_payload")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let vote: WorkflowRecoveryDecisionRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if stored_approval_id != command.approval_id.0
                    || vote.decision_digest != command.decision_digest
                    || vote.principal != command.principal
                    || vote.approved != command.approved
                    || vote.policy_version != command.policy_version
                {
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                tx.commit()
                    .await
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                return Ok(record);
            }
            if record.requested_by == command.principal
                || record.policy_version != command.policy_version
            {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            if record.status != WorkflowRecoveryActionStatus::AwaitingApproval {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let observed = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
            if observed >= record.expires_at_epoch_ms {
                record.status = WorkflowRecoveryActionStatus::Expired;
                append_audit(
                    &mut tx,
                    cols,
                    &mut record,
                    "expired",
                    None,
                    None,
                    None,
                    serde_json::json!({"cause":"decision_after_expiry"}),
                )
                .await?;
                tx.commit()
                    .await
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            let state: String = current
                .try_get("state")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let generation: i64 = current
                .try_get("run_generation")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let version: i64 = current
                .try_get("instance_version")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            if state != super::state_key(record.expected_state)
                || u64::try_from(generation).ok() != Some(record.expected_run_generation.get())
                || u64::try_from(version).ok() != Some(record.expected_instance_version.get())
            {
                record.status = WorkflowRecoveryActionStatus::Stale;
                append_audit(
                    &mut tx,
                    cols,
                    &mut record,
                    "stale",
                    None,
                    None,
                    None,
                    serde_json::json!({"cause":"workflow_version_or_generation_changed"}),
                )
                .await?;
                tx.commit()
                    .await
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let decision = WorkflowRecoveryDecisionRecord {
                approval_id: command.approval_id,
                action_id: command.action_id,
                principal: command.principal,
                approved: command.approved,
                policy_version: command.policy_version.clone(),
                reason_code: command.reason_code.clone(),
                evidence_reference: command.evidence_reference.clone(),
                decision_digest: command.decision_digest.clone(),
                committed_at_epoch_ms: observed,
            };
            let decision_payload = serde_json::to_value(&decision).map_err(json_error)?;
            let observed_us = db_i64(observed, "recovery approval time")?
                .checked_mul(1000)
                .ok_or_else(|| {
                    WorkflowPortError::Adapter("recovery approval timestamp overflow".into())
                })?;
            let inserted=sqlx::query(
                "INSERT INTO platform_workflow_recovery_approvals
                 (scope_kind,tenant_id,tenant_scope_id,instance_id,action_id,approval_id,principal_id,approved,policy_version,decision_digest,record_payload,committed_at)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND)) ON DUPLICATE KEY UPDATE approval_id=approval_id",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(command.instance_id.0)
             .bind(command.action_id.0).bind(command.approval_id.0).bind(command.principal.0).bind(command.approved)
             .bind(command.policy_version.as_str()).bind(&command.decision_digest).bind(decision_payload).bind(observed_us)
             .execute(&mut *tx).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery vote insert: {e}")))?;
            if inserted.rows_affected() == 0 {
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            let approved_count:i64=sqlx::query_scalar("SELECT count(*) FROM platform_workflow_recovery_approvals WHERE scope_kind=? AND tenant_scope_id=? AND action_id=? AND approved=TRUE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.action_id.0).fetch_one(&mut *tx).await
                .map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery quorum count: {e}")))?;
            record.approved_count =
                u8::try_from(approved_count).map_err(|_| WorkflowPortError::IllegalTransition)?;
            record.status = if !command.approved {
                WorkflowRecoveryActionStatus::Rejected
            } else if record.approved_count >= record.required_approvals {
                WorkflowRecoveryActionStatus::Approved
            } else {
                WorkflowRecoveryActionStatus::AwaitingApproval
            };
            let audit_approved_count = record.approved_count;
            let audit_required_approvals = record.required_approvals;
            append_audit(&mut tx,cols,&mut record,if command.approved{"approved"}else{"rejected"},Some(command.principal),Some(command.reason_code),Some(command.evidence_reference),serde_json::json!({
                "approval_id":command.approval_id.0,"decision_digest":command.decision_digest,"approved":command.approved,
                "approved_count":audit_approved_count,"required_approvals":audit_required_approvals,"policy_version":command.policy_version.as_str(),
            })).await?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery decision commit: {e}"))
            })?;
            Ok(record)
        })
    }

    fn expire_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowRecoveryActionRecord>> {
        Box::pin(async move {
            platform_services::workflows::validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut discovery = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let candidates=sqlx::query("SELECT instance_id,action_id FROM platform_workflow_recovery_actions WHERE scope_kind=? AND tenant_scope_id=? AND status='awaiting_approval' AND expires_at<=UTC_TIMESTAMP(6) ORDER BY expires_at,instance_id,action_id LIMIT ?")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(i64::try_from(limit).map_err(|_|WorkflowPortError::InvalidPageSize)?)
                .fetch_all(&mut *discovery).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery expiry discovery: {e}")))?;
            discovery
                .commit()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let mut expired = Vec::new();
            for candidate in candidates {
                let instance_id: Uuid = candidate
                    .try_get("instance_id")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let action_id: Uuid = candidate
                    .try_get("action_id")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let mut tx = self
                    .pool
                    .begin()
                    .await
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let _instance=sqlx::query("SELECT instance_id FROM platform_workflow_instances WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? FOR UPDATE")
                    .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).fetch_optional(&mut *tx).await
                    .map_err(|e|WorkflowPortError::Adapter(e.to_string()))?;
                let Some(mut record) =
                    fetch_action_tx(&mut tx, cols, instance_id, Some(action_id), None, true)
                        .await?
                else {
                    tx.rollback()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    continue;
                };
                let now = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
                if record.status == WorkflowRecoveryActionStatus::AwaitingApproval
                    && now >= record.expires_at_epoch_ms
                {
                    record.status = WorkflowRecoveryActionStatus::Expired;
                    append_audit(
                        &mut tx,
                        cols,
                        &mut record,
                        "expired",
                        None,
                        None,
                        None,
                        serde_json::json!({"cause":"approval_window_elapsed"}),
                    )
                    .await?;
                    tx.commit()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    expired.push(record);
                } else {
                    tx.commit()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                }
            }
            Ok(expired)
        })
    }

    fn list_audit<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: platform_services::workflows::WorkflowInstanceId,
        action_id: WorkflowRecoveryActionId,
        after_sequence: u64,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowRecoveryAuditRecord>> {
        Box::pin(async move {
            platform_services::workflows::validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let rows=sqlx::query("SELECT record_payload FROM platform_workflow_recovery_audit WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=? AND audit_sequence>? ORDER BY audit_sequence LIMIT ?")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(action_id.0)
                .bind(db_i64(after_sequence,"audit cursor")?).bind(i64::try_from(limit).map_err(|_|WorkflowPortError::InvalidPageSize)?)
                .fetch_all(&mut *tx).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery audit list: {e}")))?;
            let mut records = Vec::with_capacity(rows.len());
            for row in rows {
                let payload: serde_json::Value = row
                    .try_get("record_payload")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                records.push(serde_json::from_value(payload).map_err(json_error)?);
            }
            tx.commit()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            Ok(records)
        })
    }
}

// -----------------------------------------------------------------------------
// KF06 CONT-05-04-02-01: policy-reauthorized recovery execution claims.
// -----------------------------------------------------------------------------

use crate::coordination::{CoordinationScope, FencingToken};
use crate::database::mysql::fencing::MySqlFencingAuthority;
use platform_services::workflows::{
    WorkflowOperatorRecoveryExecutionStore, WorkflowRecoveryExecutionClaimCommand,
    WorkflowRecoveryExecutionFinishCommand, WorkflowRecoveryExecutionOutcome,
    WorkflowRecoveryExecutionRecord, WorkflowRecoveryExecutionRenewCommand,
    WorkflowRecoveryExecutionStatus, MAX_RECOVERY_EXECUTION_ATTEMPTS,
};
use std::time::Duration;

fn recovery_coordination_scope(
    scope: &WorkflowScope,
) -> Result<CoordinationScope, WorkflowPortError> {
    match scope {
        WorkflowScope::Platform => Ok(CoordinationScope::Platform),
        WorkflowScope::Tenant(tenant) if !tenant.0.is_nil() => {
            Ok(CoordinationScope::Tenant(tenant.0.to_string()))
        }
        WorkflowScope::Tenant(_) => Err(WorkflowPortError::ScopeMismatch),
    }
}

fn recovery_execution_lock_id(instance_id: Uuid, action_id: WorkflowRecoveryActionId) -> String {
    format!(
        "operator-recovery-execution:{}:{}",
        instance_id, action_id.0
    )
}

fn recovery_epoch_micros(value: u64, name: &str) -> Result<i64, WorkflowPortError> {
    db_i64(value, name)?.checked_mul(1000).ok_or_else(|| {
        WorkflowPortError::Adapter(format!("{name} microsecond conversion overflow"))
    })
}

async fn fetch_execution_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    instance_id: Uuid,
    action_id: WorkflowRecoveryActionId,
    for_update: bool,
) -> Result<Option<WorkflowRecoveryExecutionRecord>, WorkflowPortError> {
    let query = if for_update {
        sqlx::query(
            "SELECT record_payload FROM platform_workflow_recovery_executions
             WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=? FOR UPDATE",
        )
    } else {
        sqlx::query(
            "SELECT record_payload FROM platform_workflow_recovery_executions
             WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=?",
        )
    };
    let row = query
        .bind(cols.kind)
        .bind(cols.tenant_scope_id)
        .bind(instance_id)
        .bind(action_id.0)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery execution read: {e}")))?;
    match row {
        Some(row) => {
            let payload: serde_json::Value = row
                .try_get("record_payload")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let record: WorkflowRecoveryExecutionRecord =
                serde_json::from_value(payload).map_err(json_error)?;
            record.validate()?;
            Ok(Some(record))
        }
        None => Ok(None),
    }
}

async fn fetch_execution_attempt_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    execution_id: Uuid,
    for_update: bool,
) -> Result<Option<WorkflowRecoveryExecutionRecord>, WorkflowPortError> {
    let query = if for_update {
        sqlx::query("SELECT record_payload FROM platform_workflow_recovery_execution_attempts WHERE scope_kind=? AND tenant_scope_id=? AND execution_id=? FOR UPDATE")
    } else {
        sqlx::query("SELECT record_payload FROM platform_workflow_recovery_execution_attempts WHERE scope_kind=? AND tenant_scope_id=? AND execution_id=?")
    };
    let row = query
        .bind(cols.kind)
        .bind(cols.tenant_scope_id)
        .bind(execution_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery attempt read: {e}")))?;
    match row {
        Some(row) => {
            let payload: serde_json::Value = row
                .try_get("record_payload")
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let record: WorkflowRecoveryExecutionRecord =
                serde_json::from_value(payload).map_err(json_error)?;
            record.validate()?;
            Ok(Some(record))
        }
        None => Ok(None),
    }
}

async fn persist_execution_attempt_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    record: &WorkflowRecoveryExecutionRecord,
) -> Result<(), WorkflowPortError> {
    record.validate()?;
    let payload = serde_json::to_value(record).map_err(json_error)?;
    let existing = fetch_execution_attempt_tx(tx, cols, record.execution_id, true).await?;
    let lease_us =
        recovery_epoch_micros(record.lease_expires_at_epoch_ms, "recovery attempt expiry")?;
    let updated_us = recovery_epoch_micros(record.updated_at_epoch_ms, "recovery attempt update")?;
    let finished_us = record
        .finished_at_epoch_ms
        .map(|v| recovery_epoch_micros(v, "recovery attempt finish"))
        .transpose()?;
    if let Some(existing) = existing {
        if existing.scope != record.scope
            || existing.instance_id != record.instance_id
            || existing.action_id != record.action_id
            || existing.worker_principal != record.worker_principal
            || existing.worker_id != record.worker_id
            || existing.policy_version != record.policy_version
            || existing.attempt_number != record.attempt_number
            || existing.claim_token != record.claim_token
            || existing.fence_epoch != record.fence_epoch
            || existing.created_at_epoch_ms != record.created_at_epoch_ms
            || existing.claimed_at_epoch_ms != record.claimed_at_epoch_ms
        {
            return Err(WorkflowPortError::IdempotencyConflict);
        }
        sqlx::query(
            "UPDATE platform_workflow_recovery_execution_attempts SET status=?,
             lease_expires_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
             updated_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
             finished_at=CASE WHEN ? IS NULL THEN NULL ELSE DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND) END,
             record_payload=? WHERE scope_kind=? AND tenant_scope_id=? AND execution_id=?",
        ).bind(record.status.as_str()).bind(lease_us).bind(updated_us).bind(finished_us).bind(finished_us)
         .bind(payload).bind(cols.kind).bind(cols.tenant_scope_id).bind(record.execution_id)
         .execute(&mut **tx).await.map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery attempt update: {e}")))?;
    } else {
        let created_us =
            recovery_epoch_micros(record.created_at_epoch_ms, "recovery attempt creation")?;
        let claimed_us =
            recovery_epoch_micros(record.claimed_at_epoch_ms, "recovery attempt claim")?;
        sqlx::query(
            "INSERT INTO platform_workflow_recovery_execution_attempts
             (scope_kind,tenant_id,tenant_scope_id,instance_id,action_id,execution_id,worker_principal_id,worker_id,
              policy_version,attempt_number,claim_token,fence_epoch,status,lease_expires_at,created_at,claimed_at,
              updated_at,finished_at,record_payload)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              CASE WHEN ? IS NULL THEN NULL ELSE DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND) END,?)",
        ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(record.instance_id.0)
         .bind(record.action_id.0).bind(record.execution_id).bind(record.worker_principal.0).bind(record.worker_id.as_str())
         .bind(record.policy_version.as_str()).bind(i16::from(record.attempt_number)).bind(record.claim_token)
         .bind(db_i64(record.fence_epoch, "recovery attempt fence")?).bind(record.status.as_str())
         .bind(lease_us).bind(created_us).bind(claimed_us).bind(updated_us).bind(finished_us).bind(finished_us).bind(payload)
         .execute(&mut **tx).await.map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery attempt insert: {e}")))?;
    }
    Ok(())
}

async fn persist_execution_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    record: &WorkflowRecoveryExecutionRecord,
) -> Result<(), WorkflowPortError> {
    record.validate()?;
    let payload = serde_json::to_value(record).map_err(json_error)?;
    let lease_us = recovery_epoch_micros(
        record.lease_expires_at_epoch_ms,
        "recovery execution lease expiry",
    )?;
    let created_us = recovery_epoch_micros(
        record.created_at_epoch_ms,
        "recovery execution creation time",
    )?;
    let claimed_us =
        recovery_epoch_micros(record.claimed_at_epoch_ms, "recovery execution claim time")?;
    let updated_us =
        recovery_epoch_micros(record.updated_at_epoch_ms, "recovery execution update time")?;
    let finished_us = record
        .finished_at_epoch_ms
        .map(|value| recovery_epoch_micros(value, "recovery execution finish time"))
        .transpose()?;

    // UPDATE-by-primary-key first, then INSERT only when the action has no projection. This
    // avoids MySQL ON DUPLICATE KEY UPDATE accidentally targeting another action through the
    // independent execution_id/claim_token unique keys.
    sqlx::query(
        "UPDATE platform_workflow_recovery_executions SET
          execution_id=?,worker_principal_id=?,worker_id=?,policy_version=?,attempt_number=?,claim_token=?,
          fence_epoch=?,status=?,lease_expires_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
          created_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
          claimed_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
          updated_at=DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
          finished_at=CASE WHEN ? IS NULL THEN NULL ELSE DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND) END,
          record_payload=?
         WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=?",
    )
    .bind(record.execution_id).bind(record.worker_principal.0).bind(record.worker_id.as_str())
    .bind(record.policy_version.as_str()).bind(i16::from(record.attempt_number)).bind(record.claim_token)
    .bind(db_i64(record.fence_epoch, "recovery execution fence epoch")?)
    .bind(record.status.as_str()).bind(lease_us).bind(created_us).bind(claimed_us).bind(updated_us)
    .bind(finished_us).bind(finished_us).bind(payload.clone())
    .bind(cols.kind).bind(cols.tenant_scope_id).bind(record.instance_id.0).bind(record.action_id.0)
    .execute(&mut **tx).await
    .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery execution projection update: {e}")))?;

    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_workflow_recovery_executions
         WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=?)",
    )
    .bind(cols.kind)
    .bind(cols.tenant_scope_id)
    .bind(record.instance_id.0)
    .bind(record.action_id.0)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        WorkflowPortError::Adapter(format!(
            "MySQL recovery execution projection existence: {e}"
        ))
    })?;
    if !exists {
        sqlx::query(
            "INSERT INTO platform_workflow_recovery_executions
             (scope_kind,tenant_id,tenant_scope_id,instance_id,action_id,execution_id,worker_principal_id,worker_id,
              policy_version,attempt_number,claim_token,fence_epoch,status,lease_expires_at,created_at,claimed_at,
              updated_at,finished_at,record_payload)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND),
              CASE WHEN ? IS NULL THEN NULL ELSE DATE_ADD('1970-01-01 00:00:00',INTERVAL ? MICROSECOND) END,?)",
        )
        .bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(record.instance_id.0)
        .bind(record.action_id.0).bind(record.execution_id).bind(record.worker_principal.0).bind(record.worker_id.as_str())
        .bind(record.policy_version.as_str()).bind(i16::from(record.attempt_number)).bind(record.claim_token)
        .bind(db_i64(record.fence_epoch, "recovery execution fence epoch")?)
        .bind(record.status.as_str()).bind(lease_us).bind(created_us).bind(claimed_us).bind(updated_us)
        .bind(finished_us).bind(finished_us).bind(payload)
        .execute(&mut **tx).await
        .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery execution projection insert: {e}")))?;
    }
    Ok(())
}

async fn lock_and_validate_recovery_action_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    scope: &WorkflowScope,
    instance_id: platform_services::workflows::WorkflowInstanceId,
    action_id: WorkflowRecoveryActionId,
) -> Result<WorkflowRecoveryActionRecord, WorkflowPortError> {
    // Global recovery lock order: instance -> action -> execution -> KF05 authority -> resource fence.
    let instance = sqlx::query(
        "SELECT state,run_generation,instance_version,
                (deadline_at IS NULL OR deadline_at>UTC_TIMESTAMP(6)) AS deadline_live
         FROM platform_workflow_instances WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? FOR UPDATE",
    ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
     .fetch_optional(&mut **tx).await
     .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery execution instance lock: {e}")))?
     .ok_or(WorkflowPortError::NotFound)?;
    let action = fetch_action_tx(tx, cols, instance_id.0, Some(action_id.0), None, true)
        .await?
        .ok_or(WorkflowPortError::NotFound)?;
    let state: String = instance
        .try_get("state")
        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
    let generation: i64 = instance
        .try_get("run_generation")
        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
    let version: i64 = instance
        .try_get("instance_version")
        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
    let deadline_live: bool = instance
        .try_get("deadline_live")
        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
    if action.scope != *scope
        || action.instance_id != instance_id
        || action.status != WorkflowRecoveryActionStatus::Approved
        || action.observed_at_epoch_ms >= action.expires_at_epoch_ms
        || !deadline_live
        || state != super::state_key(action.expected_state)
        || from_db_i64(generation, "recovery execution run generation")?
            != action.expected_run_generation.get()
        || from_db_i64(version, "recovery execution instance version")?
            != action.expected_instance_version.get()
    {
        return Err(WorkflowPortError::VersionConflict);
    }
    let approvals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM platform_workflow_recovery_approvals
         WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND action_id=?
           AND approved=TRUE AND policy_version=?",
    )
    .bind(cols.kind)
    .bind(cols.tenant_scope_id)
    .bind(instance_id.0)
    .bind(action_id.0)
    .bind(action.policy_version.as_str())
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        WorkflowPortError::Adapter(format!("MySQL recovery approval quorum recheck: {e}"))
    })?;
    if u64::try_from(approvals)
        .ok()
        .filter(|count| *count >= u64::from(action.required_approvals))
        .is_none()
        || u64::from(action.approved_count) < u64::from(action.required_approvals)
    {
        return Err(WorkflowPortError::IllegalTransition);
    }
    Ok(action)
}

async fn ensure_recovery_lease_horizon_tx(
    tx: &mut Transaction<'_, MySql>,
    cols: crate::database::workflow_scope::WorkflowScopeColumns,
    instance_id: platform_services::workflows::WorkflowInstanceId,
    action_id: WorkflowRecoveryActionId,
    ttl_ms: u64,
) -> Result<(), WorkflowPortError> {
    let ttl_micros = db_i64(ttl_ms, "recovery execution lease horizon")?
        .checked_mul(1000)
        .ok_or_else(|| WorkflowPortError::Adapter("recovery execution horizon overflow".into()))?;
    let (approval_covers, deadline_covers): (bool, bool) = sqlx::query_as(
        "SELECT a.expires_at > DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND),
                (i.deadline_at IS NULL OR i.deadline_at > DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND))
         FROM platform_workflow_recovery_actions a
         JOIN platform_workflow_instances i
           ON i.scope_kind=a.scope_kind AND i.tenant_scope_id=a.tenant_scope_id AND i.instance_id=a.instance_id
         WHERE a.scope_kind=? AND a.tenant_scope_id=? AND a.instance_id=? AND a.action_id=?",
    ).bind(ttl_micros).bind(ttl_micros).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(action_id.0)
     .fetch_one(&mut **tx).await
     .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery claim horizon: {e}")))?;
    if !approval_covers || !deadline_covers {
        return Err(WorkflowPortError::VersionConflict);
    }
    Ok(())
}

fn recovery_audit_evidence_reference(
    event_id: Uuid,
) -> Result<RecoveryEvidenceReference, WorkflowPortError> {
    RecoveryEvidenceReference::parse(format!("evidence://kelson/recovery-audit/{event_id}"))
}

fn execution_token(epoch: u64) -> Result<FencingToken, WorkflowPortError> {
    FencingToken::new(epoch).map_err(WorkflowPortError::Adapter)
}

impl WorkflowOperatorRecoveryExecutionStore for MySqlWorkflowStorage {
    fn claim<'a>(
        &'a self,
        command: WorkflowRecoveryExecutionClaimCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionRecord> {
        Box::pin(async move {
            platform_services::workflows::validate_lease_ttl(command.ttl_ms)?;
            if command.execution_id.is_nil()
                || command.claim_token.is_nil()
                || command.principal.0.is_nil()
                || command.worker_id.as_str().is_empty()
                || command.action_id.0.is_nil()
            {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let cols = self.columns(&command.scope)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            // Lock parent and action rows without applying new-claim eligibility yet. This
            // permits an authenticated, read-only retry to retrieve its prior committed attempt
            // even after approval expiry or a workflow generation change.
            sqlx::query("SELECT instance_id FROM platform_workflow_instances WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0)
                .fetch_optional(&mut *tx).await
                .map_err(|e| WorkflowPortError::Adapter(format!("MySQL recovery claim parent lock: {e}")))?
                .ok_or(WorkflowPortError::NotFound)?;
            let action = fetch_action_tx(
                &mut tx,
                cols,
                command.instance_id.0,
                Some(command.action_id.0),
                None,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
            if action.policy_version != command.policy_version {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            // Lock the current projection before consulting attempt history. Global order:
            // instance -> action -> current projection -> KF05 authority/resource -> attempt history.
            let previous = fetch_execution_tx(
                &mut tx,
                cols,
                command.instance_id.0,
                command.action_id,
                true,
            )
            .await?;
            if previous.as_ref().is_some_and(|record| {
                record.scope != command.scope
                    || record.instance_id != command.instance_id
                    || record.action_id != command.action_id
            }) {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            let now = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
            // The host supplies a stable execution_id per claim request. A retry of the same
            // request returns its exact attempt rather than allocating a second epoch or attempt.
            // The history read is intentionally non-locking here: the instance/action locks
            // serialize all writers, and any history update happens after the KF05 lock.
            if let Some(existing) =
                fetch_execution_attempt_tx(&mut tx, cols, command.execution_id, false).await?
            {
                if previous.is_none() {
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                if existing.scope != command.scope
                    || existing.instance_id != command.instance_id
                    || existing.action_id != command.action_id
                    || existing.worker_principal != command.principal
                    || existing.worker_id != command.worker_id
                    || existing.policy_version != command.policy_version
                {
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                if existing.status == WorkflowRecoveryExecutionStatus::Claimed
                    && now >= existing.lease_expires_at_epoch_ms
                {
                    let mut expired = existing.clone();
                    expired.status = WorkflowRecoveryExecutionStatus::Indeterminate;
                    expired.last_outcome = Some(WorkflowRecoveryExecutionOutcome::Indeterminate);
                    expired.outcome_evidence = None;
                    expired.updated_at_epoch_ms = now;
                    expired.finished_at_epoch_ms = Some(now);
                    expired.lease_expires_at_epoch_ms = now;
                    let db_scope = recovery_coordination_scope(&command.scope)?;
                    let lock_id =
                        recovery_execution_lock_id(command.instance_id.0, command.action_id);
                    let token = execution_token(existing.fence_epoch)?;
                    let _ = MySqlFencingAuthority::release_in_transaction(
                        &mut tx, &db_scope, &lock_id, token,
                    )
                    .await
                    .map_err(|e| {
                        WorkflowPortError::Adapter(format!(
                            "release idempotent expired recovery claim fence: {e}"
                        ))
                    })?;
                    let mut audit_action = action.clone();
                    let reason = audit_action.reason_code.clone();
                    let audit_event_id = append_audit(&mut tx, cols, &mut audit_action, "execution_indeterminate", Some(existing.worker_principal),
                        Some(reason), None, serde_json::json!({
                            "execution_id":existing.execution_id,"attempt":existing.attempt_number,"cause":"idempotent_claim_retry_after_expiry"
                        })).await?;
                    expired.outcome_evidence =
                        Some(recovery_audit_evidence_reference(audit_event_id)?);
                    persist_execution_attempt_tx(&mut tx, cols, &expired).await?;
                    if previous
                        .as_ref()
                        .is_some_and(|current| current.execution_id == existing.execution_id)
                    {
                        persist_execution_tx(&mut tx, cols, &expired).await?;
                    }
                    tx.commit()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    return Err(WorkflowPortError::LeaseLost);
                }
                tx.commit()
                    .await
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                return Ok(existing);
            }
            let action = lock_and_validate_recovery_action_tx(
                &mut tx,
                cols,
                &command.scope,
                command.instance_id,
                command.action_id,
            )
            .await?;
            if action.policy_version != command.policy_version {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            ensure_recovery_lease_horizon_tx(
                &mut tx,
                cols,
                command.instance_id,
                command.action_id,
                command.ttl_ms,
            )
            .await?;
            let attempt_number = match previous.as_ref() {
                None => 1,
                Some(record) if record.status == WorkflowRecoveryExecutionStatus::Claimed => {
                    if now < record.lease_expires_at_epoch_ms {
                        return Err(WorkflowPortError::LeaseHeld);
                    }
                    let mut expired = record.clone();
                    expired.status = WorkflowRecoveryExecutionStatus::Indeterminate;
                    expired.last_outcome = Some(WorkflowRecoveryExecutionOutcome::Indeterminate);
                    expired.outcome_evidence = None;
                    expired.updated_at_epoch_ms = now;
                    expired.finished_at_epoch_ms = Some(now);
                    expired.lease_expires_at_epoch_ms = now;
                    let expired_scope = recovery_coordination_scope(&command.scope)?;
                    let expired_lock_id =
                        recovery_execution_lock_id(command.instance_id.0, command.action_id);
                    let expired_token = execution_token(record.fence_epoch)?;
                    // Exact-generation release is best-effort: the KF05 TTL is the final recovery boundary.
                    let _ = MySqlFencingAuthority::release_in_transaction(
                        &mut tx,
                        &expired_scope,
                        &expired_lock_id,
                        expired_token,
                    )
                    .await
                    .map_err(|e| {
                        WorkflowPortError::Adapter(format!(
                            "release expired KF05 recovery execution fence: {e}"
                        ))
                    })?;
                    let mut audit_action = action.clone();
                    let reason = audit_action.reason_code.clone();
                    let audit_event_id = append_audit(&mut tx, cols, &mut audit_action, "execution_indeterminate", Some(record.worker_principal),
                        Some(reason), None, serde_json::json!({
                            "execution_id":record.execution_id,"attempt":record.attempt_number,"cause":"claim_expired_before_reclaim"
                        })).await?;
                    expired.outcome_evidence =
                        Some(recovery_audit_evidence_reference(audit_event_id)?);
                    persist_execution_tx(&mut tx, cols, &expired).await?;
                    persist_execution_attempt_tx(&mut tx, cols, &expired).await?;
                    tx.commit()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    return Err(WorkflowPortError::LeaseLost);
                }
                Some(record) if record.status == WorkflowRecoveryExecutionStatus::Retryable => {
                    if record.attempt_number >= MAX_RECOVERY_EXECUTION_ATTEMPTS {
                        let mut failed = record.clone();
                        failed.status = WorkflowRecoveryExecutionStatus::Failed;
                        failed.last_outcome =
                            Some(WorkflowRecoveryExecutionOutcome::RetryableNotAccepted);
                        failed.updated_at_epoch_ms = now;
                        failed.finished_at_epoch_ms = Some(now);
                        failed.lease_expires_at_epoch_ms = now;
                        persist_execution_tx(&mut tx, cols, &failed).await?;
                        persist_execution_attempt_tx(&mut tx, cols, &failed).await?;
                        let mut audit_action = action.clone();
                        let reason = audit_action.reason_code.clone();
                        let evidence = audit_action.evidence_reference.clone();
                        append_audit(&mut tx, cols, &mut audit_action, "execution_failed", Some(command.principal),
                            Some(reason), Some(evidence), serde_json::json!({
                                "execution_id":record.execution_id,"attempt":record.attempt_number,"cause":"retry_limit_exhausted"
                            })).await?;
                        tx.commit()
                            .await
                            .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                        return Err(WorkflowPortError::IllegalTransition);
                    }
                    record.attempt_number + 1
                }
                Some(_) => return Err(WorkflowPortError::IllegalTransition),
            };
            let db_scope = recovery_coordination_scope(&command.scope)?;
            let lock_id = recovery_execution_lock_id(command.instance_id.0, command.action_id);
            let token = MySqlFencingAuthority::allocate_in_transaction(
                &mut tx,
                &db_scope,
                &lock_id,
                Duration::from_millis(command.ttl_ms),
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("allocate KF05 recovery execution fence: {e}"))
            })?
            .ok_or(WorkflowPortError::LeaseHeld)?;
            MySqlFencingAuthority::check_and_advance_resource_fence(
                &mut tx,
                &db_scope,
                &lock_id,
                lock_id.as_str(),
                token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("check KF05 recovery execution fence: {e}"))
            })?;
            let expires = now.checked_add(command.ttl_ms).ok_or_else(|| {
                WorkflowPortError::Adapter("recovery execution lease expiry overflow".into())
            })?;
            let record = WorkflowRecoveryExecutionRecord {
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                action_id: command.action_id,
                execution_id: command.execution_id,
                worker_principal: command.principal,
                worker_id: command.worker_id,
                policy_version: command.policy_version,
                attempt_number,
                claim_token: command.claim_token,
                fence_epoch: token.epoch(),
                status: WorkflowRecoveryExecutionStatus::Claimed,
                lease_expires_at_epoch_ms: expires,
                created_at_epoch_ms: now,
                claimed_at_epoch_ms: now,
                updated_at_epoch_ms: now,
                finished_at_epoch_ms: None,
                last_outcome: None,
                outcome_evidence: None,
            };
            record.validate()?;
            persist_execution_tx(&mut tx, cols, &record).await?;
            persist_execution_attempt_tx(&mut tx, cols, &record).await?;
            let mut audit_action = action;
            let reason = audit_action.reason_code.clone();
            let evidence = audit_action.evidence_reference.clone();
            append_audit(&mut tx, cols, &mut audit_action, "execution_claimed", Some(command.principal),
                Some(reason), Some(evidence), serde_json::json!({
                    "execution_id":record.execution_id,"worker_id":record.worker_id.as_str(),
                    "attempt":record.attempt_number,"fence_epoch":record.fence_epoch,"lease_expires_at_epoch_ms":record.lease_expires_at_epoch_ms
                })).await?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery execution claim commit: {e}"))
            })?;
            Ok(record)
        })
    }

    fn renew<'a>(
        &'a self,
        command: WorkflowRecoveryExecutionRenewCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionRecord> {
        Box::pin(async move {
            platform_services::workflows::validate_lease_ttl(command.ttl_ms)?;
            command.execution.validate()?;
            if command.principal != command.execution.worker_principal {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            let cols = self.columns(&command.execution.scope)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let _action = lock_and_validate_recovery_action_tx(
                &mut tx,
                cols,
                &command.execution.scope,
                command.execution.instance_id,
                command.execution.action_id,
            )
            .await?;
            let mut current = fetch_execution_tx(
                &mut tx,
                cols,
                command.execution.instance_id.0,
                command.execution.action_id,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
            if current.status != WorkflowRecoveryExecutionStatus::Claimed
                || current.scope != command.execution.scope
                || current.instance_id != command.execution.instance_id
                || current.action_id != command.execution.action_id
                || current.execution_id != command.execution.execution_id
                || current.claim_token != command.execution.claim_token
                || current.worker_id != command.execution.worker_id
                || current.worker_principal != command.principal
                || current.policy_version != command.execution.policy_version
                || current.fence_epoch != command.execution.fence_epoch
                || current.attempt_number != command.execution.attempt_number
            {
                return Err(WorkflowPortError::LeaseLost);
            }
            let now = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
            if now >= current.lease_expires_at_epoch_ms {
                return Err(WorkflowPortError::LeaseLost);
            }
            ensure_recovery_lease_horizon_tx(
                &mut tx,
                cols,
                current.instance_id,
                current.action_id,
                command.ttl_ms,
            )
            .await?;
            let db_scope = recovery_coordination_scope(&current.scope)?;
            let lock_id = recovery_execution_lock_id(current.instance_id.0, current.action_id);
            let token = execution_token(current.fence_epoch)?;
            let renewed = MySqlFencingAuthority::renew_in_transaction(
                &mut tx,
                &db_scope,
                &lock_id,
                token,
                Duration::from_millis(command.ttl_ms),
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("renew KF05 recovery execution fence: {e}"))
            })?;
            if !renewed {
                return Err(WorkflowPortError::LeaseLost);
            }
            MySqlFencingAuthority::check_and_advance_resource_fence(
                &mut tx,
                &db_scope,
                &lock_id,
                lock_id.as_str(),
                token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "check KF05 recovery execution fence on renewal: {e}"
                ))
            })?;
            current.lease_expires_at_epoch_ms =
                now.checked_add(command.ttl_ms).ok_or_else(|| {
                    WorkflowPortError::Adapter("recovery execution renewal expiry overflow".into())
                })?;
            current.updated_at_epoch_ms = now;
            persist_execution_tx(&mut tx, cols, &current).await?;
            persist_execution_attempt_tx(&mut tx, cols, &current).await?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery execution renewal commit: {e}"))
            })?;
            Ok(current)
        })
    }

    fn finish<'a>(
        &'a self,
        command: WorkflowRecoveryExecutionFinishCommand,
    ) -> WorkflowPortFuture<'a, WorkflowRecoveryExecutionRecord> {
        Box::pin(async move {
            command.execution.validate()?;
            if command.principal != command.execution.worker_principal {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            let cols = self.columns(&command.execution.scope)?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let action = lock_and_validate_recovery_action_tx(
                &mut tx,
                cols,
                &command.execution.scope,
                command.execution.instance_id,
                command.execution.action_id,
            )
            .await?;
            let mut current = fetch_execution_tx(
                &mut tx,
                cols,
                command.execution.instance_id.0,
                command.execution.action_id,
                true,
            )
            .await?
            .ok_or(WorkflowPortError::NotFound)?;
            if current.status != WorkflowRecoveryExecutionStatus::Claimed
                || current.scope != command.execution.scope
                || current.instance_id != command.execution.instance_id
                || current.action_id != command.execution.action_id
                || current.execution_id != command.execution.execution_id
                || current.claim_token != command.execution.claim_token
                || current.worker_id != command.execution.worker_id
                || current.worker_principal != command.principal
                || current.policy_version != command.execution.policy_version
                || current.fence_epoch != command.execution.fence_epoch
                || current.attempt_number != command.execution.attempt_number
            {
                return Err(WorkflowPortError::LeaseLost);
            }
            let now = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
            if now >= current.lease_expires_at_epoch_ms {
                return Err(WorkflowPortError::LeaseLost);
            }
            let db_scope = recovery_coordination_scope(&current.scope)?;
            let lock_id = recovery_execution_lock_id(current.instance_id.0, current.action_id);
            let token = execution_token(current.fence_epoch)?;
            MySqlFencingAuthority::check_and_advance_resource_fence(
                &mut tx,
                &db_scope,
                &lock_id,
                lock_id.as_str(),
                token,
            )
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!(
                    "check KF05 recovery execution fence on finish: {e}"
                ))
            })?;
            current.last_outcome = Some(command.outcome);
            current.outcome_evidence = command.evidence.clone();
            current.status = match command.outcome {
                WorkflowRecoveryExecutionOutcome::Succeeded => {
                    WorkflowRecoveryExecutionStatus::Completed
                }
                WorkflowRecoveryExecutionOutcome::RetryableNotAccepted
                    if current.attempt_number < MAX_RECOVERY_EXECUTION_ATTEMPTS =>
                {
                    WorkflowRecoveryExecutionStatus::Retryable
                }
                WorkflowRecoveryExecutionOutcome::RetryableNotAccepted => {
                    WorkflowRecoveryExecutionStatus::Failed
                }
                WorkflowRecoveryExecutionOutcome::Indeterminate => {
                    WorkflowRecoveryExecutionStatus::Indeterminate
                }
                WorkflowRecoveryExecutionOutcome::PermanentFailure => {
                    WorkflowRecoveryExecutionStatus::Failed
                }
            };
            current.updated_at_epoch_ms = now;
            current.finished_at_epoch_ms = Some(now);
            current.lease_expires_at_epoch_ms = now;
            current.validate()?;
            persist_execution_tx(&mut tx, cols, &current).await?;
            persist_execution_attempt_tx(&mut tx, cols, &current).await?;
            let audit_kind = match command.outcome {
                WorkflowRecoveryExecutionOutcome::Succeeded => "execution_completed",
                WorkflowRecoveryExecutionOutcome::RetryableNotAccepted
                    if current.status == WorkflowRecoveryExecutionStatus::Retryable =>
                {
                    "execution_retryable"
                }
                WorkflowRecoveryExecutionOutcome::RetryableNotAccepted => "execution_failed",
                WorkflowRecoveryExecutionOutcome::Indeterminate => "execution_indeterminate",
                WorkflowRecoveryExecutionOutcome::PermanentFailure => "execution_failed",
            };
            let mut audit_action = action;
            let reason = audit_action.reason_code.clone();
            append_audit(&mut tx, cols, &mut audit_action, audit_kind, Some(command.principal),
                Some(reason), command.evidence, serde_json::json!({
                    "execution_id":current.execution_id,"attempt":current.attempt_number,
                    "outcome":command.outcome,"status":current.status.as_str(),"fence_epoch":current.fence_epoch
                })).await?;
            let released =
                MySqlFencingAuthority::release_in_transaction(&mut tx, &db_scope, &lock_id, token)
                    .await
                    .map_err(|e| {
                        WorkflowPortError::Adapter(format!(
                            "release KF05 recovery execution fence: {e}"
                        ))
                    })?;
            if !released {
                return Err(WorkflowPortError::LeaseLost);
            }
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery execution finish commit: {e}"))
            })?;
            Ok(current)
        })
    }

    fn expire_claims<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowRecoveryExecutionRecord>> {
        Box::pin(async move {
            platform_services::workflows::validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut discovery = self
                .pool
                .begin()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let candidates = sqlx::query(
                "SELECT instance_id,action_id FROM platform_workflow_recovery_executions
                 WHERE scope_kind=? AND tenant_scope_id=? AND status='claimed' AND lease_expires_at<=UTC_TIMESTAMP(6)
                 ORDER BY lease_expires_at,instance_id,action_id LIMIT ?",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(i64::try_from(limit).map_err(|_|WorkflowPortError::InvalidPageSize)?)
             .fetch_all(&mut *discovery).await.map_err(|e|WorkflowPortError::Adapter(format!("MySQL recovery claim expiry discovery: {e}")))?;
            discovery
                .commit()
                .await
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let mut expired = Vec::new();
            for candidate in candidates {
                let instance_id: Uuid = candidate
                    .try_get("instance_id")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let action_id = WorkflowRecoveryActionId(
                    candidate
                        .try_get("action_id")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                );
                let mut tx = self
                    .pool
                    .begin()
                    .await
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let _instance = sqlx::query("SELECT instance_id FROM platform_workflow_instances WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? FOR UPDATE")
                    .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).fetch_optional(&mut *tx).await
                    .map_err(|e|WorkflowPortError::Adapter(e.to_string()))?
                    .ok_or(WorkflowPortError::NotFound)?;
                let Some(action) =
                    fetch_action_tx(&mut tx, cols, instance_id, Some(action_id.0), None, true)
                        .await?
                else {
                    tx.rollback()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    continue;
                };
                let Some(mut execution) =
                    fetch_execution_tx(&mut tx, cols, instance_id, action_id, true).await?
                else {
                    tx.rollback()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    continue;
                };
                if execution.scope != *scope
                    || execution.instance_id
                        != platform_services::workflows::WorkflowInstanceId(instance_id)
                    || execution.action_id != action_id
                {
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                let now = MySqlWorkflowStorage::db_now_ms(&mut tx).await?;
                if execution.status == WorkflowRecoveryExecutionStatus::Claimed
                    && now >= execution.lease_expires_at_epoch_ms
                {
                    execution.status = WorkflowRecoveryExecutionStatus::Indeterminate;
                    execution.last_outcome = Some(WorkflowRecoveryExecutionOutcome::Indeterminate);
                    execution.outcome_evidence = None;
                    execution.updated_at_epoch_ms = now;
                    execution.finished_at_epoch_ms = Some(now);
                    execution.lease_expires_at_epoch_ms = now;
                    let db_scope = recovery_coordination_scope(scope)?;
                    let lock_id = recovery_execution_lock_id(instance_id, action_id);
                    let token = execution_token(execution.fence_epoch)?;
                    let _ = MySqlFencingAuthority::release_in_transaction(
                        &mut tx, &db_scope, &lock_id, token,
                    )
                    .await
                    .map_err(|e| {
                        WorkflowPortError::Adapter(format!(
                            "release expired KF05 recovery execution fence: {e}"
                        ))
                    })?;
                    let mut audit_action = action;
                    let reason = audit_action.reason_code.clone();
                    let audit_event_id = append_audit(&mut tx, cols, &mut audit_action, "execution_indeterminate", Some(execution.worker_principal),
                        Some(reason), None, serde_json::json!({
                            "execution_id":execution.execution_id,"attempt":execution.attempt_number,"cause":"execution_lease_expired"
                        })).await?;
                    execution.outcome_evidence =
                        Some(recovery_audit_evidence_reference(audit_event_id)?);
                    persist_execution_tx(&mut tx, cols, &execution).await?;
                    persist_execution_attempt_tx(&mut tx, cols, &execution).await?;
                    tx.commit()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    expired.push(execution);
                } else {
                    tx.commit()
                        .await
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                }
            }
            Ok(expired)
        })
    }
}

// -----------------------------------------------------------------------------
// KF06 CONT-05-04-02-02-01: exact source reads for operation-specific handlers.
// -----------------------------------------------------------------------------

use platform_services::workflows::{
    AttemptId, StepAttemptRecord, WorkflowEvent, WorkflowRecoverySourceStore,
};

impl WorkflowRecoverySourceStore for MySqlWorkflowStorage {
    fn get_event<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: platform_services::workflows::WorkflowInstanceId,
        event_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowEvent>> {
        Box::pin(async move {
            if event_id.is_nil() || instance_id.0.is_nil() {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source event begin: {e}"))
            })?;
            let payload: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT event_payload FROM platform_workflow_events
                 WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND event_id=?",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(instance_id.0)
            .bind(event_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source event read: {e}"))
            })?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source event commit: {e}"))
            })?;
            let Some(payload) = payload else {
                return Ok(None);
            };
            let event: WorkflowEvent = serde_json::from_value(payload).map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source event JSON: {e}"))
            })?;
            if event.scope != *scope
                || event.instance_id != instance_id
                || event.event_id != event_id
            {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            Ok(Some(event))
        })
    }

    fn get_attempt<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: platform_services::workflows::WorkflowInstanceId,
        attempt_id: AttemptId,
    ) -> WorkflowPortFuture<'a, Option<StepAttemptRecord>> {
        Box::pin(async move {
            if attempt_id.0.is_nil() || instance_id.0.is_nil() {
                return Err(WorkflowPortError::IllegalTransition);
            }
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source attempt begin: {e}"))
            })?;
            let payload: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_step_attempts
                 WHERE scope_kind=? AND tenant_scope_id=? AND instance_id=? AND attempt_id=?",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(instance_id.0)
            .bind(attempt_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source attempt read: {e}"))
            })?;
            tx.commit().await.map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source attempt commit: {e}"))
            })?;
            let Some(payload) = payload else {
                return Ok(None);
            };
            let attempt: StepAttemptRecord = serde_json::from_value(payload).map_err(|e| {
                WorkflowPortError::Adapter(format!("MySQL recovery source attempt JSON: {e}"))
            })?;
            if attempt.intent.scope != *scope
                || attempt.intent.instance_id != instance_id
                || attempt.intent.attempt_id != attempt_id
            {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            attempt.intent.validate().map_err(|e| {
                WorkflowPortError::Adapter(format!("invalid MySQL recovery source attempt: {e}"))
            })?;
            Ok(Some(attempt))
        })
    }
}

mod commit;
