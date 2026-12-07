//! Durable job queue on PostgreSQL (S2 item 22): SKIP LOCKED claiming, so N
//! workers pull concurrently without coordination. Backoff on failure is
//! applied by updating available_at (exponential, 30s base, 10min cap).
//!
//! The JobStore contract is sync (frozen, STAGE-0-SPEC §5); pg calls bridge
//! through crate::bridge (dedicated multi-thread bridge runtime via keel-adapter-kit).
//! persistent bridge runtime otherwise).

use keel_foundation::{AppError, TenantId};
use keel_jobs::{DurableJob, JobStatus, JobStore, JobStoreAdmin, TenantJobStore};
use sqlx::postgres::PgPool;

use super::bridge::block_on;
use sqlx::Row;
use uuid::Uuid;

pub struct PgJobStore {
    pool: PgPool,
}

impl PgJobStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn status_text(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Pending => "pending",
        JobStatus::Running => "running",
        JobStatus::Succeeded => "succeeded",
        JobStatus::Failed => "failed",
        JobStatus::Dead => "dead",
    }
}

fn status_from(text: &str) -> Result<JobStatus, AppError> {
    Ok(match text {
        "pending" => JobStatus::Pending,
        "running" => JobStatus::Running,
        "succeeded" => JobStatus::Succeeded,
        "failed" => JobStatus::Failed,
        "dead" => JobStatus::Dead,
        other => return Err(AppError::internal(format!("unknown job status {other}"))),
    })
}

fn job_from_row(row: sqlx::postgres::PgRow) -> Result<DurableJob, AppError> {
    let causation: Option<Uuid> = row.try_get("causation_id").map_err(pg)?;
    let correlation: Option<Uuid> = row.try_get("correlation_id").map_err(pg)?;
    Ok(DurableJob {
        id: row.try_get("id").map_err(pg)?,
        execution_id: keel_foundation::ExecutionId::from_uuid(
            row.try_get("execution_id").map_err(pg)?,
        ),
        name: row.try_get("name").map_err(pg)?,
        payload: row.try_get("payload").map_err(pg)?,
        queue: row.try_get("queue").map_err(pg)?,
        attempt: row.try_get::<i32, _>("attempt").map_err(pg)? as u32,
        claim_generation: row.try_get::<i64, _>("claim_generation").map_err(pg)? as u64,
        max_attempts: row.try_get::<i32, _>("max_attempts").map_err(pg)? as u32,
        deadline: row.try_get("deadline").map_err(pg)?,
        available_at: row.try_get("available_at").map_err(pg)?,
        status: status_from(&row.try_get::<String, _>("status").map_err(pg)?)?,
        priority: row.try_get("priority").map_err(pg)?,
        claimed_by: row.try_get("claimed_by").map_err(pg)?,
        claimed_at: row.try_get("claimed_at").map_err(pg)?,
        lease_expires_at: row.try_get("lease_expires_at").map_err(pg)?,
        causation_id: causation.map(keel_foundation::CorrelationId::from_uuid),
        correlation_id: correlation.map(keel_foundation::CorrelationId::from_uuid),
        last_error: row.try_get("last_error").map_err(pg)?,
        enqueued_at: row.try_get("enqueued_at").map_err(pg)?,
        finished_at: row.try_get("finished_at").map_err(pg)?,
        tenant_id: row
            .try_get::<Option<Uuid>, _>("tenant_id")
            .map_err(pg)?
            .map(keel_foundation::TenantId::from_uuid),
        // §5.1: pre-Phase-3 rows have no column (NULL) → v1, so every
        // in-flight job loads with zero deserialization errors.
        schema_version: row
            .try_get::<Option<i32>, _>("schema_version")
            .map_err(pg)?
            .map(|v| v as u32)
            .unwrap_or(1),
    })
}

fn pg(e: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("jobs_queue: {e}"))
}

impl JobStore for PgJobStore {
    fn enqueue(&self, job: DurableJob) -> Result<Uuid, AppError> {
        job.validate_enqueue_state()?;
        let id = job.id;
        let pool = self.pool.clone();
        block_on(async move {
            sqlx::query(
                "INSERT INTO jobs_queue
                 (id, execution_id, name, payload, queue, attempt, max_attempts, deadline,
                  available_at, status, priority, causation_id, correlation_id, last_error,
                  enqueued_at, finished_at, tenant_id, schema_version, claim_generation, lease_expires_at)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)",
            )
            .bind(id)
            .bind(*job.execution_id.as_uuid())
            .bind(&job.name)
            .bind(&job.payload)
            .bind(&job.queue)
            .bind(job.attempt as i32)
            .bind(job.max_attempts as i32)
            .bind(job.deadline)
            .bind(job.available_at)
            .bind(status_text(job.status))
            .bind(job.priority)
            .bind(job.causation_id.map(|c| *c.as_uuid()))
            .bind(job.correlation_id.map(|c| *c.as_uuid()))
            .bind(&job.last_error)
            .bind(job.enqueued_at)
            .bind(job.finished_at)
            .bind(job.tenant_id.map(|t| *t.as_uuid()))
            .bind(job.schema_version as i32)
            .bind(job.claim_generation as i64)
            .bind(job.lease_expires_at)
            .execute(&pool)
            .await
            .map_err(pg)?;
            Ok::<_, AppError>(id)
        })
    }

    fn claim(&self, worker: &str) -> Result<Option<DurableJob>, AppError> {
        let worker = worker.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            // Expire hard job deadlines independently from claim leases. This
            // runs before selection, so an expired pending job or an in-flight
            // job past its persisted deadline cannot be dispatched/reclaimed.
            sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'dead',
                     last_error = COALESCE(last_error, 'job deadline expired'),
                     finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE status IN ('pending', 'running') AND deadline <= clock_timestamp()",
            )
            .execute(&pool)
            .await
            .map_err(pg)?;

            // P0 crash recovery: the candidate set is now TWO classes. (1) the
            // due `pending` rows, exactly as before; and (2) `running` rows
            // whose claim lease has expired — a worker that crashed, was
            // evicted, or lost its host left them `running` forever, and
            // before this arm existed such a job could neither run again nor
            // be requeued (`requeue` refuses `running`). Reclaiming re-enters
            // the normal path and advances `attempt`, so the retry budget
            // still bounds a job that keeps killing its worker. The leading
            // data-modifying CTE dead-letters abandoned claims whose budget is
            // already spent, so an exhausted orphan becomes terminal instead
            // of invisible; the outer select already excludes it (`attempt <
            // max_attempts`), so the sweep and the pick never race.
            let row: Option<sqlx::postgres::PgRow> = sqlx::query(
                "WITH swept AS (
                     UPDATE jobs_queue
                     SET status = 'dead',
                         last_error = COALESCE(last_error, 'claim lease expired; retries exhausted'),
                         finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                     WHERE status = 'running' AND attempt >= max_attempts
                       AND deadline > clock_timestamp()
                       AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp())
                     RETURNING 1
                 )
                 UPDATE jobs_queue
                 SET status = 'running', attempt = attempt + 1, claim_generation = claim_generation + 1,
                     claimed_by = $1, claimed_at = clock_timestamp(),
                     lease_expires_at = LEAST(clock_timestamp() + make_interval(secs => $2), deadline)
                 WHERE id = (
                     SELECT id FROM jobs_queue
                     WHERE (status = 'pending' AND available_at <= clock_timestamp()
                            AND deadline > clock_timestamp() AND attempt < max_attempts)
                        OR (status = 'running' AND attempt < max_attempts
                            AND deadline > clock_timestamp()
                            AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp()))
                     ORDER BY priority DESC, available_at, enqueued_at
                     LIMIT 1
                     FOR UPDATE SKIP LOCKED
                 )
                 RETURNING *",
            )
            .bind(&worker)
            .bind(keel_jobs::DEFAULT_CLAIM_LEASE_SECS as f64)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            row.map(job_from_row).transpose()
        })
    }

    fn claim_from_queue(&self, worker: &str, queue: &str) -> Result<Option<DurableJob>, AppError> {
        if queue.trim().is_empty() || queue.len() > 128 {
            return Err(AppError::validation("queue must contain 1..=128 bytes"));
        }
        let worker = worker.to_string();
        let queue = queue.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'dead', last_error = COALESCE(last_error, 'job deadline expired'),
                     finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE queue = $1 AND status IN ('pending', 'running') AND deadline <= clock_timestamp()",
            ).bind(&queue).execute(&pool).await.map_err(pg)?;

            let row: Option<sqlx::postgres::PgRow> = sqlx::query(
                "WITH swept AS (
                     UPDATE jobs_queue
                     SET status = 'dead', last_error = COALESCE(last_error, 'claim lease expired; retries exhausted'),
                         finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                     WHERE queue = $3 AND status = 'running' AND attempt >= max_attempts AND deadline > clock_timestamp()
                       AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp())
                     RETURNING 1
                 )
                 UPDATE jobs_queue
                 SET status = 'running', attempt = attempt + 1, claim_generation = claim_generation + 1,
                     claimed_by = $1, claimed_at = clock_timestamp(),
                     lease_expires_at = LEAST(clock_timestamp() + make_interval(secs => $2), deadline)
                 WHERE id = (
                     SELECT id FROM jobs_queue
                     WHERE queue = $3 AND (
                         (status = 'pending' AND available_at <= clock_timestamp() AND deadline > clock_timestamp() AND attempt < max_attempts)
                         OR (status = 'running' AND attempt < max_attempts AND deadline > clock_timestamp()
                             AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp()))
                     )
                     ORDER BY priority DESC, available_at, enqueued_at
                     LIMIT 1 FOR UPDATE SKIP LOCKED
                 )
                 RETURNING *",
            )
            .bind(&worker)
            .bind(keel_jobs::DEFAULT_CLAIM_LEASE_SECS as f64)
            .bind(&queue)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            row.map(job_from_row).transpose()
        })
    }

    fn renew_claim(
        &self,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        lease_secs: u64,
    ) -> Result<time::OffsetDateTime, AppError> {
        if lease_secs == 0 || lease_secs > keel_jobs::MAX_CLAIM_LEASE_SECS {
            return Err(AppError::validation(format!(
                "claim lease must be between 1 and {} seconds",
                keel_jobs::MAX_CLAIM_LEASE_SECS
            )));
        }
        let owner = owner.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let renewed: Option<time::OffsetDateTime> = sqlx::query_scalar(
                "UPDATE jobs_queue
                 SET lease_expires_at = LEAST(clock_timestamp() + make_interval(secs => $4), deadline)
                 WHERE id = $1 AND status = 'running' AND claim_generation = $2 AND claimed_by = $3
                   AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()
                 RETURNING lease_expires_at",
            )
            .bind(id)
            .bind(claim_generation as i64)
            .bind(&owner)
            .bind(lease_secs as f64)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            renewed.ok_or_else(|| {
                AppError::conflict(format!("job {id} claim is stale or cannot be renewed"))
            })
        })
    }

    fn migrate_claim(
        &self,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        migrated: keel_jobs::DurableJob,
    ) -> Result<(), AppError> {
        let owner = owner.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET schema_version = $4, payload = $5
                 WHERE id = $1 AND status = 'running' AND claim_generation = $2 AND claimed_by = $3
                   AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp()
                   AND deadline > clock_timestamp()",
            )
            .bind(id)
            .bind(claim_generation as i64)
            .bind(&owner)
            .bind(migrated.schema_version as i32)
            .bind(&migrated.payload)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() != 1 {
                return Err(AppError::conflict(format!(
                    "job {id} claim is stale or cannot be migrated"
                )));
            }
            Ok(())
        })
    }

    fn complete_claim(&self, id: Uuid, claim_generation: u64, owner: &str) -> Result<(), AppError> {
        let owner = owner.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            // The fence binds the monotonic claim generation and worker, and
            // also rejects a claim whose persisted lease has expired even if no
            // replacement worker has reclaimed the row yet.
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'succeeded', finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status = 'running' AND claim_generation = $2 AND claimed_by = $3 AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()",
            )
            .bind(id)
            .bind(claim_generation as i64)
            .bind(&owner)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict(format!(
                    "job {id} claim is stale (generation {claim_generation} of {owner} was reclaimed); completion refused"
                )));
            }
            Ok(())
        })
    }

    fn fail_claim(
        &self,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        error: &str,
    ) -> Result<JobStatus, AppError> {
        let owner = owner.to_string();
        let error = error.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let row: Option<(String,)> = sqlx::query_as(
                "UPDATE jobs_queue
                 SET last_error = $2,
                     status = CASE WHEN attempt >= max_attempts THEN 'dead' ELSE 'pending' END,
                     available_at = CASE WHEN attempt >= max_attempts THEN available_at
                                         ELSE clock_timestamp() + make_interval(secs => LEAST(600, 30 * power(2, GREATEST(attempt - 1, 0)))::int)
                                    END,
                     finished_at = CASE WHEN attempt >= max_attempts THEN clock_timestamp() ELSE NULL END,
                     claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status = 'running' AND claim_generation = $3 AND claimed_by = $4
                   AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()
                 RETURNING status",
            )
            .bind(id)
            .bind(&error)
            .bind(claim_generation as i64)
            .bind(&owner)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            let Some((status,)) = row else {
                return Err(AppError::conflict(format!(
                    "job {id} claim is stale (generation {claim_generation} of {owner} was reclaimed); failure refused"
                )));
            };
            status_from(&status)
        })
    }
}

impl JobStoreAdmin for PgJobStore {
    fn list(&self, status: Option<JobStatus>, limit: usize) -> Result<Vec<DurableJob>, AppError> {
        let status = status.map(status_text).map(|s| s.to_string());
        let pool = self.pool.clone();
        block_on(async move {
            let rows: Vec<sqlx::postgres::PgRow> = sqlx::query(
                "SELECT * FROM jobs_queue
                 WHERE ($1::text IS NULL OR status = $1)
                 ORDER BY enqueued_at DESC
                 LIMIT $2",
            )
            .bind(status)
            .bind(limit as i64)
            .fetch_all(&pool)
            .await
            .map_err(pg)?;
            rows.into_iter().map(job_from_row).collect()
        })
    }

    fn get(&self, id: Uuid) -> Result<Option<DurableJob>, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let row: Option<sqlx::postgres::PgRow> =
                sqlx::query("SELECT * FROM jobs_queue WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&pool)
                    .await
                    .map_err(pg)?;
            row.map(job_from_row).transpose()
        })
    }

    fn requeue(&self, id: Uuid) -> Result<(), AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'pending', available_at = clock_timestamp(),
                     claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL, finished_at = NULL
                 WHERE id = $1 AND status IN ('failed', 'dead')",
            )
            .bind(id)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict(
                    "only failed or dead jobs can be requeued",
                ));
            }
            Ok(())
        })
    }

    fn purge_pending(&self) -> Result<u64, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query("DELETE FROM jobs_queue WHERE status = 'pending'")
                .execute(&pool)
                .await
                .map_err(pg)?;
            Ok(done.rows_affected())
        })
    }

    fn prune_dead(&self, before: time::OffsetDateTime) -> Result<u64, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "DELETE FROM jobs_queue
                 WHERE status = 'dead'
                   AND COALESCE(finished_at, enqueued_at) < $1",
            )
            .bind(before)
            .execute(&pool)
            .await
            .map_err(pg)?;
            Ok(done.rows_affected())
        })
    }

    fn delete_dead(&self, id: Uuid) -> Result<bool, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query("DELETE FROM jobs_queue WHERE id = $1 AND status = 'dead'")
                .bind(id)
                .execute(&pool)
                .await
                .map_err(pg)?;
            Ok(done.rows_affected() == 1)
        })
    }

    fn snapshot(&self) -> Result<keel_jobs::QueueSnapshot, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let row = sqlx::query(
                "SELECT COUNT(*) FILTER (WHERE status = 'pending') AS pending,
                        COUNT(*) FILTER (WHERE status = 'running') AS running,
                        COUNT(*) FILTER (WHERE status = 'dead') AS dead,
                        COUNT(*) FILTER (WHERE status = 'succeeded') AS succeeded,
                        MIN(enqueued_at) FILTER (WHERE status = 'pending') AS oldest_pending
                   FROM jobs_queue",
            )
            .fetch_one(&pool)
            .await
            .map_err(pg)?;
            let count = |col: &str| -> Result<usize, AppError> {
                let n: i64 = row.try_get(col).map_err(pg)?;
                Ok(n.max(0) as usize)
            };
            Ok(keel_jobs::QueueSnapshot {
                pending: count("pending")?,
                running: count("running")?,
                dead: count("dead")?,
                succeeded: count("succeeded")?,
                oldest_pending: row.try_get("oldest_pending").map_err(pg)?,
            })
        })
    }

    fn kill(&self, id: Uuid, error: &str) -> Result<(), AppError> {
        let error = error.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'dead', last_error = $2, finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status IN ('pending', 'failed')",
            )
            .bind(id)
            .bind(&error)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict(format!(
                    "job {id} is already terminal; only unclaimed pending/failed jobs can be killed; running jobs require kill_claim"
                )));
            }
            Ok(())
        })
    }

    fn defer_claim(
        &self,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        available_at: time::OffsetDateTime,
    ) -> Result<(), AppError> {
        let owner = owner.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'pending',
                     attempt = GREATEST(attempt - 1, 0),
                     available_at = $2,
                     claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status = 'running' AND claim_generation = $3 AND claimed_by = $4 AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()",
            )
            .bind(id)
            .bind(available_at)
            .bind(claim_generation as i64)
            .bind(&owner)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict(format!(
                    "job {id} claim is stale (generation {claim_generation} of {owner} was reclaimed); defer refused"
                )));
            }
            Ok(())
        })
    }

    fn kill_claim(
        &self,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        error: &str,
    ) -> Result<(), AppError> {
        let owner = owner.to_string();
        let error = error.to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'dead', last_error = $2, finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status = 'running' AND claim_generation = $3 AND claimed_by = $4 AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()",
            )
            .bind(id)
            .bind(&error)
            .bind(claim_generation as i64)
            .bind(&owner)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() == 0 {
                return Err(AppError::conflict(format!(
                    "job {id} claim is stale (generation {claim_generation} of {owner} was reclaimed); kill refused"
                )));
            }
            Ok(())
        })
    }
}

// ----------------------------------------- tenant-scoped port (target §3.1)

/// Disambiguation for a scoped no-op: a cross-tenant id is INVISIBLE — the
/// same `NOT_FOUND` a missing id produces, so no existence oracle leaks
/// across tenants — while a VISIBLE job in the wrong state keeps the usual
/// conflict. Infra errors from the probe propagate unchanged.
async fn scoped_miss(
    pool: &PgPool,
    id: Uuid,
    tenant: Uuid,
    conflict: impl FnOnce() -> AppError,
) -> Result<AppError, AppError> {
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM jobs_queue WHERE id = $1 AND tenant_id = $2)",
    )
    .bind(id)
    .bind(tenant)
    .fetch_one(pool)
    .await
    .map_err(pg)?;
    Ok(if visible {
        conflict()
    } else {
        AppError::not_found(format!("job {id}"))
    })
}

impl TenantJobStore for PgJobStore {
    fn enqueue_for(&self, tenant: TenantId, mut job: DurableJob) -> Result<Uuid, AppError> {
        if matches!(job.tenant_id, Some(set) if set != tenant) {
            return Err(AppError::validation(
                "job tenant does not match the enqueue tenant",
            ));
        }
        job.tenant_id = Some(tenant);
        // The physical INSERT persists tenant_id, so the stamp round-trips.
        self.enqueue(job)
    }

    fn claim_for(&self, tenant: TenantId, worker: &str) -> Result<Option<DurableJob>, AppError> {
        let worker = worker.to_string();
        let tenant = *tenant.as_uuid();
        let pool = self.pool.clone();
        block_on(async move {
            // Tenant-scoped hard-deadline sweep; a tenant claim must not
            // mutate another tenant's expired jobs.
            sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'dead',
                     last_error = COALESCE(last_error, 'job deadline expired'),
                     finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE status IN ('pending', 'running') AND tenant_id = $1 AND deadline <= clock_timestamp()",
            )
            .bind(tenant)
            .execute(&pool)
            .await
            .map_err(pg)?;

            // Tenant-filtered twin of the physical claim, including the P0
            // crash-recovery arm: an expired claim lease re-enters this
            // tenant's candidate set, and a spent-budget orphan is
            // dead-lettered first. Another tenant's rows are never touched.
            let row: Option<sqlx::postgres::PgRow> = sqlx::query(
                "WITH swept AS (
                     UPDATE jobs_queue
                     SET status = 'dead',
                         last_error = COALESCE(last_error, 'claim lease expired; retries exhausted'),
                         finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                     WHERE status = 'running' AND attempt >= max_attempts AND tenant_id = $2
                       AND deadline > clock_timestamp()
                       AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp())
                     RETURNING 1
                 )
                 UPDATE jobs_queue
                 SET status = 'running', attempt = attempt + 1, claim_generation = claim_generation + 1,
                     claimed_by = $1, claimed_at = clock_timestamp(),
                     lease_expires_at = LEAST(clock_timestamp() + make_interval(secs => $3), deadline)
                 WHERE id = (
                     SELECT id FROM jobs_queue
                     WHERE tenant_id = $2
                       AND ((status = 'pending' AND available_at <= clock_timestamp()
                             AND deadline > clock_timestamp() AND attempt < max_attempts)
                            OR (status = 'running' AND attempt < max_attempts
                                AND deadline > clock_timestamp()
                                AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp())))
                     ORDER BY priority DESC, available_at, enqueued_at
                     LIMIT 1
                     FOR UPDATE SKIP LOCKED
                 )
                 RETURNING *",
            )
            .bind(&worker)
            .bind(tenant)
            .bind(keel_jobs::DEFAULT_CLAIM_LEASE_SECS as f64)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            row.map(job_from_row).transpose()
        })
    }

    fn renew_claim_for(
        &self,
        tenant: TenantId,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        lease_secs: u64,
    ) -> Result<time::OffsetDateTime, AppError> {
        if lease_secs == 0 || lease_secs > keel_jobs::MAX_CLAIM_LEASE_SECS {
            return Err(AppError::validation(format!(
                "claim lease must be between 1 and {} seconds",
                keel_jobs::MAX_CLAIM_LEASE_SECS
            )));
        }
        let owner = owner.to_string();
        let tenant = *tenant.as_uuid();
        let pool = self.pool.clone();
        block_on(async move {
            let renewed: Option<time::OffsetDateTime> = sqlx::query_scalar(
                "UPDATE jobs_queue
                 SET lease_expires_at = LEAST(clock_timestamp() + make_interval(secs => $5), deadline)
                 WHERE id = $1 AND tenant_id = $2 AND status = 'running'
                   AND claim_generation = $3 AND claimed_by = $4
                   AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()
                 RETURNING lease_expires_at",
            )
            .bind(id)
            .bind(tenant)
            .bind(claim_generation as i64)
            .bind(&owner)
            .bind(lease_secs as f64)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            match renewed {
                Some(expires_at) => Ok(expires_at),
                None => Err(scoped_miss(&pool, id, tenant, || {
                    AppError::conflict(format!("job {id} claim is stale or cannot be renewed"))
                })
                .await?),
            }
        })
    }

    fn complete_claim_for(
        &self,
        tenant: TenantId,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
    ) -> Result<(), AppError> {
        let owner = owner.to_string();
        let tenant = *tenant.as_uuid();
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "UPDATE jobs_queue
                 SET status = 'succeeded', finished_at = clock_timestamp(), claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status = 'running' AND tenant_id = $2 AND claim_generation = $3 AND claimed_by = $4 AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()",
            )
            .bind(id)
            .bind(tenant)
            .bind(claim_generation as i64)
            .bind(&owner)
            .execute(&pool)
            .await
            .map_err(pg)?;
            if done.rows_affected() == 0 {
                let miss = scoped_miss(&pool, id, tenant, || {
                    AppError::conflict(format!(
                        "job {id} claim is stale (generation {claim_generation} of {owner} was reclaimed); completion refused"
                    ))
                })
                .await?;
                return Err(miss);
            }
            Ok(())
        })
    }

    fn fail_claim_for(
        &self,
        tenant: TenantId,
        id: Uuid,
        claim_generation: u64,
        owner: &str,
        error: &str,
    ) -> Result<JobStatus, AppError> {
        let owner = owner.to_string();
        let error = error.to_string();
        let tenant = *tenant.as_uuid();
        let pool = self.pool.clone();
        block_on(async move {
            let row: Option<(String,)> = sqlx::query_as(
                "UPDATE jobs_queue
                 SET last_error = $2,
                     status = CASE WHEN attempt >= max_attempts THEN 'dead' ELSE 'pending' END,
                     available_at = CASE WHEN attempt >= max_attempts THEN available_at
                                         ELSE clock_timestamp() + make_interval(secs => LEAST(600, 30 * power(2, GREATEST(attempt - 1, 0)))::int)
                                    END,
                     finished_at = CASE WHEN attempt >= max_attempts THEN clock_timestamp() ELSE NULL END,
                     claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status = 'running' AND tenant_id = $3 AND claim_generation = $4 AND claimed_by = $5
                   AND lease_expires_at IS NOT NULL AND lease_expires_at > clock_timestamp() AND deadline > clock_timestamp()
                 RETURNING status",
            )
            .bind(id)
            .bind(&error)
            .bind(tenant)
            .bind(claim_generation as i64)
            .bind(&owner)
            .fetch_optional(&pool)
            .await
            .map_err(pg)?;
            let Some((status,)) = row else {
                let miss = scoped_miss(&pool, id, tenant, || {
                    AppError::conflict(format!(
                        "job {id} claim is stale (generation {claim_generation} of {owner} was reclaimed); failure refused"
                    ))
                })
                .await?;
                return Err(miss);
            };
            status_from(&status)
        })
    }
}
