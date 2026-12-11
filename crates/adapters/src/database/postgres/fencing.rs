//! PostgreSQL durable fencing authority and protected-resource fence checks.
//!
//! The counter row is also the authoritative lease row. Allocation, renewal,
//! release and protected-resource validation all serialize on this row using
//! PostgreSQL's clock. Resource validation holds a shared row lock until the
//! caller commits its domain mutation, preventing a successor from being
//! issued while an already-authorized mutation is still in flight.

use crate::coordination::fencing::{
    validate_component, CoordinationScope, FencingToken, FencingTokenAuthority,
};
use sqlx::{PgPool, Postgres, Transaction};
use std::time::Duration;

#[derive(Clone)]
pub struct PgFencingAuthority {
    pool: PgPool,
}

impl PgFencingAuthority {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    fn ttl_millis(ttl: Duration) -> Result<i64, String> {
        let millis = ttl.as_millis();
        if millis == 0 {
            return Err("fencing lease TTL must be at least one millisecond".into());
        }
        i64::try_from(millis)
            .map_err(|_| "fencing lease TTL exceeds PostgreSQL interval range".into())
    }

    async fn set_tenant_context(
        tx: &mut Transaction<'_, Postgres>,
        scope: &CoordinationScope,
    ) -> Result<(), String> {
        if let CoordinationScope::Tenant(tenant_id) = scope {
            let parsed = uuid::Uuid::parse_str(tenant_id)
                .map_err(|_| "PostgreSQL tenant fencing scope must be a tenant UUID".to_string())?;
            if tenant_id != &parsed.to_string() {
                return Err(
                    "PostgreSQL tenant fencing scope must use canonical lowercase UUID form".into(),
                );
            }
            sqlx::query_scalar::<_, String>("SELECT set_config('kelson.tenant_id', $1, true)")
                .bind(parsed.to_string())
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| format!("set PostgreSQL fencing tenant context: {e}"))?;
        }
        Ok(())
    }

    pub async fn allocate_in_transaction(
        tx: &mut Transaction<'_, Postgres>,
        scope: &CoordinationScope,
        lock_id: &str,
        ttl: Duration,
    ) -> Result<Option<FencingToken>, String> {
        let namespace = scope.authority_namespace(lock_id)?;
        let ttl_ms = Self::ttl_millis(ttl)?;
        Self::verify_scope_context(tx, scope).await?;

        // A conflict on a still-live lease returns no row and therefore no
        // authority. An expired lease is atomically advanced to a new epoch.
        let epoch: Option<i64> = sqlx::query_scalar(
            r#"INSERT INTO eghil_coordination_fence_counters
                   (namespace, last_epoch, lease_expires_at)
               VALUES ($1, 1, clock_timestamp() + ($2::bigint * INTERVAL '1 millisecond'))
               ON CONFLICT (namespace) DO UPDATE
                 SET last_epoch = eghil_coordination_fence_counters.last_epoch + 1,
                     lease_expires_at = EXCLUDED.lease_expires_at
               WHERE eghil_coordination_fence_counters.lease_expires_at <= clock_timestamp()
               RETURNING last_epoch"#,
        )
        .bind(&namespace)
        .bind(ttl_ms)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| format!("allocate PostgreSQL fencing lease: {e}"))?;

        epoch
            .map(|value| {
                let value = u64::try_from(value)
                    .map_err(|_| "invalid PostgreSQL fence epoch".to_string())?;
                FencingToken::new(value)
            })
            .transpose()
    }

    pub async fn renew_in_transaction(
        tx: &mut Transaction<'_, Postgres>,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
        ttl: Duration,
    ) -> Result<bool, String> {
        let namespace = scope.authority_namespace(lock_id)?;
        let ttl_ms = Self::ttl_millis(ttl)?;
        let epoch = i64::try_from(token.epoch())
            .map_err(|_| "fencing token exceeds PostgreSQL BIGINT range".to_string())?;
        Self::verify_scope_context(tx, scope).await?;
        let result = sqlx::query(
            r#"UPDATE eghil_coordination_fence_counters
               SET lease_expires_at = clock_timestamp() + ($3::bigint * INTERVAL '1 millisecond')
               WHERE namespace = $1 AND last_epoch = $2
                 AND lease_expires_at > clock_timestamp()"#,
        )
        .bind(&namespace)
        .bind(epoch)
        .bind(ttl_ms)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("renew PostgreSQL fencing lease: {e}"))?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn release_in_transaction(
        tx: &mut Transaction<'_, Postgres>,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
    ) -> Result<bool, String> {
        let namespace = scope.authority_namespace(lock_id)?;
        let epoch = i64::try_from(token.epoch())
            .map_err(|_| "fencing token exceeds PostgreSQL BIGINT range".to_string())?;
        Self::verify_scope_context(tx, scope).await?;
        let result = sqlx::query(
            r#"UPDATE eghil_coordination_fence_counters
               SET lease_expires_at = clock_timestamp()
               WHERE namespace = $1 AND last_epoch = $2
                 AND lease_expires_at > clock_timestamp()"#,
        )
        .bind(&namespace)
        .bind(epoch)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("release PostgreSQL fencing lease: {e}"))?;
        Ok(result.rows_affected() == 1)
    }

    /// Call inside the SAME transaction as the protected domain mutation.
    /// Equal epochs are allowed for repeated writes by one live lease. The
    /// authority row is locked until COMMIT, so allocation cannot pass an
    /// already-authorized domain transaction.
    pub async fn check_and_advance_resource_fence(
        tx: &mut Transaction<'_, Postgres>,
        scope: &CoordinationScope,
        lock_id: &str,
        resource_key: &str,
        token: FencingToken,
    ) -> Result<(), String> {
        let authority_namespace = scope.authority_namespace(lock_id)?;
        let resource_scope = scope.namespace()?;
        Self::verify_scope_context(tx, scope).await?;
        validate_component("fenced resource key", resource_key, 512)?;
        let epoch = i64::try_from(token.epoch())
            .map_err(|_| "fencing token exceeds PostgreSQL BIGINT range".to_string())?;

        let (current_epoch, lease_live): (i64, bool) = sqlx::query_as(
            "SELECT last_epoch, lease_expires_at > clock_timestamp() FROM eghil_coordination_fence_counters WHERE namespace = $1 FOR SHARE",
        )
        .bind(&authority_namespace)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("lock and validate PostgreSQL fencing lease: {e}"))?;
        if current_epoch != epoch || !lease_live {
            return Err(format!(
                "stale or expired fencing token rejected: authority epoch {current_epoch}, offered {epoch}, live={lease_live}"
            ));
        }

        let accepted: Option<i64> = sqlx::query_scalar(
            r#"INSERT INTO eghil_resource_fences(scope, resource_key, last_epoch, updated_at)
               VALUES ($1, $2, $3, clock_timestamp())
               ON CONFLICT (scope, resource_key) DO UPDATE
                 SET last_epoch = EXCLUDED.last_epoch, updated_at = clock_timestamp()
                 WHERE eghil_resource_fences.last_epoch <= EXCLUDED.last_epoch
               RETURNING last_epoch"#,
        )
        .bind(&resource_scope)
        .bind(resource_key)
        .bind(epoch)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| format!("check PostgreSQL resource fence: {e}"))?;
        if accepted == Some(epoch) {
            Ok(())
        } else {
            Err("stale fencing token rejected by protected resource".to_string())
        }
    }

    async fn verify_scope_context(
        tx: &mut Transaction<'_, Postgres>,
        scope: &CoordinationScope,
    ) -> Result<(), String> {
        match scope {
            CoordinationScope::Platform => {
                let role: String = sqlx::query_scalar("SELECT current_user")
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|e| format!("read PostgreSQL fencing role: {e}"))?;
                if role != "eghil_platform" {
                    return Err(
                        "platform fencing requires the eghil_platform database role".into(),
                    );
                }
            }
            CoordinationScope::Tenant(tenant_id) => {
                let parsed = uuid::Uuid::parse_str(tenant_id).map_err(|_| {
                    "PostgreSQL tenant fencing scope must be a tenant UUID".to_string()
                })?;
                if tenant_id != &parsed.to_string() {
                    return Err(
                        "PostgreSQL tenant fencing scope must use canonical lowercase UUID form"
                            .into(),
                    );
                }
                let current: Option<String> = sqlx::query_scalar(
                    "SELECT NULLIF(current_setting('kelson.tenant_id', true), '')",
                )
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| format!("read PostgreSQL transaction tenant context: {e}"))?;
                let expected = parsed.to_string();
                if current.as_deref() != Some(expected.as_str()) {
                    return Err(
                        "PostgreSQL fencing transaction tenant context is absent or mismatched"
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }
}

impl FencingTokenAuthority for PgFencingAuthority {
    async fn allocate(
        &self,
        scope: &CoordinationScope,
        lock_id: &str,
        ttl: Duration,
    ) -> Result<Option<FencingToken>, String> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| format!("begin PostgreSQL fence transaction: {e}"))?;
        Self::set_tenant_context(&mut tx, scope).await?;
        let token = Self::allocate_in_transaction(&mut tx, scope, lock_id, ttl).await?;
        tx.commit()
            .await
            .map_err(|e| format!("commit PostgreSQL fence lease: {e}"))?;
        Ok(token)
    }

    async fn renew(
        &self,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
        ttl: Duration,
    ) -> Result<bool, String> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| format!("begin PostgreSQL fence renewal: {e}"))?;
        Self::set_tenant_context(&mut tx, scope).await?;
        let renewed = Self::renew_in_transaction(&mut tx, scope, lock_id, token, ttl).await?;
        tx.commit()
            .await
            .map_err(|e| format!("commit PostgreSQL fence renewal: {e}"))?;
        Ok(renewed)
    }

    async fn release(
        &self,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
    ) -> Result<bool, String> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| format!("begin PostgreSQL fence release: {e}"))?;
        Self::set_tenant_context(&mut tx, scope).await?;
        let released = Self::release_in_transaction(&mut tx, scope, lock_id, token).await?;
        tx.commit()
            .await
            .map_err(|e| format!("commit PostgreSQL fence release: {e}"))?;
        Ok(released)
    }
}
