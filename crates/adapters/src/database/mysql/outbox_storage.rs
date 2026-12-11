//! MySQL 8 implementation of the KF-04 `platform_services::events::OutboxStorage` port.
//!
//! This adapter is deliberately separate from `MySqlOutboxStore`, which implements
//! the legacy `eghil_event::OutboxStore` API over the historical `outbox` table.
//! MySQL has no native RLS: construction requires an explicit `OutboxAccessScope`.

use platform_services::events::outbox::validate_new_record;
use platform_services::events::{
    DeliveryStatus, OutboxFuture, OutboxRecord, OutboxStorage, OutboxStorageError,
};
use sqlx::mysql::{MySqlPool, MySqlRow};
use sqlx::{MySql, Row, Transaction};
use uuid::Uuid;

use crate::database::outbox_scope::{db_numeric, OutboxAccessScope};

pub const MAX_OUTBOX_LEASE_MS: u64 = 86_400_000;
pub const MAX_OUTBOX_BATCH_SIZE: usize = 500;

#[derive(Clone)]
pub struct MySqlOutboxStorage {
    pool: MySqlPool,
    scope: OutboxAccessScope,
}

impl MySqlOutboxStorage {
    /// Construct with an explicit database authorization scope. Never use a
    /// platform scope for tenant-facing request paths.
    pub fn new(pool: MySqlPool, scope: OutboxAccessScope) -> Result<Self, OutboxStorageError> {
        if matches!(scope, OutboxAccessScope::Tenant(tenant_id) if tenant_id.is_nil()) {
            return Err(OutboxStorageError::Conflict(
                "the nil UUID cannot be used as a tenant adapter scope".into(),
            ));
        }
        Ok(Self { pool, scope })
    }

    /// Append a batch within the caller's domain transaction. A savepoint
    /// guarantees that a failed append cannot leave a partial outbox prefix
    /// even when the caller catches the error and commits the outer transaction.
    pub async fn enqueue_batch_in_transaction(
        &self,
        tx: &mut Transaction<'_, MySql>,
        records: Vec<OutboxRecord>,
    ) -> Result<(), OutboxStorageError> {
        if matches!(self.scope, OutboxAccessScope::Platform)
            && records.iter().any(|record| record.tenant_id.is_some())
        {
            return Err(OutboxStorageError::Conflict(
                "platform adapter requires an explicit tenant scope for tenant-owned caller-transaction appends".into(),
            ));
        }
        append_records_in_transaction(tx, records, self.scope).await
    }

    /// Append tenant-owned records using a scope derived by the canonical
    /// execution backend from its authenticated execution context. MySQL has
    /// no RLS, so this explicit scope is the adapter's mandatory tenant fence.
    pub async fn enqueue_batch_in_transaction_scoped(
        &self,
        tx: &mut Transaction<'_, MySql>,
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
        append_records_in_transaction(tx, records, requested_scope).await
    }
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

fn mysql_error(error: sqlx::Error) -> OutboxStorageError {
    OutboxStorageError::Conflict(format!("MySQL outbox operation failed: {error}"))
}

fn mysql_insert_error(error: sqlx::Error, idempotency_key: &str) -> OutboxStorageError {
    if let sqlx::Error::Database(database_error) = &error {
        if database_error
            .message()
            .contains("uq_platform_outbox_idempotency")
        {
            return OutboxStorageError::DuplicateEvent(idempotency_key.to_string());
        }
    }
    mysql_error(error)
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

fn record_from_row(row: MySqlRow) -> Result<OutboxRecord, OutboxStorageError> {
    let tenant_id: Option<Uuid> = row.try_get("tenant_id").map_err(mysql_error)?;
    let aggregate_version: Option<i64> = row.try_get("aggregate_version").map_err(mysql_error)?;
    let event_sequence: Option<i64> = row.try_get("event_sequence").map_err(mysql_error)?;
    let lease_expires_at_epoch_ms: Option<i64> = row
        .try_get("lease_expires_at_epoch_ms")
        .map_err(mysql_error)?;
    let published_at_epoch_ms: Option<i64> =
        row.try_get("published_at_epoch_ms").map_err(mysql_error)?;
    let available_at_epoch_ms: i64 = row.try_get("available_at_epoch_ms").map_err(mysql_error)?;
    let created_at_epoch_ms: i64 = row.try_get("created_at_epoch_ms").map_err(mysql_error)?;
    let attempt_count: i64 = row.try_get("attempt_count").map_err(mysql_error)?;
    let delivery_status: String = row.try_get("delivery_status").map_err(mysql_error)?;

    Ok(OutboxRecord {
        id: row.try_get("id").map_err(mysql_error)?,
        idempotency_key: row.try_get("idempotency_key").map_err(mysql_error)?,
        tenant_id: tenant_id.map(|id| id.to_string()),
        event_type: row.try_get("event_type").map_err(mysql_error)?,
        topic: row.try_get("topic").map_err(mysql_error)?,
        aggregate_type: row.try_get("aggregate_type").map_err(mysql_error)?,
        aggregate_id: row.try_get("aggregate_id").map_err(mysql_error)?,
        aggregate_version: decode_optional_i64(aggregate_version, "aggregate_version")?,
        event_sequence: decode_optional_i64(event_sequence, "event_sequence")?,
        payload: row.try_get("payload").map_err(mysql_error)?,
        delivery_status: status_from(&delivery_status)?,
        attempt_count: u32::try_from(attempt_count).map_err(|_| {
            OutboxStorageError::Conflict("stored attempt_count is outside u32 range".into())
        })?,
        lease_owner: row.try_get("lease_owner").map_err(mysql_error)?,
        lease_token: row.try_get("lease_token").map_err(mysql_error)?,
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
    tx: &mut Transaction<'_, MySql>,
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
        r#"INSERT INTO platform_outbox (
               id, tenant_id, tenant_scope_id, idempotency_key, event_type, topic,
               aggregate_type, aggregate_id, aggregate_version, event_sequence,
               payload, delivery_status, attempt_count, lease_owner, lease_token,
               lease_expires_at_epoch_ms, published_at_epoch_ms,
               available_at_epoch_ms, created_at_epoch_ms, indeterminate_reason
           ) VALUES (
               ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', 0, NULL, NULL, NULL, NULL,
               CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED),
               CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED), NULL
           )"#,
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

    result.map_err(|error| mysql_insert_error(error, &key))?;
    Ok(())
}

async fn append_records_in_transaction(
    tx: &mut Transaction<'_, MySql>,
    records: Vec<OutboxRecord>,
    scope: OutboxAccessScope,
) -> Result<(), OutboxStorageError> {
    for record in &records {
        validate_for_scope(record, scope)?;
    }
    if records.is_empty() {
        return Ok(());
    }

    let savepoint = format!("kf04_outbox_{}", Uuid::now_v7().simple());
    let savepoint_sql = format!("SAVEPOINT {savepoint}");
    sqlx::query(&savepoint_sql)
        .execute(&mut **tx)
        .await
        .map_err(mysql_error)?;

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
        .map_err(mysql_error)?;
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

fn scope_key(scope: OutboxAccessScope) -> Option<Uuid> {
    match scope {
        OutboxAccessScope::Platform => None,
        OutboxAccessScope::Tenant(id) => Some(id),
    }
}

async fn lock_record_token(
    tx: &mut Transaction<'_, MySql>,
    id: Uuid,
    scope_tenant: Option<Uuid>,
) -> Result<Option<Option<Uuid>>, OutboxStorageError> {
    let row = sqlx::query(
        "SELECT lease_token FROM platform_outbox
         WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
         FOR UPDATE",
    )
    .bind(id)
    .bind(scope_tenant)
    .fetch_optional(&mut **tx)
    .await
    .map_err(mysql_error)?;
    row.map(|row| row.try_get("lease_token").map_err(mysql_error))
        .transpose()
}

fn fenced_error(worker_id: &str, expected: Uuid, actual: Option<Uuid>) -> OutboxStorageError {
    OutboxStorageError::FencedWorker {
        worker_id: worker_id.to_string(),
        expected_token: Some(expected),
        actual_token: actual,
    }
}

impl OutboxStorage for MySqlOutboxStorage {
    fn enqueue_record(&self, record: OutboxRecord) -> OutboxFuture<Result<(), OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope = self.scope;
        Box::pin(async move {
            validate_for_scope(&record, scope)?;
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            insert_record(&mut tx, record).await?;
            tx.commit().await.map_err(mysql_error)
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
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            if let Err(append_error) = append_records_in_transaction(&mut tx, records, scope).await
            {
                return match tx.rollback().await {
                    Ok(()) => Err(append_error),
                    Err(rollback_error) => Err(OutboxStorageError::Conflict(format!(
                        "MySQL outbox batch append failed ({append_error}); transaction rollback also failed: {rollback_error}"
                    ))),
                };
            }
            tx.commit().await.map_err(mysql_error)
        })
    }

    fn get_record(&self, id: Uuid) -> OutboxFuture<Result<OutboxRecord, OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT * FROM platform_outbox
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)",
            )
            .bind(id)
            .bind(scope_tenant)
            .fetch_optional(&pool)
            .await
            .map_err(mysql_error)?
            .ok_or(OutboxStorageError::NotFound(id))?;
            record_from_row(row)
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
        let worker_id = worker_id.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let candidate_ids: Vec<Uuid> = sqlx::query_scalar(
                r#"SELECT o.id
                   FROM platform_outbox o
                   WHERE o.tenant_scope_id = COALESCE(?, o.tenant_scope_id)
                     AND o.topic <> 'kelson.jobs.enqueue'
                     AND (
                       (o.delivery_status IN ('pending', 'retrying')
                        AND o.available_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
                       OR
                       (o.delivery_status = 'leased'
                        AND o.lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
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
                   LIMIT ?
                   FOR UPDATE SKIP LOCKED"#,
            )
            .bind(scope_tenant)
            .bind(limit)
            .fetch_all(&mut *tx)
            .await
            .map_err(mysql_error)?;

            let mut records = Vec::with_capacity(candidate_ids.len());
            for id in candidate_ids {
                let token = Uuid::now_v7();
                let updated = sqlx::query(
                    "UPDATE platform_outbox
                     SET delivery_status = 'leased', lease_owner = ?, lease_token = ?,
                         lease_expires_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) + ?,
                         attempt_count = attempt_count + 1
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                       AND (
                         (delivery_status IN ('pending', 'retrying')
                          AND available_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
                         OR
                         (delivery_status = 'leased'
                          AND lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
                       )",
                )
                .bind(&worker_id)
                .bind(token)
                .bind(lease_ms)
                .bind(id)
                .bind(scope_tenant)
                .execute(&mut *tx)
                .await
                .map_err(mysql_error)?;
                if updated.rows_affected() != 1 {
                    continue;
                }
                let row = sqlx::query(
                    "SELECT * FROM platform_outbox
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)",
                )
                .bind(id)
                .bind(scope_tenant)
                .fetch_optional(&mut *tx)
                .await
                .map_err(mysql_error)?
                .ok_or(OutboxStorageError::NotFound(id))?;
                records.push(record_from_row(row)?);
            }
            tx.commit().await.map_err(mysql_error)?;
            sort_claimed(&mut records);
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
        let worker_id = worker_id.to_string();
        let topic = topic.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let candidate_ids: Vec<Uuid> = sqlx::query_scalar(
                r#"SELECT o.id
                   FROM platform_outbox o
                   WHERE o.tenant_scope_id = COALESCE(?, o.tenant_scope_id)
                     AND o.topic = ?
                     AND (
                       (o.delivery_status IN ('pending', 'retrying')
                        AND o.available_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
                       OR
                       (o.delivery_status = 'leased'
                        AND o.lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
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
                   LIMIT ?
                   FOR UPDATE SKIP LOCKED"#
            )
            .bind(scope_tenant)
            .bind(&topic)
            .bind(limit)
            .fetch_all(&mut *tx)
            .await
            .map_err(mysql_error)?;
            let mut records = Vec::with_capacity(candidate_ids.len());
            for id in candidate_ids {
                let token = Uuid::now_v7();
                let updated = sqlx::query(
                    "UPDATE platform_outbox
                     SET delivery_status = 'leased', lease_owner = ?, lease_token = ?,
                         lease_expires_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) + ?,
                         attempt_count = attempt_count + 1
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id) AND topic = ?
                       AND (
                         (delivery_status IN ('pending', 'retrying')
                          AND available_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
                         OR
                         (delivery_status = 'leased'
                          AND lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED))
                       )",
                )
                .bind(&worker_id)
                .bind(token)
                .bind(lease_ms)
                .bind(id)
                .bind(scope_tenant)
                .bind(&topic)
                .execute(&mut *tx)
                .await
                .map_err(mysql_error)?;
                if updated.rows_affected() != 1 {
                    continue;
                }
                let row = sqlx::query(
                    "SELECT * FROM platform_outbox
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id) AND topic = ?",
                )
                .bind(id)
                .bind(scope_tenant)
                .bind(&topic)
                .fetch_optional(&mut *tx)
                .await
                .map_err(mysql_error)?
                .ok_or(OutboxStorageError::NotFound(id))?;
                records.push(record_from_row(row)?);
            }
            tx.commit().await.map_err(mysql_error)?;
            sort_claimed(&mut records);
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
        let worker_id = worker_id.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let candidate_ids: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM platform_outbox
                 WHERE delivery_status = 'indeterminate'
                   AND topic <> 'kelson.jobs.enqueue'
                   AND lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)
                   AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                 ORDER BY created_at_epoch_ms, id
                 LIMIT ? FOR UPDATE SKIP LOCKED",
            )
            .bind(scope_tenant)
            .bind(limit)
            .fetch_all(&mut *tx)
            .await
            .map_err(mysql_error)?;

            let mut records = Vec::with_capacity(candidate_ids.len());
            for id in candidate_ids {
                let token = Uuid::now_v7();
                let updated = sqlx::query(
                    "UPDATE platform_outbox
                     SET lease_owner = ?, lease_token = ?,
                         lease_expires_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) + ?
                     WHERE id = ? AND delivery_status = 'indeterminate'
                       AND topic <> 'kelson.jobs.enqueue'
                       AND lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)
                       AND tenant_scope_id = COALESCE(?, tenant_scope_id)",
                )
                .bind(&worker_id)
                .bind(token)
                .bind(lease_ms)
                .bind(id)
                .bind(scope_tenant)
                .execute(&mut *tx)
                .await
                .map_err(mysql_error)?;
                if updated.rows_affected() != 1 {
                    continue;
                }
                let row = sqlx::query(
                    "SELECT * FROM platform_outbox
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)",
                )
                .bind(id)
                .bind(scope_tenant)
                .fetch_optional(&mut *tx)
                .await
                .map_err(mysql_error)?
                .ok_or(OutboxStorageError::NotFound(id))?;
                records.push(record_from_row(row)?);
            }
            tx.commit().await.map_err(mysql_error)?;
            records.sort_by_key(|record| (record.created_at_epoch_ms, record.id));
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
        let worker_id = worker_id.to_string();
        let topic = topic.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let candidate_ids: Vec<Uuid> = sqlx::query_scalar(
                r#"SELECT o.id
                   FROM platform_outbox o
                   WHERE o.tenant_scope_id = COALESCE(?, o.tenant_scope_id)
                     AND o.topic = ?
                     AND o.delivery_status = 'indeterminate'
                     AND o.lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)
                   ORDER BY o.created_at_epoch_ms, o.id
                   LIMIT ?
                   FOR UPDATE SKIP LOCKED"#,
            )
            .bind(scope_tenant)
            .bind(&topic)
            .bind(limit)
            .fetch_all(&mut *tx)
            .await
            .map_err(mysql_error)?;
            let mut records = Vec::with_capacity(candidate_ids.len());
            for id in candidate_ids {
                let token = Uuid::now_v7();
                let updated = sqlx::query(
                    "UPDATE platform_outbox
                     SET lease_owner = ?, lease_token = ?,
                         lease_expires_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) + ?
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                       AND topic = ? AND delivery_status = 'indeterminate'
                       AND lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
                )
                .bind(&worker_id)
                .bind(token)
                .bind(lease_ms)
                .bind(id)
                .bind(scope_tenant)
                .bind(&topic)
                .execute(&mut *tx)
                .await
                .map_err(mysql_error)?;
                if updated.rows_affected() != 1 {
                    continue;
                }
                let row = sqlx::query(
                    "SELECT * FROM platform_outbox
                     WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                       AND topic = ? AND delivery_status = 'indeterminate'",
                )
                .bind(id)
                .bind(scope_tenant)
                .bind(&topic)
                .fetch_optional(&mut *tx)
                .await
                .map_err(mysql_error)?
                .ok_or(OutboxStorageError::NotFound(id))?;
                records.push(record_from_row(row)?);
            }
            tx.commit().await.map_err(mysql_error)?;
            sort_claimed(&mut records);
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
        let scope_tenant = scope_key(self.scope);
        let worker_id = worker_id.to_string();
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET lease_expires_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) + ?
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                   AND delivery_status = 'leased' AND lease_owner = ? AND lease_token = ?
                   AND lease_expires_at_epoch_ms > CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
            )
            .bind(lease_ms)
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(mysql_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            let expiry: i64 = sqlx::query_scalar(
                "SELECT lease_expires_at_epoch_ms FROM platform_outbox
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)",
            )
            .bind(id)
            .bind(scope_tenant)
            .fetch_one(&mut *tx)
            .await
            .map_err(mysql_error)?;
            tx.commit().await.map_err(mysql_error)?;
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
        let worker_id = worker_id.to_string();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'published',
                     published_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED),
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                   AND delivery_status = 'leased' AND lease_owner = ? AND lease_token = ?
                   AND lease_expires_at_epoch_ms > CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(mysql_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(mysql_error)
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
        let worker_id = worker_id.to_string();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'retrying',
                     available_at_epoch_ms = CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) + ?,
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                   AND delivery_status = 'leased' AND lease_owner = ? AND lease_token = ?
                   AND lease_expires_at_epoch_ms > CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
            )
            .bind(delay_ms)
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(mysql_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(mysql_error)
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
        let worker_id = worker_id.to_string();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'dead_letter',
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                   AND delivery_status = 'leased' AND lease_owner = ? AND lease_token = ?
                   AND lease_expires_at_epoch_ms > CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
            )
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(mysql_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(mysql_error)
        })
    }

    fn recover_expired_leases(
        &self,
        _now_epoch_ms: u64,
    ) -> OutboxFuture<Result<usize, OutboxStorageError>> {
        let pool = self.pool.clone();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let result = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'indeterminate',
                     indeterminate_reason = 'delivery lease expired; broker outcome requires reconciliation'
                 WHERE delivery_status = 'leased'
                   AND lease_expires_at_epoch_ms <= CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)
                   AND tenant_scope_id = COALESCE(?, tenant_scope_id)",
            )
            .bind(scope_tenant)
            .execute(&pool)
            .await
            .map_err(mysql_error)?;
            usize::try_from(result.rows_affected()).map_err(|_| {
                OutboxStorageError::Conflict("recovery row count exceeds usize".into())
            })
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
        let worker_id = worker_id.to_string();
        let reason = reason.to_string();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = 'indeterminate', indeterminate_reason = ?
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                   AND delivery_status = 'leased' AND lease_owner = ? AND lease_token = ?
                   AND lease_expires_at_epoch_ms > CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
            )
            .bind(&reason)
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(mysql_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(mysql_error)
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
        let worker_id = worker_id.to_string();
        let resolved = status_text(resolved).to_string();
        let scope_tenant = scope_key(self.scope);
        Box::pin(async move {
            let mut tx = pool.begin().await.map_err(mysql_error)?;
            let actual_token = lock_record_token(&mut tx, id, scope_tenant)
                .await?
                .ok_or(OutboxStorageError::NotFound(id))?;
            let updated = sqlx::query(
                "UPDATE platform_outbox
                 SET delivery_status = ?,
                     published_at_epoch_ms = CASE WHEN ? = 'published' THEN CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) ELSE NULL END,
                     available_at_epoch_ms = CASE WHEN ? = 'retrying' THEN CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED) ELSE available_at_epoch_ms END,
                     lease_owner = NULL, lease_token = NULL, lease_expires_at_epoch_ms = NULL
                 WHERE id = ? AND tenant_scope_id = COALESCE(?, tenant_scope_id)
                   AND delivery_status = 'indeterminate' AND lease_owner = ? AND lease_token = ?
                   AND lease_expires_at_epoch_ms > CAST(TIMESTAMPDIFF(MICROSECOND, '1970-01-01 00:00:00', UTC_TIMESTAMP(6)) DIV 1000 AS SIGNED)",
            )
            .bind(&resolved)
            .bind(&resolved)
            .bind(&resolved)
            .bind(id)
            .bind(scope_tenant)
            .bind(&worker_id)
            .bind(lease_token)
            .execute(&mut *tx)
            .await
            .map_err(mysql_error)?;
            if updated.rows_affected() != 1 {
                return Err(fenced_error(&worker_id, lease_token, actual_token));
            }
            tx.commit().await.map_err(mysql_error)
        })
    }
}
