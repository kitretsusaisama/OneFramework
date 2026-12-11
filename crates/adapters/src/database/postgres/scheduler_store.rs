//! PostgreSQL durable scheduler store (KF13.04).
//! The database clock, unique occurrence key, claim token and fencing epoch are authoritative.
use eghil_scheduling::{
    materialize_due, occurrence_identity, DurableScheduleStore, ScheduleFuture, ScheduleItem,
    ScheduleOccurrenceClaim, ScheduleRegistration, ScheduleStoreError,
};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Clone)]
pub struct PgScheduleStore {
    pool: PgPool,
}

impl PgScheduleStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn db_now_ms(tx: &mut Transaction<'_, Postgres>) -> Result<u64, ScheduleStoreError> {
        let value: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(&mut **tx)
                .await
                .map_err(pg_error)?;
        u64::try_from(value)
            .map_err(|_| ScheduleStoreError::new("database clock returned a negative timestamp"))
    }

    async fn set_tenant(
        tx: &mut Transaction<'_, Postgres>,
        tenant: Option<Uuid>,
    ) -> Result<(), ScheduleStoreError> {
        if let Some(tenant) = tenant {
            sqlx::query("SELECT set_config('kelson.tenant_id',$1,true)")
                .bind(tenant.to_string())
                .execute(&mut **tx)
                .await
                .map_err(pg_error)?;
        }
        Ok(())
    }
}

fn pg_error(error: sqlx::Error) -> ScheduleStoreError {
    ScheduleStoreError::new(format!("PostgreSQL durable scheduler: {error}"))
}
fn scope(item: &ScheduleItem) -> Result<(&'static str, Option<Uuid>, Uuid), ScheduleStoreError> {
    match item.tenant {
        None => Ok(("P", None, Uuid::nil())),
        Some(tenant) if !tenant.0.is_nil() => Ok(("T", Some(tenant.0), tenant.0)),
        Some(_) => Err(ScheduleStoreError::new(
            "tenant schedule cannot use the nil tenant id",
        )),
    }
}
fn digest(item: &ScheduleItem) -> Result<(String, serde_json::Value), ScheduleStoreError> {
    let payload = serde_json::to_value(item)
        .map_err(|e| ScheduleStoreError::new(format!("schedule serialization: {e}")))?;
    let bytes = serde_json::to_vec(&payload)
        .map_err(|e| ScheduleStoreError::new(format!("schedule canonical serialization: {e}")))?;
    let hash = Sha256::digest(bytes);
    Ok((
        hash.iter().map(|byte| format!("{byte:02x}")).collect(),
        payload,
    ))
}
fn next_fire(item: &ScheduleItem, now_ms: u64) -> Result<Option<i64>, ScheduleStoreError> {
    if !item.enabled {
        return Ok(None);
    }
    let seconds = i64::try_from(now_ms / 1000)
        .map_err(|_| ScheduleStoreError::new("schedule timestamp overflow"))?;
    let now = time::OffsetDateTime::from_unix_timestamp(seconds)
        .map_err(|e| ScheduleStoreError::new(e.to_string()))?;
    let next = item
        .next_run(now)
        .map_err(|e| ScheduleStoreError::new(e.public_message))?;
    let value = next
        .unix_timestamp()
        .checked_mul(1000)
        .ok_or_else(|| ScheduleStoreError::new("next-fire timestamp overflow"))?;
    Ok(Some(value))
}
fn db_u64(value: u64, field: &str) -> Result<i64, ScheduleStoreError> {
    i64::try_from(value).map_err(|_| ScheduleStoreError::new(format!("{field} exceeds SQL BIGINT")))
}
fn from_db(value: i64, field: &str) -> Result<u64, ScheduleStoreError> {
    u64::try_from(value)
        .map_err(|_| ScheduleStoreError::new(format!("database returned invalid {field}")))
}
fn validate_claim_args(
    worker_id: &str,
    limit: u16,
    lease_ms: u64,
) -> Result<(), ScheduleStoreError> {
    if worker_id.trim().is_empty() || worker_id.len() > 128 || !worker_id.is_ascii() {
        return Err(ScheduleStoreError::new(
            "scheduler worker id must be 1..128 ASCII bytes",
        ));
    }
    if limit == 0 || limit > 1000 {
        return Err(ScheduleStoreError::new(
            "scheduler claim limit must be 1..1000",
        ));
    }
    if !(1_000..=300_000).contains(&lease_ms) {
        return Err(ScheduleStoreError::new(
            "scheduler lease must be between 1s and 5m",
        ));
    }
    Ok(())
}

impl DurableScheduleStore for PgScheduleStore {
    fn register<'a>(&'a self, item: ScheduleItem) -> ScheduleFuture<'a, ScheduleRegistration> {
        Box::pin(async move {
            item.validate()
                .map_err(|e| ScheduleStoreError::new(e.public_message))?;
            item.misfire_policy.validate()?;
            let (kind, tenant_id, tenant_scope_id) = scope(&item)?;
            let (definition_digest, item_payload) = digest(&item)?;
            let schedule_key = eghil_scheduling::scoped_name(&item);
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant(&mut tx, tenant_id).await?;
            let now = Self::db_now_ms(&mut tx).await?;
            let next_fire = next_fire(&item, now)?;
            let version: i64 = sqlx::query_scalar(
                "INSERT INTO platform_scheduler_schedules
                 (scope_kind,tenant_id,tenant_scope_id,schedule_key,schedule_version,definition_digest,item_payload,next_fire_at_epoch_ms,enabled)
                 VALUES ($1,$2,$3,$4,1,$5,$6,$7,$8)
                 ON CONFLICT (scope_kind,tenant_scope_id,schedule_key) DO UPDATE SET
                   schedule_version=CASE WHEN platform_scheduler_schedules.definition_digest<>EXCLUDED.definition_digest
                                         THEN platform_scheduler_schedules.schedule_version+1 ELSE platform_scheduler_schedules.schedule_version END,
                   definition_digest=EXCLUDED.definition_digest,item_payload=EXCLUDED.item_payload,
                   next_fire_at_epoch_ms=CASE WHEN platform_scheduler_schedules.definition_digest<>EXCLUDED.definition_digest
                                               THEN EXCLUDED.next_fire_at_epoch_ms ELSE platform_scheduler_schedules.next_fire_at_epoch_ms END,
                   enabled=EXCLUDED.enabled,updated_at=clock_timestamp()
                 RETURNING schedule_version",
            ).bind(kind).bind(tenant_id).bind(tenant_scope_id).bind(&schedule_key).bind(&definition_digest)
             .bind(item_payload).bind(next_fire).bind(item.enabled)
             .fetch_one(&mut *tx).await.map_err(pg_error)?;
            let next: Option<i64> = sqlx::query_scalar(
                "SELECT next_fire_at_epoch_ms FROM platform_scheduler_schedules WHERE scope_kind=$1 AND tenant_scope_id=$2 AND schedule_key=$3",
            ).bind(kind).bind(tenant_scope_id).bind(&schedule_key).fetch_one(&mut *tx).await.map_err(pg_error)?;
            tx.commit().await.map_err(pg_error)?;
            Ok(ScheduleRegistration {
                schedule_key,
                schedule_version: from_db(version, "schedule version")?,
                definition_digest,
                next_fire_at_epoch_ms: next
                    .map(|v| from_db(v, "next-fire timestamp"))
                    .transpose()?,
            })
        })
    }

    fn claim_due<'a>(
        &'a self,
        worker_id: &'a str,
        limit: u16,
        lease_ms: u64,
    ) -> ScheduleFuture<'a, Vec<ScheduleOccurrenceClaim>> {
        Box::pin(async move {
            validate_claim_args(worker_id, limit, lease_ms)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            let now = Self::db_now_ms(&mut tx).await?;
            let now_i64 = db_u64(now, "database clock")?;
            let schedules = sqlx::query(
                "SELECT scope_kind,tenant_id,tenant_scope_id,schedule_key,schedule_version,definition_digest,item_payload,next_fire_at_epoch_ms
                 FROM platform_scheduler_schedules WHERE enabled=TRUE AND next_fire_at_epoch_ms IS NOT NULL AND next_fire_at_epoch_ms<=$1
                 ORDER BY next_fire_at_epoch_ms,scope_kind,tenant_scope_id,schedule_key LIMIT 128 FOR UPDATE SKIP LOCKED",
            ).bind(now_i64).fetch_all(&mut *tx).await.map_err(pg_error)?;
            for row in schedules {
                let kind: String = row.try_get("scope_kind").map_err(pg_error)?;
                let tenant_id: Option<Uuid> = row.try_get("tenant_id").map_err(pg_error)?;
                let tenant_scope_id: Uuid = row.try_get("tenant_scope_id").map_err(pg_error)?;
                let key: String = row.try_get("schedule_key").map_err(pg_error)?;
                let version: i64 = row.try_get("schedule_version").map_err(pg_error)?;
                let definition_digest: String =
                    row.try_get("definition_digest").map_err(pg_error)?;
                let payload: serde_json::Value = row.try_get("item_payload").map_err(pg_error)?;
                let first: Option<i64> = row.try_get("next_fire_at_epoch_ms").map_err(pg_error)?;
                let item: ScheduleItem = serde_json::from_value(payload.clone()).map_err(|e| {
                    ScheduleStoreError::new(format!("stored schedule {key} is invalid: {e}"))
                })?;
                let Some(first) = first else {
                    continue;
                };
                let first = from_db(first, "next-fire timestamp")?;
                let (due, next_cursor) = materialize_due(&item, first, now)?;
                for scheduled_for in due {
                    let (occurrence_id, job_id) = occurrence_identity(
                        &key,
                        from_db(version, "schedule version")?,
                        scheduled_for,
                    );
                    sqlx::query(
                        "INSERT INTO platform_scheduler_occurrences
                         (scope_kind,tenant_id,tenant_scope_id,occurrence_id,job_id,schedule_key,schedule_version,definition_digest,scheduled_for_epoch_ms,item_payload,status,attempt_count,available_at_epoch_ms)
                         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'pending',0,$11) ON CONFLICT DO NOTHING",
                    ).bind(&kind).bind(tenant_id).bind(tenant_scope_id).bind(occurrence_id).bind(job_id).bind(&key)
                     .bind(version).bind(&definition_digest).bind(db_u64(scheduled_for,"occurrence time")?)
                     .bind(payload.clone()).bind(now_i64).execute(&mut *tx).await.map_err(pg_error)?;
                }
                sqlx::query(
                    "UPDATE platform_scheduler_schedules SET next_fire_at_epoch_ms=$1,updated_at=clock_timestamp()
                     WHERE scope_kind=$2 AND tenant_scope_id=$3 AND schedule_key=$4 AND schedule_version=$5",
                ).bind(db_u64(next_cursor,"next occurrence cursor")?).bind(&kind).bind(tenant_scope_id).bind(&key).bind(version)
                 .execute(&mut *tx).await.map_err(pg_error)?;
            }

            let lease_expiry = now
                .checked_add(lease_ms)
                .ok_or_else(|| ScheduleStoreError::new("scheduler lease timestamp overflow"))?;
            let rows = sqlx::query(
                "SELECT scope_kind,tenant_scope_id,occurrence_id,job_id,schedule_key,schedule_version,definition_digest,
                        scheduled_for_epoch_ms,item_payload,fence_epoch,attempt_count
                 FROM platform_scheduler_occurrences
                 WHERE ((status IN ('pending','retrying') AND available_at_epoch_ms<=$1)
                     OR (status='claimed' AND lease_expires_at_epoch_ms<=$1))
                 ORDER BY scheduled_for_epoch_ms,scope_kind,tenant_scope_id,occurrence_id
                 LIMIT $2 FOR UPDATE SKIP LOCKED",
            ).bind(now_i64).bind(i64::from(limit)).fetch_all(&mut *tx).await.map_err(pg_error)?;
            let mut claims = Vec::with_capacity(rows.len());
            for row in rows {
                let kind: String = row.try_get("scope_kind").map_err(pg_error)?;
                let tenant_scope_id: Uuid = row.try_get("tenant_scope_id").map_err(pg_error)?;
                let occurrence_id: Uuid = row.try_get("occurrence_id").map_err(pg_error)?;
                let job_id: Uuid = row.try_get("job_id").map_err(pg_error)?;
                let schedule_key: String = row.try_get("schedule_key").map_err(pg_error)?;
                let version: i64 = row.try_get("schedule_version").map_err(pg_error)?;
                let definition_digest: String =
                    row.try_get("definition_digest").map_err(pg_error)?;
                let scheduled: i64 = row.try_get("scheduled_for_epoch_ms").map_err(pg_error)?;
                let payload: serde_json::Value = row.try_get("item_payload").map_err(pg_error)?;
                let prior_fence: i64 = row.try_get("fence_epoch").map_err(pg_error)?;
                let prior_attempt: i32 = row.try_get("attempt_count").map_err(pg_error)?;
                let fence = prior_fence
                    .checked_add(1)
                    .ok_or_else(|| ScheduleStoreError::new("scheduler fencing epoch overflow"))?;
                let token = Uuid::now_v7();
                let updated = sqlx::query(
                    "UPDATE platform_scheduler_occurrences SET status='claimed',claimed_by=$1,claim_token=$2,
                     fence_epoch=$3,attempt_count=attempt_count+1,lease_expires_at_epoch_ms=$4,updated_at=clock_timestamp()
                     WHERE scope_kind=$5 AND tenant_scope_id=$6 AND occurrence_id=$7",
                ).bind(worker_id).bind(token).bind(fence).bind(db_u64(lease_expiry,"lease expiry")?)
                 .bind(&kind).bind(tenant_scope_id).bind(occurrence_id).execute(&mut *tx).await.map_err(pg_error)?;
                if updated.rows_affected() != 1 {
                    return Err(ScheduleStoreError::new(
                        "scheduler occurrence claim lost while locked",
                    ));
                }
                let item: ScheduleItem = serde_json::from_value(payload).map_err(|e| {
                    ScheduleStoreError::new(format!("stored occurrence payload invalid: {e}"))
                })?;
                claims.push(ScheduleOccurrenceClaim {
                    occurrence_id,
                    job_id,
                    schedule_key,
                    schedule_version: from_db(version, "schedule version")?,
                    definition_digest,
                    scheduled_for_epoch_ms: from_db(scheduled, "scheduled time")?,
                    item,
                    claim_token: token,
                    fence_epoch: from_db(fence, "scheduler fencing epoch")?,
                    lease_expires_at_epoch_ms: lease_expiry,
                    attempt_count: u32::try_from(prior_attempt.saturating_add(1))
                        .unwrap_or(u32::MAX),
                });
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(claims)
        })
    }

    fn renew<'a>(
        &'a self,
        claim: &'a ScheduleOccurrenceClaim,
        lease_ms: u64,
    ) -> ScheduleFuture<'a, ScheduleOccurrenceClaim> {
        Box::pin(async move {
            if !(1_000..=300_000).contains(&lease_ms) {
                return Err(ScheduleStoreError::new(
                    "scheduler lease must be between 1s and 5m",
                ));
            }
            let (kind, tenant_id, tenant_scope_id) = scope(&claim.item)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant(&mut tx, tenant_id).await?;
            let now = Self::db_now_ms(&mut tx).await?;
            let expiry = now
                .checked_add(lease_ms)
                .ok_or_else(|| ScheduleStoreError::new("scheduler lease timestamp overflow"))?;
            let result=sqlx::query("UPDATE platform_scheduler_occurrences SET lease_expires_at_epoch_ms=$1,updated_at=clock_timestamp() WHERE scope_kind=$2 AND tenant_scope_id=$3 AND occurrence_id=$4 AND status='claimed' AND claim_token=$5 AND fence_epoch=$6 AND lease_expires_at_epoch_ms>$7")
                .bind(db_u64(expiry,"lease expiry")?).bind(kind).bind(tenant_scope_id).bind(claim.occurrence_id).bind(claim.claim_token)
                .bind(db_u64(claim.fence_epoch,"scheduler fence")?).bind(db_u64(now,"database clock")?)
                .execute(&mut *tx).await.map_err(pg_error)?;
            if result.rows_affected() != 1 {
                return Err(ScheduleStoreError::new("scheduler claim lease lost"));
            }
            tx.commit().await.map_err(pg_error)?;
            let mut renewed = claim.clone();
            renewed.lease_expires_at_epoch_ms = expiry;
            Ok(renewed)
        })
    }

    fn mark_published<'a>(&'a self, claim: &'a ScheduleOccurrenceClaim) -> ScheduleFuture<'a, ()> {
        Box::pin(async move {
            let (kind, tenant_id, tenant_scope_id) = scope(&claim.item)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant(&mut tx, tenant_id).await?;
            let now = Self::db_now_ms(&mut tx).await?;
            let result=sqlx::query("UPDATE platform_scheduler_occurrences SET status='published',claimed_by=NULL,claim_token=NULL,lease_expires_at_epoch_ms=NULL,last_error=NULL,updated_at=clock_timestamp() WHERE scope_kind=$1 AND tenant_scope_id=$2 AND occurrence_id=$3 AND status='claimed' AND claim_token=$4 AND fence_epoch=$5 AND lease_expires_at_epoch_ms>$6")
                .bind(kind).bind(tenant_scope_id).bind(claim.occurrence_id).bind(claim.claim_token).bind(db_u64(claim.fence_epoch,"scheduler fence")?).bind(db_u64(now,"database clock")?)
                .execute(&mut *tx).await.map_err(pg_error)?;
            if result.rows_affected() != 1 {
                return Err(ScheduleStoreError::new(
                    "scheduler claim was stale or expired before publication acknowledgement",
                ));
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(())
        })
    }

    fn mark_failed<'a>(
        &'a self,
        claim: &'a ScheduleOccurrenceClaim,
        retry_after_ms: u64,
        error: &'a str,
    ) -> ScheduleFuture<'a, ()> {
        Box::pin(async move {
            let (kind, tenant_id, tenant_scope_id) = scope(&claim.item)?;
            let mut tx = self.pool.begin().await.map_err(pg_error)?;
            Self::set_tenant(&mut tx, tenant_id).await?;
            let now = Self::db_now_ms(&mut tx).await?;
            let retry = now
                .checked_add(retry_after_ms.min(86_400_000))
                .ok_or_else(|| ScheduleStoreError::new("scheduler retry timestamp overflow"))?;
            let safe_error: String = error.chars().take(2048).collect();
            let result=sqlx::query("UPDATE platform_scheduler_occurrences SET status='retrying',available_at_epoch_ms=$1,claimed_by=NULL,claim_token=NULL,lease_expires_at_epoch_ms=NULL,last_error=$2,updated_at=clock_timestamp() WHERE scope_kind=$3 AND tenant_scope_id=$4 AND occurrence_id=$5 AND status='claimed' AND claim_token=$6 AND fence_epoch=$7 AND lease_expires_at_epoch_ms>$8")
                .bind(db_u64(retry,"retry timestamp")?).bind(safe_error).bind(kind).bind(tenant_scope_id).bind(claim.occurrence_id)
                .bind(claim.claim_token).bind(db_u64(claim.fence_epoch,"scheduler fence")?).bind(db_u64(now,"database clock")?)
                .execute(&mut *tx).await.map_err(pg_error)?;
            if result.rows_affected() != 1 {
                return Err(ScheduleStoreError::new(
                    "scheduler claim was stale or expired before failure acknowledgement",
                ));
            }
            tx.commit().await.map_err(pg_error)?;
            Ok(())
        })
    }
}
