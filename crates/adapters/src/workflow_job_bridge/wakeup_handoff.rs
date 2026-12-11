//! KF06 CONT-04-03: atomic KF04 inbox -> KF03 durable workflow-job handoff.
//!
//! This adapter intentionally runs no workflow handler. It verifies the KF04
//! wake-up event, writes the inbox receipt, inserts/verifies the KF03 job, and
//! marks the internal wake-up consumed in one database transaction. The broker
//! may ACK only after `consume_outbox_payload` returns successfully.

use kernel::digest::content::ContentDigest;
use platform_services::workflows::{
    WakeupReason, WorkflowInstanceId, WorkflowScope, WorkflowWakeup, WORKFLOW_DISPATCH_JOB_NAME,
    WORKFLOW_DISPATCH_QUEUE,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use super::durable_job_for_workflow_wakeup_at;
use eghil_jobs::DurableJob;

pub const WORKFLOW_WAKEUP_CONSUMER_ID: &str = "kelson.workflow.wakeup-to-job.v1";
pub const WORKFLOW_WAKEUP_OUTBOX_SCHEMA: &str = "kelson.workflow.wakeup.v1";
pub const MAX_WORKFLOW_WAKEUP_EVENT_BYTES: usize = 16 * 1024;
pub const MAX_REPUMP_BATCH: u16 = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowWakeupOutboxEvent {
    pub schema: String,
    pub event_id: Uuid,
    pub scope_kind: String,
    pub tenant_id: Option<Uuid>,
    pub instance_id: Uuid,
    pub reason: String,
}

impl WorkflowWakeupOutboxEvent {
    pub fn parse(payload: &[u8]) -> Result<Self, String> {
        if payload.is_empty() || payload.len() > MAX_WORKFLOW_WAKEUP_EVENT_BYTES {
            return Err("workflow wake-up event payload is empty or exceeds the size limit".into());
        }
        let event: Self = serde_json::from_slice(payload)
            .map_err(|_| "workflow wake-up event payload is invalid".to_string())?;
        event.validate()?;
        Ok(event)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema != WORKFLOW_WAKEUP_OUTBOX_SCHEMA
            || self.event_id.is_nil()
            || self.instance_id.is_nil()
            || self.reason.trim().is_empty()
            || self.reason.len() > 128
        {
            return Err("workflow wake-up event identity or schema is invalid".into());
        }
        match (self.scope_kind.as_str(), self.tenant_id) {
            ("P", None) => {}
            ("T", Some(id)) if !id.is_nil() => {}
            _ => return Err("workflow wake-up event tenant scope is invalid".into()),
        }
        WakeupReason::parse(self.reason.clone())
            .map_err(|_| "workflow wake-up reason is invalid".to_string())?;
        Ok(())
    }

    pub fn scope(&self) -> Result<WorkflowScope, String> {
        self.validate()?;
        match (self.scope_kind.as_str(), self.tenant_id) {
            ("P", None) => Ok(WorkflowScope::Platform),
            ("T", Some(id)) => Ok(WorkflowScope::Tenant(kernel::identity::TenantId(id))),
            _ => Err("workflow wake-up event tenant scope is invalid".into()),
        }
    }

    pub fn wakeup(&self) -> Result<WorkflowWakeup, String> {
        Ok(WorkflowWakeup {
            event_id: self.event_id,
            scope: self.scope()?,
            instance_id: WorkflowInstanceId(self.instance_id),
            reason: WakeupReason::parse(self.reason.clone())
                .map_err(|_| "workflow wake-up reason is invalid".to_string())?,
            // The exact database timestamp is authoritative. The delay is not
            // reconstructed from wall-clock time and is normalized by the job builder.
            not_before_delay_ms: 0,
        })
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        serde_json::to_vec(self)
            .map_err(|_| "workflow wake-up event canonicalization failed".into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowWakeupHandoffOutcome {
    Enqueued,
    SkippedDuplicate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkflowWakeupRepumpReport {
    pub scanned: u64,
    pub enqueued: u64,
    pub duplicates: u64,
}

fn build_job(
    event: &WorkflowWakeupOutboxEvent,
    available_at: OffsetDateTime,
) -> Result<DurableJob, String> {
    let wakeup = event.wakeup()?;
    durable_job_for_workflow_wakeup_at(wakeup, available_at)
        .map_err(|_| "workflow wake-up cannot be converted to a durable job".to_string())
}

fn job_payload_matches(existing: &serde_json::Value, expected: &serde_json::Value) -> bool {
    if existing == expected {
        return true;
    }
    // Compatibility with CONT-04-02 jobs produced before `available_at` became
    // the sole scheduling authority: ignore only the serialized delay field.
    let Some(mut old) = existing.as_object().cloned() else {
        return false;
    };
    let Some(mut new) = expected.as_object().cloned() else {
        return false;
    };
    if let (Some(old_wakeup), Some(new_wakeup)) = (
        old.get_mut("wakeup")
            .and_then(serde_json::Value::as_object_mut),
        new.get_mut("wakeup")
            .and_then(serde_json::Value::as_object_mut),
    ) {
        old_wakeup.insert("not_before_delay_ms".into(), serde_json::json!(0));
        new_wakeup.insert("not_before_delay_ms".into(), serde_json::json!(0));
        serde_json::Value::Object(old) == serde_json::Value::Object(new)
    } else {
        false
    }
}

#[cfg(test)]
fn digest_bytes(event: &WorkflowWakeupOutboxEvent) -> Result<Vec<u8>, String> {
    let canonical = event.canonical_bytes()?;
    Ok(ContentDigest::of_bytes(&canonical).as_bytes().to_vec())
}

#[cfg(feature = "postgres")]
mod postgres {
    use super::*;
    use crate::database::workflow_scope::{WorkflowAccessScope, WorkflowScopeColumns};
    use sqlx::{PgPool, Postgres, Row, Transaction};

    #[derive(Clone)]
    pub struct PgWorkflowWakeupHandoff {
        pool: PgPool,
        access_scope: WorkflowAccessScope,
    }

    impl PgWorkflowWakeupHandoff {
        pub fn new(pool: PgPool, access_scope: WorkflowAccessScope) -> Result<Self, String> {
            if matches!(access_scope, WorkflowAccessScope::Tenant(id) if id.is_nil()) {
                return Err("nil tenant scope is invalid".into());
            }
            Ok(Self { pool, access_scope })
        }

        /// A broker adapter must ACK only after this transaction commits.
        pub async fn consume_outbox_payload(
            &self,
            payload: &[u8],
        ) -> Result<WorkflowWakeupHandoffOutcome, String> {
            let event = WorkflowWakeupOutboxEvent::parse(payload)?;
            let columns = self.authorize(&event)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant_context(&mut tx, event.tenant_id).await?;
            let row = sqlx::query(
                "SELECT reason, status, available_at FROM platform_workflow_wakeups
                 WHERE scope_kind=$1 AND tenant_scope_id=$2 AND event_id=$3 AND instance_id=$4 FOR UPDATE",
            )
            .bind(columns.kind).bind(columns.tenant_scope_id).bind(event.event_id).bind(event.instance_id)
            .fetch_optional(&mut *tx).await.map_err(pg_error)?
            .ok_or_else(|| "workflow wake-up row does not exist".to_string())?;
            let reason: String = row.try_get("reason").map_err(pg_error)?;
            let status: String = row.try_get("status").map_err(pg_error)?;
            let available_at: OffsetDateTime = row.try_get("available_at").map_err(pg_error)?;
            if reason != event.reason {
                return Err(
                    "workflow outbox event does not match the durable wake-up reason".into(),
                );
            }
            let outcome =
                Self::handoff_locked(&mut tx, columns, &event, &status, available_at).await?;
            tx.commit().await.map_err(pg_error)?;
            Ok(outcome)
        }

        /// Re-pump every pending wake-up in a bounded, locked batch. Future
        /// wake-ups are also handed off now; their exact `available_at` is copied
        /// to `jobs_queue`, so no work can run before its persisted due time.
        pub async fn repump_pending(
            &self,
            limit: u16,
        ) -> Result<WorkflowWakeupRepumpReport, String> {
            if limit == 0 || limit > MAX_REPUMP_BATCH {
                return Err(format!(
                    "re-pump limit must be between 1 and {MAX_REPUMP_BATCH}"
                ));
            }
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            let rows = match self.access_scope {
                WorkflowAccessScope::Platform => sqlx::query(
                    "SELECT scope_kind, tenant_id, tenant_scope_id, event_id, instance_id, reason, status, available_at
                     FROM platform_workflow_wakeups WHERE status='pending'
                     ORDER BY available_at, created_at, event_id LIMIT $1 FOR UPDATE SKIP LOCKED",
                ).bind(i64::from(limit)).fetch_all(&mut *tx).await.map_err(pg_error)?,
                WorkflowAccessScope::Tenant(tenant) => {
                    Self::set_tenant_context(&mut tx, Some(tenant)).await?;
                    sqlx::query(
                        "SELECT scope_kind, tenant_id, tenant_scope_id, event_id, instance_id, reason, status, available_at
                         FROM platform_workflow_wakeups WHERE scope_kind='T' AND tenant_scope_id=$1 AND status='pending'
                         ORDER BY available_at, created_at, event_id LIMIT $2 FOR UPDATE SKIP LOCKED",
                    ).bind(tenant).bind(i64::from(limit)).fetch_all(&mut *tx).await.map_err(pg_error)?
                }
            };
            let mut report = WorkflowWakeupRepumpReport::default();
            for row in rows {
                let event = event_from_pg_row(&row)?;
                let columns = self.authorize(&event)?;
                let status: String = row.try_get("status").map_err(pg_error)?;
                let due: OffsetDateTime = row.try_get("available_at").map_err(pg_error)?;
                let outcome = Self::handoff_locked(&mut tx, columns, &event, &status, due).await?;
                report.scanned += 1;
                match outcome {
                    WorkflowWakeupHandoffOutcome::Enqueued => report.enqueued += 1,
                    WorkflowWakeupHandoffOutcome::SkippedDuplicate => report.duplicates += 1,
                }
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(report)
        }

        fn authorize(
            &self,
            event: &WorkflowWakeupOutboxEvent,
        ) -> Result<WorkflowScopeColumns, String> {
            let scope = event.scope()?;
            self.access_scope
                .authorize(&scope)
                .map_err(|_| "workflow wake-up is outside adapter scope".into())
        }

        async fn set_tenant_context(
            tx: &mut Transaction<'_, Postgres>,
            tenant: Option<Uuid>,
        ) -> Result<(), String> {
            if let Some(tenant) = tenant {
                let _: String = sqlx::query_scalar("SELECT set_config('kelson.tenant_id',$1,true)")
                    .bind(tenant.to_string())
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(pg_error)?;
            }
            Ok(())
        }

        async fn handoff_locked(
            tx: &mut Transaction<'_, Postgres>,
            columns: WorkflowScopeColumns,
            event: &WorkflowWakeupOutboxEvent,
            wakeup_status: &str,
            available_at: OffsetDateTime,
        ) -> Result<WorkflowWakeupHandoffOutcome, String> {
            if !matches!(wakeup_status, "pending" | "consumed") {
                return Err(format!(
                    "workflow wake-up is in non-handoff state '{wakeup_status}'"
                ));
            }
            let canonical = event.canonical_bytes()?;
            let digest = ContentDigest::of_bytes(&canonical);
            let marker: Option<Uuid> = sqlx::query_scalar(
                "INSERT INTO platform_inbox
                 (tenant_id,tenant_scope_id,consumer_id,event_id,schema_id,payload_digest,status,response_payload,created_at_epoch_ms,processed_at_epoch_ms)
                 VALUES($1,$2,$3,$4,$5,$6,'processing',NULL,
                   floor(extract(epoch FROM clock_timestamp())*1000)::bigint,NULL)
                 ON CONFLICT(tenant_scope_id,consumer_id,event_id) DO NOTHING RETURNING event_id",
            )
            .bind(columns.tenant_id).bind(columns.tenant_scope_id).bind(WORKFLOW_WAKEUP_CONSUMER_ID)
            .bind(event.event_id).bind(WORKFLOW_WAKEUP_OUTBOX_SCHEMA).bind(digest.as_bytes().as_slice())
            .fetch_optional(&mut **tx).await.map_err(pg_error)?;

            let inserted = marker.is_some();
            let job = build_job(event, available_at)?;
            if inserted {
                if wakeup_status == "pending" {
                    Self::insert_or_verify_job(tx, &job).await?;
                } else {
                    Self::verify_existing_job(tx, &job).await?;
                }
            } else {
                let inbox = sqlx::query(
                    "SELECT payload_digest,status FROM platform_inbox
                     WHERE tenant_scope_id=$1 AND consumer_id=$2 AND event_id=$3 FOR UPDATE",
                )
                .bind(columns.tenant_scope_id)
                .bind(WORKFLOW_WAKEUP_CONSUMER_ID)
                .bind(event.event_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(pg_error)?
                .ok_or_else(|| "workflow inbox duplicate row disappeared".to_string())?;
                let recorded: Vec<u8> = inbox.try_get("payload_digest").map_err(pg_error)?;
                let status: String = inbox.try_get("status").map_err(pg_error)?;
                if recorded.as_slice() != digest.as_bytes().as_slice() {
                    return Err(
                        "workflow inbox event identity was reused with a different payload".into(),
                    );
                }
                if status != "processed" {
                    return Err("workflow inbox contains a non-terminal marker".into());
                }
                Self::verify_existing_job(tx, &job).await?;
            }

            if wakeup_status == "pending" {
                let changed = sqlx::query(
                    "UPDATE platform_workflow_wakeups SET status='consumed'
                     WHERE scope_kind=$1 AND tenant_scope_id=$2 AND event_id=$3 AND status='pending'",
                ).bind(columns.kind).bind(columns.tenant_scope_id).bind(event.event_id)
                 .execute(&mut **tx).await.map_err(pg_error)?.rows_affected();
                if changed != 1 {
                    return Err("workflow wake-up consumption lost its row lock".into());
                }
            }
            if inserted {
                let response =
                    serde_json::json!({"job_id": job.id, "available_at": job.available_at});
                let changed = sqlx::query(
                    "UPDATE platform_inbox SET status='processed',response_payload=$1,
                       processed_at_epoch_ms=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
                     WHERE tenant_scope_id=$2 AND consumer_id=$3 AND event_id=$4 AND status='processing'",
                ).bind(response).bind(columns.tenant_scope_id).bind(WORKFLOW_WAKEUP_CONSUMER_ID).bind(event.event_id)
                 .execute(&mut **tx).await.map_err(pg_error)?.rows_affected();
                if changed != 1 {
                    return Err("workflow inbox finalization did not affect exactly one row".into());
                }
                Ok(WorkflowWakeupHandoffOutcome::Enqueued)
            } else {
                Ok(WorkflowWakeupHandoffOutcome::SkippedDuplicate)
            }
        }

        async fn insert_or_verify_job(
            tx: &mut Transaction<'_, Postgres>,
            job: &DurableJob,
        ) -> Result<(), String> {
            let tenant_id = job.tenant_id.map(|tenant| *tenant.as_uuid());
            let payload = job.payload.clone();
            sqlx::query(
                "INSERT INTO jobs_queue
                 (id,execution_id,name,payload,queue,attempt,max_attempts,deadline,available_at,status,priority,
                  claimed_by,claimed_at,causation_id,correlation_id,last_error,enqueued_at,finished_at,tenant_id,schema_version,claim_generation,lease_expires_at)
                 VALUES($1,$2,$3,$4,$5,0,$6,$7,$8,'pending',0,NULL,NULL,NULL,NULL,NULL,clock_timestamp(),NULL,$9,$10,0,NULL)
                 ON CONFLICT(id) DO NOTHING",
            ).bind(job.id).bind(*job.execution_id.as_uuid()).bind(&job.name).bind(&payload).bind(&job.queue)
             .bind(job.max_attempts as i32).bind(job.deadline).bind(job.available_at).bind(tenant_id).bind(job.schema_version as i32)
             .execute(&mut **tx).await.map_err(pg_error)?;
            Self::verify_existing_job(tx, job).await
        }

        async fn verify_existing_job(
            tx: &mut Transaction<'_, Postgres>,
            job: &DurableJob,
        ) -> Result<(), String> {
            let row = sqlx::query(
                "SELECT execution_id,name,payload,queue,tenant_id,schema_version,available_at
                 FROM jobs_queue WHERE id=$1 FOR UPDATE",
            )
            .bind(job.id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(pg_error)?
            .ok_or_else(|| "durable workflow job is missing after handoff".to_string())?;
            let execution: Uuid = row.try_get("execution_id").map_err(pg_error)?;
            let name: String = row.try_get("name").map_err(pg_error)?;
            let payload: serde_json::Value = row.try_get("payload").map_err(pg_error)?;
            let queue: String = row.try_get("queue").map_err(pg_error)?;
            let tenant: Option<Uuid> = row.try_get("tenant_id").map_err(pg_error)?;
            let schema: Option<i32> = row.try_get("schema_version").map_err(pg_error)?;
            let due: OffsetDateTime = row.try_get("available_at").map_err(pg_error)?;
            if execution != *job.execution_id.as_uuid()
                || name != WORKFLOW_DISPATCH_JOB_NAME
                || queue != WORKFLOW_DISPATCH_QUEUE
                || tenant != job.tenant_id.map(|t| *t.as_uuid())
                || schema.unwrap_or(1) != 1
                || !job_payload_matches(&payload, &job.payload)
                || due != job.available_at
            {
                return Err("workflow job deterministic identity is already bound to different content or schedule".into());
            }
            Ok(())
        }
    }

    fn event_from_pg_row(row: &sqlx::postgres::PgRow) -> Result<WorkflowWakeupOutboxEvent, String> {
        let event = WorkflowWakeupOutboxEvent {
            schema: WORKFLOW_WAKEUP_OUTBOX_SCHEMA.into(),
            event_id: row.try_get("event_id").map_err(pg_error)?,
            scope_kind: row.try_get("scope_kind").map_err(pg_error)?,
            tenant_id: row.try_get("tenant_id").map_err(pg_error)?,
            instance_id: row.try_get("instance_id").map_err(pg_error)?,
            reason: row.try_get("reason").map_err(pg_error)?,
        };
        event.validate()?;
        Ok(event)
    }

    fn pg_error(error: impl std::fmt::Display) -> String {
        format!("PostgreSQL workflow wake-up handoff failed: {error}")
    }

    pub use PgWorkflowWakeupHandoff as Adapter;
}

#[cfg(feature = "mysql")]
mod mysql {
    use super::*;
    use crate::database::workflow_scope::{WorkflowAccessScope, WorkflowScopeColumns};
    use sqlx::{MySql, MySqlPool, Row, Transaction};

    #[derive(Clone)]
    pub struct MySqlWorkflowWakeupHandoff {
        pool: MySqlPool,
        access_scope: WorkflowAccessScope,
    }

    impl MySqlWorkflowWakeupHandoff {
        pub fn new(pool: MySqlPool, access_scope: WorkflowAccessScope) -> Result<Self, String> {
            if matches!(access_scope, WorkflowAccessScope::Tenant(id) if id.is_nil()) {
                return Err("nil tenant scope is invalid".into());
            }
            Ok(Self { pool, access_scope })
        }

        /// A broker adapter must ACK only after this transaction commits.
        pub async fn consume_outbox_payload(
            &self,
            payload: &[u8],
        ) -> Result<WorkflowWakeupHandoffOutcome, String> {
            let event = WorkflowWakeupOutboxEvent::parse(payload)?;
            let columns = self.authorize(&event)?;
            let mut tx = self.pool.begin().await.map_err(my_error)?;
            let row = sqlx::query(
                "SELECT reason,status,available_at FROM platform_workflow_wakeups
                 WHERE scope_kind=? AND tenant_scope_id=? AND event_id=? AND instance_id=? FOR UPDATE",
            ).bind(columns.kind).bind(columns.tenant_scope_id).bind(event.event_id).bind(event.instance_id)
             .fetch_optional(&mut *tx).await.map_err(my_error)?
             .ok_or_else(|| "workflow wake-up row does not exist".to_string())?;
            let reason: String = row.try_get("reason").map_err(my_error)?;
            let status: String = row.try_get("status").map_err(my_error)?;
            let available_at: OffsetDateTime = row.try_get("available_at").map_err(my_error)?;
            if reason != event.reason {
                return Err(
                    "workflow outbox event does not match the durable wake-up reason".into(),
                );
            }
            let outcome =
                Self::handoff_locked(&mut tx, columns, &event, &status, available_at).await?;
            tx.commit().await.map_err(my_error)?;
            Ok(outcome)
        }

        pub async fn repump_pending(
            &self,
            limit: u16,
        ) -> Result<WorkflowWakeupRepumpReport, String> {
            if limit == 0 || limit > MAX_REPUMP_BATCH {
                return Err(format!(
                    "re-pump limit must be between 1 and {MAX_REPUMP_BATCH}"
                ));
            }
            let mut tx = self.pool.begin().await.map_err(my_error)?;
            let rows = match self.access_scope {
                WorkflowAccessScope::Platform => sqlx::query(
                    "SELECT scope_kind,tenant_id,tenant_scope_id,event_id,instance_id,reason,status,available_at
                     FROM platform_workflow_wakeups WHERE status='pending'
                     ORDER BY available_at,created_at,event_id LIMIT ? FOR UPDATE SKIP LOCKED",
                ).bind(i64::from(limit)).fetch_all(&mut *tx).await.map_err(my_error)?,
                WorkflowAccessScope::Tenant(tenant) => sqlx::query(
                    "SELECT scope_kind,tenant_id,tenant_scope_id,event_id,instance_id,reason,status,available_at
                     FROM platform_workflow_wakeups WHERE scope_kind='T' AND tenant_scope_id=? AND status='pending'
                     ORDER BY available_at,created_at,event_id LIMIT ? FOR UPDATE SKIP LOCKED",
                ).bind(tenant).bind(i64::from(limit)).fetch_all(&mut *tx).await.map_err(my_error)?,
            };
            let mut report = WorkflowWakeupRepumpReport::default();
            for row in rows {
                let event = event_from_mysql_row(&row)?;
                let columns = self.authorize(&event)?;
                let status: String = row.try_get("status").map_err(my_error)?;
                let due: OffsetDateTime = row.try_get("available_at").map_err(my_error)?;
                let outcome = Self::handoff_locked(&mut tx, columns, &event, &status, due).await?;
                report.scanned += 1;
                match outcome {
                    WorkflowWakeupHandoffOutcome::Enqueued => report.enqueued += 1,
                    WorkflowWakeupHandoffOutcome::SkippedDuplicate => report.duplicates += 1,
                }
            }
            tx.commit().await.map_err(my_error)?;
            Ok(report)
        }

        fn authorize(
            &self,
            event: &WorkflowWakeupOutboxEvent,
        ) -> Result<WorkflowScopeColumns, String> {
            self.access_scope
                .authorize(&event.scope()?)
                .map_err(|_| "workflow wake-up is outside adapter scope".into())
        }

        async fn handoff_locked(
            tx: &mut Transaction<'_, MySql>,
            columns: WorkflowScopeColumns,
            event: &WorkflowWakeupOutboxEvent,
            wakeup_status: &str,
            available_at: OffsetDateTime,
        ) -> Result<WorkflowWakeupHandoffOutcome, String> {
            if !matches!(wakeup_status, "pending" | "consumed") {
                return Err(format!(
                    "workflow wake-up is in non-handoff state '{wakeup_status}'"
                ));
            }
            let digest = ContentDigest::of_bytes(&event.canonical_bytes()?);
            let inserted = match sqlx::query(
                "INSERT INTO platform_inbox
                 (id,tenant_id,tenant_scope_id,consumer_id,event_id,schema_id,payload_digest,status,response_payload,created_at_epoch_ms,processed_at_epoch_ms)
                 VALUES(?,?,?,?,?,?,?,'processing',NULL,
                   CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01 00:00:00',UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED),NULL)",
            ).bind(Uuid::now_v7()).bind(columns.tenant_id).bind(columns.tenant_scope_id)
             .bind(WORKFLOW_WAKEUP_CONSUMER_ID).bind(event.event_id).bind(WORKFLOW_WAKEUP_OUTBOX_SCHEMA)
             .bind(digest.as_bytes().as_slice()).execute(&mut **tx).await {
                Ok(_) => true,
                Err(sqlx::Error::Database(db)) if db.is_unique_violation() => false,
                Err(error) => return Err(my_error(error)),
            };

            let job = build_job(event, available_at)?;
            if inserted {
                if wakeup_status == "pending" {
                    Self::insert_or_verify_job(tx, &job).await?;
                } else {
                    Self::verify_existing_job(tx, &job).await?;
                }
            } else {
                let inbox = sqlx::query(
                    "SELECT payload_digest,status FROM platform_inbox
                     WHERE tenant_scope_id=? AND consumer_id=? AND event_id=? FOR UPDATE",
                )
                .bind(columns.tenant_scope_id)
                .bind(WORKFLOW_WAKEUP_CONSUMER_ID)
                .bind(event.event_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(my_error)?
                .ok_or_else(|| "workflow inbox duplicate row disappeared".to_string())?;
                let recorded: Vec<u8> = inbox.try_get("payload_digest").map_err(my_error)?;
                let status: String = inbox.try_get("status").map_err(my_error)?;
                if recorded.as_slice() != digest.as_bytes().as_slice() {
                    return Err(
                        "workflow inbox event identity was reused with a different payload".into(),
                    );
                }
                if status != "processed" {
                    return Err("workflow inbox contains a non-terminal marker".into());
                }
                Self::verify_existing_job(tx, &job).await?;
            }
            if wakeup_status == "pending" {
                let changed = sqlx::query(
                    "UPDATE platform_workflow_wakeups SET status='consumed'
                     WHERE scope_kind=? AND tenant_scope_id=? AND event_id=? AND status='pending'",
                )
                .bind(columns.kind)
                .bind(columns.tenant_scope_id)
                .bind(event.event_id)
                .execute(&mut **tx)
                .await
                .map_err(my_error)?
                .rows_affected();
                if changed != 1 {
                    return Err("workflow wake-up consumption lost its row lock".into());
                }
            }
            if inserted {
                let response = serde_json::json!({"job_id":job.id,"available_at":job.available_at});
                let changed = sqlx::query(
                    "UPDATE platform_inbox SET status='processed',response_payload=?,
                       processed_at_epoch_ms=CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01 00:00:00',UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)
                     WHERE tenant_scope_id=? AND consumer_id=? AND event_id=? AND status='processing'",
                ).bind(response).bind(columns.tenant_scope_id).bind(WORKFLOW_WAKEUP_CONSUMER_ID).bind(event.event_id)
                 .execute(&mut **tx).await.map_err(my_error)?.rows_affected();
                if changed != 1 {
                    return Err("workflow inbox finalization did not affect exactly one row".into());
                }
                Ok(WorkflowWakeupHandoffOutcome::Enqueued)
            } else {
                Ok(WorkflowWakeupHandoffOutcome::SkippedDuplicate)
            }
        }

        async fn insert_or_verify_job(
            tx: &mut Transaction<'_, MySql>,
            job: &DurableJob,
        ) -> Result<(), String> {
            let tenant_id = job.tenant_id.map(|tenant| *tenant.as_uuid());
            let result = sqlx::query(
                "INSERT INTO jobs_queue
                 (id,execution_id,name,payload,queue,attempt,max_attempts,deadline,available_at,status,priority,
                  claimed_by,claimed_at,causation_id,correlation_id,last_error,enqueued_at,finished_at,tenant_id,schema_version,claim_generation,lease_expires_at)
                 VALUES(?,?,?,?,?,0,?,?,?,'pending',0,NULL,NULL,NULL,NULL,NULL,UTC_TIMESTAMP(6),NULL,?,?,0,NULL)",
            ).bind(job.id).bind(*job.execution_id.as_uuid()).bind(&job.name).bind(&job.payload).bind(&job.queue)
             .bind(job.max_attempts as i32).bind(job.deadline).bind(job.available_at).bind(tenant_id).bind(job.schema_version as i32)
             .execute(&mut **tx).await;
            match result {
                Ok(_) => {}
                Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {}
                Err(error) => return Err(my_error(error)),
            }
            Self::verify_existing_job(tx, job).await
        }

        async fn verify_existing_job(
            tx: &mut Transaction<'_, MySql>,
            job: &DurableJob,
        ) -> Result<(), String> {
            let row = sqlx::query(
                "SELECT execution_id,name,payload,queue,tenant_id,schema_version,available_at
                 FROM jobs_queue WHERE id=? FOR UPDATE",
            )
            .bind(job.id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(my_error)?
            .ok_or_else(|| "durable workflow job is missing after handoff".to_string())?;
            let execution: Uuid = row.try_get("execution_id").map_err(my_error)?;
            let name: String = row.try_get("name").map_err(my_error)?;
            let payload: serde_json::Value = row.try_get("payload").map_err(my_error)?;
            let queue: String = row.try_get("queue").map_err(my_error)?;
            let tenant: Option<Uuid> = row.try_get("tenant_id").map_err(my_error)?;
            let schema: Option<i32> = row.try_get("schema_version").map_err(my_error)?;
            let due: OffsetDateTime = row.try_get("available_at").map_err(my_error)?;
            if execution != *job.execution_id.as_uuid()
                || name != WORKFLOW_DISPATCH_JOB_NAME
                || queue != WORKFLOW_DISPATCH_QUEUE
                || tenant != job.tenant_id.map(|t| *t.as_uuid())
                || schema.unwrap_or(1) != 1
                || !job_payload_matches(&payload, &job.payload)
                || due != job.available_at
            {
                return Err("workflow job deterministic identity is already bound to different content or schedule".into());
            }
            Ok(())
        }
    }

    fn event_from_mysql_row(
        row: &sqlx::mysql::MySqlRow,
    ) -> Result<WorkflowWakeupOutboxEvent, String> {
        let event = WorkflowWakeupOutboxEvent {
            schema: WORKFLOW_WAKEUP_OUTBOX_SCHEMA.into(),
            event_id: row.try_get("event_id").map_err(my_error)?,
            scope_kind: row.try_get("scope_kind").map_err(my_error)?,
            tenant_id: row.try_get("tenant_id").map_err(my_error)?,
            instance_id: row.try_get("instance_id").map_err(my_error)?,
            reason: row.try_get("reason").map_err(my_error)?,
        };
        event.validate()?;
        Ok(event)
    }

    fn my_error(error: impl std::fmt::Display) -> String {
        format!("MySQL workflow wake-up handoff failed: {error}")
    }

    pub use MySqlWorkflowWakeupHandoff as Adapter;
}

#[cfg(feature = "mysql")]
pub use mysql::Adapter as MySqlWorkflowWakeupHandoff;
#[cfg(feature = "postgres")]
pub use postgres::Adapter as PgWorkflowWakeupHandoff;

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::identity::TenantId;

    #[test]
    fn outbox_event_requires_canonical_scope_and_identity() {
        let event = WorkflowWakeupOutboxEvent {
            schema: WORKFLOW_WAKEUP_OUTBOX_SCHEMA.into(),
            event_id: Uuid::now_v7(),
            scope_kind: "T".into(),
            tenant_id: Some(Uuid::now_v7()),
            instance_id: Uuid::now_v7(),
            reason: "workflow.step.ready".into(),
        };
        assert!(event.validate().is_ok());
        let mut invalid = event.clone();
        invalid.scope_kind = "P".into();
        assert!(invalid.validate().is_err());
        let mut invalid = event;
        invalid.tenant_id = Some(Uuid::nil());
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn canonical_event_round_trip_uses_same_digest() {
        let event = WorkflowWakeupOutboxEvent {
            schema: WORKFLOW_WAKEUP_OUTBOX_SCHEMA.into(),
            event_id: Uuid::now_v7(),
            scope_kind: "P".into(),
            tenant_id: None,
            instance_id: Uuid::now_v7(),
            reason: "workflow.step.ready".into(),
        };
        let first = event.canonical_bytes().unwrap();
        let decoded = WorkflowWakeupOutboxEvent::parse(&first).unwrap();
        assert_eq!(
            digest_bytes(&event).unwrap(),
            digest_bytes(&decoded).unwrap()
        );
        assert_eq!(decoded.scope().unwrap(), WorkflowScope::Platform);
        assert_ne!(
            event.scope().unwrap(),
            WorkflowScope::Tenant(TenantId(Uuid::now_v7()))
        );
    }

    #[test]
    fn strict_event_parser_rejects_unknown_fields_and_oversized_payloads() {
        let event = WorkflowWakeupOutboxEvent {
            schema: WORKFLOW_WAKEUP_OUTBOX_SCHEMA.into(),
            event_id: Uuid::now_v7(),
            scope_kind: "P".into(),
            tenant_id: None,
            instance_id: Uuid::now_v7(),
            reason: "workflow.step.ready".into(),
        };
        let mut value = serde_json::to_value(&event).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), serde_json::json!(true));
        let unknown = serde_json::to_vec(&value).unwrap();
        assert!(WorkflowWakeupOutboxEvent::parse(&unknown).is_err());
        assert!(
            WorkflowWakeupOutboxEvent::parse(&vec![b' '; MAX_WORKFLOW_WAKEUP_EVENT_BYTES + 1])
                .is_err()
        );
    }

    #[test]
    fn repump_job_preserves_database_due_time_without_reapplying_delay() {
        let event = WorkflowWakeupOutboxEvent {
            schema: WORKFLOW_WAKEUP_OUTBOX_SCHEMA.into(),
            event_id: Uuid::now_v7(),
            scope_kind: "P".into(),
            tenant_id: None,
            instance_id: Uuid::now_v7(),
            reason: "workflow.step.ready".into(),
        };
        let due = OffsetDateTime::now_utc() + time::Duration::hours(3);
        let job = build_job(&event, due).unwrap();
        assert_eq!(job.available_at, due);
        assert_eq!(
            job.payload
                .pointer("/wakeup/not_before_delay_ms")
                .and_then(serde_json::Value::as_u64),
            Some(0)
        );
    }
}
