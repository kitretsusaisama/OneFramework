//! MySQL durable fencing authority and protected-resource fence checks.
//!
//! InnoDB stores both the monotonic generation and its authoritative lease
//! expiry. Every resource mutation locks the authority row until its domain
//! transaction commits. This prevents a successor allocation from racing an
//! already-authorized protected write.

use crate::coordination::fencing::{
    validate_component, CoordinationScope, FencingToken, FencingTokenAuthority,
};
use sqlx::{MySql, MySqlPool, Transaction};
use std::time::Duration;

#[derive(Clone)]
pub struct MySqlFencingAuthority {
    pool: MySqlPool,
}

impl MySqlFencingAuthority {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }

    fn ttl_micros(ttl: Duration) -> Result<i64, String> {
        let micros = ttl.as_micros();
        if micros == 0 {
            return Err("fencing lease TTL must be at least one microsecond".into());
        }
        i64::try_from(micros).map_err(|_| "fencing lease TTL exceeds MySQL interval range".into())
    }

    pub async fn allocate_in_transaction(
        tx: &mut Transaction<'_, MySql>,
        scope: &CoordinationScope,
        lock_id: &str,
        ttl: Duration,
    ) -> Result<Option<FencingToken>, String> {
        let namespace = scope.authority_namespace(lock_id)?;
        let ttl_us = Self::ttl_micros(ttl)?;

        // INSERT IGNORE creates the first epoch or waits for a concurrent
        // allocator on the unique namespace key. The following FOR UPDATE
        // serializes expiry inspection and epoch advancement.
        let inserted = sqlx::query(
            r#"INSERT IGNORE INTO eghil_coordination_fence_counters
                   (namespace, last_epoch, lease_expires_at)
               VALUES (?, 1, DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND))"#,
        )
        .bind(&namespace)
        .bind(ttl_us)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("insert MySQL fencing lease: {e}"))?
        .rows_affected()
            == 1;

        let (mut epoch, lease_live): (u64, bool) = sqlx::query_as(
            "SELECT last_epoch, lease_expires_at > UTC_TIMESTAMP(6) FROM eghil_coordination_fence_counters WHERE namespace = ? FOR UPDATE",
        )
        .bind(&namespace)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("lock MySQL fencing lease row: {e}"))?;

        if !inserted {
            if lease_live {
                return Ok(None);
            }
            let updated = sqlx::query(
                r#"UPDATE eghil_coordination_fence_counters
                   SET last_epoch = last_epoch + 1,
                       lease_expires_at = DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND)
                   WHERE namespace = ? AND last_epoch = ?
                     AND lease_expires_at <= UTC_TIMESTAMP(6)"#,
            )
            .bind(ttl_us)
            .bind(&namespace)
            .bind(epoch)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("advance expired MySQL fencing lease: {e}"))?;
            if updated.rows_affected() != 1 {
                return Ok(None);
            }
            epoch = sqlx::query_scalar(
                "SELECT last_epoch FROM eghil_coordination_fence_counters WHERE namespace = ?",
            )
            .bind(&namespace)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| format!("read advanced MySQL fencing epoch: {e}"))?;
        }

        FencingToken::new(epoch).map(Some)
    }

    pub async fn renew_in_transaction(
        tx: &mut Transaction<'_, MySql>,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
        ttl: Duration,
    ) -> Result<bool, String> {
        let namespace = scope.authority_namespace(lock_id)?;
        let ttl_us = Self::ttl_micros(ttl)?;
        let result = sqlx::query(
            r#"UPDATE eghil_coordination_fence_counters
               SET lease_expires_at = DATE_ADD(UTC_TIMESTAMP(6), INTERVAL ? MICROSECOND)
               WHERE namespace = ? AND last_epoch = ?
                 AND lease_expires_at > UTC_TIMESTAMP(6)"#,
        )
        .bind(ttl_us)
        .bind(&namespace)
        .bind(token.epoch())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("renew MySQL fencing lease: {e}"))?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn release_in_transaction(
        tx: &mut Transaction<'_, MySql>,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
    ) -> Result<bool, String> {
        let namespace = scope.authority_namespace(lock_id)?;
        let result = sqlx::query(
            r#"UPDATE eghil_coordination_fence_counters
               SET lease_expires_at = UTC_TIMESTAMP(6)
               WHERE namespace = ? AND last_epoch = ?
                 AND lease_expires_at > UTC_TIMESTAMP(6)"#,
        )
        .bind(&namespace)
        .bind(token.epoch())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("release MySQL fencing lease: {e}"))?;
        Ok(result.rows_affected() == 1)
    }

    /// Call in the same transaction as the protected domain mutation. The
    /// authority row remains share-locked until COMMIT; a new allocation must
    /// wait. Equal tokens support repeated writes while the lease is live.
    pub async fn check_and_advance_resource_fence(
        tx: &mut Transaction<'_, MySql>,
        scope: &CoordinationScope,
        lock_id: &str,
        resource_key: &str,
        token: FencingToken,
    ) -> Result<(), String> {
        let authority_namespace = scope.authority_namespace(lock_id)?;
        let resource_scope = scope.namespace()?;
        validate_component("fenced resource key", resource_key, 512)?;

        let (current_epoch, lease_live): (u64, bool) = sqlx::query_as(
            "SELECT last_epoch, lease_expires_at > UTC_TIMESTAMP(6) FROM eghil_coordination_fence_counters WHERE namespace = ? FOR SHARE",
        )
        .bind(&authority_namespace)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("lock and validate MySQL fencing lease: {e}"))?;
        if current_epoch != token.epoch() || !lease_live {
            return Err(format!(
                "stale or expired fencing token rejected: authority epoch {current_epoch}, offered {}, live={lease_live}",
                token.epoch()
            ));
        }

        sqlx::query(
            r#"INSERT INTO eghil_resource_fences(scope, resource_key, last_epoch, updated_at)
               VALUES (?, ?, ?, UTC_TIMESTAMP(6))
               ON DUPLICATE KEY UPDATE last_epoch = GREATEST(last_epoch, VALUES(last_epoch)),
                 updated_at = IF(last_epoch <= VALUES(last_epoch), UTC_TIMESTAMP(6), updated_at)"#,
        )
        .bind(&resource_scope)
        .bind(resource_key)
        .bind(token.epoch())
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("advance MySQL resource fence: {e}"))?;
        let current: u64 = sqlx::query_scalar(
            "SELECT last_epoch FROM eghil_resource_fences WHERE scope = ? AND resource_key = ? FOR UPDATE",
        )
        .bind(&resource_scope)
        .bind(resource_key)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("read MySQL resource fence: {e}"))?;
        if current == token.epoch() {
            Ok(())
        } else {
            Err("stale fencing token rejected by protected resource".to_string())
        }
    }
}

impl FencingTokenAuthority for MySqlFencingAuthority {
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
            .map_err(|e| format!("begin MySQL fence transaction: {e}"))?;
        let token = Self::allocate_in_transaction(&mut tx, scope, lock_id, ttl).await?;
        tx.commit()
            .await
            .map_err(|e| format!("commit MySQL fence lease: {e}"))?;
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
            .map_err(|e| format!("begin MySQL fence renewal: {e}"))?;
        let renewed = Self::renew_in_transaction(&mut tx, scope, lock_id, token, ttl).await?;
        tx.commit()
            .await
            .map_err(|e| format!("commit MySQL fence renewal: {e}"))?;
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
            .map_err(|e| format!("begin MySQL fence release: {e}"))?;
        let released = Self::release_in_transaction(&mut tx, scope, lock_id, token).await?;
        tx.commit()
            .await
            .map_err(|e| format!("commit MySQL fence release: {e}"))?;
        Ok(released)
    }
}
