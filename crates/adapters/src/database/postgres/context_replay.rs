//! Cluster-wide PostgreSQL replay protection for host execution-context attestations.
//!
//! The pool MUST authenticate as `kelson_platform` and point at the primary
//! database, not an asynchronously replicated read replica. The backing table
//! is global platform security state and intentionally has no tenant key.

use keel_context::{
    ContextReplayConsistency, ContextReplayFuture, ContextReplayGuard,
};
use keel_foundation::AppError;
use sqlx::postgres::PgPool;

#[derive(Clone)]
pub struct PgContextReplayGuard {
    pool: PgPool,
}

impl std::fmt::Debug for PgContextReplayGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgContextReplayGuard")
            .field("pool", &"[configured]")
            .finish()
    }
}

impl PgContextReplayGuard {
    /// Construct with the dedicated platform-role pool. A tenant-role pool is
    /// intentionally denied by the table's platform-only RLS policy.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Verify that this pool is connected as the dedicated platform role and
    /// that the replay table grants the required insert path. The probe runs in
    /// a transaction which is always rolled back, so startup qualification
    /// leaves no nonce behind. A normal application/tenant pool must not pass.
    pub async fn startup_check(&self) -> Result<(), AppError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|_| AppError::persistence("context replay startup transaction failed"))?;
        let session_role: String = sqlx::query_scalar("SELECT session_user")
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| AppError::persistence("context replay session role check failed"))?;
        let active_role: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| AppError::persistence("context replay active role check failed"))?;
        let in_recovery: bool = sqlx::query_scalar("SELECT pg_is_in_recovery()")
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| AppError::persistence("context replay primary-role check failed"))?;
        if session_role != "kelson_platform"
            || active_role != "kelson_platform"
            || in_recovery
        {
            let _ = tx.rollback().await;
            return Err(AppError::denied(
                "context replay pool must authenticate as kelson_platform on the writable primary",
            ));
        }

        let nonce = uuid::Uuid::new_v4().simple().to_string();
        // Seed an expired row, then exercise the exact conflict-update path
        // used by reserve_once. Testing only INSERT would miss a deployment
        // where UPDATE privilege or the RLS UPDATE policy had drifted.
        let seed = sqlx::query(
            "INSERT INTO keel_context_replay_nonces (issuer_id, nonce, expires_at) VALUES ('kelson-startup-check', $1, now() - interval '1 second')",
        )
        .bind(&nonce)
        .execute(&mut *tx)
        .await;
        let replay_update = if seed.is_ok() {
            Some(sqlx::query_scalar::<_, i32>(
                r#"INSERT INTO keel_context_replay_nonces (issuer_id, nonce, expires_at)
                   VALUES ('kelson-startup-check', $1, now() + interval '60 seconds')
                   ON CONFLICT (issuer_id, nonce) DO UPDATE
                     SET expires_at = EXCLUDED.expires_at
                   WHERE keel_context_replay_nonces.expires_at <= now()
                   RETURNING 1"#,
            )
            .bind(&nonce)
            .fetch_optional(&mut *tx)
            .await)
        } else {
            None
        };
        let replay_update_ok = matches!(replay_update.as_ref(), Some(Ok(Some(1))));
        let delete_probe = if replay_update_ok {
            Some(
                sqlx::query(
                    "DELETE FROM keel_context_replay_nonces WHERE issuer_id = 'kelson-startup-check' AND nonce = $1",
                )
                .bind(&nonce)
                .execute(&mut *tx)
                .await,
            )
        } else {
            None
        };
        let delete_probe_ok = delete_probe
            .as_ref()
            .is_some_and(|result| matches!(result, Ok(query) if query.rows_affected() == 1));
        let rollback = tx.rollback().await;
        if seed.is_err()
            || !replay_update_ok
            || !delete_probe_ok
            || rollback.is_err()
        {
            return Err(AppError::persistence(
                "context replay table insert/update/delete path is unavailable to kelson_platform",
            ));
        }
        Ok(())
    }

    /// Delete an explicitly bounded batch of expired nonce rows. The host
    /// maintenance task invokes this on a bounded cadence; verification itself
    /// never depends on cleanup succeeding.
    pub async fn prune_expired(&self, batch_size: i64) -> Result<u64, AppError> {
        let batch_size = batch_size.clamp(1, 10_000);
        let result = sqlx::query(
            r#"WITH expired AS (
                   SELECT issuer_id, nonce
                   FROM keel_context_replay_nonces
                   WHERE expires_at <= now()
                   ORDER BY expires_at
                   LIMIT $1
                   FOR UPDATE SKIP LOCKED
               )
               DELETE FROM keel_context_replay_nonces AS target
               USING expired
               WHERE target.issuer_id = expired.issuer_id
                 AND target.nonce = expired.nonce"#,
        )
        .bind(batch_size)
        .execute(&self.pool)
        .await
        .map_err(|_| AppError::persistence("context replay nonce cleanup failed"))?;
        Ok(result.rows_affected())
    }
}

impl ContextReplayGuard for PgContextReplayGuard {
    fn consistency(&self) -> ContextReplayConsistency {
        ContextReplayConsistency::ClusterWideAtomic
    }

    fn reserve_once<'a>(
        &'a self,
        issuer_id: &'a str,
        nonce: &'a str,
        expires_at_unix_ms: i64,
        now_unix_ms: i64,
    ) -> ContextReplayFuture<'a> {
        Box::pin(async move {
            // One PostgreSQL statement arbitrates all replicas. A conflicting
            // nonce is only replaceable after its recorded expiry; a live nonce
            // yields no RETURNING row and is therefore rejected as a replay.
            let inserted = sqlx::query_scalar::<_, i32>(
                r#"INSERT INTO keel_context_replay_nonces (issuer_id, nonce, expires_at)
                   VALUES ($1, $2, to_timestamp($3))
                   ON CONFLICT (issuer_id, nonce) DO UPDATE
                     SET expires_at = EXCLUDED.expires_at
                   WHERE keel_context_replay_nonces.expires_at <= to_timestamp($4)
                   RETURNING 1"#,
            )
            .bind(issuer_id)
            .bind(nonce)
            .bind(expires_at_unix_ms as f64 / 1_000.0)
            .bind(now_unix_ms as f64 / 1_000.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(|_| AppError::persistence("context replay nonce reservation failed"))?;
            Ok(inserted.is_some())
        })
    }
}
