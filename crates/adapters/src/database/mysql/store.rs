//! Transactional execution-level idempotency on MySQL 8 (KF11).
//!
//! Tenant scope is explicit in every lookup and mutation. The backend locks
//! and completes an acquired reservation in the same transaction as domain,
//! audit and outbox writes.

use super::tenant_pool::MySqlTenantPoolRegistry;
use eghil_context::ExecutionContext;
use eghil_execution::ports::{ClaimOutcome, IdempotencyClaim, IdempotencyKey, IdempotencyPort};
use eghil_execution::BoxFuture;
use eghil_foundation::{AppError, OperationId, SecurityPlane, TenantId};
use serde_json::Value;
use sqlx::mysql::MySqlPool;
use uuid::Uuid;

// Wide `sqlx::query_as` row tuple, named because it is longer than the query
// that produces it and clippy refuses to let it appear inline.
type IdempotencyReserveRow = (String, String, Option<Value>, Option<Uuid>, i64);

// Wide `sqlx::query_as` row tuple, named because it is longer than the query
// that produces it and clippy refuses to let it appear inline.

const RESERVATION_LEASE_SECONDS: i64 = 120;
const PLATFORM_TENANT_SCOPE: Uuid = Uuid::nil();

pub struct MySqlIdempotency {
    /// Platform/control-plane pool. It is used only for platform executions.
    pool: MySqlPool,
    /// Tenant execution claims are stored in the tenant's own isolated schema,
    /// on the same database surface used by `MySqlBackend`.
    tenant_pools: Option<MySqlTenantPoolRegistry>,
}

impl MySqlIdempotency {
    pub fn new(pool: MySqlPool) -> Self {
        Self {
            pool,
            tenant_pools: None,
        }
    }

    pub fn with_tenant_pools(pool: MySqlPool, tenant_pools: MySqlTenantPoolRegistry) -> Self {
        Self {
            pool,
            tenant_pools: Some(tenant_pools),
        }
    }
}

fn tenant_scope(tenant: Option<TenantId>) -> Uuid {
    tenant
        .map(|value| *value.as_uuid())
        .unwrap_or(PLATFORM_TENANT_SCOPE)
}

fn verified_tenant(ctx: &ExecutionContext) -> Result<Option<TenantId>, AppError> {
    match ctx.plane {
        SecurityPlane::Tenant => Ok(Some(ctx.ensure_verified_tenant()?)),
        SecurityPlane::Platform if ctx.tenant_id().is_none() => Ok(None),
        _ => Err(AppError::denied(
            "MySQL idempotency scope does not match its verified security plane",
        )),
    }
}

impl IdempotencyPort for MySqlIdempotency {
    fn reserve<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        operation: &'a OperationId,
        key: &'a IdempotencyKey,
        payload_hash: &'a str,
    ) -> BoxFuture<'a, Result<ClaimOutcome, AppError>> {
        Box::pin(async move {
            let tenant = verified_tenant(ctx)?;
            let scope = tenant_scope(tenant);
            let token = Uuid::now_v7();
            let mut conn = match tenant {
                Some(_) => {
                    self.tenant_pools
                        .as_ref()
                        .ok_or_else(|| {
                            AppError::denied(
                        "tenant idempotency requires the authenticated tenant pool registry",
                    )
                        })?
                        .acquire_for_execution(ctx)
                        .await?
                }
                None => self.pool.acquire().await.map_err(|error| {
                    AppError::persistence(format!("MySQL platform idempotency connection: {error}"))
                })?,
            };
            let mut tx: sqlx::Transaction<'_, sqlx::MySql> =
                sqlx::Transaction::begin(&mut *conn, None)
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!("MySQL idempotency reserve begin: {error}"))
                    })?;

            sqlx::query(
                r"INSERT INTO idempotency_keys
                    (id, tenant_id, tenant_scope, operation, `key`, payload_hash, result,
                     status, claim_token, lease_expires_at, created_at)
                  VALUES (?, ?, ?, ?, ?, ?, NULL, 'reserved', ?,
                          DATE_ADD(NOW(6), INTERVAL ? SECOND), NOW(6))
                  ON DUPLICATE KEY UPDATE id = id",
            )
            .bind(Uuid::now_v7())
            .bind(tenant.map(|value| *value.as_uuid()))
            .bind(scope)
            .bind(operation.as_str())
            .bind(&key.0)
            .bind(payload_hash)
            .bind(token)
            .bind(RESERVATION_LEASE_SECONDS)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                AppError::persistence(format!("MySQL idempotency reserve insert: {error}"))
            })?;

            let row: Option<IdempotencyReserveRow> = sqlx::query_as(
                r"SELECT payload_hash, status, result, claim_token,
                          CAST(COALESCE(lease_expires_at > NOW(6), 0) AS SIGNED) AS lease_live
                   FROM idempotency_keys
                   WHERE tenant_scope = ? AND operation = ? AND `key` = ?
                   FOR UPDATE",
            )
            .bind(scope)
            .bind(operation.as_str())
            .bind(&key.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| {
                AppError::persistence(format!("MySQL idempotency reserve lock: {error}"))
            })?;

            let outcome = match row {
                None => {
                    return Err(AppError::persistence(
                        "MySQL idempotency reservation row disappeared after insert/lock",
                    ));
                }
                Some((stored_hash, _status, _result, _owner, _lease_live))
                    if stored_hash != payload_hash =>
                {
                    ClaimOutcome::HashConflict
                }
                Some((_stored_hash, status, Some(result), _, _)) if status == "completed" => {
                    ClaimOutcome::Replay(result)
                }
                Some((_stored_hash, status, None, Some(owner), lease_live))
                    if status == "reserved" && owner != token && lease_live != 0 =>
                {
                    ClaimOutcome::InProgress
                }
                Some((_stored_hash, status, None, Some(owner), _))
                    if status == "reserved" && owner == token =>
                {
                    ClaimOutcome::Acquired(IdempotencyClaim {
                        tenant_id: tenant,
                        operation: operation.clone(),
                        key: key.clone(),
                        payload_hash: payload_hash.to_owned(),
                        token,
                    })
                }
                Some((_stored_hash, status, None, _, _)) if status == "reserved" => {
                    sqlx::query(
                        r"UPDATE idempotency_keys
                          SET claim_token = ?,
                              lease_expires_at = DATE_ADD(NOW(6), INTERVAL ? SECOND)
                          WHERE tenant_scope = ? AND operation = ? AND `key` = ?
                            AND status = 'reserved'",
                    )
                    .bind(token)
                    .bind(RESERVATION_LEASE_SECONDS)
                    .bind(scope)
                    .bind(operation.as_str())
                    .bind(&key.0)
                    .execute(&mut *tx)
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!(
                            "MySQL idempotency reservation reclaim: {error}"
                        ))
                    })?;
                    ClaimOutcome::Acquired(IdempotencyClaim {
                        tenant_id: tenant,
                        operation: operation.clone(),
                        key: key.clone(),
                        payload_hash: payload_hash.to_owned(),
                        token,
                    })
                }
                Some(_) => {
                    return Err(AppError::persistence(
                        "MySQL idempotency reservation has an unsupported state",
                    ));
                }
            };

            tx.commit().await.map_err(|error| {
                AppError::persistence(format!("MySQL idempotency reserve commit: {error}"))
            })?;
            Ok(outcome)
        })
    }

    fn complete<'a>(
        &'a self,
        _claim: &'a IdempotencyClaim,
        _result: &'a Value,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            Err(AppError::denied(
                "MySQL idempotency completion is only permitted inside the execution transaction",
            ))
        })
    }

    fn abandon<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        claim: &'a IdempotencyClaim,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let tenant = verified_tenant(ctx)?;
            if tenant != claim.tenant_id {
                return Err(AppError::denied(
                    "MySQL idempotency abandon tenant does not match the claim",
                ));
            }
            let mut conn = match tenant {
                Some(_) => {
                    self.tenant_pools
                        .as_ref()
                        .ok_or_else(|| {
                            AppError::denied(
                            "tenant idempotency requires the authenticated tenant pool registry",
                        )
                        })?
                        .acquire_for_execution(ctx)
                        .await?
                }
                None => self.pool.acquire().await.map_err(|error| {
                    AppError::persistence(format!(
                        "MySQL platform idempotency abandon connection: {error}"
                    ))
                })?,
            };
            let mut tx: sqlx::Transaction<'_, sqlx::MySql> =
                sqlx::Transaction::begin(&mut *conn, None)
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!("MySQL idempotency abandon begin: {error}"))
                    })?;
            sqlx::query(
                "DELETE FROM idempotency_keys WHERE tenant_scope = ? AND operation = ? AND `key` = ? AND payload_hash = ? AND claim_token = ? AND status = 'reserved'",
            )
            .bind(tenant_scope(tenant))
            .bind(claim.operation.as_str())
            .bind(&claim.key.0)
            .bind(&claim.payload_hash)
            .bind(claim.token)
            .execute(&mut *tx)
            .await
            .map_err(|error| AppError::persistence(format!("MySQL idempotency abandon delete: {error}")))?;
            tx.commit().await.map_err(|error| {
                AppError::persistence(format!("MySQL idempotency abandon commit: {error}"))
            })?;
            Ok(())
        })
    }
}



