//! Durable JWT revocation tombstones on PostgreSQL.
//!
//! The composite key is `(issuer, jti)`. Reads are bounded by token expiry;
//! repeated revocations extend rather than shorten the tombstone lifetime.

use eghil_foundation::AppError;
use eghil_tokens::JwtRevocationStore;
use sqlx::postgres::PgPool;
use time::OffsetDateTime;

use super::bridge::block_on;

pub struct PgJwtRevocationStore {
    pool: PgPool,
}

impl PgJwtRevocationStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn pg(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("jwt_token_revocations: {error}"))
}

impl JwtRevocationStore for PgJwtRevocationStore {
    fn is_revoked(&self, issuer: &str, jti: &str, now: OffsetDateTime) -> Result<bool, AppError> {
        if issuer.len() > 512 || jti.is_empty() || jti.len() > 128 {
            return Err(AppError::validation("invalid JWT revocation lookup key"));
        }
        let pool = self.pool.clone();
        let issuer = issuer.to_string();
        let jti = jti.to_string();
        block_on(async move {
            let (revoked,): (bool,) = sqlx::query_as(
                "SELECT EXISTS (
                    SELECT 1 FROM jwt_token_revocations
                    WHERE issuer = $1 AND jti = $2 AND expires_at > $3
                 )",
            )
            .bind(&issuer)
            .bind(&jti)
            .bind(now)
            .fetch_one(&pool)
            .await
            .map_err(pg)?;
            Ok(revoked)
        })
    }

    fn revoke(
        &self,
        issuer: &str,
        jti: &str,
        expires_at: OffsetDateTime,
        revoked_at: OffsetDateTime,
    ) -> Result<(), AppError> {
        if issuer.len() > 512
            || issuer.chars().any(char::is_control)
            || jti.is_empty()
            || jti.len() > 128
            || jti.chars().any(char::is_control)
            || expires_at <= revoked_at
        {
            return Err(AppError::validation("invalid JWT revocation record"));
        }
        let pool = self.pool.clone();
        let issuer = issuer.to_string();
        let jti = jti.to_string();
        block_on(async move {
            sqlx::query(
                "INSERT INTO jwt_token_revocations (issuer, jti, expires_at, revoked_at)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (issuer, jti) DO UPDATE SET
                    expires_at = GREATEST(jwt_token_revocations.expires_at, EXCLUDED.expires_at),
                    revoked_at = LEAST(jwt_token_revocations.revoked_at, EXCLUDED.revoked_at)",
            )
            .bind(&issuer)
            .bind(&jti)
            .bind(expires_at)
            .bind(revoked_at)
            .execute(&pool)
            .await
            .map_err(pg)?;
            Ok(())
        })
    }

    fn is_subject_revoked(
        &self,
        issuer: &str,
        subject: &str,
        issued_at: i64,
    ) -> Result<bool, AppError> {
        if issuer.len() > 512
            || issuer.chars().any(char::is_control)
            || subject.is_empty()
            || subject.len() > 128
            || subject.chars().any(char::is_control)
        {
            return Err(AppError::validation(
                "invalid JWT subject revocation lookup key",
            ));
        }
        let pool = self.pool.clone();
        let issuer = issuer.to_string();
        let subject = subject.to_string();
        block_on(async move {
            let (revoked,): (bool,) = sqlx::query_as(
                "SELECT EXISTS (
                    SELECT 1 FROM jwt_subject_revocations
                    WHERE issuer = $1 AND subject = $2 AND $3 < revoked_before
                 )",
            )
            .bind(&issuer)
            .bind(&subject)
            .bind(issued_at)
            .fetch_one(&pool)
            .await
            .map_err(pg)?;
            Ok(revoked)
        })
    }

    fn revoke_subject(
        &self,
        issuer: &str,
        subject: &str,
        revoked_before: i64,
    ) -> Result<(), AppError> {
        if issuer.len() > 512
            || issuer.chars().any(char::is_control)
            || subject.is_empty()
            || subject.len() > 128
            || subject.chars().any(char::is_control)
            || revoked_before <= 0
        {
            return Err(AppError::validation(
                "invalid JWT subject revocation record",
            ));
        }
        let pool = self.pool.clone();
        let issuer = issuer.to_string();
        let subject = subject.to_string();
        block_on(async move {
            sqlx::query(
                "INSERT INTO jwt_subject_revocations (issuer, subject, revoked_before, updated_at)
                 VALUES ($1, $2, $3, CURRENT_TIMESTAMP)
                 ON CONFLICT (issuer, subject) DO UPDATE SET
                    revoked_before = GREATEST(jwt_subject_revocations.revoked_before, EXCLUDED.revoked_before),
                    updated_at = GREATEST(jwt_subject_revocations.updated_at, EXCLUDED.updated_at)",
            )
            .bind(&issuer)
            .bind(&subject)
            .bind(revoked_before)
            .execute(&pool)
            .await
            .map_err(pg)?;
            Ok(())
        })
    }

    fn purge_expired(&self, now: OffsetDateTime, limit: u32) -> Result<u64, AppError> {
        if limit == 0 {
            return Ok(0);
        }
        let pool = self.pool.clone();
        block_on(async move {
            let done = sqlx::query(
                "WITH doomed AS (
                    SELECT issuer, jti FROM jwt_token_revocations
                    WHERE expires_at <= $1 ORDER BY expires_at, issuer, jti LIMIT $2
                 )
                 DELETE FROM jwt_token_revocations r USING doomed d
                 WHERE r.issuer = d.issuer AND r.jti = d.jti",
            )
            .bind(now)
            .bind(i64::from(limit))
            .execute(&pool)
            .await
            .map_err(pg)?;
            Ok(done.rows_affected())
        })
    }
}
