//! MNC-023: GDPR Art.17 erasure workflow and the retention scheduler.
//!
//! Two jobs, one module, because they share the same dangerous property: a
//! bulk delete that must never cross a tenant edge.
//!
//! * [`PgErasureJob::erase`] takes `(tenant, subject)` and removes the
//!   subject's rows from the four surfaces the finding names — the clinical
//!   rows (`appointments`, `consents`, the superseded `consent_records`), the
//!   in-app inbox (`notifications`), the outbox envelopes whose payload names
//!   the subject, and the `jobs_queue` rows whose payload names them. Every
//!   statement binds the tenant, and the whole run is ONE transaction, so a
//!   partial erasure can never be observed. The run appends its own
//!   hash-chained audit row (action [`ERASURE_ACTION`]) inside the same
//!   transaction, under the per-chain advisory lock the engine uses, so the
//!   evidence survives the erasure and the chain still verifies. A second run
//!   erases nothing more (idempotent); it still records the request.
//! * [`RetentionSchedule`] is the per-table, per-deployment window policy;
//!   [`PgErasureJob::sweep`] applies it. The window is a SETTING (a HIPAA
//!   164.316 retention policy), never a constant in this file: the boot
//!   supplies the schedule.
//!
//! Scope, stated rather than implied: an appointment with a NULL
//! `principal_id` cannot be attributed to a subject (the MNC-020 backfill is
//! an explicit operator step), and a platform-scoped notification
//! (`tenant_id IS NULL`) belongs to no tenant's erasure run. Neither is
//! guessed at here.

use std::collections::BTreeMap;

pub use eghil_contracts::{ErasurePort, ErasureReport};
use eghil_foundation::{AppError, BoxFuture, PrincipalId, TenantId};
use eghil_integrity::{audit_hash, canonical_audit_row, chain_id_for, GENESIS_HASH};
use eghil_transaction::advisory_lock_key;
use serde_json::json;
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The audit action an erasure run records.
pub const ERASURE_ACTION: &str = "gdpr.erasure";
/// The authority every erasure audit row carries: this is a system job, not
/// a principal's command (the request that authorized it is the caller's
/// audit, one layer up).
pub const ERASURE_AUTHORITY: &str = "system:erasure";

/// The tables the retention policy may age out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RetentionTable {
    /// Soft-deleted clinical rows (`deleted_at` past the window).
    Appointments,
    /// In-app inbox rows the principal already read (`read_at` past it).
    Notifications,
    /// Published outbox envelopes (`created_at` past it).
    Outbox,
    /// Terminal job rows (`finished_at` past it).
    Jobs,
}

impl RetentionTable {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Appointments => "appointments",
            Self::Notifications => "notifications",
            Self::Outbox => "outbox",
            Self::Jobs => "jobs_queue",
        }
    }
}

/// Per-table retention windows. A table absent from the map is KEPT
/// indefinitely — the default is "no policy", never a silently chosen
/// number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RetentionSchedule {
    windows: BTreeMap<RetentionTable, Duration>,
}

impl RetentionSchedule {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set (or replace) one table's window.
    pub fn with(mut self, table: RetentionTable, window: Duration) -> Self {
        self.windows.insert(table, window);
        self
    }

    /// The configured window for a table, if the deployment set one.
    pub fn window(&self, table: RetentionTable) -> Option<Duration> {
        self.windows.get(&table).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }
}

/// What one retention sweep removed, per table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetentionReport {
    pub appointments: u64,
    pub notifications: u64,
    pub outbox: u64,
    pub jobs: u64,
}

impl RetentionReport {
    pub fn total(&self) -> u64 {
        self.appointments + self.notifications + self.outbox + self.jobs
    }
}

/// The PostgreSQL erasure/retention executor.
#[derive(Clone, Debug)]
pub struct PgErasureJob {
    pool: PgPool,
}

impl PgErasureJob {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Erase one subject's data inside one tenant, in one transaction, and
    /// append the erasure's audit row to the tenant's chain.
    pub async fn erase(
        &self,
        tenant: TenantId,
        subject: PrincipalId,
    ) -> Result<ErasureReport, AppError> {
        let tenant_uuid = *tenant.as_uuid();
        let subject_uuid = *subject.as_uuid();
        let subject_text = subject.to_string();

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::persistence(format!("erasure: begin: {e}")))?;

        // The clinical rows. `appointments.principal_id` is nullable: a row
        // with no link cannot be attributed to this subject and is left
        // alone (MNC-020 names the backfill as an operator step).
        let appointments =
            sqlx::query("DELETE FROM appointments WHERE tenant_id = $1 AND principal_id = $2")
                .bind(tenant_uuid)
                .bind(subject_uuid)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::persistence(format!("erasure: appointments: {e}")))?
                .rows_affected();

        let consents =
            sqlx::query("DELETE FROM consents WHERE tenant_id = $1 AND principal_id = $2")
                .bind(tenant_uuid)
                .bind(subject_uuid)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::persistence(format!("erasure: consents: {e}")))?
                .rows_affected();

        // The PHI lane's earlier draft table: it has no reader any more, but
        // it may hold rows from before the ledger superseded it, and erasure
        // is exactly the run that must not leave them behind.
        let consent_records =
            sqlx::query("DELETE FROM consent_records WHERE tenant_id = $1 AND principal_id = $2")
                .bind(tenant_uuid)
                .bind(subject_uuid)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::persistence(format!("erasure: consent_records: {e}")))?
                .rows_affected();

        // The inbox. Platform-scoped rows (`tenant_id IS NULL`) are not this
        // tenant's to erase; the doc comment above names that boundary.
        let notifications =
            sqlx::query("DELETE FROM notifications WHERE tenant_id = $1 AND principal_id = $2")
                .bind(tenant_uuid)
                .bind(subject_uuid)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::persistence(format!("erasure: notifications: {e}")))?
                .rows_affected();

        // Envelopes carry the subject inside JSON, not in a column. The
        // canonical UUID string is matched against the payload's text
        // rendering: an envelope that names the subject is the subject's
        // data, whether or not the producer used a column.
        let outbox = sqlx::query(
            "DELETE FROM outbox WHERE tenant_id = $1 AND payload::text LIKE '%' || $2 || '%'",
        )
        .bind(tenant_uuid)
        .bind(&subject_text)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("erasure: outbox: {e}")))?
        .rows_affected();

        let jobs = sqlx::query(
            "DELETE FROM jobs_queue WHERE tenant_id = $1 AND payload::text LIKE '%' || $2 || '%'",
        )
        .bind(tenant_uuid)
        .bind(&subject_text)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("erasure: jobs: {e}")))?
        .rows_affected();

        // The evidence. Same chain, same lock, same canonical row shape as
        // the engine's writer (D-74), inside the deleting transaction.
        let at = truncate_to_micros(OffsetDateTime::now_utc());
        let tenant_str = tenant.to_string();
        let day = at.date().to_string();
        let chain_id = chain_id_for(Some(&tenant_str), &day);
        let lock_key = format!("{tenant_str}:{chain_id}");
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(advisory_lock_key("audit-chain", &lock_key))
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("erasure: chain lock: {e}")))?;

        let prev: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT chain_hash FROM audit_records
              WHERE tenant_id = $1 AND chain_id = $2 AND chain_hash IS NOT NULL
              ORDER BY at DESC, id DESC LIMIT 1",
        )
        .bind(tenant_uuid)
        .bind(chain_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("erasure: chain tail: {e}")))?;
        let prev_hash: [u8; 32] = prev
            .and_then(|bytes| bytes.try_into().ok())
            .unwrap_or(GENESIS_HASH);

        let audit_id = Uuid::now_v7();
        let report = ErasureReport {
            appointments,
            consents,
            consent_records,
            notifications,
            outbox,
            jobs,
            audit_id,
        };
        let detail = json!({
            "subject": subject_text,
            "surfaces": {
                "appointments": appointments,
                "consents": consents,
                "consent_records": consent_records,
                "notifications": notifications,
                "outbox": outbox,
                "jobs": jobs,
            },
        });
        // The engine's canonical detail is the merged `{detail, outcome}`
        // object; mirror it so a verifier rebuilds this row like any other.
        let merged = json!({ "detail": detail, "outcome": "Success" });
        let at_iso = at
            .format(&Rfc3339)
            .map_err(|e| AppError::persistence(format!("erasure: audit time: {e}")))?;
        let resource = format!("Principal:{subject_text}");
        let canonical = canonical_audit_row(
            Some(&tenant_str),
            None,
            ERASURE_ACTION,
            &resource,
            ERASURE_AUTHORITY,
            &merged,
            &at_iso,
        );
        let chain_hash = audit_hash(&prev_hash, &canonical);

        sqlx::query(
            r"INSERT INTO audit_records
                (id, execution_id, tenant_id, principal_id, action, resource, authority, outcome, detail, at, chain_id, prev_hash, chain_hash)
              VALUES ($1,$2,$3,NULL,$4,$5,$6,'Success',$7,$8,$9,$10,$11)",
        )
        .bind(audit_id)
        .bind(Uuid::now_v7())
        .bind(tenant_uuid)
        .bind(ERASURE_ACTION)
        .bind(&resource)
        .bind(ERASURE_AUTHORITY)
        .bind(&detail)
        .bind(at)
        .bind(chain_id)
        .bind(prev_hash.to_vec())
        .bind(chain_hash.to_vec())
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("erasure: audit: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| AppError::persistence(format!("erasure: commit: {e}")))?;
        Ok(report)
    }

    /// Apply a retention schedule. `tenant: Some` sweeps one tenant;
    /// `None` is the scheduled all-tenant sweep. Every delete is one
    /// transaction, and a table with no configured window is not touched.
    pub async fn sweep(
        &self,
        schedule: &RetentionSchedule,
        tenant: Option<TenantId>,
        now: OffsetDateTime,
    ) -> Result<RetentionReport, AppError> {
        let tenant_uuid = tenant.map(|t| *t.as_uuid());
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::persistence(format!("retention: begin: {e}")))?;
        let mut report = RetentionReport::default();

        if let Some(window) = schedule.window(RetentionTable::Appointments) {
            let cutoff = now - window;
            report.appointments = sqlx::query(
                "DELETE FROM appointments
                  WHERE deleted_at IS NOT NULL AND deleted_at < $1
                    AND ($2::uuid IS NULL OR tenant_id = $2)",
            )
            .bind(cutoff)
            .bind(tenant_uuid)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("retention: appointments: {e}")))?
            .rows_affected();
        }
        if let Some(window) = schedule.window(RetentionTable::Notifications) {
            let cutoff = now - window;
            report.notifications = sqlx::query(
                "DELETE FROM notifications
                  WHERE read_at IS NOT NULL AND read_at < $1
                    AND ($2::uuid IS NULL OR tenant_id = $2)",
            )
            .bind(cutoff)
            .bind(tenant_uuid)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("retention: notifications: {e}")))?
            .rows_affected();
        }
        if let Some(window) = schedule.window(RetentionTable::Outbox) {
            let cutoff = now - window;
            report.outbox = sqlx::query(
                "DELETE FROM outbox
                  WHERE published = true AND created_at < $1
                    AND ($2::uuid IS NULL OR tenant_id = $2)",
            )
            .bind(cutoff)
            .bind(tenant_uuid)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("retention: outbox: {e}")))?
            .rows_affected();
        }
        if let Some(window) = schedule.window(RetentionTable::Jobs) {
            let cutoff = now - window;
            report.jobs = sqlx::query(
                "DELETE FROM jobs_queue
                  WHERE finished_at IS NOT NULL
                    AND status IN ('succeeded','failed','dead')
                    AND finished_at < $1
                    AND ($2::uuid IS NULL OR tenant_id = $2)",
            )
            .bind(cutoff)
            .bind(tenant_uuid)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("retention: jobs: {e}")))?
            .rows_affected();
        }

        tx.commit()
            .await
            .map_err(|e| AppError::persistence(format!("retention: commit: {e}")))?;
        Ok(report)
    }
}

impl ErasurePort for PgErasureJob {
    fn erase(
        &self,
        tenant: TenantId,
        subject: PrincipalId,
    ) -> BoxFuture<'_, Result<ErasureReport, AppError>> {
        Box::pin(self.erase(tenant, subject))
    }
}

fn truncate_to_micros(at: OffsetDateTime) -> OffsetDateTime {
    let micros = at.unix_timestamp_nanos() / 1_000;
    OffsetDateTime::from_unix_timestamp_nanos(micros * 1_000).unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnc_023_the_retention_schedule_is_per_table_and_opt_in() {
        let schedule = RetentionSchedule::new();
        assert!(schedule.is_empty());
        for table in [
            RetentionTable::Appointments,
            RetentionTable::Notifications,
            RetentionTable::Outbox,
            RetentionTable::Jobs,
        ] {
            assert_eq!(
                schedule.window(table),
                None,
                "{} must have no default window",
                table.as_str()
            );
        }

        let schedule = schedule
            .with(RetentionTable::Appointments, Duration::days(365 * 7))
            .with(RetentionTable::Notifications, Duration::days(30));
        assert_eq!(
            schedule.window(RetentionTable::Appointments),
            Some(Duration::days(365 * 7))
        );
        assert_eq!(
            schedule.window(RetentionTable::Notifications),
            Some(Duration::days(30))
        );
        assert_eq!(schedule.window(RetentionTable::Outbox), None);
        assert_eq!(schedule.window(RetentionTable::Jobs), None);
        assert_eq!(schedule.len(), 2);
    }

    #[test]
    fn mnc_023_a_table_window_is_a_deployment_setting_not_a_constant() {
        // The same executor must honour two different deployments' policies.
        let strict = RetentionSchedule::new().with(RetentionTable::Jobs, Duration::days(7));
        let loose = RetentionSchedule::new().with(RetentionTable::Jobs, Duration::days(90));
        assert_ne!(
            strict.window(RetentionTable::Jobs),
            loose.window(RetentionTable::Jobs)
        );
        assert_eq!(strict.window(RetentionTable::Jobs), Some(Duration::days(7)));
    }
}
