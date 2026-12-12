//! Transactional execution-level idempotency on PostgreSQL (KF11).
//!
//! Reservations are durable and fenced. The backend takes a `FOR UPDATE`
//! lock on the reservation row and writes the completed result in the same
//! transaction as domain state, audit and outbox records.

use eghil_context::ExecutionContext;
use eghil_execution::ports::{ClaimOutcome, IdempotencyClaim, IdempotencyKey, IdempotencyPort};
use eghil_execution::BoxFuture;
use eghil_foundation::{AppError, OperationId, SecurityPlane, TenantId};
use serde_json::Value;
use sqlx::postgres::PgPool;
use uuid::Uuid;

// The `sqlx::query_as` row tuple is named here: it is longer than the query it
// describes, and clippy refuses to let it appear inline.
type StoredEntityRow = (String, String, Option<Value>, Option<Uuid>, bool);

const RESERVATION_LEASE_SECONDS: i64 = 120;
const PLATFORM_TENANT_SCOPE: Uuid = Uuid::nil();

pub struct PgIdempotency {
    pool: PgPool,
}

impl PgIdempotency {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn tenant_scope(tenant: Option<TenantId>) -> Uuid {
    tenant
        .map(|value| *value.as_uuid())
        .unwrap_or(PLATFORM_TENANT_SCOPE)
}

async fn establish_execution_scope(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ctx: &ExecutionContext,
) -> Result<Option<TenantId>, AppError> {
    match ctx.plane {
        SecurityPlane::Tenant => {
            let tenant = ctx.ensure_verified_tenant()?;
            let db_tenant: Option<String> =
                sqlx::query_scalar("SELECT public.eghil_session_tenant()::text")
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!(
                            "idempotency tenant principal lookup: {error}"
                        ))
                    })?;
            let tenant_text = tenant.to_string();
            if db_tenant.as_deref() != Some(tenant_text.as_str()) {
                return Err(AppError::denied(
                    "authenticated database principal is not bound to the idempotency tenant",
                ));
            }
            sqlx::query("SELECT set_config('eghil.tenant_id', $1, true)")
                .bind(tenant.to_string())
                .execute(&mut **tx)
                .await
                .map_err(|error| {
                    AppError::persistence(format!("idempotency tenant scope: {error}"))
                })?;
            Ok(Some(tenant))
        }
        SecurityPlane::Platform if ctx.tenant_id().is_none() => {
            let database_role: String = sqlx::query_scalar("SELECT current_user::text")
                .fetch_one(&mut **tx)
                .await
                .map_err(|error| {
                    AppError::persistence(format!("idempotency platform role lookup: {error}"))
                })?;
            if database_role != "eghil_platform" {
                return Err(AppError::denied(
                    "platform idempotency requires the dedicated eghil_platform database role",
                ));
            }
            Ok(None)
        }
        _ => Err(AppError::denied(
            "idempotency execution scope does not match its verified security plane",
        )),
    }
}

impl IdempotencyPort for PgIdempotency {
    fn reserve<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        operation: &'a OperationId,
        key: &'a IdempotencyKey,
        payload_hash: &'a str,
    ) -> BoxFuture<'a, Result<ClaimOutcome, AppError>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|error| {
                AppError::persistence(format!("idempotency reserve begin: {error}"))
            })?;
            let tenant = establish_execution_scope(&mut tx, ctx).await?;
            let scope = tenant_scope(tenant);
            let token = Uuid::now_v7();

            sqlx::query(
                r"INSERT INTO idempotency_keys
                    (id, tenant_id, tenant_scope, operation, key, payload_hash, result,
                     status, claim_token, lease_expires_at, created_at)
                  VALUES ($1,$2,$3,$4,$5,$6,NULL,'reserved',$7,
                          now() + ($8::double precision * interval '1 second'),now())
                  ON CONFLICT (tenant_scope, operation, key) DO NOTHING",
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
                AppError::persistence(format!("idempotency reserve insert: {error}"))
            })?;

            let row: Option<StoredEntityRow> = sqlx::query_as(
                r"SELECT payload_hash, status, result, claim_token,
                          COALESCE(lease_expires_at > now(), false) AS lease_live
                   FROM idempotency_keys
                   WHERE tenant_scope = $1 AND operation = $2 AND key = $3
                   FOR UPDATE",
            )
            .bind(scope)
            .bind(operation.as_str())
            .bind(&key.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| AppError::persistence(format!("idempotency reserve lock: {error}")))?;

            let outcome = match row {
                None => {
                    return Err(AppError::persistence(
                        "idempotency reservation row disappeared after insert/lock",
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
                Some((_stored_hash, status, None, Some(owner), true))
                    if status == "reserved" && owner != token =>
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
                          SET claim_token = $1,
                              lease_expires_at = now() + ($2 * interval '1 second')
                          WHERE tenant_scope = $3 AND operation = $4 AND key = $5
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
                        AppError::persistence(format!("idempotency reservation reclaim: {error}"))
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
                        "idempotency reservation has an unsupported state",
                    ));
                }
            };

            tx.commit().await.map_err(|error| {
                AppError::persistence(format!("idempotency reserve commit: {error}"))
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
                "PostgreSQL idempotency completion is only permitted inside the execution transaction",
            ))
        })
    }

    fn abandon<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        claim: &'a IdempotencyClaim,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(|error| {
                AppError::persistence(format!("idempotency abandon begin: {error}"))
            })?;
            let tenant = establish_execution_scope(&mut tx, ctx).await?;
            if tenant != claim.tenant_id {
                return Err(AppError::denied(
                    "idempotency abandon tenant does not match the claim",
                ));
            }
            sqlx::query(
                "DELETE FROM idempotency_keys WHERE tenant_scope = $1 AND operation = $2 AND key = $3 AND payload_hash = $4 AND claim_token = $5 AND status = 'reserved'",
            )
            .bind(tenant_scope(tenant))
            .bind(claim.operation.as_str())
            .bind(&claim.key.0)
            .bind(&claim.payload_hash)
            .bind(claim.token)
            .execute(&mut *tx)
            .await
            .map_err(|error| AppError::persistence(format!("idempotency abandon delete: {error}")))?;
            tx.commit().await.map_err(|error| {
                AppError::persistence(format!("idempotency abandon commit: {error}"))
            })?;
            Ok(())
        })
    }
}

