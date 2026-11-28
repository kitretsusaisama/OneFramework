//! PostgreSQL implementation of the KF-04 `platform_services::events::OutboxStorage` port.
//!
//! This is intentionally separate from `PgOutboxStore`, which implements the
//! legacy `keel_event::OutboxStore` contract over the historical `outbox` table.

use platform_services::events::outbox::validate_new_record;
use platform_services::events::{
    DeliveryStatus, OutboxFuture, OutboxRecord, OutboxStorage, OutboxStorageError,
};
use sqlx::postgres::{PgPool, PgRow};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::database::outbox_scope::{db_numeric, OutboxAccessScope};

pub const MAX_OUTBOX_LEASE_MS: u64 = 86_400_000;
pub const MAX_OUTBOX_BATCH_SIZE: usize = 500;

#[derive(Clone)]
pub struct PgOutboxStorage {
    pool: PgPool,
    scope: OutboxAccessScope,
}

impl PgOutboxStorage {
    /// Construct with an explicit authorization scope. Cross-tenant relay and
    /// reconciliation workers must use the platform DB role and Platform scope.
    pub fn new(pool: PgPool, scope: OutboxAccessScope) -> Result<Self, OutboxStorageError> {
        if matches!(scope, OutboxAccessScope::Tenant(tenant_id) if tenant_id.is_nil()) {
            return Err(OutboxStorageError::Conflict(
                "the nil UUID cannot be used as a tenant adapter scope".into(),
            ));
        }
        Ok(Self { pool, scope })
    }

    /// Append a batch to a caller-owned transaction. Call this from the same
    /// transaction that mutates the aggregate/domain rows; do not commit either
    /// side separately. The transaction must already carry the matching
    /// `kelson.tenant_id` before domain writes. A savepoint ensures a failed
    /// append cannot leave a committed prefix if the caller continues the outer transaction.
    pub async fn enqueue_batch_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        records: Vec<OutboxRecord>,
    ) -> Result<(), OutboxStorageError> {
        if matches!(self.scope, OutboxAccessScope::Platform)
            && records.iter().any(|record| record.tenant_id.is_some())
        {
            return Err(OutboxStorageError::Conflict(
                "platform adapter requires an explicit tenant scope for tenant-owned caller-transaction appends".into(),
            ));
        }
        append_records_in_transaction(tx, records, self.scope, true).await
    }

    /// Append tenant-owned records from a caller-owned domain transaction.
    /// A platform-capable backend must pass the tenant derived from its
    /// authenticated execution context; the adapter then verifies every row
    /// and the PostgreSQL transaction-local tenant GUC against that scope.
    pub async fn enqueue_batch_in_transaction_scoped(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        records: Vec<OutboxRecord>,
        tenant_id: Option<Uuid>,
    ) -> Result<(), OutboxStorageError> {
        let requested_scope = tenant_id
            .map(OutboxAccessScope::Tenant)
            .unwrap_or(OutboxAccessScope::Platform);
        match (self.scope, requested_scope) {
            (OutboxAccessScope::Platform, _) => {}
            (OutboxAccessScope::Tenant(expected), OutboxAccessScope::Tenant(actual))
                if expected == actual => {}
            _ => {
                return Err(OutboxStorageError::Conflict(
                    "requested transaction scope exceeds the outbox adapter authorization".into(),
                ))
            }
        }
        append_records_in_transaction(tx, records, requested_scope, true).await
    }
}

fn scope_key(scope: OutboxAccessScope) -> Option<Uuid> {
    match scope {
        OutboxAccessScope::Platform => None,
        OutboxAccessScope::Tenant(id) => Some(id),
    }
}

/// Apply the adapter's tenant scope transaction-locally so the existing
/// PostgreSQL RLS policy (`kelson_current_tenant()`) is satisfied without
/// leaking session state back into the pool. A conflicting GUC is rejected;
/// caller-owned domain transactions must already have a matching GUC, while
/// adapter-owned transactions may initialize it before their first statement.
async fn set_transaction_tenant(
    tx: &mut Transaction<'_, Postgres>,
    scope: OutboxAccessScope,
    require_existing_context: bool,
) -> Result<(), OutboxStorageError> {
    let tenant_id = match scope {
        OutboxAccessScope::Platform => return Ok(()),
        OutboxAccessScope::Tenant(id) if !id.is_nil() => id,
        OutboxAccessScope::Tenant(_) => {
            return Err(OutboxStorageError::Conflict(
                "the nil UUID cannot be used as a tenant adapter scope".into(),
            ));
        }
    };

    let current: Option<Uuid> =
        sqlx::query_scalar("SELECT NULLIF(current_setting('kelson.tenant_id', true), '')::uuid")
            .fetch_one(&mut **tx)
            .await
            .map_err(pg_error)?;
    if current.map(|value| value != tenant_id).unwrap_or(false) {
        return Err(OutboxStorageError::Conflict(
            "transaction tenant context does not match the outbox adapter scope".into(),
        ));
    }
    if current.is_none() && require_existing_context {
        return Err(OutboxStorageError::Conflict(
            "caller-owned domain transaction must establish its tenant context before domain writes".into(),
        ));
    }

    let tenant_text = tenant_id.to_string();
    let _: String = sqlx::query_scalar("SELECT set_config('kelson.tenant_id', $1, true)")
        .bind(&tenant_text)
        .fetch_one(&mut **tx)
        .await
        .map_err(pg_error)?;
    Ok(())
}

fn validate_for_scope(
    record: &OutboxRecord,
    scope: OutboxAccessScope,
) -> Result<(), OutboxStorageError> {
    validate_new_record(record)?;
    scope.tenant_id_for_record(record.tenant_id.as_deref())?;
    if record.event_type.len() > 255 || record.topic.trim().is_empty() || record.topic.len() > 255 {
        return Err(OutboxStorageError::Conflict(
            "event_type and topic must be non-empty and not exceed 255 UTF-8 bytes".into(),
        ));
    }
    if record
        .aggregate_type
        .as_ref()
        .map(|v| v.len() > 128)
        .unwrap_or(false)
        || record
            .aggregate_id
            .as_ref()
            .map(|v| v.len() > 128)
            .unwrap_or(false)
    {
        return Err(OutboxStorageError::Conflict(
            "aggregate_type and aggregate_id must not exceed 128 UTF-8 bytes".into(),
        ));
    }
    Ok(())
}

fn pg_error(error: sqlx::Error) -> OutboxStorageError {
    OutboxStorageError::Conflict(format!("PostgreSQL outbox operation failed: {error}"))
}

fn pg_insert_error(error: sqlx::Error, idempotency_key: &str) -> OutboxStorageError {
    if let sqlx::Error::Database(database_error) = &error {
        if database_error.code().as_deref() == Some("23505")
            && database_error.constraint() == Some("uq_platform_outbox_idempotency")
        {
            return OutboxStorageError::DuplicateEvent(idempotency_key.to_string());
        }
    }
    pg_error(error)
}

fn decode_i64(value: i64, field: &str) -> Result<u64, OutboxStorageError> {
    u64::try_from(value)
        .map_err(|_| OutboxStorageError::Conflict(format!("stored {field} is negative or invalid")))
}

fn decode_optional_i64(value: Option<i64>, field: &str) -> Result<Option<u64>, OutboxStorageError> {
    value.map(|v| decode_i64(v, field)).transpose()
}

fn status_from(value: &str) -> Result<DeliveryStatus, OutboxStorageError> {
    match value {
        "pending" => Ok(DeliveryStatus::Pending),
        "leased" => Ok(DeliveryStatus::Leased),
        "published" => Ok(DeliveryStatus::Published),
        "retrying" => Ok(DeliveryStatus::Retrying),
        "dead_letter" => Ok(DeliveryStatus::DeadLetter),
        "indeterminate" => Ok(DeliveryStatus::Indeterminate),
        other => Err(OutboxStorageError::Conflict(format!(
            "unknown persisted outbox status: {other}"
        ))),
    }
}

fn status_text(value: DeliveryStatus) -> &'static str {
    match value {
        DeliveryStatus::Pending => "pending",
        DeliveryStatus::Leased => "leased",
        DeliveryStatus::Published => "published",
        DeliveryStatus::Retrying => "retrying",
        DeliveryStatus::DeadLetter => "dead_letter",
        DeliveryStatus::Indeterminate => "indeterminate",
    }
}

fn record_from_row(row: PgRow) -> Result<OutboxRecord, OutboxStorageError> {
    let tenant_id: Option<Uuid> = row.try_get("tenant_id").map_err(pg_error)?;
    let aggregate_version: Option<i64> = row.try_get("aggregate_version").map_err(pg_error)?;
    let event_sequence: Option<i64> = row.try_get("event_sequence").map_err(pg_error)?;
    let lease_expires_at_epoch_ms: Option<i64> =
        row.try_get("lease_expires_at_epoch_ms").map_err(pg_error)?;
    let published_at_epoch_ms: Option<i64> =
        row.try_get("published_at_epoch_ms").map_err(pg_error)?;
    let available_at_epoch_ms: i64 = row.try_get("available_at_epoch_ms").map_err(pg_error)?;
    let created_at_epoch_ms: i64 = row.try_get("created_at_epoch_ms").map_err(pg_error)?;
    let attempt_count: i64 = row.try_get("attempt_count").map_err(pg_error)?;
    let delivery_status: String = row.try_get("delivery_status").map_err(pg_error)?;

    Ok(OutboxRecord {
        id: row.try_get("id").map_err(pg_error)?,
        idempotency_key: row.try_get("idempotency_key").map_err(pg_error)?,
        tenant_id: tenant_id.map(|id| id.to_string()),
        event_type: row.try_get("event_type").map_err(pg_error)?,
        topic: row.try_get("topic").map_err(pg_error)?,
        aggregate_type: row.try_get("aggregate_type").map_err(pg_error)?,
        aggregate_id: row.try_get("aggregate_id").map_err(pg_error)?,
        aggregate_version: decode_optional_i64(aggregate_version, "aggregate_version")?,
        event_sequence: decode_optional_i64(event_sequence, "event_sequence")?,
        payload: row.try_get("payload").map_err(pg_error)?,
        delivery_status: status_from(&delivery_status)?,
        attempt_count: u32::try_from(attempt_count).map_err(|_| {
            OutboxStorageError::Conflict("stored attempt_count is outside u32 range".into())
        })?,
        lease_owner: row.try_get("lease_owner").map_err(pg_error)?,
        lease_token: row.try_get("lease_token").map_err(pg_error)?,
        lease_expires_at_epoch_ms: decode_optional_i64(
            lease_expires_at_epoch_ms,
            "lease_expires_at_epoch_ms",
        )?,
        published_at_epoch_ms: decode_optional_i64(published_at_epoch_ms, "published_at_epoch_ms")?,
        available_at_epoch_ms: decode_i64(available_at_epoch_ms, "available_at_epoch_ms")?,
        created_at_epoch_ms: decode_i64(created_at_epoch_ms, "created_at_epoch_ms")?,
    })
}

async fn insert_record(
    tx: &mut Transaction<'_, Postgres>,
    record: OutboxRecord,
) -> Result<(), OutboxStorageError> {
    let tenant_id = record
        .tenant_id
        .as_deref()
        .map(crate::database::outbox_scope::parse_tenant_id)
        .transpose()?;
    let tenant_scope_id = tenant_id.unwrap_or_else(Uuid::nil);
    let aggregate_version = record
        .aggregate_version
        .map(|value| db_numeric(value, "aggregate_version"))
        .transpose()?;
    let event_sequence = record
        .event_sequence
        .map(|value| db_numeric(value, "event_sequence"))
        .transpose()?;
    let key = record.idempotency_key.clone();

    let result = sqlx::query(
        r#"WITH db_now AS (
               SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint AS epoch_ms
           )
           INSERT INTO platform_outbox (
               id, tenant_id, tenant_scope_id, idempotency_key, event_type, topic,
               aggregate_type, aggregate_id, aggregate_version, event_sequence,
               payload, delivery_status, attempt_count, lease_owner, lease_token,
               lease_expires_at_epoch_ms, published_at_epoch_ms,
               available_at_epoch_ms, created_at_epoch_ms, indeterminate_reason
           )
           SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                  'pending', 0, NULL, NULL, NULL, NULL, db_now.epoch_ms, db_now.epoch_ms, NULL
           FROM db_now"#,
    )
    .bind(record.id)
    .bind(tenant_id)
    .bind(tenant_scope_id)
    .bind(&record.idempotency_key)
    .bind(&record.event_type)
    .bind(&record.topic)
    .bind(&record.aggregate_type)
    .bind(&record.aggregate_id)
    .bind(aggregate_version)
    .bind(event_sequence)
    .bind(&record.payload)
    .execute(&mut **tx)
    .await;

    result.map_err(|error| pg_insert_error(error, &key))?;
    Ok(())
}

async fn append_records_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    records: Vec<OutboxRecord>,
    scope: OutboxAccessScope,
    require_existing_tenant_context: bool,
) -> Result<(), OutboxStorageError> {
    for record in &records {
        validate_for_scope(record, scope)?;
    }
    if records.is_empty() {
        return Ok(());
    }
    set_transaction_tenant(tx, scope, require_existing_tenant_context).await?;

    // The identifier is generated locally, never supplied by a caller, so it
    // can safely be interpolated into the SAVEPOINT statements.
    let savepoint = format!("kf04_outbox_{}", Uuid::now_v7().simple());
    let savepoint_sql = format!("SAVEPOINT {savepoint}");
    sqlx::query(&savepoint_sql)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;

    let mut append_error = None;
    for record in records {
        if let Err(error) = insert_record(tx, record).await {
            append_error = Some(error);
            break;
        }
    }

    if let Some(error) = append_error {
        let rollback_sql = format!("ROLLBACK TO SAVEPOINT {savepoint}");
        if let Err(rollback_error) = sqlx::query(&rollback_sql).execute(&mut **tx).await {
            return Err(OutboxStorageError::Conflict(format!(
                "outbox append failed ({error}); rollback to savepoint also failed: {rollback_error}"
            )));
        }
        let release_sql = format!("RELEASE SAVEPOINT {savepoint}");
        if let Err(release_error) = sqlx::query(&release_sql).execute(&mut **tx).await {
            return Err(OutboxStorageError::Conflict(format!(
                "outbox append failed ({error}); savepoint release also failed: {release_error}"
            )));
        }
        return Err(error);
    }

    let release_sql = format!("RELEASE SAVEPOINT {savepoint}");
    sqlx::query(&release_sql)
        .execute(&mut **tx)
        .await
        .map_err(pg_error)?;
    Ok(())
}

fn validate_claim_request(
    worker_id: &str,
    lease_duration_ms: u64,
    limit: usize,
) -> Result<(i64, i64), OutboxStorageError> {
    if worker_id.trim().is_empty() || worker_id.len() > 255 {
        return Err(OutboxStorageError::Conflict(
            "worker_id must contain 1..=255 UTF-8 bytes".into(),
        ));
    }
    if lease_duration_ms == 0 || lease_duration_ms > MAX_OUTBOX_LEASE_MS {
        return Err(OutboxStorageError::Conflict(format!(
            "lease duration must be between 1 and {MAX_OUTBOX_LEASE_MS} milliseconds"
        )));
    }
    if limit == 0 || limit > MAX_OUTBOX_BATCH_SIZE {
        return Err(OutboxStorageError::Conflict(format!(
            "claim batch size must be between 1 and {MAX_OUTBOX_BATCH_SIZE}"
        )));
    }
    Ok((
        db_numeric(lease_duration_ms, "lease_duration_ms")?,
        i64::try_from(limit).map_err(|_| {
            OutboxStorageError::Conflict("claim batch size exceeds SQL integer range".into())
        })?,
    ))
}

fn sort_claimed(records: &mut [OutboxRecord]) {
    records.sort_by_key(|record| {
        (
            record.created_at_epoch_ms,
            record.aggregate_type.clone().unwrap_or_default(),
            record.aggregate_id.clone().unwrap_or_default(),
            record.event_sequence.unwrap_or(u64::MAX),
            record.id,
        )
    });
}

async fn lock_record_token(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    scope_tenant: Option<Uuid>,
) -> Result<Option<Option<Uuid>>, OutboxStorageError> {
    let row = sqlx::query(
        "SELECT lease_token FROM platform_outbox
         WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)
         FOR UPDATE",
    )
    .bind(id)
    .bind(scope_tenant)
    .fetch_optional(&mut **tx)
    .await
    .map_err(pg_error)?;
    row.map(|row| row.try_get("lease_token").map_err(pg_error))
        .transpose()
}

fn fenced_error(worker_id: &str, expected: Uuid, actual: Option<Uuid>) -> OutboxStorageError {
    OutboxStorageError::FencedWorker {
        worker_id: worker_id.to_string(),
        expected_token: Some(expected),
        actual_token: actual,
    }
}

impl OutboxStorage for PgOutboxStorage {
    fn enqueue_record(&self, record: OutboxRecord) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        Box::pin(async move {
            validate_for_scope(&record, scope)?;
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            insert_record(&mut tx, record).await?;
            tx.commit().await.map_err(pg_error)
        })
    }

    fn enqueue_batch_atomic(
        &self,
        records: Vec<OutboxRecord>,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        Box::pin(async move {
            for record in &records {
                validate_for_scope(record, scope)?;
            }
            let mut tx = pool.begin().await.map_err(pg_error)?;
            if let Err(append_error) =
                append_records_in_transaction(&mut tx, records, scope, false).await
            {
                return match tx.rollback().await {
                    Ok(()) => Err(append_error),
                    Err(rollback_error) => Err(OutboxStorageError::Conflict(format!(
                        "PostgreSQL outbox batch append failed ({append_error}); transaction rollback also failed: {rollback_error}"
                    ))),
                };
            }
            tx.commit().await.map_err(pg_error)
        })
    }

    fn get_record(&self, id: Uuid) -> OutboxFuture<Result<OutboxRecord, OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let row = sqlx::query(
                "SELECT * FROM platform_outbox
                 WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)",
            )
            .bind(id)
            .bind(scope_tenant)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or(OutboxStorageError::NotFound(id))?;
            let record = record_from_row(row)?;
            tx.commit().await.map_err(pg_error)?;
            Ok(record)
        })
    }

    fn claim_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        let (lease_ms, limit) = match validate_claim_request(worker_id, lease_duration_ms, limit) {
            Ok(values) => values,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let scope_tenant = match self.scope.tenant_filter(tenant_id) {
            Ok(value) => value,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let rows = sqlx::query(
                r#"WITH candidate_ids AS MATERIALIZED (
                       SELECT o.id
                       FROM platform_outbox o
                       WHERE ($1::uuid IS NULL OR o.tenant_id = $1)
                         AND o.topic <> 'kelson.jobs.enqueue'
                         AND (
                           (o.delivery_status IN ('pending', 'retrying')
                            AND o.available_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)
                           OR
                           (o.delivery_status = 'leased'
                            AND o.lease_expires_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)
                         )
                         AND NOT EXISTS (
                             SELECT 1 FROM platform_outbox prior
                             WHERE prior.tenant_scope_id = o.tenant_scope_id
                               AND prior.aggregate_type = o.aggregate_type
                               AND prior.aggregate_id = o.aggregate_id
                               AND prior.event_sequence < o.event_sequence
                               AND prior.delivery_status <> 'published'
                         )
                       ORDER BY o.created_at_epoch_ms,
                                COALESCE(o.aggregate_type, ''),
                                COALESCE(o.aggregate_id, ''),
                                COALESCE(o.event_sequence, 9223372036854775807),
                                o.id
                       LIMIT $2
                       FOR UPDATE OF o SKIP LOCKED
                   )
                   UPDATE platform_outbox o
                   SET delivery_status = 'leased',
                       lease_owner = $3,
                       lease_token = gen_random_uuid(),
                       lease_expires_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $4,
                       attempt_count = o.attempt_count + 1
                   FROM candidate_ids c
                   WHERE o.id = c.id AND ($1::uuid IS NULL OR o.tenant_id = $1)
                   RETURNING o.*"#,
            )
            .bind(scope_tenant)
            .bind(limit)
            .bind(&worker_id)
            .bind(lease_ms)
            .fetch_all(&mut *tx)
            .await
            .map_err(pg_error)?;

            let mut records = rows
                .into_iter()
                .map(record_from_row)
                .collect::<Result<Vec<_>, _>>()?;
            sort_claimed(&mut records);
            tx.commit().await.map_err(pg_error)?;
            Ok(records)
        })
    }

    fn claim_topic_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        topic: &str,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        if topic.trim().is_empty() || topic.len() > 255 {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "topic must contain 1..=255 UTF-8 bytes".to_string(),
            ))));
        }
        let (lease_ms, limit) = match validate_claim_request(worker_id, lease_duration_ms, limit) {
            Ok(values) => values,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let scope_tenant = match self.scope.tenant_filter(tenant_id) {
            Ok(value) => value,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let topic = topic.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let rows = sqlx::query(
                r#"WITH candidate_ids AS MATERIALIZED (
                       SELECT o.id
                       FROM platform_outbox o
                       WHERE ($1::uuid IS NULL OR o.tenant_id = $1)
                         AND o.topic = $2
                         AND (
                           (o.delivery_status IN ('pending', 'retrying')
                            AND o.available_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)
                           OR
                           (o.delivery_status = 'leased'
                            AND o.lease_expires_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)
                         )
                         AND NOT EXISTS (
                             SELECT 1 FROM platform_outbox prior
                             WHERE prior.tenant_scope_id = o.tenant_scope_id
                               AND prior.aggregate_type = o.aggregate_type
                               AND prior.aggregate_id = o.aggregate_id
                               AND prior.event_sequence < o.event_sequence
                               AND prior.delivery_status <> 'published'
                         )
                       ORDER BY o.created_at_epoch_ms,
                                COALESCE(o.aggregate_type, ''),
                                COALESCE(o.aggregate_id, ''),
                                COALESCE(o.event_sequence, 9223372036854775807),
                                o.id
                       LIMIT $3
                       FOR UPDATE OF o SKIP LOCKED
                   )
                   UPDATE platform_outbox o
                   SET delivery_status = 'leased',
                       lease_owner = $4,
                       lease_token = gen_random_uuid(),
                       lease_expires_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $5,
                       attempt_count = o.attempt_count + 1
                   FROM candidate_ids c
                   WHERE o.id = c.id AND ($1::uuid IS NULL OR o.tenant_id = $1) AND o.topic = $2
                   RETURNING o.*"#
            )
            .bind(scope_tenant)
            .bind(&topic)
            .bind(limit)
            .bind(&worker_id)
            .bind(lease_ms)
            .fetch_all(&mut *tx)
            .await
            .map_err(pg_error)?;
            let mut records = rows
                .into_iter()
                .map(record_from_row)
                .collect::<Result<Vec<_>, _>>()?;
            sort_claimed(&mut records);
            tx.commit().await.map_err(pg_error)?;
            Ok(records)
        })
    }

    fn claim_indeterminate_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        let (lease_ms, limit) = match validate_claim_request(worker_id, lease_duration_ms, limit) {
            Ok(values) => values,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let scope_tenant = match self.scope.tenant_filter(tenant_id) {
            Ok(value) => value,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let rows = sqlx::query(
                r#"WITH candidate_ids AS MATERIALIZED (
                       SELECT o.id
                       FROM platform_outbox o
                       WHERE o.delivery_status = 'indeterminate'
                         AND o.topic <> 'kelson.jobs.enqueue'
                         AND o.lease_expires_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint
                         AND ($1::uuid IS NULL OR o.tenant_id = $1)
                       ORDER BY o.created_at_epoch_ms, o.id
                       LIMIT $2
                       FOR UPDATE OF o SKIP LOCKED
                   )
                   UPDATE platform_outbox o
                   SET lease_owner = $3,
                       lease_token = gen_random_uuid(),
                       lease_expires_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $4
                   FROM candidate_ids c
                   WHERE o.id = c.id AND o.delivery_status = 'indeterminate'
                     AND o.topic <> 'kelson.jobs.enqueue'
                   RETURNING o.*"#,
            )
            .bind(scope_tenant)
            .bind(limit)
            .bind(&worker_id)
            .bind(lease_ms)
            .fetch_all(&mut *tx)
            .await
            .map_err(pg_error)?;
            let mut records = rows
                .into_iter()
                .map(record_from_row)
                .collect::<Result<Vec<_>, _>>()?;
            records.sort_by_key(|record| (record.created_at_epoch_ms, record.id));
            tx.commit().await.map_err(pg_error)?;
            Ok(records)
        })
    }

    fn claim_indeterminate_topic_batch(
        &self,
        worker_id: &str,
        lease_duration_ms: u64,
        limit: usize,
        tenant_id: Option<&str>,
        topic: &str,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<Vec<OutboxRecord>, OutboxStorageError>> {
        if topic.trim().is_empty() || topic.len() > 255 {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "topic must contain 1..=255 UTF-8 bytes".to_string(),
            ))));
        }
        let (lease_ms, limit) = match validate_claim_request(worker_id, lease_duration_ms, limit) {
            Ok(values) => values,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let scope_tenant = match self.scope.tenant_filter(tenant_id) {
            Ok(value) => value,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let topic = topic.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let rows = sqlx::query(
                r#"WITH candidate_ids AS MATERIALIZED (
                       SELECT o.id
                       FROM platform_outbox o
                       WHERE ($1::uuid IS NULL OR o.tenant_id = $1)
                         AND o.topic = $2
                         AND o.delivery_status = 'indeterminate'
                         AND o.lease_expires_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint
                       ORDER BY o.created_at_epoch_ms, o.id
                       LIMIT $3
                       FOR UPDATE OF o SKIP LOCKED
                   )
                   UPDATE platform_outbox o
                   SET lease_owner = $4,
                       lease_token = gen_random_uuid(),
                       lease_expires_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $5
                   FROM candidate_ids c
                   WHERE o.id = c.id
                     AND ($1::uuid IS NULL OR o.tenant_id = $1)
                     AND o.topic = $2
                     AND o.delivery_status = 'indeterminate'
                   RETURNING o.*"#,
            )
            .bind(scope_tenant)
            .bind(&topic)
            .bind(limit)
            .bind(&worker_id)
            .bind(lease_ms)
            .fetch_all(&mut *tx)
            .await
            .map_err(pg_error)?;
            let mut records = rows
                .into_iter()
                .map(record_from_row)
                .collect::<Result<Vec<_>, _>>()?;
            sort_claimed(&mut records);
            tx.commit().await.map_err(pg_error)?;
            Ok(records)
        })
    }

    fn renew_lease_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        lease_duration_ms: u64,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<u64, OutboxStorageError>> {
        let lease_ms = match db_numeric(lease_duration_ms, "lease duration") {
            Ok(value) if value > 0 && value <= MAX_OUTBOX_LEASE_MS as i64 => value,
            _ => {
                return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                    "lease duration must be within 1..=86400000 milliseconds".into(),
                ))))
            }
        };
        let pool = self.pool.clone();
        let scope = self.scope;
        let scope_tenant = scope_key(scope);
        let worker_id = worker_id.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let expiry: Option<i64> = sqlx::query_scalar(
                "UPDATE platform_outbox
                 SET lease_expires_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $1
                 WHERE id = $2 AND ($3::uuid IS NULL OR tenant_id = $3)
                   AND delivery_status = 'leased' AND lease_owner = $4 AND lease_token = $5
                   AND lease_expires_at_epoch_ms > floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint
                 RETURNING lease_expires_at_epoch_ms",
            )
            .bind(lease_ms)
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?;
            let expiry =
                expiry.ok_or_else(|| fenced_error(&worker_id, lease_token, actual_token))?;
            tx.commit().await.map_err(pg_error)?;
            decode_i64(expiry, "lease_expires_at_epoch_ms")
        })
    }

    fn mark_published_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'published',
                     published_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint,
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)
                   AND delivery_status = 'leased' AND lease_owner = $3 AND lease_token = $4
                   AND lease_expires_at_epoch_ms > floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(pg_error)
        })
    }

    fn schedule_retry_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        delay_ms: u64,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let delay_ms = match db_numeric(delay_ms, "retry delay") {
            Ok(value) => value,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'retrying',
                     available_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint + $5,
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)
                   AND delivery_status = 'leased' AND lease_owner = $3 AND lease_token = $4
                   AND lease_expires_at_epoch_ms > floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .bind(delay_ms)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(pg_error)
        })
    }

    fn mark_dead_letter_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'dead_letter',
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)
                   AND delivery_status = 'leased' AND lease_owner = $3 AND lease_token = $4
                   AND lease_expires_at_epoch_ms > floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(pg_error)
        })
    }

    fn recover_expired_leases(
        &self,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<usize, OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let result = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'indeterminate',
                     indeterminate_reason = 'delivery lease expired; broker outcome requires reconciliation'
                 WHERE delivery_status = 'leased'
                   AND lease_expires_at_epoch_ms <= floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint
                   AND ($1::uuid IS NULL OR tenant_id = $1)",
            )
            .bind(scope_tenant)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            let count = usize::try_from(result.rows_affected()).map_err(|_| {
                OutboxStorageError::Conflict("recovery row count exceeds usize".into())
            })?;
            tx.commit().await.map_err(pg_error)?;
            Ok(count)
        })
    }

    fn mark_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        reason: &str,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        if reason.len() > 4096 {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "indeterminate reason must not exceed 4096 UTF-8 bytes".into(),
            ))));
        }
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let reason = reason.to_string();
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'indeterminate', indeterminate_reason = $5
                 WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)
                   AND delivery_status = 'leased' AND lease_owner = $3 AND lease_token = $4
                   AND lease_expires_at_epoch_ms > floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .bind(&reason)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(pg_error)
        })
    }

    fn reconcile_indeterminate_fenced(
        &self,
        id: Uuid,
        worker_id: &str,
        lease_token: Uuid,
        resolved: DeliveryStatus,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<(), OutboxStorageError>> {
        if !matches!(
            resolved,
            DeliveryStatus::Published | DeliveryStatus::Retrying | DeliveryStatus::DeadLetter
        ) {
            return Box::pin(std::future::ready(Err(OutboxStorageError::Conflict(
                "indeterminate resolution must be Published, Retrying or DeadLetter".into(),
            ))));
        }
        let pool = self.pool.clone();
        let scope = self.scope;
        let worker_id = worker_id.to_string();
        let resolved = status_text(resolved).to_string();
        let scope_tenant = scope_key(scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(pg_error)?;
            set_transaction_tenant(&mut tx, scope, false).await?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = $5,
                     published_at_epoch_ms = CASE WHEN $5 = 'published' THEN floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint ELSE NULL END,
                     available_at_epoch_ms = CASE WHEN $5 = 'retrying' THEN floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint ELSE available_at_epoch_ms END,
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = $1 AND ($2::uuid IS NULL OR tenant_id = $2)
                   AND delivery_status = 'indeterminate' AND lease_owner = $3 AND lease_token = $4
                   AND lease_expires_at_epoch_ms > floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .bind(&resolved)
            .execute(&mut *tx)
            .await
            .map_err(pg_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(pg_error)
        })
    }
}
