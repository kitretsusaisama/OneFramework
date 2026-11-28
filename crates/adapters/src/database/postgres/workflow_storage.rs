//! PostgreSQL durable workflow storage (KF06 CONT-03).
//!
//! Implements immutable definitions, atomic workflow transitions, database-clock leases,
//! step/checkpoint and compensation ledgers, approval decisions, and fenced timer claims.
use crate::database::workflow_scope::{db_i64, from_db_i64, WorkflowAccessScope};
use platform_services::workflows::{
    validate_lease_ttl, validate_page_size, ApprovalDecisionCommit, ApprovalDecisionCommitResult,
    ApprovalDecisionRecord, ApprovalGateExpiryRecord, ApprovalGateSnapshot,
    ApprovalOperationsStore, ApprovalStore, AttemptId, BeginCompensationCommit,
    CompensationOutcomeCommit, CompensationRecord, CompensationStartCommit, CompensationStore,
    CreateWorkflowInstance, DefinitionReference, DefinitionRegistration,
    DurableWorkflowExecutionLeaseStore, EventSequence, EventWaitRegistration, FailureClass,
    FenceGeneration, InstanceVersion, OutcomeCertainty, RunGeneration, StepAttemptIntent,
    StepAttemptRecord, StepAttemptState, StepAttemptStore, StepCompletionCommit,
    TimerClaimCompletion, TimerStore, WorkerId, WorkflowCheckpointRecord, WorkflowCheckpointStore,
    WorkflowCompensationWorkDiscovery, WorkflowDeadlineExpiryRecord, WorkflowDeadlineStore,
    WorkflowDefinitionManifest, WorkflowDefinitionRegistry, WorkflowEvent, WorkflowEventStore,
    WorkflowEventType, WorkflowEventWaitRecord, WorkflowEventWaitRegistrationResult,
    WorkflowEventWaitStatus, WorkflowEventWaitStore, WorkflowExecutionLeaseStore,
    WorkflowInstanceId, WorkflowInstanceRecord, WorkflowLease, WorkflowPortError,
    WorkflowPortFuture, WorkflowRepository, WorkflowScope, WorkflowSignalAcceptance,
    WorkflowSignalCommand, WorkflowSignalRecord, WorkflowSignalStatus, WorkflowState,
    WorkflowTimer, WorkflowTimerClaim, WorkflowTransitionCommit, WorkflowWakeup,
};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Clone)]
pub struct PgWorkflowStorage {
    pool: PgPool,
    access_scope: WorkflowAccessScope,
}

impl PgWorkflowStorage {
    pub fn new(pool: PgPool, access_scope: WorkflowAccessScope) -> Result<Self, WorkflowPortError> {
        if matches!(access_scope, WorkflowAccessScope::Tenant(id) if id.is_nil()) {
            return Err(WorkflowPortError::ScopeMismatch);
        }
        Ok(Self { pool, access_scope })
    }

    /// Validate the workflow lease in the SAME transaction as a protected
    /// resource mutation. The shared lock is held until commit, so lease
    /// turnover cannot pass an already-authorized write. Call this before
    /// taking domain-row locks to preserve the global order:
    /// workflow lease -> resource fence -> domain rows.
    ///
    /// This is a per-workflow execution ownership check. Resources shared by
    /// multiple workflows MUST additionally use `PgFencingAuthority` with a
    /// resource-specific lock id and `check_and_advance_resource_fence` in
    /// this same transaction; per-instance workflow generations are not a
    /// substitute for resource-scoped KF05 fencing.
    pub async fn verify_compensation_workflow_fence_in_transaction(
        tx: &mut Transaction<'_, Postgres>,
        access_scope: WorkflowAccessScope,
        scope: &WorkflowScope,
        lease: &WorkflowLease,
    ) -> Result<(), WorkflowPortError> {
        if lease.scope != *scope
            || lease.instance_id.0.is_nil()
            || lease.lease_id.is_nil()
            || lease.owner_id.as_str().is_empty()
            || lease.owner_id.as_str().len() > 128
        {
            return Err(WorkflowPortError::ScopeMismatch);
        }
        let cols = access_scope.authorize(scope)?;
        Self::set_tenant_context(tx, scope).await?;
        let row = sqlx::query(
            "SELECT lease_id FROM platform_workflow_execution_leases
             WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
               AND lease_id=$4 AND owner_id=$5 AND fence_generation=$6
               AND lease_expires_at > clock_timestamp()
               AND EXISTS (
                   SELECT 1 FROM platform_workflow_instances i
                   WHERE i.scope_kind=platform_workflow_execution_leases.scope_kind
                     AND i.tenant_scope_id=platform_workflow_execution_leases.tenant_scope_id
                     AND i.instance_id=platform_workflow_execution_leases.instance_id
                     AND i.deadline_at>clock_timestamp()
                     AND state='compensating'
               ) FOR SHARE",
        )
        .bind(cols.kind)
        .bind(cols.tenant_scope_id)
        .bind(lease.instance_id.0)
        .bind(lease.lease_id)
        .bind(lease.owner_id.as_str())
        .bind(db_i64(
            lease.fence_generation.get(),
            "workflow fence generation",
        )?)
        .fetch_optional(&mut **tx)
        .await
        .map_err(pg_error)?;
        if row.is_none() {
            return Err(WorkflowPortError::LeaseLost);
        }
        // Retain a shared lock on the workflow row until the caller commits its domain
        // transaction. A terminal transition must not race past an already-authorized
        // resource write; ordering remains execution lease -> workflow instance -> resource.
        let active = sqlx::query(
            "SELECT instance_id FROM platform_workflow_instances
             WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
               AND deadline_at>clock_timestamp()
               AND state='compensating' FOR SHARE",
        )
        .bind(cols.kind)
        .bind(cols.tenant_scope_id)
        .bind(lease.instance_id.0)
        .fetch_optional(&mut **tx)
        .await
        .map_err(pg_error)?;
        if active.is_some() {
            Ok(())
        } else {
            Err(WorkflowPortError::LeaseLost)
        }
    }

    fn columns(
        &self,
        scope: &WorkflowScope,
    ) -> Result<crate::database::workflow_scope::WorkflowScopeColumns, WorkflowPortError> {
        self.access_scope.authorize(scope)
    }

    async fn set_tenant_context(
        tx: &mut Transaction<'_, Postgres>,
        scope: &WorkflowScope,
    ) -> Result<(), WorkflowPortError> {
        if let WorkflowScope::Tenant(tenant) = scope {
            sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
                .bind(tenant.0.to_string())
                .execute(&mut **tx)
                .await
                .map_err(pg_error)?;
        }
        Ok(())
    }

    async fn db_now_ms(tx: &mut Transaction<'_, Postgres>) -> Result<u64, WorkflowPortError> {
        let value: i64 = sqlx::query_scalar(
            "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(pg_error)?;
        from_db_i64(value, "database epoch milliseconds")
    }

    async fn insert_event(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        event: &WorkflowEvent,
    ) -> Result<(), WorkflowPortError> {
        let payload = serde_json::to_value(event).map_err(json_error)?;
        sqlx::query(
            "INSERT INTO platform_workflow_events
             (scope_kind, tenant_id, tenant_scope_id, instance_id, event_sequence, event_id, event_payload)
             VALUES ($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(cols.kind)
        .bind(cols.tenant_id)
        .bind(cols.tenant_scope_id)
        .bind(event.instance_id.0)
        .bind(db_i64(event.sequence.get(), "event sequence")?)
        .bind(event.event_id)
        .bind(payload)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;
        Ok(())
    }

    async fn insert_wakeup(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        wakeup: &WorkflowWakeup,
    ) -> Result<(), WorkflowPortError> {
        if wakeup.not_before_delay_ms > platform_services::workflows::MAX_RETRY_DELAY_MS {
            return Err(WorkflowPortError::Adapter(
                "workflow wake-up delay exceeds configured bound".into(),
            ));
        }
        let delay = db_i64(wakeup.not_before_delay_ms, "workflow wake-up delay")?;
        sqlx::query(
            "INSERT INTO platform_workflow_wakeups
             (scope_kind, tenant_id, tenant_scope_id, event_id, instance_id, reason, available_at)
             VALUES ($1,$2,$3,$4,$5,$6,clock_timestamp() + ($7 * interval '1 millisecond'))",
        )
        .bind(cols.kind)
        .bind(cols.tenant_id)
        .bind(cols.tenant_scope_id)
        .bind(wakeup.event_id)
        .bind(wakeup.instance_id.0)
        .bind(wakeup.reason.as_str())
        .bind(delay)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;

        // KF04 is the only event relay. The wake-up row and the canonical
        // transactional outbox record are committed by the caller's same DB tx.
        let payload = serde_json::json!({
            "schema": "kelson.workflow.wakeup.v1",
            "event_id": wakeup.event_id,
            "scope_kind": cols.kind,
            "tenant_id": cols.tenant_id,
            "instance_id": wakeup.instance_id.0,
            "reason": wakeup.reason.as_str(),
        });
        sqlx::query(
            "INSERT INTO platform_outbox
             (id, tenant_id, tenant_scope_id, idempotency_key, event_type, topic, payload,
              available_at_epoch_ms, created_at_epoch_ms)
             VALUES ($1,$2,$3,$4,'kelson.workflow.wakeup.v1','kelson.workflow.wakeup',$5,
                     floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $6,
                     floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)",
        )
        .bind(wakeup.event_id)
        .bind(cols.tenant_id)
        .bind(cols.tenant_scope_id)
        .bind(format!("workflow-wakeup:{}", wakeup.event_id))
        .bind(payload)
        .bind(delay)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;
        Ok(())
    }

    async fn insert_timer(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        timer: &WorkflowTimer,
        expected_generation: RunGeneration,
    ) -> Result<(), WorkflowPortError> {
        if timer.generation != expected_generation {
            return Err(WorkflowPortError::ScopeMismatch);
        }
        let payload = serde_json::to_value(timer).map_err(json_error)?;
        let due_ms = db_i64(timer.due_at_epoch_ms, "timer due time")?;
        sqlx::query(
            "INSERT INTO platform_workflow_timers
             (scope_kind, tenant_id, tenant_scope_id, timer_id, instance_id, due_at, run_generation, kind, record_payload)
             VALUES ($1,$2,$3,$4,$5,to_timestamp($6::double precision / 1000.0),$7,$8,$9)",
        )
        .bind(cols.kind)
        .bind(cols.tenant_id)
        .bind(cols.tenant_scope_id)
        .bind(timer.timer_id)
        .bind(timer.instance_id.0)
        .bind(due_ms)
        .bind(db_i64(timer.generation.get(), "timer generation")?)
        .bind(timer.kind.as_str())
        .bind(payload)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;
        Ok(())
    }

    async fn apply_timer_state_transition(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        instance_id: WorkflowInstanceId,
        generation: RunGeneration,
        from: WorkflowState,
        to: WorkflowState,
    ) -> Result<(), WorkflowPortError> {
        let generation = db_i64(generation.get(), "timer run generation")?;
        if to == WorkflowState::Suspended && from != WorkflowState::Suspended {
            sqlx::query(
                "UPDATE platform_workflow_timers SET status='suspended',
                 remaining_ms=GREATEST(0,floor(extract(epoch FROM (due_at-clock_timestamp()))*1000)::bigint),
                 lease_id=NULL,owner_id=NULL,lease_expires_at=NULL
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4
                   AND status IN ('pending','claimed')",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(generation)
             .execute(&mut **tx).await.map_err(pg_error)?;
        } else if from == WorkflowState::Suspended && to == WorkflowState::Resuming {
            sqlx::query(
                "UPDATE platform_workflow_timers SET status='pending',
                 due_at=clock_timestamp()+(COALESCE(remaining_ms,0)*interval '1 millisecond'),remaining_ms=NULL
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4 AND status='suspended'",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(generation)
             .execute(&mut **tx).await.map_err(pg_error)?;
            // A signal matched while the instance was suspended is durable but must not
            // wake a deliberately suspended workflow. Release its deterministic wake-up
            // exactly once in the same transaction that resumes the instance.
            let deferred = sqlx::query(
                "SELECT wait_id,signal_id,record_payload FROM platform_workflow_event_waits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
                   AND run_generation=$4 AND status='matched_suspended' FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(instance_id.0)
            .bind(generation)
            .fetch_all(&mut **tx)
            .await
            .map_err(pg_error)?;
            for row in deferred {
                let wait_id: Uuid = row.try_get("wait_id").map_err(pg_error)?;
                let signal_id: Uuid = row.try_get("signal_id").map_err(pg_error)?;
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                let mut wait: WorkflowEventWaitRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if wait.wait_id != wait_id
                    || wait.matched_signal_id != Some(signal_id)
                    || wait.run_generation.get()
                        != from_db_i64(generation, "event-wait generation")?
                    || wait.status != WorkflowEventWaitStatus::MatchedSuspended
                {
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                wait.status = WorkflowEventWaitStatus::Matched;
                wait.validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let record = serde_json::to_value(&wait).map_err(json_error)?;
                let changed = sqlx::query(
                    "UPDATE platform_workflow_event_waits SET status='matched',record_payload=$1,updated_at=clock_timestamp()
                     WHERE scope_kind=$2 AND tenant_scope_id=$3 AND wait_id=$4 AND status='matched_suspended'",
                ).bind(record).bind(cols.kind).bind(cols.tenant_scope_id).bind(wait_id)
                 .execute(&mut **tx).await.map_err(pg_error)?;
                if changed.rows_affected() != 1 {
                    return Err(WorkflowPortError::VersionConflict);
                }
                let event_id = kf06_event_wait_matched_event_id(wait_id, signal_id);
                let wakeup = WorkflowWakeup {
                    event_id,
                    scope: wait.scope.clone(),
                    instance_id: wait.instance_id,
                    reason: platform_services::workflows::WakeupReason::parse("event.wait.matched")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                    not_before_delay_ms: 0,
                };
                Self::insert_wakeup(tx, cols, &wakeup).await?;
            }
        } else if to.is_terminal() {
            sqlx::query(
                "UPDATE platform_workflow_timers SET status='cancelled',remaining_ms=NULL,
                 lease_id=NULL,owner_id=NULL,lease_expires_at=NULL
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status IN ('pending','claimed','suspended')",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
             .execute(&mut **tx).await.map_err(pg_error)?;
            sqlx::query("UPDATE platform_workflow_event_waits SET status='cancelled',record_payload=jsonb_set(record_payload,'{status}','\"cancelled\"'::jsonb),updated_at=clock_timestamp() WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status='waiting'")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
                .execute(&mut **tx).await.map_err(pg_error)?;
            sqlx::query("UPDATE platform_workflow_signals SET status='expired',record_payload=jsonb_set(record_payload,'{status}','\"expired\"'::jsonb) WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status='pending'")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
                .execute(&mut **tx).await.map_err(pg_error)?;
        }
        Ok(())
    }

    async fn pause_inserted_timer(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        timer: &WorkflowTimer,
    ) -> Result<(), WorkflowPortError> {
        sqlx::query(
            "UPDATE platform_workflow_timers SET status='suspended',
             remaining_ms=GREATEST(0,floor(extract(epoch FROM (due_at-clock_timestamp()))*1000)::bigint)
             WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND timer_id=$4 AND status='pending'",
        )
        .bind(cols.kind).bind(cols.tenant_scope_id).bind(timer.instance_id.0).bind(timer.timer_id)
        .execute(&mut **tx).await.map_err(pg_error)?;
        Ok(())
    }

    async fn insert_gate(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        instance_id: WorkflowInstanceId,
        gate: &platform_services::workflows::ApprovalGateIntent,
    ) -> Result<(), WorkflowPortError> {
        let payload = serde_json::to_value(gate).map_err(json_error)?;
        sqlx::query(
            "INSERT INTO platform_workflow_approval_gates
             (scope_kind, tenant_id, tenant_scope_id, instance_id, gate_id, policy_version,
              required_approvals, require_distinct_approvers, dual_control, expires_at, record_payload)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,
                     clock_timestamp() + ($10 * interval '1 millisecond'),$11)",
        )
        .bind(cols.kind)
        .bind(cols.tenant_id)
        .bind(cols.tenant_scope_id)
        .bind(instance_id.0)
        .bind(gate.gate_id.as_str())
        .bind(gate.policy_version.as_str())
        .bind(i16::from(gate.required_approvals))
        .bind(gate.require_distinct_approvers)
        .bind(gate.dual_control)
        .bind(db_i64(gate.expires_after_ms, "approval expiry")?)
        .bind(payload)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;
        Ok(())
    }

    async fn verify_execution_lease(
        tx: &mut Transaction<'_, Postgres>,
        cols: crate::database::workflow_scope::WorkflowScopeColumns,
        instance_id: WorkflowInstanceId,
        lease_id: Uuid,
        owner_id: &str,
        fence_generation: u64,
    ) -> Result<(), WorkflowPortError> {
        let row = sqlx::query(
            "SELECT lease_id FROM platform_workflow_execution_leases
             WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND lease_id=$4
               AND owner_id=$5 AND fence_generation=$6 AND lease_expires_at > clock_timestamp()
               AND EXISTS (SELECT 1 FROM platform_workflow_instances i
                           WHERE i.scope_kind=platform_workflow_execution_leases.scope_kind
                             AND i.tenant_scope_id=platform_workflow_execution_leases.tenant_scope_id
                             AND i.instance_id=platform_workflow_execution_leases.instance_id
                             AND i.deadline_at>clock_timestamp()
                             AND i.state NOT IN ('completed','failed','cancelled','quarantined')) FOR UPDATE",
        )
        .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(lease_id)
        .bind(owner_id).bind(db_i64(fence_generation, "fence generation")?)
        .fetch_optional(&mut **tx).await.map_err(pg_error)?;
        if row.is_some() {
            Ok(())
        } else {
            Err(WorkflowPortError::LeaseLost)
        }
    }
}

impl WorkflowDefinitionRegistry for PgWorkflowStorage {
    fn register<'a>(
        &'a self,
        scope: WorkflowScope,
        manifest: WorkflowDefinitionManifest,
    ) -> WorkflowPortFuture<'a, DefinitionRegistration> {
        Box::pin(async move {
            let cols = self.columns(&scope)?;
            manifest
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let reference = manifest
                .reference(scope.clone())
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let canonical_value: serde_json::Value = serde_json::from_slice(
                &manifest
                    .canonical_bytes()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
            )
            .map_err(json_error)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &scope).await?;
            let inserted = sqlx::query(
                "INSERT INTO platform_workflow_definitions
                 (scope_kind, tenant_id, tenant_scope_id, workflow_id, definition_version, definition_digest, manifest)
                 VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING",
            )
            .bind(cols.kind)
            .bind(cols.tenant_id)
            .bind(cols.tenant_scope_id)
            .bind(manifest.workflow_id.as_str())
            .bind(db_i64(manifest.version.get(), "definition version")?)
            .bind(reference.digest.as_str())
            .bind(canonical_value)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?
            .rows_affected() == 1;
            let stored: String = sqlx::query_scalar(
                "SELECT definition_digest FROM platform_workflow_definitions
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND workflow_id=$3 AND definition_version=$4",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(manifest.workflow_id.as_str())
            .bind(db_i64(manifest.version.get(), "definition version")?)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or_else(|| WorkflowPortError::Adapter("definition insert did not become visible".into()))?;
            if stored != reference.digest.as_str() {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::DefinitionVersionConflict);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(DefinitionRegistration {
                reference,
                inserted,
            })
        })
    }

    fn get<'a>(
        &'a self,
        reference: &'a DefinitionReference,
    ) -> WorkflowPortFuture<'a, Option<WorkflowDefinitionManifest>> {
        Box::pin(async move {
            let cols = self.columns(&reference.scope)?;
            reference
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &reference.scope).await?;
            let row = sqlx::query(
                "SELECT definition_digest, manifest FROM platform_workflow_definitions
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND workflow_id=$3 AND definition_version=$4",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(reference.workflow_id.as_str())
            .bind(db_i64(reference.version.get(), "definition version")?)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;
            let result = if let Some(row) = row {
                let digest: String = row.try_get("definition_digest").map_err(pg_error)?;
                let manifest: serde_json::Value = row.try_get("manifest").map_err(pg_error)?;
                if digest != reference.digest.as_str() {
                    None
                } else {
                    let decoded: WorkflowDefinitionManifest =
                        serde_json::from_value(manifest).map_err(json_error)?;
                    if decoded
                        .digest()
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?
                        != reference.digest
                    {
                        return Err(WorkflowPortError::DefinitionVersionConflict);
                    }
                    Some(decoded)
                }
            } else {
                None
            };
            tx.commit().await.map_err(pg_error)?;
            Ok(result)
        })
    }
}

impl WorkflowRepository for PgWorkflowStorage {
    fn create<'a>(
        &'a self,
        command: CreateWorkflowInstance,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&command.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &command.scope).await?;
            let definition_row = sqlx::query(
                "SELECT definition_digest,manifest FROM platform_workflow_definitions
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND workflow_id=$3 AND definition_version=$4 FOR SHARE",
            )
            .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.definition.workflow_id.as_str())
            .bind(db_i64(command.definition.version.get(), "definition version")?)
            .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            let Some(definition_row) = definition_row else {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::NotFound);
            };
            let definition_digest: String = definition_row
                .try_get("definition_digest")
                .map_err(pg_error)?;
            let definition_manifest: serde_json::Value =
                definition_row.try_get("manifest").map_err(pg_error)?;
            if definition_digest != command.definition.digest.as_str() {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::NotFound);
            }
            let manifest: WorkflowDefinitionManifest =
                serde_json::from_value(definition_manifest).map_err(json_error)?;
            let now = Self::db_now_ms(&mut tx).await?;
            let deadline_at_epoch_ms = now
                .checked_add(manifest.max_runtime_ms)
                .ok_or_else(|| WorkflowPortError::Adapter("workflow deadline overflow".into()))?;
            let record = WorkflowInstanceRecord {
                scope: command.scope.clone(),
                id: command.id,
                definition: command.definition.clone(),
                state: WorkflowState::Created,
                input: command.input.clone(),
                current_output: serde_json::Value::Null,
                current_step: None,
                run_generation: RunGeneration::new(1)?,
                version: InstanceVersion::new(1)?,
                created_at_epoch_ms: now,
                updated_at_epoch_ms: now,
            };
            let payload = serde_json::to_value(&record).map_err(json_error)?;
            sqlx::query(
                "INSERT INTO platform_workflow_instances
                 (scope_kind,tenant_id,tenant_scope_id,instance_id,workflow_id,definition_version,definition_digest,state,
                  run_generation,instance_version,current_step_id,record_payload,deadline_at)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,1,1,NULL,$9,to_timestamp($10::double precision / 1000.0))",
            )
            .bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(command.id.0)
            .bind(command.definition.workflow_id.as_str()).bind(db_i64(command.definition.version.get(), "definition version")?)
            .bind(command.definition.digest.as_str()).bind(state_key(WorkflowState::Created)).bind(payload)
            .bind(db_i64(deadline_at_epoch_ms, "workflow deadline")?)
            .execute(&mut *tx).await.map_err(pg_error)?;
            sqlx::query(
                "INSERT INTO platform_workflow_execution_leases
                 (scope_kind,tenant_id,tenant_scope_id,instance_id) VALUES ($1,$2,$3,$4)",
            )
            .bind(cols.kind)
            .bind(cols.tenant_id)
            .bind(cols.tenant_scope_id)
            .bind(command.id.0)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: command.created_event_id,
                scope: command.scope.clone(),
                instance_id: command.id,
                sequence: EventSequence::new(1)?,
                instance_version: record.version,
                event_type: command.created_event_type.clone(),
                actor: command.actor,
                correlation_id: command.correlation_id,
                causation_id: None,
                payload: command.created_event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = &command.wakeup {
                Self::insert_wakeup(&mut tx, cols, wakeup).await?;
            }
            if let Some(timer) = &command.scheduled_timer {
                Self::insert_timer(&mut tx, cols, timer, record.run_generation).await?;
                if record.state == WorkflowState::Suspended {
                    Self::pause_inserted_timer(&mut tx, cols, timer).await?;
                }
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(record)
        })
    }

    fn get<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
    ) -> WorkflowPortFuture<'a, Option<WorkflowInstanceRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let payload: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            payload
                .map(|v| serde_json::from_value(v).map_err(json_error))
                .transpose()
        })
    }

    fn commit_transition<'a>(
        &'a self,
        command: WorkflowTransitionCommit,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&command.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &command.scope).await?;
            let payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut record: WorkflowInstanceRecord =
                serde_json::from_value(payload).map_err(json_error)?;
            if record.scope != command.scope {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }
            if record.version != command.expected_version || record.state != command.expected_state
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let next_version = record
                .version
                .next()
                .ok_or_else(|| WorkflowPortError::Adapter("instance version exhausted".into()))?;
            let now = Self::db_now_ms(&mut tx).await?;
            record.state = command.new_state;
            record.current_step = command.new_current_step.clone();
            if let Some(output) = &command.new_output {
                record.current_output = output.clone();
            }
            record.version = next_version;
            record.updated_at_epoch_ms = now;
            let new_payload = serde_json::to_value(&record).map_err(json_error)?;
            let updated = sqlx::query(
                "UPDATE platform_workflow_instances SET state=$1,current_step_id=$2,instance_version=$3,record_payload=$4,updated_at=clock_timestamp()
                 WHERE scope_kind=$5 AND tenant_scope_id=$6 AND instance_id=$7 AND instance_version=$8",
            ).bind(state_key(record.state)).bind(record.current_step.as_ref().map(|v| v.as_str()))
             .bind(db_i64(record.version.get(), "instance version")?).bind(new_payload)
             .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0)
             .bind(db_i64(command.expected_version.get(), "expected instance version")?)
             .execute(&mut *tx).await.map_err(pg_error)?;
            if updated.rows_affected() != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            Self::apply_timer_state_transition(
                &mut tx,
                cols,
                command.instance_id,
                record.run_generation,
                command.expected_state,
                command.new_state,
            )
            .await?;
            let sequence: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0)
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: command.event_id,
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: record.version,
                event_type: command.event_type.clone(),
                actor: command.actor,
                correlation_id: command.correlation_id,
                causation_id: command.causation_id,
                payload: command.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = &command.wakeup {
                Self::insert_wakeup(&mut tx, cols, wakeup).await?;
            }
            if let Some(gate) = &command.approval_gate {
                Self::insert_gate(&mut tx, cols, command.instance_id, gate).await?;
            }
            if let Some(timer) = &command.scheduled_timer {
                Self::insert_timer(&mut tx, cols, timer, record.run_generation).await?;
                if record.state == WorkflowState::Suspended {
                    Self::pause_inserted_timer(&mut tx, cols, timer).await?;
                }
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(record)
        })
    }

    fn commit_step_completion<'a>(
        &'a self,
        command: StepCompletionCommit,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&command.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &command.scope).await?;
            Self::verify_execution_lease(
                &mut tx,
                cols,
                command.instance_id,
                command.lease_id,
                command.lease_owner_id.as_str(),
                command.fence_generation.get(),
            )
            .await?;
            let value:serde_json::Value=sqlx::query_scalar("SELECT record_payload FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut record: WorkflowInstanceRecord =
                serde_json::from_value(value).map_err(json_error)?;
            if record.scope != command.scope {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }
            if record.version != command.expected_instance_version
                || record.state != command.expected_state
                || record.run_generation != command.run_generation
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let attempt_value:serde_json::Value=sqlx::query_scalar("SELECT record_payload FROM platform_workflow_step_attempts WHERE scope_kind=$1 AND tenant_scope_id=$2 AND attempt_id=$3 FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.attempt_id.0).fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut attempt: StepAttemptRecord =
                serde_json::from_value(attempt_value).map_err(json_error)?;
            if attempt.intent.instance_id != command.instance_id
                || attempt.intent.run_generation != command.run_generation
                || attempt.intent.step_id != command.step_id
                || attempt.intent.effect_id != command.effect_id
                || attempt.state != StepAttemptState::Running
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            let now = Self::db_now_ms(&mut tx).await?;
            attempt.state = command.outcome;
            attempt.certainty = Some(command.certainty);
            attempt.failure_class = command.failure_class.clone();
            attempt.output = command.output.clone();
            attempt.finished_at_epoch_ms = Some(now);
            let attempt_json = serde_json::to_value(&attempt).map_err(json_error)?;
            sqlx::query("UPDATE platform_workflow_step_attempts SET state=$1,record_payload=$2,finished_at=clock_timestamp() WHERE scope_kind=$3 AND tenant_scope_id=$4 AND attempt_id=$5")
                .bind(attempt_state_key(command.outcome)).bind(attempt_json).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.attempt_id.0)
                .execute(&mut *tx).await.map_err(pg_error)?;
            if command.outcome == StepAttemptState::Succeeded {
                let output = command
                    .output
                    .clone()
                    .expect("validated successful completion has output");
                let digest =
                    platform_services::workflows::EffectRequestDigest::for_payload(&output)
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let checkpoint = WorkflowCheckpointRecord {
                    scope: command.scope.clone(),
                    instance_id: command.instance_id,
                    run_generation: command.run_generation,
                    step_id: command.step_id.clone(),
                    attempt_id: command.attempt_id,
                    effect_id: command.effect_id,
                    output: output.clone(),
                    output_sha256: digest.as_str().to_owned(),
                    completed_at_epoch_ms: now,
                };
                let checkpoint_json = serde_json::to_value(&checkpoint).map_err(json_error)?;
                sqlx::query("INSERT INTO platform_workflow_checkpoints(scope_kind,tenant_id,tenant_scope_id,instance_id,run_generation,step_id,attempt_id,effect_id,output_payload,output_sha256,record_payload) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
                    .bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(command.instance_id.0).bind(db_i64(command.run_generation.get(),"run generation")?)
                    .bind(command.step_id.as_str()).bind(command.attempt_id.0).bind(command.effect_id.0).bind(output).bind(digest.as_str()).bind(checkpoint_json)
                    .execute(&mut *tx).await.map_err(pg_error)?;
            }
            let next = record
                .version
                .next()
                .ok_or_else(|| WorkflowPortError::Adapter("instance version exhausted".into()))?;
            record.state = command.next_state;
            record.current_step = command.next_step.clone();
            if let Some(output) = &command.output {
                record.current_output = output.clone();
            }
            record.version = next;
            record.updated_at_epoch_ms = now;
            let updated_json = serde_json::to_value(&record).map_err(json_error)?;
            let changed=sqlx::query("UPDATE platform_workflow_instances SET state=$1,current_step_id=$2,instance_version=$3,record_payload=$4,updated_at=clock_timestamp() WHERE scope_kind=$5 AND tenant_scope_id=$6 AND instance_id=$7 AND instance_version=$8")
                .bind(state_key(record.state)).bind(record.current_step.as_ref().map(|v|v.as_str())).bind(db_i64(record.version.get(),"instance version")?).bind(updated_json)
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).bind(db_i64(command.expected_instance_version.get(),"expected instance version")?)
                .execute(&mut *tx).await.map_err(pg_error)?;
            if changed.rows_affected() != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            Self::apply_timer_state_transition(
                &mut tx,
                cols,
                command.instance_id,
                record.run_generation,
                command.expected_state,
                command.next_state,
            )
            .await?;
            let sequence:i64=sqlx::query_scalar("SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_one(&mut *tx).await.map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: command.event_id,
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: record.version,
                event_type: command.event_type.clone(),
                actor: None,
                correlation_id: None,
                causation_id: Some(command.attempt_id.0),
                payload: command.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = &command.wakeup {
                Self::insert_wakeup(&mut tx, cols, wakeup).await?;
            }
            if let Some(gate) = &command.approval_gate {
                Self::insert_gate(&mut tx, cols, command.instance_id, gate).await?;
            }
            if let Some(timer) = &command.scheduled_timer {
                Self::insert_timer(&mut tx, cols, timer, record.run_generation).await?;
                if record.state == WorkflowState::Suspended {
                    Self::pause_inserted_timer(&mut tx, cols, timer).await?;
                }
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(record)
        })
    }

    fn begin_compensation<'a>(
        &'a self,
        command: BeginCompensationCommit,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&command.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &command.scope).await?;
            Self::verify_execution_lease(
                &mut tx,
                cols,
                command.instance_id,
                command.lease_id,
                command.lease_owner_id.as_str(),
                command.fence_generation.get(),
            )
            .await?;
            let value:serde_json::Value=sqlx::query_scalar("SELECT record_payload FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut record: WorkflowInstanceRecord =
                serde_json::from_value(value).map_err(json_error)?;
            if record.version != command.expected_instance_version
                || record.state != command.expected_state
                || record.run_generation != command.run_generation
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let now = Self::db_now_ms(&mut tx).await?;
            let next = record
                .version
                .next()
                .ok_or_else(|| WorkflowPortError::Adapter("instance version exhausted".into()))?;
            record.state = WorkflowState::Compensating;
            record.version = next;
            record.updated_at_epoch_ms = now;
            let instance_json = serde_json::to_value(&record).map_err(json_error)?;
            sqlx::query("UPDATE platform_workflow_instances SET state='compensating',instance_version=$1,record_payload=$2,updated_at=clock_timestamp() WHERE scope_kind=$3 AND tenant_scope_id=$4 AND instance_id=$5 AND instance_version=$6")
                .bind(db_i64(next.get(),"instance version")?).bind(instance_json).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).bind(db_i64(command.expected_instance_version.get(),"expected instance version")?)
                .execute(&mut *tx).await.map_err(pg_error)?;
            for intent in &command.plan {
                let compensation = CompensationRecord {
                    intent: intent.clone(),
                    state: StepAttemptState::Intent,
                    certainty: None,
                    attempts: 0,
                    last_error_class: None,
                    last_event_id: None,
                    last_event_payload_digest: None,
                    updated_at_epoch_ms: now,
                };
                let payload = serde_json::to_value(&compensation).map_err(json_error)?;
                sqlx::query("INSERT INTO platform_workflow_compensations(scope_kind,tenant_id,tenant_scope_id,instance_id,run_generation,compensation_step_id,reverse_ordinal,effect_id,state,record_payload) VALUES($1,$2,$3,$4,$5,$6,$7,$8,'intent',$9)")
                    .bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(command.instance_id.0).bind(db_i64(command.run_generation.get(),"run generation")?)
                    .bind(intent.compensation_step_id.as_str()).bind(i16::try_from(intent.reverse_ordinal).map_err(|_|WorkflowPortError::InvalidGeneration)?).bind(intent.effect_id.0).bind(payload)
                    .execute(&mut *tx).await.map_err(pg_error)?;
            }
            let sequence:i64=sqlx::query_scalar("SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_one(&mut *tx).await.map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: command.event_id,
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: record.version,
                event_type: command.event_type.clone(),
                actor: None,
                correlation_id: None,
                causation_id: None,
                payload: command.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = &command.wakeup {
                Self::insert_wakeup(&mut tx, cols, wakeup).await?;
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(record)
        })
    }
}

impl WorkflowExecutionLeaseStore for PgWorkflowStorage {
    fn acquire<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        owner_id: platform_services::workflows::WorkerId,
        ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, WorkflowLease> {
        Box::pin(async move {
            validate_lease_ttl(ttl_ms)?;
            let cols = self.columns(scope)?;
            let ttl = db_i64(ttl_ms, "lease TTL")?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            sqlx::query(
                "INSERT INTO platform_workflow_execution_leases(scope_kind,tenant_id,tenant_scope_id,instance_id)
                 VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(instance_id.0)
             .execute(&mut *tx).await.map_err(pg_error)?;
            let (generation, live, admissible): (i64, bool, bool) = sqlx::query_as(
                "SELECT fence_generation, COALESCE(lease_expires_at > clock_timestamp(),FALSE),
                        EXISTS (SELECT 1 FROM platform_workflow_instances i
                                WHERE i.scope_kind=platform_workflow_execution_leases.scope_kind
                                  AND i.tenant_scope_id=platform_workflow_execution_leases.tenant_scope_id
                                  AND i.instance_id=platform_workflow_execution_leases.instance_id
                                  AND i.deadline_at>clock_timestamp()
                                  AND i.state NOT IN ('completed','failed','cancelled','quarantined'))
                 FROM platform_workflow_execution_leases WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            if !admissible {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            if live {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::LeaseHeld);
            }
            let next = generation.checked_add(1).ok_or_else(|| {
                WorkflowPortError::Adapter("workflow lease fence exhausted".into())
            })?;
            let lease_id = Uuid::now_v7();
            let expiry: i64 = sqlx::query_scalar(
                "UPDATE platform_workflow_execution_leases SET lease_id=$1,owner_id=$2,fence_generation=$3,
                 lease_expires_at=clock_timestamp()+($4 * interval '1 millisecond'),updated_at=clock_timestamp()
                 WHERE scope_kind=$5 AND tenant_scope_id=$6 AND instance_id=$7
                 RETURNING floor(extract(epoch FROM lease_expires_at)*1000)::bigint",
            ).bind(lease_id).bind(owner_id.as_str()).bind(next).bind(ttl)
             .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            Ok(WorkflowLease {
                scope: scope.clone(),
                instance_id,
                owner_id,
                lease_id,
                fence_generation: FenceGeneration::new(from_db_i64(next, "fence generation")?)?,
                expires_at_epoch_ms: from_db_i64(expiry, "lease expiry")?,
            })
        })
    }

    fn renew<'a>(
        &'a self,
        lease: WorkflowLease,
        ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, WorkflowLease> {
        Box::pin(async move {
            validate_lease_ttl(ttl_ms)?;
            let cols = self.columns(&lease.scope)?;
            let ttl = db_i64(ttl_ms, "lease TTL")?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &lease.scope).await?;
            let expiry: Option<i64> = sqlx::query_scalar(
                "UPDATE platform_workflow_execution_leases SET lease_expires_at=clock_timestamp()+($1 * interval '1 millisecond'),updated_at=clock_timestamp()
                 WHERE scope_kind=$2 AND tenant_scope_id=$3 AND instance_id=$4 AND lease_id=$5 AND owner_id=$6
                   AND fence_generation=$7 AND lease_expires_at > clock_timestamp()
                   AND EXISTS (SELECT 1 FROM platform_workflow_instances i
                               WHERE i.scope_kind=platform_workflow_execution_leases.scope_kind
                                 AND i.tenant_scope_id=platform_workflow_execution_leases.tenant_scope_id
                                 AND i.instance_id=platform_workflow_execution_leases.instance_id
                                 AND i.deadline_at>clock_timestamp()
                                 AND i.state NOT IN ('completed','failed','cancelled','quarantined'))
                 RETURNING floor(extract(epoch FROM lease_expires_at)*1000)::bigint",
            ).bind(ttl).bind(cols.kind).bind(cols.tenant_scope_id).bind(lease.instance_id.0)
             .bind(lease.lease_id).bind(lease.owner_id.as_str()).bind(db_i64(lease.fence_generation.get(),"fence generation")?)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            let expiry = match expiry {
                Some(value) => value,
                None => {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::LeaseLost);
                }
            };
            tx.commit().await.map_err(pg_error)?;
            Ok(WorkflowLease {
                expires_at_epoch_ms: from_db_i64(expiry, "lease expiry")?,
                ..lease
            })
        })
    }

    fn release<'a>(&'a self, lease: WorkflowLease) -> WorkflowPortFuture<'a, ()> {
        Box::pin(async move {
            let cols = self.columns(&lease.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &lease.scope).await?;
            let result = sqlx::query(
                "UPDATE platform_workflow_execution_leases SET lease_id=NULL,owner_id=NULL,lease_expires_at=NULL,updated_at=clock_timestamp()
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND lease_id=$4 AND owner_id=$5
                   AND fence_generation=$6 AND lease_expires_at > clock_timestamp()",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(lease.instance_id.0).bind(lease.lease_id)
             .bind(lease.owner_id.as_str()).bind(db_i64(lease.fence_generation.get(),"fence generation")?)
             .execute(&mut *tx).await.map_err(pg_error)?;
            if result.rows_affected() != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::LeaseLost);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(())
        })
    }
}

impl DurableWorkflowExecutionLeaseStore for PgWorkflowStorage {}

impl StepAttemptStore for PgWorkflowStorage {
    fn begin<'a>(&'a self, intent: StepAttemptIntent) -> WorkflowPortFuture<'a, StepAttemptRecord> {
        Box::pin(async move {
            intent
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&intent.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &intent.scope).await?;
            let existing: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_step_attempts WHERE scope_kind=$1 AND tenant_scope_id=$2 AND attempt_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(intent.attempt_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            if let Some(payload) = existing {
                let record: StepAttemptRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if record.intent != intent {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                tx.commit().await.map_err(pg_error)?;
                return Ok(record);
            }
            let digest_conflict: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM platform_workflow_step_attempts WHERE scope_kind=$1 AND tenant_scope_id=$2 AND effect_id=$3 AND request_digest<>$4)",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(intent.effect_id.0).bind(intent.request_digest.as_str())
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            if digest_conflict {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            let now = Self::db_now_ms(&mut tx).await?;
            let record = StepAttemptRecord {
                intent: intent.clone(),
                state: StepAttemptState::Intent,
                certainty: None,
                output: None,
                failure_class: None,
                started_at_epoch_ms: now,
                finished_at_epoch_ms: None,
            };
            let payload = serde_json::to_value(&record).map_err(json_error)?;
            sqlx::query(
                "INSERT INTO platform_workflow_step_attempts(scope_kind,tenant_id,tenant_scope_id,instance_id,attempt_id,run_generation,step_id,attempt_number,effect_id,request_digest,state,record_payload)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'intent',$11)",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(intent.instance_id.0)
             .bind(intent.attempt_id.0).bind(db_i64(intent.run_generation.get(),"run generation")?)
             .bind(intent.step_id.as_str()).bind(i16::try_from(intent.attempt_number).map_err(|_|WorkflowPortError::InvalidGeneration)?)
             .bind(intent.effect_id.0).bind(intent.request_digest.as_str()).bind(payload)
             .execute(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            Ok(record)
        })
    }

    fn mark_running<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        attempt_id: AttemptId,
        lease: WorkflowLease,
    ) -> WorkflowPortFuture<'a, bool> {
        Box::pin(async move {
            if lease.scope != *scope || lease.instance_id != instance_id || lease.lease_id.is_nil()
            {
                return Err(WorkflowPortError::ScopeMismatch);
            }
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            Self::verify_execution_lease(
                &mut tx,
                cols,
                instance_id,
                lease.lease_id,
                lease.owner_id.as_str(),
                lease.fence_generation.get(),
            )
            .await?;
            // Lock order is lease -> instance -> attempt, matching completion.
            // The started event and Intent -> Running transition are atomic.
            let instance_payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(instance_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(WorkflowPortError::NotFound)?;
            let instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_payload).map_err(json_error)?;
            if instance.scope != *scope || instance.state != WorkflowState::Running {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            let payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_step_attempts
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND attempt_id=$4 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(attempt_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut record: StepAttemptRecord =
                serde_json::from_value(payload).map_err(json_error)?;
            if record.intent.scope != *scope
                || record.intent.instance_id != instance_id
                || record.intent.attempt_id != attempt_id
                || record.intent.run_generation != instance.run_generation
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }
            if record.state != StepAttemptState::Intent {
                tx.commit().await.map_err(pg_error)?;
                return Ok(false);
            }
            record.state = StepAttemptState::Running;
            let record_payload = serde_json::to_value(&record).map_err(json_error)?;
            let changed = sqlx::query(
                "UPDATE platform_workflow_step_attempts SET state='running', record_payload=$1
                 WHERE scope_kind=$2 AND tenant_scope_id=$3 AND instance_id=$4 AND attempt_id=$5 AND state='intent'",
            ).bind(record_payload).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(attempt_id.0)
             .execute(&mut *tx).await.map_err(pg_error)?.rows_affected();
            if changed != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Ok(false);
            }
            let sequence: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(instance_id.0)
            .fetch_one(&mut *tx)
            .await
            .map_err(pg_error)?;
            let now = Self::db_now_ms(&mut tx).await?;
            let event = WorkflowEvent {
                event_id: Uuid::now_v7(),
                scope: scope.clone(),
                instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: instance.version,
                event_type: WorkflowEventType::parse("workflow.step.started")
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                actor: None,
                correlation_id: None,
                causation_id: Some(attempt_id.0),
                payload: serde_json::json!({
                    "step_id": record.intent.step_id.as_str(),
                    "attempt_number": record.intent.attempt_number,
                    "effect_id": record.intent.effect_id.0,
                    "request_digest": record.intent.request_digest.as_str(),
                    "fence_generation": lease.fence_generation.get(),
                }),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            tx.commit().await.map_err(pg_error)?;
            Ok(true)
        })
    }

    fn get<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        attempt_id: AttemptId,
    ) -> WorkflowPortFuture<'a, Option<StepAttemptRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let payload:Option<serde_json::Value>=sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_step_attempts WHERE scope_kind=$1 AND tenant_scope_id=$2 AND attempt_id=$3",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(attempt_id.0).fetch_optional(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            payload
                .map(|v| serde_json::from_value(v).map_err(json_error))
                .transpose()
        })
    }

    fn latest_for_effect<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        effect_id: platform_services::workflows::EffectId,
    ) -> WorkflowPortFuture<'a, Option<StepAttemptRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let row = sqlx::query(
                "SELECT request_digest, record_payload FROM platform_workflow_step_attempts
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND effect_id=$3
                 ORDER BY attempt_number DESC LIMIT 1",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(effect_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;
            let result = if let Some(row) = row {
                let request_digest: String = row.try_get("request_digest").map_err(pg_error)?;
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                let record: StepAttemptRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if record.intent.scope != *scope
                    || record.intent.effect_id != effect_id
                    || record.intent.request_digest.as_str() != request_digest
                {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                Some(record)
            } else {
                None
            };
            tx.commit().await.map_err(pg_error)?;
            Ok(result)
        })
    }
}

impl WorkflowCheckpointStore for PgWorkflowStorage {
    fn list_for_instance<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        after_step: Option<platform_services::workflows::StepId>,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowCheckpointRecord>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let rows=sqlx::query(
                "SELECT c.record_payload FROM platform_workflow_checkpoints c
                 JOIN platform_workflow_instances i ON i.scope_kind=c.scope_kind AND i.tenant_scope_id=c.tenant_scope_id AND i.instance_id=c.instance_id
                 JOIN platform_workflow_definitions d ON d.scope_kind=i.scope_kind AND d.tenant_scope_id=i.tenant_scope_id AND d.workflow_id=i.workflow_id AND d.definition_version=i.definition_version
                 WHERE c.scope_kind=$1 AND c.tenant_scope_id=$2 AND c.instance_id=$3
                   AND ($4::text IS NULL OR
                     (SELECT (s->>'ordinal')::int FROM jsonb_array_elements(d.manifest->'steps') s WHERE s->>'step_id' = c.step_id) >
                     COALESCE((SELECT (s->>'ordinal')::int FROM jsonb_array_elements(d.manifest->'steps') s WHERE s->>'step_id' = $4),-1))
                 ORDER BY (SELECT (s->>'ordinal')::int FROM jsonb_array_elements(d.manifest->'steps') s WHERE s->>'step_id' = c.step_id)
                 LIMIT $5",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(after_step.as_ref().map(|s|s.as_str()))
             .bind(i64::try_from(limit).map_err(|_|WorkflowPortError::InvalidPageSize)?)
             .fetch_all(&mut *tx).await.map_err(pg_error)?;
            let mut result = Vec::with_capacity(rows.len());
            for row in rows {
                let value: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                result.push(serde_json::from_value(value).map_err(json_error)?);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(result)
        })
    }
}

impl WorkflowEventStore for PgWorkflowStorage {
    fn read_after<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        after: Option<EventSequence>,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowEvent>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let rows=sqlx::query(
                "SELECT event_payload FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND event_sequence>$4 ORDER BY event_sequence ASC LIMIT $5",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
             .bind(after.map(|v|db_i64(v.get(),"after event sequence")).transpose()?.unwrap_or(0))
             .bind(i64::try_from(limit).map_err(|_|WorkflowPortError::InvalidPageSize)?)
             .fetch_all(&mut *tx).await.map_err(pg_error)?;
            let mut events = Vec::with_capacity(rows.len());
            for row in rows {
                let value: serde_json::Value = row.try_get("event_payload").map_err(pg_error)?;
                events.push(serde_json::from_value(value).map_err(json_error)?);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(events)
        })
    }
}

impl WorkflowCompensationWorkDiscovery for PgWorkflowStorage {
    fn list_compensating_work<'a>(
        &'a self,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<(WorkflowScope, WorkflowInstanceId)>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            let rows = match self.access_scope {
                WorkflowAccessScope::Platform => sqlx::query(
                    "SELECT scope_kind,tenant_id,instance_id FROM platform_workflow_instances
                     WHERE state='compensating' AND deadline_at>clock_timestamp()
                     ORDER BY updated_at ASC,scope_kind ASC,tenant_scope_id ASC,instance_id ASC LIMIT $1",
                ).bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
                 .fetch_all(&mut *tx).await.map_err(pg_error)?,
                WorkflowAccessScope::Tenant(tenant_id) => {
                    sqlx::query(
                        "SELECT scope_kind,tenant_id,instance_id FROM platform_workflow_instances
                         WHERE scope_kind='T' AND tenant_scope_id=$1 AND state='compensating'
                           AND deadline_at>clock_timestamp()
                         ORDER BY updated_at ASC,instance_id ASC LIMIT $2",
                    ).bind(tenant_id)
                     .bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
                     .fetch_all(&mut *tx).await.map_err(pg_error)?
                }
            };
            let mut work = Vec::with_capacity(rows.len());
            for row in rows {
                let kind: String = row.try_get("scope_kind").map_err(pg_error)?;
                let tenant: Option<Uuid> = row.try_get("tenant_id").map_err(pg_error)?;
                let instance: Uuid = row.try_get("instance_id").map_err(pg_error)?;
                let scope = match kind.as_str() {
                    "P" if tenant.is_none() => WorkflowScope::Platform,
                    "T" => WorkflowScope::Tenant(kernel::identity::TenantId(
                        tenant.ok_or(WorkflowPortError::ScopeMismatch)?,
                    )),
                    _ => return Err(WorkflowPortError::ScopeMismatch),
                };
                work.push((scope, WorkflowInstanceId(instance)));
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(work)
        })
    }
}

impl CompensationStore for PgWorkflowStorage {
    fn mark_running<'a>(
        &'a self,
        command: CompensationStartCommit,
    ) -> WorkflowPortFuture<'a, bool> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&command.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &command.scope).await?;
            Self::verify_execution_lease(
                &mut tx,
                cols,
                command.instance_id,
                command.lease.lease_id,
                command.lease.owner_id.as_str(),
                command.lease.fence_generation.get(),
            )
            .await?;

            // Lock order is always lease -> workflow instance -> compensation row.
            let instance_payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(command.instance_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(WorkflowPortError::NotFound)?;
            let instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_payload).map_err(json_error)?;
            if instance.state != WorkflowState::Compensating
                || instance.run_generation != command.run_generation
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }

            let row = sqlx::query(
                "SELECT record_payload, reverse_ordinal FROM platform_workflow_compensations
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4
                   AND compensation_step_id=$5 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(command.instance_id.0)
            .bind(db_i64(command.run_generation.get(), "run generation")?)
            .bind(command.compensation_step_id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(WorkflowPortError::NotFound)?;
            let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
            let ordinal: i16 = row.try_get("reverse_ordinal").map_err(pg_error)?;
            let mut record: CompensationRecord =
                serde_json::from_value(payload).map_err(json_error)?;
            if record.intent.effect_id != command.effect_id {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            let start_digest = platform_services::workflows::EffectRequestDigest::for_payload(
                &serde_json::json!({"transition":"running","event_type":command.event_type.as_str(),"payload":command.event_payload,"effect_id":command.effect_id.0}),
            ).map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            if record.last_event_id == Some(command.event_id) {
                if record.state == StepAttemptState::Running
                    && record.last_event_payload_digest.as_ref() == Some(&start_digest)
                {
                    tx.commit().await.map_err(pg_error)?;
                    return Ok(false);
                }
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            if !matches!(
                record.state,
                StepAttemptState::Intent | StepAttemptState::RetryableFailure
            ) {
                tx.commit().await.map_err(pg_error)?;
                return Ok(false);
            }

            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(
                    SELECT 1 FROM platform_workflow_compensations
                    WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4
                      AND reverse_ordinal < $5 AND state <> 'succeeded'
                 )",
            )
            .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0)
            .bind(db_i64(command.run_generation.get(), "run generation")?).bind(ordinal)
            .fetch_one(&mut *tx).await.map_err(pg_error)?;
            if blocked {
                tx.commit().await.map_err(pg_error)?;
                return Ok(false);
            }

            record.attempts = record.attempts.checked_add(1).ok_or_else(|| {
                WorkflowPortError::Adapter("compensation attempt counter exhausted".into())
            })?;
            record.state = StepAttemptState::Running;
            record.certainty = None;
            record.last_error_class = None;
            record.last_event_id = Some(command.event_id);
            record.last_event_payload_digest = Some(start_digest);
            let now = Self::db_now_ms(&mut tx).await?;
            record.updated_at_epoch_ms = now;
            let updated_payload = serde_json::to_value(&record).map_err(json_error)?;
            sqlx::query(
                "UPDATE platform_workflow_compensations
                 SET state='running', record_payload=$1, updated_at=clock_timestamp()
                 WHERE scope_kind=$2 AND tenant_scope_id=$3 AND instance_id=$4 AND run_generation=$5
                   AND compensation_step_id=$6 AND effect_id=$7",
            )
            .bind(updated_payload)
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(command.instance_id.0)
            .bind(db_i64(command.run_generation.get(), "run generation")?)
            .bind(command.compensation_step_id.as_str())
            .bind(command.effect_id.0)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;

            let sequence: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(command.instance_id.0)
            .fetch_one(&mut *tx)
            .await
            .map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: command.event_id,
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: instance.version,
                event_type: command.event_type.clone(),
                actor: None,
                correlation_id: None,
                causation_id: Some(command.effect_id.0),
                payload: command.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            tx.commit().await.map_err(pg_error)?;
            Ok(true)
        })
    }

    fn commit_outcome<'a>(
        &'a self,
        outcome: CompensationOutcomeCommit,
    ) -> WorkflowPortFuture<'a, ()> {
        Box::pin(async move {
            outcome
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&outcome.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &outcome.scope).await?;
            Self::verify_execution_lease(
                &mut tx,
                cols,
                outcome.instance_id,
                outcome.lease_id,
                outcome.lease_owner_id.as_str(),
                outcome.fence_generation.get(),
            )
            .await?;

            // Preserve the same lock order as mark_running to prevent worker deadlocks.
            let instance_payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(outcome.instance_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(WorkflowPortError::NotFound)?;
            let instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_payload).map_err(json_error)?;
            if instance.state != WorkflowState::Compensating
                || instance.run_generation != outcome.run_generation
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let value: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_compensations
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4
                   AND compensation_step_id=$5 AND effect_id=$6 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(outcome.instance_id.0)
            .bind(db_i64(outcome.run_generation.get(), "run generation")?)
            .bind(outcome.compensation_step_id.as_str())
            .bind(outcome.effect_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(WorkflowPortError::NotFound)?;
            let mut record: CompensationRecord =
                serde_json::from_value(value).map_err(json_error)?;

            // The event ID is the idempotency key for uncertain database commit responses.
            let outcome_digest = platform_services::workflows::EffectRequestDigest::for_payload(
                &serde_json::json!({"transition":"outcome","event_type":outcome.event_type.as_str(),"payload":outcome.event_payload,"effect_id":outcome.effect_id.0,"outcome":outcome.outcome,"certainty":outcome.certainty,"failure_class":outcome.failure_class,"wakeup":outcome.wakeup}),
            ).map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            if record.last_event_id == Some(outcome.event_id) {
                if record.state == outcome.outcome
                    && record.certainty == Some(outcome.certainty)
                    && record.last_event_payload_digest.as_ref() == Some(&outcome_digest)
                {
                    tx.commit().await.map_err(pg_error)?;
                    return Ok(());
                }
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            if record.state != StepAttemptState::Running {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let now = Self::db_now_ms(&mut tx).await?;
            record.state = outcome.outcome;
            record.certainty = Some(outcome.certainty);
            record.last_error_class = outcome.failure_class.clone();
            record.last_event_id = Some(outcome.event_id);
            record.last_event_payload_digest = Some(outcome_digest);
            record.updated_at_epoch_ms = now;
            let payload = serde_json::to_value(&record).map_err(json_error)?;
            sqlx::query(
                "UPDATE platform_workflow_compensations SET state=$1, record_payload=$2, updated_at=clock_timestamp()
                 WHERE scope_kind=$3 AND tenant_scope_id=$4 AND instance_id=$5 AND run_generation=$6
                   AND compensation_step_id=$7 AND effect_id=$8",
            )
            .bind(attempt_state_key(outcome.outcome)).bind(payload).bind(cols.kind).bind(cols.tenant_scope_id)
            .bind(outcome.instance_id.0).bind(db_i64(outcome.run_generation.get(), "run generation")?)
            .bind(outcome.compensation_step_id.as_str()).bind(outcome.effect_id.0)
            .execute(&mut *tx).await.map_err(pg_error)?;

            let sequence: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(outcome.instance_id.0)
            .fetch_one(&mut *tx)
            .await
            .map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: outcome.event_id,
                scope: outcome.scope.clone(),
                instance_id: outcome.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: instance.version,
                event_type: outcome.event_type.clone(),
                actor: None,
                correlation_id: None,
                causation_id: Some(outcome.effect_id.0),
                payload: outcome.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = &outcome.wakeup {
                Self::insert_wakeup(&mut tx, cols, wakeup).await?;
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(())
        })
    }

    fn list_pending<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<CompensationRecord>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let rows = sqlx::query(
                "SELECT c.record_payload FROM platform_workflow_compensations c
                 JOIN platform_workflow_instances i ON i.scope_kind=c.scope_kind AND i.tenant_scope_id=c.tenant_scope_id AND i.instance_id=c.instance_id
                 WHERE c.scope_kind=$1 AND c.tenant_scope_id=$2 AND c.instance_id=$3
                   AND c.run_generation=i.run_generation AND i.state='compensating'
                   AND c.state IN ('intent','retryable_failure')
                 ORDER BY c.reverse_ordinal ASC LIMIT $4",
            )
            .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
            .bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
            .fetch_all(&mut *tx).await.map_err(pg_error)?;
            let mut records = Vec::with_capacity(rows.len());
            for row in rows {
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                records.push(serde_json::from_value(payload).map_err(json_error)?);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(records)
        })
    }

    fn list_reconciliation<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<CompensationRecord>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let rows = sqlx::query(
                "SELECT c.record_payload FROM platform_workflow_compensations c
                 JOIN platform_workflow_instances i ON i.scope_kind=c.scope_kind AND i.tenant_scope_id=c.tenant_scope_id AND i.instance_id=c.instance_id
                 WHERE c.scope_kind=$1 AND c.tenant_scope_id=$2 AND c.instance_id=$3
                   AND c.run_generation=i.run_generation AND i.state='compensating'
                   AND c.state IN ('running','permanent_failure','indeterminate')
                 ORDER BY c.reverse_ordinal ASC LIMIT $4",
            )
            .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
            .bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
            .fetch_all(&mut *tx).await.map_err(pg_error)?;
            let mut records = Vec::with_capacity(rows.len());
            for row in rows {
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                records.push(serde_json::from_value(payload).map_err(json_error)?);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(records)
        })
    }
}

impl ApprovalStore for PgWorkflowStorage {
    fn decide<'a>(
        &'a self,
        command: ApprovalDecisionCommit,
    ) -> WorkflowPortFuture<'a, ApprovalDecisionCommitResult> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let decision = &command.decision;
            let cols = self.columns(&decision.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &decision.scope).await?;

            // Lock order is instance -> approval gate -> decision rows. Every path that
            // resolves a gate must follow this order so quorum tally and event sequence serialize.
            let instance_payload: serde_json::Value = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_payload).map_err(json_error)?;
            if instance.scope != decision.scope {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }
            // The idempotency key is scoped to a gate. Replays with identical content return
            // the already committed decision; reusing the key with changed content is rejected.
            let prior: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_approvals WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 AND idempotency_id=$5",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0)
             .bind(decision.gate_id.as_str()).bind(decision.idempotency_id)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            if let Some(payload) = prior {
                let prior_record: ApprovalDecisionRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if prior_record.decision != *decision {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                tx.commit().await.map_err(pg_error)?;
                return Ok(ApprovalDecisionCommitResult {
                    decision: prior_record,
                    instance,
                });
            }
            if instance.version != command.expected_instance_version
                || instance.state != WorkflowState::WaitingForApproval
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }

            let gate_row = sqlx::query(
                "SELECT policy_version, required_approvals, require_distinct_approvers, dual_control, expires_at, resolved_at\n                 FROM platform_workflow_approval_gates WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0).bind(decision.gate_id.as_str())
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let policy_version: String = gate_row.try_get("policy_version").map_err(pg_error)?;
            let required: i16 = gate_row.try_get("required_approvals").map_err(pg_error)?;
            let distinct: bool = gate_row
                .try_get("require_distinct_approvers")
                .map_err(pg_error)?;
            let dual_control: bool = gate_row.try_get("dual_control").map_err(pg_error)?;
            let resolved_at: Option<time::OffsetDateTime> =
                gate_row.try_get("resolved_at").map_err(pg_error)?;
            let expiry_ms: i64 = sqlx::query_scalar("SELECT floor(extract(epoch FROM expires_at)*1000)::bigint FROM platform_workflow_approval_gates WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0).bind(decision.gate_id.as_str())
                .fetch_one(&mut *tx).await.map_err(pg_error)?;
            let now = Self::db_now_ms(&mut tx).await?;
            if policy_version != decision.policy_version.as_str()
                || resolved_at.is_some()
                || expiry_ms <= db_i64(now, "approval clock")?
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            if dual_control && (!distinct || required < 2) {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::Adapter(
                    "persisted dual-control policy is inconsistent".into(),
                ));
            }
            if distinct {
                let duplicate_principal: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM platform_workflow_approvals WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 AND principal_id=$5)",
                ).bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0).bind(decision.gate_id.as_str()).bind(decision.principal.0)
                 .fetch_one(&mut *tx).await.map_err(pg_error)?;
                if duplicate_principal {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
            }

            let record = ApprovalDecisionRecord {
                decision: decision.clone(),
                committed_at_epoch_ms: now,
                expires_at_epoch_ms: Some(from_db_i64(expiry_ms, "approval expiry")?),
            };
            let record_payload = serde_json::to_value(&record).map_err(json_error)?;
            sqlx::query(
                "INSERT INTO platform_workflow_approvals(scope_kind,tenant_id,tenant_scope_id,instance_id,gate_id,idempotency_id,principal_id,policy_version,approved,record_payload)\n                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(decision.instance_id.0)
             .bind(decision.gate_id.as_str()).bind(decision.idempotency_id).bind(decision.principal.0)
             .bind(decision.policy_version.as_str()).bind(decision.approved).bind(record_payload)
             .execute(&mut *tx).await.map_err(pg_error)?;

            let approved_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM platform_workflow_approvals WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 AND approved=TRUE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0).bind(decision.gate_id.as_str())
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            let next_state = if !decision.approved {
                WorkflowState::Failed
            } else if approved_count >= i64::from(required) {
                WorkflowState::Resuming
            } else {
                WorkflowState::WaitingForApproval
            };
            if command.next_state != next_state
                || (next_state == WorkflowState::WaitingForApproval
                    && (command.next_step.is_some() || command.wakeup.is_some()))
                || (next_state != WorkflowState::WaitingForApproval && command.wakeup.is_none())
                || (next_state == WorkflowState::Failed && command.next_step.is_some())
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            let next_version = instance.version.next().ok_or_else(|| {
                WorkflowPortError::Adapter("workflow instance version exhausted".into())
            })?;
            instance.state = next_state;
            instance.current_step = command.next_step.clone();
            instance.version = next_version;
            instance.updated_at_epoch_ms = now;
            let instance_payload = serde_json::to_value(&instance).map_err(json_error)?;
            let changed = sqlx::query(
                "UPDATE platform_workflow_instances SET state=$1,current_step_id=$2,instance_version=$3,record_payload=$4,updated_at=clock_timestamp()\n                 WHERE scope_kind=$5 AND tenant_scope_id=$6 AND instance_id=$7 AND instance_version=$8",
            ).bind(state_key(next_state)).bind(instance.current_step.as_ref().map(|s| s.as_str()))
             .bind(db_i64(next_version.get(), "instance version")?).bind(instance_payload)
             .bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0)
             .bind(db_i64(command.expected_instance_version.get(), "expected instance version")?)
             .execute(&mut *tx).await.map_err(pg_error)?;
            if changed.rows_affected() != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            if next_state != WorkflowState::WaitingForApproval {
                sqlx::query("UPDATE platform_workflow_approval_gates SET resolved_at=clock_timestamp() WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 AND resolved_at IS NULL")
                    .bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0).bind(decision.gate_id.as_str())
                    .execute(&mut *tx).await.map_err(pg_error)?;
            }
            let sequence: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(decision.instance_id.0).fetch_one(&mut *tx).await.map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: command.event_id,
                scope: decision.scope.clone(),
                instance_id: decision.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: next_version,
                event_type: command.event_type.clone(),
                actor: Some(decision.principal),
                correlation_id: None,
                causation_id: Some(decision.idempotency_id),
                payload: command.event_payload.clone(),
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = &command.wakeup {
                Self::insert_wakeup(&mut tx, cols, wakeup).await?;
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(ApprovalDecisionCommitResult {
                decision: record,
                instance,
            })
        })
    }
}

impl ApprovalOperationsStore for PgWorkflowStorage {
    fn get_gate<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        gate_id: &'a platform_services::workflows::StepId,
    ) -> WorkflowPortFuture<'a, ApprovalGateSnapshot> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let row = sqlx::query(
                "SELECT g.policy_version, g.required_approvals, g.require_distinct_approvers,
                        g.dual_control, floor(extract(epoch FROM g.expires_at)*1000)::bigint AS expiry_ms,
                        (g.resolved_at IS NOT NULL) AS resolved,
                        COUNT(a.idempotency_id) FILTER (WHERE a.approved = TRUE) AS approved_count
                 FROM platform_workflow_approval_gates g
                 LEFT JOIN platform_workflow_approvals a
                   ON a.scope_kind=g.scope_kind AND a.tenant_scope_id=g.tenant_scope_id
                  AND a.instance_id=g.instance_id AND a.gate_id=g.gate_id
                 WHERE g.scope_kind=$1 AND g.tenant_scope_id=$2 AND g.instance_id=$3 AND g.gate_id=$4
                 GROUP BY g.policy_version,g.required_approvals,g.require_distinct_approvers,
                          g.dual_control,g.expires_at,g.resolved_at",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0).bind(gate_id.as_str())
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let policy_version: String = row.try_get("policy_version").map_err(pg_error)?;
            let required: i16 = row.try_get("required_approvals").map_err(pg_error)?;
            let distinct: bool = row
                .try_get("require_distinct_approvers")
                .map_err(pg_error)?;
            let dual_control: bool = row.try_get("dual_control").map_err(pg_error)?;
            let expiry_ms: i64 = row.try_get("expiry_ms").map_err(pg_error)?;
            let resolved: bool = row.try_get("resolved").map_err(pg_error)?;
            let approved_count: i64 = row.try_get("approved_count").map_err(pg_error)?;
            let observed_at = Self::db_now_ms(&mut tx).await?;
            tx.commit().await.map_err(pg_error)?;
            let snapshot = ApprovalGateSnapshot {
                scope: scope.clone(),
                instance_id,
                gate_id: gate_id.clone(),
                policy_version: platform_services::workflows::PolicyVersion::parse(policy_version)
                    .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                required_approvals: u8::try_from(required).map_err(|_| {
                    WorkflowPortError::Adapter("invalid persisted approval quorum".into())
                })?,
                approved_count: u8::try_from(approved_count).map_err(|_| {
                    WorkflowPortError::Adapter("approval count exceeds contract bound".into())
                })?,
                require_distinct_approvers: distinct,
                dual_control: dual_control,
                expires_at_epoch_ms: from_db_i64(expiry_ms, "approval gate expiry")?,
                resolved,
                observed_at_epoch_ms: observed_at,
            };
            snapshot
                .validate()
                .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?;
            Ok(snapshot)
        })
    }

    fn get_decision<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        gate_id: &'a platform_services::workflows::StepId,
        idempotency_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<ApprovalDecisionRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let payload: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_approvals
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 AND idempotency_id=$5",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id.0)
             .bind(gate_id.as_str()).bind(idempotency_id)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            payload
                .map(|value| serde_json::from_value(value).map_err(json_error))
                .transpose()
        })
    }

    fn expire_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<ApprovalGateExpiryRecord>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            // Candidate discovery is intentionally unlocked. Each candidate is then locked in
            // the same instance -> gate order used by decide(), avoiding an expiry/decision
            // deadlock while allowing concurrent sweepers to race safely.
            let candidates = sqlx::query(
                "SELECT instance_id, gate_id FROM platform_workflow_approval_gates
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND resolved_at IS NULL
                   AND expires_at <= clock_timestamp()
                 ORDER BY expires_at,instance_id,gate_id LIMIT $3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
            .fetch_all(&mut *tx)
            .await
            .map_err(pg_error)?;
            let mut expired = Vec::with_capacity(candidates.len());
            for candidate in candidates {
                let instance_id: Uuid = candidate.try_get("instance_id").map_err(pg_error)?;
                let gate_key: String = candidate.try_get("gate_id").map_err(pg_error)?;
                let instance_payload: Option<serde_json::Value> = sqlx::query_scalar(
                    "SELECT record_payload FROM platform_workflow_instances
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
                )
                .bind(cols.kind)
                .bind(cols.tenant_scope_id)
                .bind(instance_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(pg_error)?;
                let Some(instance_payload) = instance_payload else {
                    continue;
                };
                let mut instance: WorkflowInstanceRecord =
                    serde_json::from_value(instance_payload).map_err(json_error)?;
                if instance.scope != *scope {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                let gate_row = sqlx::query(
                    "SELECT policy_version, resolved_at, floor(extract(epoch FROM expires_at)*1000)::bigint AS expiry_ms
                     FROM platform_workflow_approval_gates
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4 FOR UPDATE",
                ).bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id).bind(&gate_key)
                 .fetch_optional(&mut *tx).await.map_err(pg_error)?;
                let Some(gate_row) = gate_row else {
                    continue;
                };
                let policy_version: String =
                    gate_row.try_get("policy_version").map_err(pg_error)?;
                let resolved_at: Option<time::OffsetDateTime> =
                    gate_row.try_get("resolved_at").map_err(pg_error)?;
                let expiry_ms: i64 = gate_row.try_get("expiry_ms").map_err(pg_error)?;
                let now = Self::db_now_ms(&mut tx).await?;
                if resolved_at.is_some() || expiry_ms > db_i64(now, "approval expiry clock")? {
                    continue;
                }
                let marked = sqlx::query(
                    "UPDATE platform_workflow_approval_gates SET resolved_at=clock_timestamp()
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND gate_id=$4
                       AND resolved_at IS NULL AND expires_at <= clock_timestamp()",
                )
                .bind(cols.kind)
                .bind(cols.tenant_scope_id)
                .bind(instance_id)
                .bind(&gate_key)
                .execute(&mut *tx)
                .await
                .map_err(pg_error)?;
                if marked.rows_affected() != 1 {
                    continue;
                }
                let workflow_failed = instance.state == WorkflowState::WaitingForApproval;
                if workflow_failed {
                    let previous_version = instance.version;
                    let next_version = instance.version.next().ok_or_else(|| {
                        WorkflowPortError::Adapter("workflow instance version exhausted".into())
                    })?;
                    instance.state = WorkflowState::Failed;
                    instance.current_step = None;
                    instance.version = next_version;
                    instance.updated_at_epoch_ms = now;
                    let payload = serde_json::to_value(&instance).map_err(json_error)?;
                    let changed = sqlx::query(
                        "UPDATE platform_workflow_instances SET state='failed',current_step_id=NULL,instance_version=$1,
                         record_payload=$2,updated_at=clock_timestamp()
                         WHERE scope_kind=$3 AND tenant_scope_id=$4 AND instance_id=$5 AND instance_version=$6",
                    ).bind(db_i64(next_version.get(), "instance version")?).bind(payload)
                     .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                     .bind(db_i64(previous_version.get(), "previous instance version")?)
                     .execute(&mut *tx).await.map_err(pg_error)?;
                    if changed.rows_affected() != 1 {
                        tx.rollback().await.map_err(pg_error)?;
                        return Err(WorkflowPortError::VersionConflict);
                    }
                    let event_id = Uuid::now_v7();
                    let sequence: i64 = sqlx::query_scalar(
                        "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events
                         WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
                    )
                    .bind(cols.kind)
                    .bind(cols.tenant_scope_id)
                    .bind(instance_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(pg_error)?;
                    let event = WorkflowEvent {
                        event_id,
                        scope: scope.clone(),
                        instance_id: WorkflowInstanceId(instance_id),
                        sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                        instance_version: next_version,
                        event_type: WorkflowEventType::parse("workflow.approval.expired")
                            .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                        actor: None,
                        correlation_id: None,
                        causation_id: None,
                        payload: serde_json::json!({
                            "schema": "kelson.workflow.approval-expired.v1",
                            "gate_id": gate_key,
                            "policy_version": policy_version,
                            "expired_at_epoch_ms": expiry_ms,
                        }),
                        occurred_at_epoch_ms: now,
                    };
                    Self::insert_event(&mut tx, cols, &event).await?;
                }
                expired.push(ApprovalGateExpiryRecord {
                    scope: scope.clone(),
                    instance_id: WorkflowInstanceId(instance_id),
                    gate_id: platform_services::workflows::StepId::parse(gate_key)
                        .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                    policy_version: platform_services::workflows::PolicyVersion::parse(
                        policy_version,
                    )
                    .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                    expired_at_epoch_ms: from_db_i64(expiry_ms, "approval gate expiry")?,
                    workflow_failed,
                });
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(expired)
        })
    }
}

impl TimerStore for PgWorkflowStorage {
    fn claim_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        owner_id: WorkerId,
        limit: usize,
        lease_ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowTimerClaim>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            validate_lease_ttl(lease_ttl_ms)?;
            let cols = self.columns(scope)?;
            let ttl = db_i64(lease_ttl_ms, "timer lease TTL")?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            // Retire timers from superseded runs or terminal instances before reclaiming work.
            sqlx::query(
                "UPDATE platform_workflow_timers AS t SET status='cancelled',remaining_ms=NULL,lease_id=NULL,owner_id=NULL,lease_expires_at=NULL\n                 WHERE t.scope_kind=$1 AND t.tenant_scope_id=$2 AND t.status IN ('pending','claimed')\n                   AND EXISTS (SELECT 1 FROM platform_workflow_instances i WHERE i.scope_kind=t.scope_kind AND i.tenant_scope_id=t.tenant_scope_id AND i.instance_id=t.instance_id\n                     AND (i.run_generation<>t.run_generation OR i.state IN ('completed','failed','cancelled','quarantined','suspended') OR i.deadline_at<=clock_timestamp()))",
            ).bind(cols.kind).bind(cols.tenant_scope_id).execute(&mut *tx).await.map_err(pg_error)?;
            let rows = sqlx::query(
                "SELECT timer_id,instance_id,record_payload,fence_generation,\n                        floor(extract(epoch FROM due_at)*1000)::bigint AS due_at_ms\n                 FROM platform_workflow_timers\n                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND due_at<=clock_timestamp()\n                   AND (status='pending' OR (status='claimed' AND lease_expires_at<=clock_timestamp()))\n                   AND EXISTS (SELECT 1 FROM platform_workflow_instances i WHERE i.scope_kind=platform_workflow_timers.scope_kind AND i.tenant_scope_id=platform_workflow_timers.tenant_scope_id AND i.instance_id=platform_workflow_timers.instance_id AND i.run_generation=platform_workflow_timers.run_generation
                       AND i.state NOT IN ('suspended','completed','failed','cancelled','quarantined')
                       AND i.deadline_at>clock_timestamp())\n                 ORDER BY due_at,timer_id LIMIT $3 FOR UPDATE SKIP LOCKED",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
             .fetch_all(&mut *tx).await.map_err(pg_error)?;
            let mut claims = Vec::with_capacity(rows.len());
            for row in rows {
                let timer_id: Uuid = row.try_get("timer_id").map_err(pg_error)?;
                let stored_instance_id: Uuid = row.try_get("instance_id").map_err(pg_error)?;
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                let due_at_ms: i64 = row.try_get("due_at_ms").map_err(pg_error)?;
                let mut timer: WorkflowTimer =
                    serde_json::from_value(payload).map_err(json_error)?;
                timer.due_at_epoch_ms = from_db_i64(due_at_ms, "timer due time")?;
                timer
                    .validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                if timer.scope != *scope
                    || timer.timer_id != timer_id
                    || timer.instance_id.0 != stored_instance_id
                {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                let previous: i64 = row.try_get("fence_generation").map_err(pg_error)?;
                let next = previous.checked_add(1).ok_or_else(|| {
                    WorkflowPortError::Adapter("timer fence generation exhausted".into())
                })?;
                let lease_id = Uuid::now_v7();
                let expiry: i64 = sqlx::query_scalar(
                    "UPDATE platform_workflow_timers SET status='claimed',lease_id=$1,owner_id=$2,fence_generation=$3,\n                     lease_expires_at=clock_timestamp()+($4 * interval '1 millisecond')\n                     WHERE scope_kind=$5 AND tenant_scope_id=$6 AND timer_id=$7\n                     RETURNING floor(extract(epoch FROM lease_expires_at)*1000)::bigint",
                ).bind(lease_id).bind(owner_id.as_str()).bind(next).bind(ttl).bind(cols.kind).bind(cols.tenant_scope_id).bind(timer_id)
                 .fetch_one(&mut *tx).await.map_err(pg_error)?;
                claims.push(WorkflowTimerClaim {
                    timer,
                    lease_id,
                    owner_id: owner_id.clone(),
                    fence_generation: FenceGeneration::new(from_db_i64(
                        next,
                        "timer fence generation",
                    )?)?,
                    lease_expires_at_epoch_ms: from_db_i64(expiry, "timer lease expiry")?,
                });
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(claims)
        })
    }

    fn renew_claim<'a>(
        &'a self,
        claim: WorkflowTimerClaim,
        lease_ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, WorkflowTimerClaim> {
        Box::pin(async move {
            claim
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            validate_lease_ttl(lease_ttl_ms)?;
            let cols = self.columns(&claim.timer.scope)?;
            let ttl = db_i64(lease_ttl_ms, "timer lease TTL")?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &claim.timer.scope).await?;
            // Lock workflow before timer, matching suspend/resume and completion. The database
            // clock is evaluated after the lock is acquired, so a blocked heartbeat cannot
            // renew a claim after the absolute workflow deadline.
            let active = sqlx::query(
                "SELECT instance_id FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND deadline_at>clock_timestamp() AND state NOT IN ('completed','failed','cancelled','quarantined','suspended') FOR SHARE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            if active.is_none() {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::LeaseLost);
            }
            let expiry: Option<i64> = sqlx::query_scalar(
                "UPDATE platform_workflow_timers SET lease_expires_at=clock_timestamp()+($1 * interval '1 millisecond')\n                 WHERE scope_kind=$2 AND tenant_scope_id=$3 AND timer_id=$4 AND instance_id=$5 AND status='claimed' AND lease_id=$6 AND owner_id=$7 AND fence_generation=$8 AND lease_expires_at>clock_timestamp()\n                 RETURNING floor(extract(epoch FROM lease_expires_at)*1000)::bigint",
            ).bind(ttl).bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.timer_id).bind(claim.timer.instance_id.0)
             .bind(claim.lease_id).bind(claim.owner_id.as_str()).bind(db_i64(claim.fence_generation.get(),"timer fence generation")?)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            let expiry = expiry.ok_or(WorkflowPortError::LeaseLost)?;
            tx.commit().await.map_err(pg_error)?;
            let mut renewed = claim;
            renewed.lease_expires_at_epoch_ms = from_db_i64(expiry, "timer lease expiry")?;
            Ok(renewed)
        })
    }

    fn complete_claim<'a>(
        &'a self,
        completion: TimerClaimCompletion,
    ) -> WorkflowPortFuture<'a, ()> {
        Box::pin(async move {
            completion
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let claim = &completion.claim;
            let cols = self.columns(&claim.timer.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &claim.timer.scope).await?;
            let instance_row = sqlx::query("SELECT record_payload,deadline_at>clock_timestamp() AS deadline_live,state FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.instance_id.0).fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let instance_payload: serde_json::Value =
                instance_row.try_get("record_payload").map_err(pg_error)?;
            let deadline_live: bool = instance_row.try_get("deadline_live").map_err(pg_error)?;
            let persisted_state: String = instance_row.try_get("state").map_err(pg_error)?;
            let mut instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_payload).map_err(json_error)?;
            if instance.scope != claim.timer.scope {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }
            let timer_row = sqlx::query(
                "SELECT status,fired_event_id FROM platform_workflow_timers WHERE scope_kind=$1 AND tenant_scope_id=$2 AND timer_id=$3 AND instance_id=$4 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.timer_id).bind(claim.timer.instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let timer_status: String = timer_row.try_get("status").map_err(pg_error)?;
            let fired_event_id: Option<Uuid> =
                timer_row.try_get("fired_event_id").map_err(pg_error)?;
            if timer_status == "fired" {
                if fired_event_id == Some(completion.event_id) {
                    tx.commit().await.map_err(pg_error)?;
                    return Ok(());
                }
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            if !deadline_live
                || matches!(
                    persisted_state.as_str(),
                    "completed" | "failed" | "cancelled" | "quarantined" | "suspended"
                )
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            if instance.run_generation != claim.timer.generation {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            let claimed: Option<Uuid> = sqlx::query_scalar(
                "SELECT lease_id FROM platform_workflow_timers WHERE scope_kind=$1 AND tenant_scope_id=$2 AND timer_id=$3 AND instance_id=$4 AND status='claimed' AND lease_id=$5 AND owner_id=$6 AND fence_generation=$7 AND lease_expires_at>clock_timestamp() FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.timer_id).bind(claim.timer.instance_id.0).bind(claim.lease_id)
             .bind(claim.owner_id.as_str()).bind(db_i64(claim.fence_generation.get(),"timer fence generation")?)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?;
            if claimed.is_none() {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::LeaseLost);
            }
            let now = Self::db_now_ms(&mut tx).await?;
            let mut event_payload = completion.event_payload.clone();
            let mut event_version = instance.version;
            if claim.timer.kind.as_str() == "event_wait.timeout" {
                if persisted_state != "waiting"
                    || instance.state != WorkflowState::Waiting
                    || completion.event_type.as_str() != "workflow.event_wait.timed_out"
                {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IllegalTransition);
                }
                let wait_payload: serde_json::Value = sqlx::query_scalar(
                    "SELECT record_payload FROM platform_workflow_event_waits
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND timeout_timer_id=$4
                       AND run_generation=$5 AND status='waiting' FOR UPDATE",
                ).bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.instance_id.0).bind(claim.timer.timer_id)
                 .bind(db_i64(claim.timer.generation.get(),"run generation")?)
                 .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::LeaseLost)?;
                let mut wait: WorkflowEventWaitRecord =
                    serde_json::from_value(wait_payload).map_err(json_error)?;
                if wait.timeout_timer_id != Some(claim.timer.timer_id)
                    || wait.run_generation != claim.timer.generation
                {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::VersionConflict);
                }
                wait.status = WorkflowEventWaitStatus::TimedOut;
                wait.validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let wait_json = serde_json::to_value(&wait).map_err(json_error)?;
                sqlx::query("UPDATE platform_workflow_event_waits SET status='timed_out',record_payload=$1,updated_at=clock_timestamp() WHERE scope_kind=$2 AND tenant_scope_id=$3 AND wait_id=$4 AND status='waiting'")
                    .bind(wait_json).bind(cols.kind).bind(cols.tenant_scope_id).bind(wait.wait_id)
                    .execute(&mut *tx).await.map_err(pg_error)?;
                instance.state = WorkflowState::Resuming;
                instance.version = instance.version.next().ok_or_else(|| {
                    WorkflowPortError::Adapter("instance version exhausted".into())
                })?;
                instance.updated_at_epoch_ms = now;
                event_version = instance.version;
                if let Some(object) = event_payload.as_object_mut() {
                    object.insert("wait_id".into(), serde_json::json!(wait.wait_id));
                    object.insert(
                        "run_generation".into(),
                        serde_json::json!(wait.run_generation.get()),
                    );
                    object.insert(
                        "timeout_after_ms".into(),
                        serde_json::json!(wait.timeout_after_ms),
                    );
                }
                let instance_json = serde_json::to_value(&instance).map_err(json_error)?;
                sqlx::query("UPDATE platform_workflow_instances SET state=$1,instance_version=$2,record_payload=$3,updated_at=clock_timestamp() WHERE scope_kind=$4 AND tenant_scope_id=$5 AND instance_id=$6")
                    .bind(state_key(instance.state)).bind(db_i64(instance.version.get(),"instance version")?).bind(instance_json)
                    .bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.instance_id.0)
                    .execute(&mut *tx).await.map_err(pg_error)?;
            }
            sqlx::query("UPDATE platform_workflow_timers SET status='fired',fired_event_id=$1,remaining_ms=NULL,lease_id=NULL,owner_id=NULL,lease_expires_at=NULL WHERE scope_kind=$2 AND tenant_scope_id=$3 AND timer_id=$4")
                .bind(completion.event_id).bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.timer_id).execute(&mut *tx).await.map_err(pg_error)?;
            let sequence: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(claim.timer.instance_id.0).fetch_one(&mut *tx).await.map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id: completion.event_id,
                scope: claim.timer.scope.clone(),
                instance_id: claim.timer.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: event_version,
                event_type: completion.event_type.clone(),
                actor: None,
                correlation_id: None,
                causation_id: Some(claim.timer.timer_id),
                payload: event_payload,
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            Self::insert_wakeup(&mut tx, cols, &completion.wakeup).await?;
            tx.commit().await.map_err(pg_error)?;
            Ok(())
        })
    }

    fn cancel<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        timer_id: Uuid,
    ) -> WorkflowPortFuture<'a, ()> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let status: Option<String> = sqlx::query_scalar("SELECT status FROM platform_workflow_timers WHERE scope_kind=$1 AND tenant_scope_id=$2 AND timer_id=$3 AND instance_id=$4 FOR UPDATE")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(timer_id).bind(instance_id.0).fetch_optional(&mut *tx).await.map_err(pg_error)?;
            match status.as_deref() {
                None => {
                    tx.rollback().await.map_err(pg_error)?;
                    Err(WorkflowPortError::NotFound)
                }
                Some("cancelled") => {
                    tx.commit().await.map_err(pg_error)?;
                    Ok(())
                }
                Some("fired") => {
                    tx.rollback().await.map_err(pg_error)?;
                    Err(WorkflowPortError::VersionConflict)
                }
                Some(_) => {
                    sqlx::query("UPDATE platform_workflow_timers SET status='cancelled',remaining_ms=NULL,lease_id=NULL,owner_id=NULL,lease_expires_at=NULL WHERE scope_kind=$1 AND tenant_scope_id=$2 AND timer_id=$3 AND instance_id=$4")
                        .bind(cols.kind).bind(cols.tenant_scope_id).bind(timer_id).bind(instance_id.0).execute(&mut *tx).await.map_err(pg_error)?;
                    tx.commit().await.map_err(pg_error)?;
                    Ok(())
                }
            }
        })
    }
}

impl WorkflowDeadlineStore for PgWorkflowStorage {
    fn expire_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowDeadlineExpiryRecord>> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;

            // This is a candidate scan only, deliberately without row locks. Lock order for
            // workflow execution is lease -> instance -> attempt -> timer/event rows. Locking
            // instances in this scan first would deadlock against step completion.
            let mut scan_tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut scan_tx, scope).await?;
            let candidates = sqlx::query(
                "SELECT instance_id FROM platform_workflow_instances
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND deadline_at<=clock_timestamp()
                   AND state NOT IN ('completed','failed','cancelled','quarantined')
                 ORDER BY deadline_at,instance_id LIMIT $3",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
            .fetch_all(&mut *scan_tx)
            .await
            .map_err(pg_error)?;
            scan_tx.commit().await.map_err(pg_error)?;

            let mut expired = Vec::with_capacity(candidates.len());
            for candidate in candidates {
                let instance_id: Uuid = candidate.try_get("instance_id").map_err(pg_error)?;
                let mut tx = self.pool.begin().await.map_err(pg_error)?;
                Self::set_tenant_context(&mut tx, scope).await?;

                // Lease rows are created atomically with instances and backfilled by the
                // migration. Locking this row first preserves the global lease -> instance
                // order used by worker completion and heartbeat.
                sqlx::query(
                    "SELECT instance_id FROM platform_workflow_execution_leases
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
                )
                .bind(cols.kind)
                .bind(cols.tenant_scope_id)
                .bind(instance_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(pg_error)?
                .ok_or_else(|| {
                    WorkflowPortError::Adapter(
                        "workflow execution lease row missing after insert".into(),
                    )
                })?;

                let row = sqlx::query(
                    "SELECT record_payload,floor(extract(epoch FROM deadline_at)*1000)::bigint AS deadline_ms
                     FROM platform_workflow_instances
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
                       AND deadline_at<=clock_timestamp()
                       AND state NOT IN ('completed','failed','cancelled','quarantined')
                     FOR UPDATE",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .fetch_optional(&mut *tx).await.map_err(pg_error)?;
                let Some(row) = row else {
                    tx.commit().await.map_err(pg_error)?;
                    continue;
                };
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                let deadline_ms: i64 = row.try_get("deadline_ms").map_err(pg_error)?;
                let mut record: WorkflowInstanceRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if record.scope != *scope || record.id.0 != instance_id {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::ScopeMismatch);
                }

                let active_attempt_rows = sqlx::query(
                    "SELECT attempt_id,record_payload FROM platform_workflow_step_attempts
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
                       AND run_generation=$4 AND state='running' FOR UPDATE",
                )
                .bind(cols.kind)
                .bind(cols.tenant_scope_id)
                .bind(instance_id)
                .bind(db_i64(
                    record.run_generation.get(),
                    "deadline run generation",
                )?)
                .fetch_all(&mut *tx)
                .await
                .map_err(pg_error)?;
                let active_compensation_rows = sqlx::query(
                    "SELECT compensation_step_id,record_payload FROM platform_workflow_compensations
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
                       AND run_generation=$4 AND state='running' FOR UPDATE",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .bind(db_i64(record.run_generation.get(), "deadline run generation")?)
                .fetch_all(&mut *tx).await.map_err(pg_error)?;
                let ambiguous_execution = !active_attempt_rows.is_empty()
                    || !active_compensation_rows.is_empty()
                    || matches!(
                        record.state,
                        WorkflowState::Running
                            | WorkflowState::Compensating
                            | WorkflowState::Resuming
                    );
                let terminal_state = if ambiguous_execution {
                    WorkflowState::Quarantined
                } else {
                    WorkflowState::Failed
                };
                let now = Self::db_now_ms(&mut tx).await?;
                record.state = terminal_state;
                if terminal_state == WorkflowState::Failed {
                    record.current_step = None;
                }
                record.version = record.version.next().ok_or_else(|| {
                    WorkflowPortError::Adapter("workflow instance version exhausted".into())
                })?;
                record.updated_at_epoch_ms = now;
                let updated_payload = serde_json::to_value(&record).map_err(json_error)?;
                let changed = sqlx::query(
                    "UPDATE platform_workflow_instances
                     SET state=$1, current_step_id=$2, instance_version=$3, record_payload=$4, updated_at=clock_timestamp()
                     WHERE scope_kind=$5 AND tenant_scope_id=$6 AND instance_id=$7
                       AND deadline_at<=clock_timestamp() AND state NOT IN ('completed','failed','cancelled','quarantined')",
                )
                .bind(state_key(terminal_state))
                .bind(record.current_step.as_ref().map(|step| step.as_str()))
                .bind(db_i64(record.version.get(), "workflow instance version")?)
                .bind(updated_payload)
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .execute(&mut *tx).await.map_err(pg_error)?;
                if changed.rows_affected() != 1 {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::VersionConflict);
                }

                // Any started handler has an uncertain external outcome at workflow deadline.
                // Persist that uncertainty instead of leaving a permanently Running attempt.
                for attempt_row in active_attempt_rows {
                    let attempt_id: Uuid = attempt_row.try_get("attempt_id").map_err(pg_error)?;
                    let attempt_payload: serde_json::Value =
                        attempt_row.try_get("record_payload").map_err(pg_error)?;
                    let mut attempt: StepAttemptRecord =
                        serde_json::from_value(attempt_payload).map_err(json_error)?;
                    if attempt.intent.scope != *scope
                        || attempt.intent.instance_id.0 != instance_id
                        || attempt.intent.run_generation != record.run_generation
                    {
                        tx.rollback().await.map_err(pg_error)?;
                        return Err(WorkflowPortError::ScopeMismatch);
                    }
                    attempt.state = StepAttemptState::Indeterminate;
                    attempt.certainty = Some(OutcomeCertainty::Indeterminate);
                    attempt.failure_class = Some(
                        FailureClass::parse("workflow.deadline")
                            .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                    );
                    attempt.finished_at_epoch_ms = Some(now);
                    let attempt_json = serde_json::to_value(&attempt).map_err(json_error)?;
                    sqlx::query(
                        "UPDATE platform_workflow_step_attempts
                         SET state='indeterminate',record_payload=$1,finished_at=clock_timestamp()
                         WHERE scope_kind=$2 AND tenant_scope_id=$3 AND attempt_id=$4 AND state='running'",
                    )
                    .bind(attempt_json).bind(cols.kind).bind(cols.tenant_scope_id).bind(attempt_id)
                    .execute(&mut *tx).await.map_err(pg_error)?;
                }

                for compensation_row in active_compensation_rows {
                    let step_id: String = compensation_row
                        .try_get("compensation_step_id")
                        .map_err(pg_error)?;
                    let payload: serde_json::Value = compensation_row
                        .try_get("record_payload")
                        .map_err(pg_error)?;
                    let mut compensation: CompensationRecord =
                        serde_json::from_value(payload).map_err(json_error)?;
                    if compensation.intent.scope != *scope
                        || compensation.intent.instance_id.0 != instance_id
                        || compensation.intent.run_generation != record.run_generation
                        || compensation.intent.compensation_step_id.as_str() != step_id
                    {
                        tx.rollback().await.map_err(pg_error)?;
                        return Err(WorkflowPortError::ScopeMismatch);
                    }
                    compensation.state = StepAttemptState::Indeterminate;
                    compensation.certainty = Some(OutcomeCertainty::Indeterminate);
                    compensation.last_error_class = Some(
                        FailureClass::parse("workflow.deadline")
                            .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                    );
                    compensation.updated_at_epoch_ms = now;
                    let payload = serde_json::to_value(&compensation).map_err(json_error)?;
                    sqlx::query(
                        "UPDATE platform_workflow_compensations
                         SET state='indeterminate',record_payload=$1,updated_at=clock_timestamp()
                         WHERE scope_kind=$2 AND tenant_scope_id=$3 AND instance_id=$4
                           AND run_generation=$5 AND compensation_step_id=$6 AND state='running'",
                    )
                    .bind(payload)
                    .bind(cols.kind)
                    .bind(cols.tenant_scope_id)
                    .bind(instance_id)
                    .bind(db_i64(
                        record.run_generation.get(),
                        "deadline run generation",
                    )?)
                    .bind(step_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(pg_error)?;
                }

                sqlx::query(
                    "UPDATE platform_workflow_timers
                     SET status='cancelled',remaining_ms=NULL,lease_id=NULL,owner_id=NULL,lease_expires_at=NULL
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
                       AND status IN ('pending','claimed','suspended')",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .execute(&mut *tx).await.map_err(pg_error)?;
                // Terminal deadline closure cancels active waits and expires buffered
                // signals while this transaction still holds the workflow-instance row.
                sqlx::query(
                    "UPDATE platform_workflow_event_waits
                     SET status='cancelled',record_payload=jsonb_set(record_payload,'{status}','\"cancelled\"'::jsonb),updated_at=clock_timestamp()
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status='waiting'",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .execute(&mut *tx).await.map_err(pg_error)?;
                sqlx::query(
                    "UPDATE platform_workflow_signals
                     SET status='expired',record_payload=jsonb_set(record_payload,'{status}','\"expired\"'::jsonb)
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status='pending'",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .execute(&mut *tx).await.map_err(pg_error)?;

                sqlx::query(
                    "UPDATE platform_workflow_execution_leases
                     SET lease_id=NULL,owner_id=NULL,lease_expires_at=NULL,updated_at=clock_timestamp()
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .execute(&mut *tx).await.map_err(pg_error)?;
                sqlx::query(
                    "UPDATE platform_workflow_approval_gates SET resolved_at=clock_timestamp()
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND resolved_at IS NULL",
                )
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(instance_id)
                .execute(&mut *tx).await.map_err(pg_error)?;

                let sequence: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
                )
                .bind(cols.kind)
                .bind(cols.tenant_scope_id)
                .bind(instance_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(pg_error)?;
                let event_id = Uuid::new_v5(
                    &Uuid::NAMESPACE_OID,
                    format!(
                        "kf06.workflow.deadline.v1|{:?}|{}|{}",
                        scope,
                        instance_id,
                        record.run_generation.get()
                    )
                    .as_bytes(),
                );
                let event_type = if ambiguous_execution {
                    "workflow.deadline.quarantined"
                } else {
                    "workflow.deadline.exceeded"
                };
                let event = WorkflowEvent {
                    event_id,
                    scope: scope.clone(),
                    instance_id: record.id,
                    sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                    instance_version: record.version,
                    event_type: WorkflowEventType::parse(event_type)
                        .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?,
                    actor: None,
                    correlation_id: None,
                    causation_id: None,
                    payload: serde_json::json!({
                        "schema": "kelson.workflow.deadline.v1",
                        "deadline_at_epoch_ms": from_db_i64(deadline_ms, "workflow deadline")?,
                        "run_generation": record.run_generation.get(),
                        "terminal_state": state_key(terminal_state),
                        "external_outcome_may_be_indeterminate": ambiguous_execution,
                    }),
                    occurred_at_epoch_ms: now,
                };
                Self::insert_event(&mut tx, cols, &event).await?;
                tx.commit().await.map_err(pg_error)?;
                expired.push(WorkflowDeadlineExpiryRecord {
                    scope: scope.clone(),
                    instance_id: record.id,
                    run_generation: record.run_generation,
                    deadline_at_epoch_ms: from_db_i64(deadline_ms, "workflow deadline")?,
                    terminal_state,
                    event_id,
                });
            }
            Ok(expired)
        })
    }
}

fn state_key(state: WorkflowState) -> &'static str {
    match state {
        WorkflowState::Created => "created",
        WorkflowState::Validating => "validating",
        WorkflowState::Authorized => "authorized",
        WorkflowState::Scheduled => "scheduled",
        WorkflowState::Running => "running",
        WorkflowState::Waiting => "waiting",
        WorkflowState::WaitingForApproval => "waiting_for_approval",
        WorkflowState::Compensating => "compensating",
        WorkflowState::Suspended => "suspended",
        WorkflowState::Resuming => "resuming",
        WorkflowState::Completed => "completed",
        WorkflowState::Failed => "failed",
        WorkflowState::Cancelled => "cancelled",
        WorkflowState::Quarantined => "quarantined",
    }
}

fn attempt_state_key(state: StepAttemptState) -> &'static str {
    match state {
        StepAttemptState::Intent => "intent",
        StepAttemptState::Running => "running",
        StepAttemptState::Succeeded => "succeeded",
        StepAttemptState::RetryableFailure => "retryable_failure",
        StepAttemptState::PermanentFailure => "permanent_failure",
        StepAttemptState::Indeterminate => "indeterminate",
    }
}

fn json_error(error: serde_json::Error) -> WorkflowPortError {
    WorkflowPortError::Adapter(format!("workflow JSON encode/decode: {error}"))
}

fn pg_error(error: sqlx::Error) -> WorkflowPortError {
    WorkflowPortError::Adapter(format!("PostgreSQL workflow persistence: {error}"))
}

impl WorkflowEventWaitStore for PgWorkflowStorage {
    fn register_wait<'a>(
        &'a self,
        registration: EventWaitRegistration,
    ) -> WorkflowPortFuture<'a, WorkflowEventWaitRegistrationResult> {
        Box::pin(async move {
            registration
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let lease = &registration.lease;
            let cols = self.columns(&lease.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &lease.scope).await?;

            // Exact retries are resolved by their immutable wait identity. The record is a
            // bounded wait receipt, not workflow input/output; its original lease identity must
            // match so a stale worker cannot reuse another worker's wait ID.
            // Global lock order: execution lease -> workflow instance -> wait/signal -> timer.
            let live_lease: Option<Uuid> = sqlx::query_scalar(
                "SELECT lease_id FROM platform_workflow_execution_leases
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3
                   AND lease_id=$4 AND owner_id=$5 AND fence_generation=$6
                   AND lease_expires_at>clock_timestamp() FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(lease.instance_id.0)
            .bind(lease.lease_id)
            .bind(lease.owner_id.as_str())
            .bind(db_i64(
                lease.fence_generation.get(),
                "workflow fence generation",
            )?)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;
            if live_lease.is_none() {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::LeaseLost);
            }

            let instance_row = sqlx::query(
                "SELECT record_payload,deadline_at>clock_timestamp() AS deadline_live
                 FROM platform_workflow_instances
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(lease.instance_id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(WorkflowPortError::NotFound)?;
            let mut instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_row.try_get("record_payload").map_err(pg_error)?)
                    .map_err(json_error)?;
            let deadline_live: bool = instance_row.try_get("deadline_live").map_err(pg_error)?;
            if instance.scope != lease.scope {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }
            if !deadline_live {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            if let Some(payload) = sqlx::query_scalar::<_, serde_json::Value>(
                "SELECT record_payload FROM platform_workflow_event_waits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND wait_id=$3 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(registration.wait_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            {
                let prior: WorkflowEventWaitRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                prior
                    .validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let same = prior.scope == lease.scope
                    && prior.instance_id == lease.instance_id
                    && prior.run_generation == instance.run_generation
                    && prior.wait_id == registration.wait_id
                    && prior.event_type == registration.event_type
                    && prior.correlation_key == registration.correlation_key
                    && prior.timeout_after_ms == registration.timeout_after_ms
                    && prior.registered_by_lease_id == lease.lease_id
                    && prior.registered_by_owner_id == lease.owner_id
                    && prior.registered_by_fence_generation == lease.fence_generation;
                if !same {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                tx.commit().await.map_err(pg_error)?;
                return Ok(WorkflowEventWaitRegistrationResult {
                    wait: prior,
                    already_registered: true,
                });
            }

            if !matches!(
                instance.state,
                WorkflowState::Running | WorkflowState::Waiting
            ) {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            if sqlx::query_scalar::<_, Uuid>(
                "SELECT wait_id FROM platform_workflow_event_waits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status='waiting' FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(lease.instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.is_some() {
                tx.rollback().await.map_err(pg_error)?; return Err(WorkflowPortError::VersionConflict);
            }

            let now = Self::db_now_ms(&mut tx).await?;
            let expires_at = now
                .checked_add(registration.timeout_after_ms)
                .ok_or_else(|| WorkflowPortError::Adapter("event-wait expiry overflow".into()))?;
            sqlx::query("UPDATE platform_workflow_signals SET status='expired',record_payload=jsonb_set(record_payload,'{status}','\"expired\"'::jsonb) WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND status='pending' AND expires_at<=clock_timestamp()")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(lease.instance_id.0)
                .execute(&mut *tx).await.map_err(pg_error)?;

            let pending_signal_payload = sqlx::query_scalar::<_, serde_json::Value>(
                "SELECT record_payload FROM platform_workflow_signals
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4
                   AND event_type=$5 AND correlation_key=$6 AND status='pending'
                   AND expires_at>clock_timestamp()
                 ORDER BY received_at,signal_id LIMIT 1 FOR UPDATE",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(lease.instance_id.0)
            .bind(db_i64(instance.run_generation.get(), "run generation")?)
            .bind(registration.event_type.as_str())
            .bind(&registration.correlation_key)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;

            let mut wait = WorkflowEventWaitRecord {
                scope: lease.scope.clone(),
                instance_id: lease.instance_id,
                run_generation: instance.run_generation,
                wait_id: registration.wait_id,
                event_type: registration.event_type.clone(),
                correlation_key: registration.correlation_key.clone(),
                timeout_after_ms: registration.timeout_after_ms,
                expires_at_epoch_ms: expires_at,
                timeout_timer_id: None,
                registered_by_lease_id: lease.lease_id,
                registered_by_owner_id: lease.owner_id.clone(),
                registered_by_fence_generation: lease.fence_generation,
                status: WorkflowEventWaitStatus::Waiting,
                matched_signal_id: None,
                matched_signal_digest: None,
                matched_at_epoch_ms: None,
            };
            let pending_signal = pending_signal_payload
                .map(serde_json::from_value::<WorkflowSignalRecord>)
                .transpose()
                .map_err(json_error)?;

            let timer = if pending_signal.is_none() {
                let timer_id = kf06_event_wait_timeout_timer_id(registration.wait_id);
                wait.timeout_timer_id = Some(timer_id);
                Some(WorkflowTimer {
                    scope: lease.scope.clone(),
                    instance_id: lease.instance_id,
                    timer_id,
                    due_at_epoch_ms: expires_at,
                    generation: instance.run_generation,
                    kind: platform_services::workflows::TimerKind::parse("event_wait.timeout")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                })
            } else {
                None
            };

            let mut event_payloads: Vec<(
                Uuid,
                WorkflowEventType,
                serde_json::Value,
                Option<uuid::Uuid>,
            )> = Vec::new();
            let registered_event_id = kf06_event_wait_registered_event_id(
                &lease.scope,
                lease.instance_id,
                instance.run_generation,
                registration.wait_id,
            );
            let first_version = instance
                .version
                .next()
                .ok_or_else(|| WorkflowPortError::Adapter("instance version exhausted".into()))?;
            instance.state = WorkflowState::Waiting;
            instance.version = first_version;
            instance.updated_at_epoch_ms = now;
            event_payloads.push((
                registered_event_id,
                WorkflowEventType::parse("workflow.event_wait.registered").map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                serde_json::json!({"schema":"kelson.workflow.event-wait-registered.v1","wait_id":registration.wait_id,
                    "event_type":registration.event_type.as_str(),"correlation_key":registration.correlation_key,
                    "run_generation":instance.run_generation.get(),"expires_at_epoch_ms":expires_at}),
                None,
            ));

            let matched_signal = if let Some(mut signal) = pending_signal {
                if signal.scope != lease.scope
                    || signal.instance_id != lease.instance_id
                    || signal.run_generation != instance.run_generation
                    || signal.event_type != registration.event_type
                    || signal.correlation_key != registration.correlation_key
                    || signal.status != WorkflowSignalStatus::Pending
                {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IdempotencyConflict);
                }
                signal
                    .validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                signal.status = WorkflowSignalStatus::Matched;
                signal.matched_wait_id = Some(registration.wait_id);
                signal.matched_at_epoch_ms = Some(now);
                wait.status = WorkflowEventWaitStatus::Matched;
                wait.matched_signal_id = Some(signal.signal_id);
                wait.matched_signal_digest = Some(signal.payload_digest.clone());
                wait.matched_at_epoch_ms = Some(now);
                let matched_payload = serde_json::json!({
                    "schema":"kelson.workflow.event-wait-matched.v1", "wait_id":registration.wait_id,
                    "signal_id":signal.signal_id, "event_type":signal.event_type.as_str(),
                    "correlation_key":signal.correlation_key, "producer_id":signal.producer_id.0,
                    "payload_digest":signal.payload_digest, "payload":signal.payload.clone(),
                    "run_generation":instance.run_generation.get(),
                });
                platform_services::workflows::validate_payload(
                    &matched_payload,
                    platform_services::workflows::MAX_EVENT_PAYLOAD_BYTES,
                )
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                event_payloads.push((
                    kf06_event_wait_matched_event_id(registration.wait_id, signal.signal_id),
                    WorkflowEventType::parse("workflow.event_wait.matched")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                    matched_payload,
                    Some(signal.signal_id),
                ));
                Some(signal)
            } else {
                None
            };

            if let Some(signal) = &matched_signal {
                instance.state = WorkflowState::Resuming;
                instance.version = instance.version.next().ok_or_else(|| {
                    WorkflowPortError::Adapter("instance version exhausted".into())
                })?;
                instance.updated_at_epoch_ms = now;
                let wakeup = WorkflowWakeup {
                    event_id: event_payloads.last().expect("matched event present").0,
                    scope: lease.scope.clone(),
                    instance_id: lease.instance_id,
                    reason: platform_services::workflows::WakeupReason::parse("event.wait.matched")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                    not_before_delay_ms: 0,
                };
                Self::insert_wakeup(&mut tx, cols, &wakeup).await?;
                let _ = signal;
            } else if let Some(timer) = &timer {
                Self::insert_timer(&mut tx, cols, timer, instance.run_generation).await?;
            }

            wait.validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let wait_json = serde_json::to_value(&wait).map_err(json_error)?;
            let inserted_wait = sqlx::query(
                "INSERT INTO platform_workflow_event_waits
                 (scope_kind,tenant_id,tenant_scope_id,instance_id,run_generation,wait_id,event_type,correlation_key,
                  timeout_after_ms,expires_at,timeout_timer_id,status,registered_by_lease_id,registered_by_owner_id,
                  registered_by_fence_generation,signal_id,signal_payload_digest,matched_at,record_payload)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,to_timestamp($10::double precision/1000.0),$11,$12,$13,$14,$15,$16,$17,
                        CASE WHEN $18::bigint IS NULL THEN NULL ELSE to_timestamp($18::double precision/1000.0) END,$19)
                 ON CONFLICT (scope_kind,tenant_scope_id,wait_id) DO NOTHING",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(lease.instance_id.0)
             .bind(db_i64(instance.run_generation.get(), "run generation")?).bind(registration.wait_id)
             .bind(registration.event_type.as_str()).bind(&registration.correlation_key)
             .bind(db_i64(registration.timeout_after_ms, "event-wait timeout")?)
             .bind(db_i64(expires_at, "event-wait expiry")?).bind(wait.timeout_timer_id).bind(kf06_wait_status_key(wait.status))
             .bind(lease.lease_id).bind(lease.owner_id.as_str()).bind(db_i64(lease.fence_generation.get(), "workflow fence generation")?)
             .bind(wait.matched_signal_id).bind(wait.matched_signal_digest.as_deref())
             .bind(wait.matched_at_epoch_ms.map(|v| db_i64(v,"event-wait match time")).transpose()?)
             .bind(wait_json).execute(&mut *tx).await.map_err(pg_error)?;
            if inserted_wait.rows_affected() != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }
            if let Some(signal) = &matched_signal {
                let signal_json = serde_json::to_value(signal).map_err(json_error)?;
                let changed = sqlx::query("UPDATE platform_workflow_signals SET status='matched',matched_wait_id=$1,matched_at=to_timestamp($2::double precision/1000.0),record_payload=$3 WHERE scope_kind=$4 AND tenant_scope_id=$5 AND signal_id=$6 AND status='pending'")
                    .bind(registration.wait_id).bind(db_i64(now, "signal match time")?).bind(signal_json).bind(cols.kind).bind(cols.tenant_scope_id).bind(signal.signal_id)
                    .execute(&mut *tx).await.map_err(pg_error)?;
                if changed.rows_affected() != 1 {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::VersionConflict);
                }
            }

            let mut sequence: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(lease.instance_id.0)
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            for (event_id, event_type, payload, causation_id) in event_payloads {
                let event = WorkflowEvent {
                    event_id,
                    scope: lease.scope.clone(),
                    instance_id: lease.instance_id,
                    sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                    instance_version: if event_type.as_str() == "workflow.event_wait.registered" {
                        first_version
                    } else {
                        instance.version
                    },
                    event_type,
                    actor: None,
                    correlation_id: None,
                    causation_id,
                    payload,
                    occurred_at_epoch_ms: now,
                };
                Self::insert_event(&mut tx, cols, &event).await?;
                sequence += 1;
            }
            let instance_json = serde_json::to_value(&instance).map_err(json_error)?;
            sqlx::query("UPDATE platform_workflow_instances SET state=$1,instance_version=$2,record_payload=$3,updated_at=clock_timestamp() WHERE scope_kind=$4 AND tenant_scope_id=$5 AND instance_id=$6")
                .bind(state_key(instance.state)).bind(db_i64(instance.version.get(), "instance version")?).bind(instance_json)
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(lease.instance_id.0)
                .execute(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            Ok(WorkflowEventWaitRegistrationResult {
                wait,
                already_registered: false,
            })
        })
    }

    fn accept_signal<'a>(
        &'a self,
        command: WorkflowSignalCommand,
    ) -> WorkflowPortFuture<'a, WorkflowSignalAcceptance> {
        Box::pin(async move {
            command
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let digest =
                platform_services::workflows::EffectRequestDigest::for_payload(&command.payload)
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            let cols = self.columns(&command.scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, &command.scope).await?;
            let instance_row = sqlx::query(
                "SELECT record_payload,deadline_at>clock_timestamp() AS deadline_live
                 FROM platform_workflow_instances WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0)
             .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::NotFound)?;
            let mut instance: WorkflowInstanceRecord =
                serde_json::from_value(instance_row.try_get("record_payload").map_err(pg_error)?)
                    .map_err(json_error)?;
            let deadline_live: bool = instance_row.try_get("deadline_live").map_err(pg_error)?;
            if instance.scope != command.scope {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::ScopeMismatch);
            }

            if let Some(payload) = sqlx::query_scalar::<_, serde_json::Value>(
                "SELECT record_payload FROM platform_workflow_signals WHERE scope_kind=$1 AND tenant_scope_id=$2 AND signal_id=$3 FOR UPDATE",
            ).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.signal_id)
             .fetch_optional(&mut *tx).await.map_err(pg_error)? {
                let mut prior: WorkflowSignalRecord = serde_json::from_value(payload).map_err(json_error)?;
                prior.validate().map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let same = prior.scope == command.scope && prior.instance_id == command.instance_id
                    && prior.run_generation == command.run_generation && prior.signal_id == command.signal_id
                    && prior.event_type == command.event_type && prior.correlation_key == command.correlation_key
                    && prior.producer_id == command.producer_id && prior.payload_digest == digest.as_str()
                    && prior.payload == command.payload && prior.retention_ms == command.retention_ms;
                if !same { tx.rollback().await.map_err(pg_error)?; return Err(WorkflowPortError::IdempotencyConflict); }
                let now = Self::db_now_ms(&mut tx).await?;
                if prior.status == WorkflowSignalStatus::Pending && prior.expires_at_epoch_ms <= now {
                    prior.status = WorkflowSignalStatus::Expired;
                    prior.validate().map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                    let expired_payload = serde_json::to_value(&prior).map_err(json_error)?;
                    sqlx::query("UPDATE platform_workflow_signals SET status='expired',record_payload=$1 WHERE scope_kind=$2 AND tenant_scope_id=$3 AND signal_id=$4 AND status='pending' AND expires_at<=clock_timestamp()")
                        .bind(expired_payload).bind(cols.kind).bind(cols.tenant_scope_id).bind(command.signal_id)
                        .execute(&mut *tx).await.map_err(pg_error)?;
                }
                tx.commit().await.map_err(pg_error)?;
                return Ok(WorkflowSignalAcceptance { matched_wait_id: prior.matched_wait_id, signal: prior, already_accepted: true });
            }

            if instance.run_generation != command.run_generation {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::VersionConflict);
            }
            if !deadline_live
                || !matches!(
                    instance.state,
                    WorkflowState::Running
                        | WorkflowState::Waiting
                        | WorkflowState::Suspended
                        | WorkflowState::Resuming
                )
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IllegalTransition);
            }
            let now = Self::db_now_ms(&mut tx).await?;
            let expires_at = now
                .checked_add(command.retention_ms)
                .ok_or_else(|| WorkflowPortError::Adapter("signal expiry overflow".into()))?;
            let mut signal = WorkflowSignalRecord {
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                run_generation: command.run_generation,
                signal_id: command.signal_id,
                event_type: command.event_type.clone(),
                correlation_key: command.correlation_key.clone(),
                producer_id: command.producer_id.clone(),
                payload: command.payload.clone(),
                payload_digest: digest.as_str().to_owned(),
                retention_ms: command.retention_ms,
                received_at_epoch_ms: now,
                expires_at_epoch_ms: expires_at,
                status: WorkflowSignalStatus::Pending,
                matched_wait_id: None,
                matched_at_epoch_ms: None,
            };
            // Global lock order for signal/timeout races is instance -> timer -> wait.
            // Discover the timeout timer without locking the wait row, lock that timer,
            // then lock/re-read the wait. The instance row above serializes registration
            // and signal writers; timeout completion uses the same order.
            let candidate_wait_payload = sqlx::query_scalar::<_, serde_json::Value>(
                "SELECT record_payload FROM platform_workflow_event_waits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND run_generation=$4
                   AND event_type=$5 AND correlation_key=$6 AND status='waiting'
                   AND expires_at>clock_timestamp()",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(command.instance_id.0)
            .bind(db_i64(command.run_generation.get(), "run generation")?)
            .bind(command.event_type.as_str())
            .bind(&command.correlation_key)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;
            let candidate_wait = candidate_wait_payload
                .map(serde_json::from_value::<WorkflowEventWaitRecord>)
                .transpose()
                .map_err(json_error)?;
            let active_wait = if let Some(candidate) = candidate_wait {
                candidate
                    .validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let timer_id = candidate.timeout_timer_id.ok_or_else(|| {
                    WorkflowPortError::Adapter("active event wait has no timeout timer".into())
                })?;
                let timer_status: Option<String> = sqlx::query_scalar(
                    "SELECT status FROM platform_workflow_timers
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND timer_id=$3 AND instance_id=$4 FOR UPDATE",
                ).bind(cols.kind).bind(cols.tenant_scope_id).bind(timer_id).bind(command.instance_id.0)
                 .fetch_optional(&mut *tx).await.map_err(pg_error)?;
                if !matches!(
                    timer_status.as_deref(),
                    Some("pending" | "claimed" | "suspended")
                ) {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::LeaseLost);
                }
                let wait_payload: serde_json::Value = sqlx::query_scalar(
                    "SELECT record_payload FROM platform_workflow_event_waits
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND wait_id=$3 AND status='waiting' FOR UPDATE",
                ).bind(cols.kind).bind(cols.tenant_scope_id).bind(candidate.wait_id)
                 .fetch_optional(&mut *tx).await.map_err(pg_error)?.ok_or(WorkflowPortError::LeaseLost)?;
                Some(
                    serde_json::from_value::<WorkflowEventWaitRecord>(wait_payload)
                        .map_err(json_error)?,
                )
            } else {
                None
            };
            let mut matched_wait_id = None;
            let (event_id, event_type, event_payload, wakeup) = if let Some(mut wait) = active_wait
            {
                wait.validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                if wait.scope != command.scope
                    || wait.instance_id != command.instance_id
                    || wait.run_generation != command.run_generation
                    || wait.event_type != command.event_type
                    || wait.correlation_key != command.correlation_key
                    || wait.status != WorkflowEventWaitStatus::Waiting
                {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                if !matches!(
                    instance.state,
                    WorkflowState::Waiting | WorkflowState::Resuming | WorkflowState::Suspended
                ) {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::IllegalTransition);
                }
                let defer_wakeup_until_resume = instance.state == WorkflowState::Suspended;
                signal.status = WorkflowSignalStatus::Matched;
                signal.matched_wait_id = Some(wait.wait_id);
                signal.matched_at_epoch_ms = Some(now);
                wait.status = if defer_wakeup_until_resume {
                    WorkflowEventWaitStatus::MatchedSuspended
                } else {
                    WorkflowEventWaitStatus::Matched
                };
                wait.matched_signal_id = Some(signal.signal_id);
                wait.matched_signal_digest = Some(signal.payload_digest.clone());
                wait.matched_at_epoch_ms = Some(now);
                matched_wait_id = Some(wait.wait_id);
                wait.validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let wait_json = serde_json::to_value(&wait).map_err(json_error)?;
                let changed = sqlx::query("UPDATE platform_workflow_event_waits SET status=$1,signal_id=$2,signal_payload_digest=$3,matched_at=to_timestamp($4::double precision/1000.0),record_payload=$5,updated_at=clock_timestamp() WHERE scope_kind=$6 AND tenant_scope_id=$7 AND wait_id=$8 AND status='waiting'")
                    .bind(kf06_wait_status_key(wait.status)).bind(signal.signal_id).bind(&signal.payload_digest)
                    .bind(db_i64(now, "event-wait match time")?).bind(wait_json)
                    .bind(cols.kind).bind(cols.tenant_scope_id).bind(wait.wait_id)
                    .execute(&mut *tx).await.map_err(pg_error)?;
                if changed.rows_affected() != 1 {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::VersionConflict);
                }
                if let Some(timer_id) = wait.timeout_timer_id {
                    sqlx::query("UPDATE platform_workflow_timers SET status='cancelled',remaining_ms=NULL,lease_id=NULL,owner_id=NULL,lease_expires_at=NULL WHERE scope_kind=$1 AND tenant_scope_id=$2 AND timer_id=$3 AND instance_id=$4 AND status IN ('pending','claimed','suspended')")
                        .bind(cols.kind).bind(cols.tenant_scope_id).bind(timer_id).bind(command.instance_id.0)
                        .execute(&mut *tx).await.map_err(pg_error)?;
                }
                let event_payload = serde_json::json!({
                    "schema":"kelson.workflow.event-wait-matched.v1", "wait_id":wait.wait_id,
                    "signal_id":signal.signal_id, "event_type":signal.event_type.as_str(),
                    "correlation_key":signal.correlation_key, "producer_id":signal.producer_id.0,
                    "payload_digest":signal.payload_digest, "payload":signal.payload.clone(),
                    "run_generation":signal.run_generation.get(),
                });
                platform_services::workflows::validate_payload(
                    &event_payload,
                    platform_services::workflows::MAX_EVENT_PAYLOAD_BYTES,
                )
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                (
                    kf06_event_wait_matched_event_id(wait.wait_id, signal.signal_id),
                    WorkflowEventType::parse("workflow.event_wait.matched")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                    event_payload,
                    if defer_wakeup_until_resume {
                        None
                    } else {
                        Some(WorkflowWakeup {
                            event_id: kf06_event_wait_matched_event_id(
                                wait.wait_id,
                                signal.signal_id,
                            ),
                            scope: command.scope.clone(),
                            instance_id: command.instance_id,
                            reason: platform_services::workflows::WakeupReason::parse(
                                "event.wait.matched",
                            )
                            .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                            not_before_delay_ms: 0,
                        })
                    },
                )
            } else {
                let buffered_payload = serde_json::json!({"schema":"kelson.workflow.signal-buffered.v1",
                    "signal_id":signal.signal_id,"event_type":signal.event_type.as_str(),
                    "correlation_key":signal.correlation_key,"producer_id":signal.producer_id.0,
                    "payload_digest":signal.payload_digest,"run_generation":signal.run_generation.get()});
                (
                    kf06_signal_buffered_event_id(signal.signal_id),
                    WorkflowEventType::parse("workflow.signal.buffered")
                        .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?,
                    buffered_payload,
                    None,
                )
            };
            let signal_json = serde_json::to_value(&signal).map_err(json_error)?;
            let inserted = sqlx::query(
                "INSERT INTO platform_workflow_signals
                 (scope_kind,tenant_id,tenant_scope_id,signal_id,instance_id,run_generation,event_type,correlation_key,
                  producer_id,payload_digest,payload,retention_ms,status,matched_wait_id,received_at,expires_at,matched_at,record_payload)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,
                        to_timestamp($15::double precision/1000.0),
                        to_timestamp($16::double precision/1000.0),
                        CASE WHEN $17::bigint IS NULL THEN NULL ELSE to_timestamp($17::double precision/1000.0) END,$18)
                ON CONFLICT (scope_kind,tenant_scope_id,signal_id) DO NOTHING",
            ).bind(cols.kind).bind(cols.tenant_id).bind(cols.tenant_scope_id).bind(signal.signal_id).bind(signal.instance_id.0)
             .bind(db_i64(signal.run_generation.get(), "run generation")?).bind(signal.event_type.as_str()).bind(&signal.correlation_key)
             .bind(signal.producer_id.0).bind(&signal.payload_digest).bind(&signal.payload)
             .bind(db_i64(signal.retention_ms, "signal retention")?).bind(kf06_signal_status_key(signal.status))
             .bind(signal.matched_wait_id).bind(db_i64(signal.received_at_epoch_ms, "signal received time")?)
             .bind(db_i64(signal.expires_at_epoch_ms, "signal expiry")?)
             .bind(signal.matched_at_epoch_ms.map(|v| db_i64(v, "signal match time")).transpose()?)
             .bind(signal_json)
             .execute(&mut *tx).await.map_err(pg_error)?;
            if inserted.rows_affected() != 1 {
                tx.rollback().await.map_err(pg_error)?;
                return Err(WorkflowPortError::IdempotencyConflict);
            }

            if matched_wait_id.is_some() && instance.state != WorkflowState::Suspended {
                if instance.state != WorkflowState::Resuming {
                    instance.version = instance.version.next().ok_or_else(|| {
                        WorkflowPortError::Adapter("instance version exhausted".into())
                    })?;
                }
                instance.state = WorkflowState::Resuming;
                instance.updated_at_epoch_ms = now;
            }
            let sequence: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(event_sequence),0)+1 FROM platform_workflow_events WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3")
                .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).fetch_one(&mut *tx).await.map_err(pg_error)?;
            let event = WorkflowEvent {
                event_id,
                scope: command.scope.clone(),
                instance_id: command.instance_id,
                sequence: EventSequence::new(from_db_i64(sequence, "event sequence")?)?,
                instance_version: instance.version,
                event_type,
                actor: Some(command.producer_id.clone()),
                correlation_id: None,
                causation_id: Some(command.signal_id),
                payload: event_payload,
                occurred_at_epoch_ms: now,
            };
            Self::insert_event(&mut tx, cols, &event).await?;
            if let Some(wakeup) = wakeup {
                Self::insert_wakeup(&mut tx, cols, &wakeup).await?;
            }
            if matched_wait_id.is_some() {
                let instance_json = serde_json::to_value(&instance).map_err(json_error)?;
                sqlx::query("UPDATE platform_workflow_instances SET state=$1,instance_version=$2,record_payload=$3,updated_at=clock_timestamp() WHERE scope_kind=$4 AND tenant_scope_id=$5 AND instance_id=$6")
                    .bind(state_key(instance.state)).bind(db_i64(instance.version.get(),"instance version")?).bind(instance_json)
                    .bind(cols.kind).bind(cols.tenant_scope_id).bind(command.instance_id.0).execute(&mut *tx).await.map_err(pg_error)?;
            }
            signal
                .validate()
                .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
            tx.commit().await.map_err(pg_error)?;
            Ok(WorkflowSignalAcceptance {
                signal,
                matched_wait_id,
                already_accepted: false,
            })
        })
    }

    fn expire_due_signals<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, usize> {
        Box::pin(async move {
            validate_page_size(limit)?;
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let rows = sqlx::query(
                "SELECT signal_id,record_payload FROM platform_workflow_signals
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND status='pending'
                   AND expires_at<=clock_timestamp()
                 ORDER BY expires_at,signal_id LIMIT $3 FOR UPDATE SKIP LOCKED",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(i64::try_from(limit).map_err(|_| WorkflowPortError::InvalidPageSize)?)
            .fetch_all(&mut *tx)
            .await
            .map_err(pg_error)?;
            let mut expired = 0usize;
            for row in rows {
                let signal_id: Uuid = row.try_get("signal_id").map_err(pg_error)?;
                let payload: serde_json::Value = row.try_get("record_payload").map_err(pg_error)?;
                let mut signal: WorkflowSignalRecord =
                    serde_json::from_value(payload).map_err(json_error)?;
                if signal.scope != *scope || signal.signal_id != signal_id {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                if signal.status != WorkflowSignalStatus::Pending {
                    tx.rollback().await.map_err(pg_error)?;
                    return Err(WorkflowPortError::VersionConflict);
                }
                signal.status = WorkflowSignalStatus::Expired;
                signal
                    .validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                let record = serde_json::to_value(&signal).map_err(json_error)?;
                let changed = sqlx::query(
                    "UPDATE platform_workflow_signals SET status='expired',record_payload=$1
                     WHERE scope_kind=$2 AND tenant_scope_id=$3 AND signal_id=$4
                       AND status='pending' AND expires_at<=clock_timestamp()",
                )
                .bind(record)
                .bind(cols.kind)
                .bind(cols.tenant_scope_id)
                .bind(signal_id)
                .execute(&mut *tx)
                .await
                .map_err(pg_error)?;
                expired += usize::try_from(changed.rows_affected()).unwrap_or(0);
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(expired)
        })
    }

    fn get_wait<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        wait_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowEventWaitRecord>> {
        Box::pin(async move {
            let cols = self.columns(scope)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, scope).await?;
            let payload: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT record_payload FROM platform_workflow_event_waits
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND instance_id=$3 AND wait_id=$4",
            )
            .bind(cols.kind)
            .bind(cols.tenant_scope_id)
            .bind(instance_id.0)
            .bind(wait_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            let wait = payload
                .map(serde_json::from_value::<WorkflowEventWaitRecord>)
                .transpose()
                .map_err(json_error)?;
            if let Some(wait) = &wait {
                wait.validate()
                    .map_err(|e| WorkflowPortError::Adapter(e.to_string()))?;
                if wait.scope != *scope
                    || wait.instance_id != instance_id
                    || wait.wait_id != wait_id
                {
                    return Err(WorkflowPortError::ScopeMismatch);
                }
            }
            Ok(wait)
        })
    }
}

fn kf06_wait_status_key(status: WorkflowEventWaitStatus) -> &'static str {
    match status {
        WorkflowEventWaitStatus::Waiting => "waiting",
        WorkflowEventWaitStatus::Matched => "matched",
        WorkflowEventWaitStatus::MatchedSuspended => "matched_suspended",
        WorkflowEventWaitStatus::TimedOut => "timed_out",
        WorkflowEventWaitStatus::Cancelled => "cancelled",
    }
}

fn kf06_signal_status_key(status: WorkflowSignalStatus) -> &'static str {
    match status {
        WorkflowSignalStatus::Pending => "pending",
        WorkflowSignalStatus::Matched => "matched",
        WorkflowSignalStatus::Expired => "expired",
    }
}

fn kf06_event_wait_timeout_timer_id(wait_id: Uuid) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("kf06.event-wait.timeout.v1|{wait_id}").as_bytes(),
    )
}

fn kf06_event_wait_registered_event_id(
    scope: &WorkflowScope,
    instance_id: WorkflowInstanceId,
    generation: RunGeneration,
    wait_id: Uuid,
) -> Uuid {
    let scope = serde_json::to_string(scope).unwrap_or_default();
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!(
            "kf06.event-wait.registered.v1|{scope}|{}|{}|{wait_id}",
            instance_id.0,
            generation.get()
        )
        .as_bytes(),
    )
}

fn kf06_event_wait_matched_event_id(wait_id: Uuid, signal_id: Uuid) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("kf06.event-wait.matched.v1|{wait_id}|{signal_id}").as_bytes(),
    )
}

fn kf06_signal_buffered_event_id(signal_id: Uuid) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("kf06.workflow.signal-buffered.v1|{signal_id}").as_bytes(),
    )
}

mod operator_recovery;
