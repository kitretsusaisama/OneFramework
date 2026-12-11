//! Durable JWT revocation tombstones on MySQL 8.
//!
//! Binary collations preserve issuer/JTI byte identity. Upsert is idempotent
//! and extends the tombstone expiry if the same issuer/JTI is revoked again.

use eghil_foundation::AppError;
use eghil_tokens::JwtRevocationStore;
use sqlx::mysql::MySqlPool;
use time::OffsetDateTime;

use super::bridge::block_on;

pub struct MySqlJwtRevocationStore {
    pool: MySqlPool,
}

impl MySqlJwtRevocationStore {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
}

fn my(error: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("jwt_token_revocations: {error}"))
}

impl JwtRevocationStore for MySqlJwtRevocationStore {
    fn is_revoked(&self, issuer: &str, jti: &str, now: OffsetDateTime) -> Result<bool, AppError> {
        if issuer.len() > 512 || jti.is_empty() || jti.len() > 128 {
            return Err(AppError::validation("invalid JWT revocation lookup key"));
        }
        let pool = self.pool.clone();
        let issuer = issuer.to_string();
        let jti = jti.to_string();
        block_on(async move {
            let revoked: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM jwt_token_revocations
                    WHERE issuer = ? AND jti = ? AND expires_at > ?
                 )",
            )
            .bind(&issuer)
            .bind(&jti)
            .bind(now)
            .fetch_one(&pool)
            .await
            .map_err(my)?;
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
                 VALUES (?, ?, ?, ?)
                 ON DUPLICATE KEY UPDATE
                    expires_at = GREATEST(expires_at, VALUES(expires_at)),
                    revoked_at = LEAST(revoked_at, VALUES(revoked_at))",
            )
            .bind(&issuer)
            .bind(&jti)
            .bind(expires_at)
            .bind(revoked_at)
            .execute(&pool)
            .await
            .map_err(my)?;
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
            let revoked: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM jwt_subject_revocations
                    WHERE issuer = ? AND subject = ? AND ? < revoked_before
                 )",
            )
            .bind(&issuer)
            .bind(&subject)
            .bind(issued_at)
            .fetch_one(&pool)
            .await
            .map_err(my)?;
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
                 VALUES (?, ?, ?, CURRENT_TIMESTAMP(6))
                 ON DUPLICATE KEY UPDATE
                    revoked_before = GREATEST(revoked_before, VALUES(revoked_before)),
                    updated_at = GREATEST(updated_at, VALUES(updated_at))",
            )
            .bind(&issuer)
            .bind(&subject)
            .bind(revoked_before)
            .execute(&pool)
            .await
            .map_err(my)?;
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
                "DELETE FROM jwt_token_revocations
                 WHERE expires_at <= ? ORDER BY expires_at LIMIT ?",
            )
            .bind(now)
            .bind(i64::from(limit))
            .execute(&pool)
            .await
            .map_err(my)?;
            Ok(done.rows_affected())
        })
    }
}
