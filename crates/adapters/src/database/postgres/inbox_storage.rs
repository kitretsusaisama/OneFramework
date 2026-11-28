//! PostgreSQL durable inbox. The inbox marker, domain mutation, and outbox
//! append must use this transaction; a handler failure rolls all of them back.

use kernel::digest::content::ContentDigest;
use platform_services::events::{ConsumerOutcome, InboxError};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::future::Future;
use std::pin::Pin;
use uuid::Uuid;

use crate::database::outbox_scope::OutboxAccessScope;

#[derive(Clone)]
pub struct PgInboxStorage {
    pool: PgPool,
    scope: OutboxAccessScope,
}

impl PgInboxStorage {
    pub fn new(pool: PgPool, scope: OutboxAccessScope) -> Result<Self, InboxError> {
        if matches!(scope, OutboxAccessScope::Tenant(id) if id.is_nil()) {
            return Err(InboxError::InvalidRequest(
                "nil UUID is not a tenant scope".into(),
            ));
        }
        Ok(Self { pool, scope })
    }

    /// Process one event atomically. The callback receives the same SQL
    /// connection used for the inbox marker; callers may mutate domain rows and
    /// append outbox rows through `PgOutboxStorage::enqueue_batch_in_transaction`.
    pub async fn execute_once<F>(
        &self,
        consumer_id: &str,
        tenant_id: Option<Uuid>,
        event_id: Uuid,
        schema_id: &str,
        payload_bytes: &[u8],
        handler: F,
    ) -> Result<(ConsumerOutcome, Option<serde_json::Value>), InboxError>
    where
        F: for<'a> FnOnce(
                &'a mut Transaction<'_, Postgres>,
            ) -> Pin<
                Box<dyn Future<Output = Result<Option<serde_json::Value>, InboxError>> + Send + 'a>,
            > + Send
            + 'static,
    {
        validate_request(consumer_id, schema_id)?;
        self.validate_scope(tenant_id)?;
        let digest = ContentDigest::of_bytes(payload_bytes);
        let tenant_scope_id = tenant_id.unwrap_or_else(Uuid::nil);
        let mut tx = self.pool.begin().await.map_err(pg_error)?;
        self.set_tenant_context(&mut tx, tenant_id).await?;

        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO platform_inbox\n             (tenant_id, tenant_scope_id, consumer_id, event_id, schema_id, payload_digest, status, response_payload, created_at_epoch_ms, processed_at_epoch_ms)\n             VALUES ($1, $2, $3, $4, $5, $6, 'processing', NULL, floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint, NULL)\n             ON CONFLICT (tenant_scope_id, consumer_id, event_id) DO NOTHING\n             RETURNING event_id",
        )
        .bind(tenant_id)
        .bind(tenant_scope_id)
        .bind(consumer_id)
        .bind(event_id)
        .bind(schema_id)
        .bind(digest.as_bytes().as_slice())
        .fetch_optional(&mut *tx)
        .await
        .map_err(pg_error)?;

        if inserted.is_none() {
            let row = sqlx::query(
                "SELECT schema_id, payload_digest, status, response_payload\n                 FROM platform_inbox\n                 WHERE tenant_scope_id = $1 AND consumer_id = $2 AND event_id = $3\n                 FOR UPDATE",
            )
            .bind(tenant_scope_id)
            .bind(consumer_id)
            .bind(event_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg_error)?
            .ok_or_else(|| InboxError::Persistence("unique inbox conflict row disappeared".into()))?;
            let recorded_schema: String = row.try_get("schema_id").map_err(pg_error)?;
            let recorded_digest: Vec<u8> = row.try_get("payload_digest").map_err(pg_error)?;
            let status: String = row.try_get("status").map_err(pg_error)?;
            let response: Option<serde_json::Value> =
                row.try_get("response_payload").map_err(pg_error)?;
            let recorded_hex = hex_bytes(&recorded_digest);
            if recorded_digest.as_slice() != digest.as_bytes().as_slice()
                || recorded_schema != schema_id
            {
                tx.rollback().await.map_err(pg_error)?;
                return Err(InboxError::ConflictingDuplicate {
                    consumer_name: consumer_id.to_string(),
                    event_id,
                    recorded_digest: format!("{}; schema={recorded_schema}", recorded_hex),
                    incoming_digest: format!("{}; schema={schema_id}", digest.to_hex()),
                });
            }
            if status != "processed" {
                tx.rollback().await.map_err(pg_error)?;
                return Err(InboxError::Persistence(format!(
                    "inbox row for event {event_id} is in non-terminal state '{status}'"
                )));
            }
            tx.rollback().await.map_err(pg_error)?;
            return Ok((ConsumerOutcome::SkippedDuplicate, response));
        }

        let response = match handler(&mut tx).await {
            Ok(response) => response,
            Err(handler_error) => {
                if let Err(rollback_error) = tx.rollback().await {
                    return Err(InboxError::Persistence(format!(
                        "handler failed ({handler_error}); transaction rollback also failed: {rollback_error}"
                    )));
                }
                return Err(handler_error);
            }
        };
        let finalized = match sqlx::query(
            "UPDATE platform_inbox\n             SET status = 'processed', response_payload = $1,\n                 processed_at_epoch_ms = floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint\n             WHERE tenant_scope_id = $2 AND consumer_id = $3 AND event_id = $4 AND status = 'processing'",
        )
        .bind(&response)
        .bind(tenant_scope_id)
        .bind(consumer_id)
        .bind(event_id)
        .execute(&mut *tx)
        .await {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                let mapped = pg_error(error);
                if let Err(rollback_error) = tx.rollback().await {
                    return Err(InboxError::Persistence(format!(
                        "inbox finalization failed ({mapped}); transaction rollback also failed: {rollback_error}"
                    )));
                }
                return Err(mapped);
            }
        };
        if finalized != 1 {
            if let Err(rollback_error) = tx.rollback().await {
                return Err(InboxError::Persistence(format!(
                    "inbox finalization affected {finalized} rows; rollback failed: {rollback_error}"
                )));
            }
            return Err(InboxError::Persistence(format!(
                "inbox finalization affected {finalized} rows; expected exactly one"
            )));
        }
        tx.commit().await.map_err(pg_error)?;
        Ok((ConsumerOutcome::Processed, response))
    }

    /// Process an event while advancing a durable per-consumer aggregate cursor.
    ///
    /// The inbox uniqueness marker, ordered cursor lock/update, domain mutation,
    /// and any transactional outbox append all share the same PostgreSQL
    /// transaction. Sequence numbers are strictly contiguous and start at one.
    /// A gap or stale sequence rolls back the inbox insert and never runs the
    /// handler. Identical already-processed deliveries are returned by the
    /// ordinary inbox deduplication path before the sequence cursor is touched.
    pub async fn execute_once_ordered<F>(
        &self,
        consumer_id: &str,
        tenant_id: Option<Uuid>,
        event_id: Uuid,
        schema_id: &str,
        payload_bytes: &[u8],
        aggregate_type: &str,
        aggregate_id: &str,
        event_sequence: u64,
        handler: F,
    ) -> Result<(ConsumerOutcome, Option<serde_json::Value>), InboxError>
    where
        F: for<'a> FnOnce(
                &'a mut Transaction<'_, Postgres>,
            ) -> Pin<
                Box<dyn Future<Output = Result<Option<serde_json::Value>, InboxError>> + Send + 'a>,
            > + Send
            + 'static,
    {
        validate_ordered_request(aggregate_type, aggregate_id, event_sequence)?;
        // The inbox event identity must bind ordering metadata as well as the
        // payload. Otherwise a duplicate event UUID with identical payload but
        // a different aggregate or sequence could be accepted as a duplicate.
        let ordered_digest_payload =
            ordered_identity_digest(aggregate_type, aggregate_id, event_sequence, payload_bytes);
        let consumer_key = consumer_id.to_owned();
        let aggregate_type_key = aggregate_type.to_owned();
        let aggregate_id_key = aggregate_id.to_owned();
        self.execute_once(
            consumer_id,
            tenant_id,
            event_id,
            schema_id,
            &ordered_digest_payload,
            move |tx| {
                Box::pin(async move {
                    let tenant_scope_id = tenant_id.unwrap_or_else(Uuid::nil);
                    sqlx::query(
                        "INSERT INTO platform_inbox_aggregate_cursors
                         (tenant_id, tenant_scope_id, consumer_id, aggregate_type, aggregate_id, last_sequence, updated_at_epoch_ms)
                         VALUES ($1,$2,$3,$4,$5,0,floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)
                         ON CONFLICT (tenant_scope_id, consumer_id, aggregate_type, aggregate_id) DO NOTHING",
                    )
                    .bind(tenant_id)
                    .bind(tenant_scope_id)
                    .bind(&consumer_key)
                    .bind(&aggregate_type_key)
                    .bind(&aggregate_id_key)
                    .execute(&mut **tx)
                    .await
                    .map_err(pg_error)?;

                    let last_sequence: i64 = sqlx::query_scalar(
                        "SELECT last_sequence FROM platform_inbox_aggregate_cursors
                         WHERE tenant_scope_id=$1 AND consumer_id=$2 AND aggregate_type=$3 AND aggregate_id=$4
                         FOR UPDATE",
                    )
                    .bind(tenant_scope_id)
                    .bind(&consumer_key)
                    .bind(&aggregate_type_key)
                    .bind(&aggregate_id_key)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(pg_error)?;
                    let expected_sequence = u64::try_from(last_sequence)
                        .ok()
                        .and_then(|value| value.checked_add(1))
                        .ok_or_else(|| InboxError::Persistence("aggregate inbox sequence exhausted or corrupt".into()))?;
                    if event_sequence != expected_sequence {
                        return Err(InboxError::SequenceViolation {
                            consumer_name: consumer_key.clone(),
                            aggregate_type: aggregate_type_key.clone(),
                            aggregate_id: aggregate_id_key.clone(),
                            expected_sequence,
                            received_sequence: event_sequence,
                        });
                    }

                    let response = handler(tx).await?;
                    let updated = sqlx::query(
                        "UPDATE platform_inbox_aggregate_cursors
                         SET last_sequence=$1, updated_at_epoch_ms=floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint
                         WHERE tenant_scope_id=$2 AND consumer_id=$3 AND aggregate_type=$4 AND aggregate_id=$5 AND last_sequence=$6",
                    )
                    .bind(i64::try_from(event_sequence).map_err(|_| InboxError::InvalidRequest("aggregate event sequence exceeds PostgreSQL BIGINT".into()))?)
                    .bind(tenant_scope_id)
                    .bind(&consumer_key)
                    .bind(&aggregate_type_key)
                    .bind(&aggregate_id_key)
                    .bind(last_sequence)
                    .execute(&mut **tx)
                    .await
                    .map_err(pg_error)?
                    .rows_affected();
                    if updated != 1 {
                        return Err(InboxError::Persistence("aggregate inbox cursor lost its locked predecessor".into()));
                    }
                    Ok(response)
                })
            },
        )
        .await
    }

    fn validate_scope(&self, tenant_id: Option<Uuid>) -> Result<(), InboxError> {
        match self.scope {
            OutboxAccessScope::Platform => Ok(()),
            OutboxAccessScope::Tenant(expected) if tenant_id == Some(expected) => Ok(()),
            OutboxAccessScope::Tenant(_) => Err(InboxError::InvalidRequest(
                "event tenant does not match inbox adapter scope".into(),
            )),
        }
    }

    async fn set_tenant_context(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        tenant_id: Option<Uuid>,
    ) -> Result<(), InboxError> {
        let tenant = match self.scope {
            OutboxAccessScope::Platform => return Ok(()),
            OutboxAccessScope::Tenant(expected) => {
                if tenant_id != Some(expected) {
                    return Err(InboxError::InvalidRequest("tenant scope mismatch".into()));
                }
                expected
            }
        };
        let current: Option<Uuid> = sqlx::query_scalar(
            "SELECT NULLIF(current_setting('kelson.tenant_id', true), '')::uuid",
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(pg_error)?;
        if current.map(|value| value != tenant).unwrap_or(false) {
            return Err(InboxError::InvalidRequest(
                "transaction tenant context mismatch".into(),
            ));
        }
        let _: String = sqlx::query_scalar("SELECT set_config('kelson.tenant_id', $1, true)")
            .bind(tenant.to_string())
            .fetch_one(&mut **tx)
            .await
            .map_err(pg_error)?;
        Ok(())
    }
}

fn validate_request(consumer_id: &str, schema_id: &str) -> Result<(), InboxError> {
    if consumer_id.trim().is_empty() || consumer_id.len() > 255 {
        return Err(InboxError::InvalidRequest(
            "consumer_id must contain 1..=255 UTF-8 bytes".into(),
        ));
    }
    if schema_id.trim().is_empty() || schema_id.len() > 255 {
        return Err(InboxError::InvalidRequest(
            "schema_id must contain 1..=255 UTF-8 bytes".into(),
        ));
    }
    Ok(())
}

fn pg_error(error: sqlx::Error) -> InboxError {
    InboxError::Persistence(format!("PostgreSQL inbox operation failed: {error}"))
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Domain-separated digest material for an ordered inbox event. Length-prefix
/// both string fields so embedded delimiters cannot create ambiguous identities.
fn ordered_identity_digest(
    aggregate_type: &str,
    aggregate_id: &str,
    event_sequence: u64,
    payload_bytes: &[u8],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"kelson.ordered-inbox.identity.v1\0");
    hasher.update((aggregate_type.len() as u64).to_be_bytes());
    hasher.update(aggregate_type.as_bytes());
    hasher.update((aggregate_id.len() as u64).to_be_bytes());
    hasher.update(aggregate_id.as_bytes());
    hasher.update(event_sequence.to_be_bytes());
    hasher.update((payload_bytes.len() as u64).to_be_bytes());
    hasher.update(payload_bytes);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

fn validate_ordered_request(
    aggregate_type: &str,
    aggregate_id: &str,
    event_sequence: u64,
) -> Result<(), InboxError> {
    if aggregate_type.trim().is_empty()
        || aggregate_type.len() > 128
        || aggregate_id.trim().is_empty()
        || aggregate_id.len() > 128
        || event_sequence == 0
        || event_sequence > i64::MAX as u64
    {
        return Err(InboxError::InvalidRequest("ordered inbox requires non-empty aggregate identity (<=128 bytes) and a sequence in 1..=i64::MAX".into()));
    }
    Ok(())
}
