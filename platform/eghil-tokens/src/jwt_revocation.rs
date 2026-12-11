//! JWT revocation persistence contract.
//!
//! A JWT `jti` is an identifier, not a one-time nonce: normal bearer access
//! tokens are intentionally reusable. This port records an explicit revocation
//! by `(issuer, jti)` until the token's expiry. Implementations MUST be durable
//! in multi-process production deployments and MUST fail closed on storage
//! errors.

use std::collections::HashMap;
use std::sync::Mutex;

use eghil_foundation::AppError;
use time::OffsetDateTime;

/// Storage contract for explicit JWT revocations.
pub trait JwtRevocationStore: Send + Sync {
    /// Returns true only while an unexpired revocation tombstone exists.
    fn is_revoked(&self, issuer: &str, jti: &str, now: OffsetDateTime) -> Result<bool, AppError>;

    /// Idempotently records revocation through `expires_at`.
    fn revoke(
        &self,
        issuer: &str,
        jti: &str,
        expires_at: OffsetDateTime,
        revoked_at: OffsetDateTime,
    ) -> Result<(), AppError>;

    /// Check whether every token for this subject issued before a durable
    /// threshold has been invalidated (for password reset/credential breach).
    fn is_subject_revoked(
        &self,
        issuer: &str,
        subject: &str,
        issued_at: i64,
    ) -> Result<bool, AppError>;

    /// Advance the subject's revocation threshold monotonically. Tokens with
    /// `iat < revoked_before` must no longer authenticate.
    fn revoke_subject(
        &self,
        issuer: &str,
        subject: &str,
        revoked_before: i64,
    ) -> Result<(), AppError>;

    /// Bounded cleanup; implementations must delete no more than `limit` rows.
    fn purge_expired(&self, now: OffsetDateTime, limit: u32) -> Result<u64, AppError>;
}

/// Process-local implementation for isolated tests and explicitly degraded
/// development only. It is NOT a production multi-instance revocation store.
#[derive(Debug, Default)]
pub struct InMemoryJwtRevocationStore {
    rows: Mutex<HashMap<(String, String), (OffsetDateTime, OffsetDateTime)>>,
    subjects: Mutex<HashMap<(String, String), i64>>,
}

impl InMemoryJwtRevocationStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl JwtRevocationStore for InMemoryJwtRevocationStore {
    fn is_revoked(&self, issuer: &str, jti: &str, now: OffsetDateTime) -> Result<bool, AppError> {
        let rows = self
            .rows
            .lock()
            .map_err(|_| AppError::internal("JWT revocation store lock poisoned"))?;
        Ok(rows
            .get(&(issuer.to_string(), jti.to_string()))
            .is_some_and(|(expires_at, _)| *expires_at > now))
    }

    fn revoke(
        &self,
        issuer: &str,
        jti: &str,
        expires_at: OffsetDateTime,
        revoked_at: OffsetDateTime,
    ) -> Result<(), AppError> {
        if issuer.len() > 512 || jti.is_empty() || jti.len() > 128 || expires_at <= revoked_at {
            return Err(AppError::validation(
                "invalid JWT revocation identity or lifetime",
            ));
        }
        let mut rows = self
            .rows
            .lock()
            .map_err(|_| AppError::internal("JWT revocation store lock poisoned"))?;
        let key = (issuer.to_string(), jti.to_string());
        rows.entry(key)
            .and_modify(|(stored_expiry, stored_revoked_at)| {
                if expires_at > *stored_expiry {
                    *stored_expiry = expires_at;
                }
                if revoked_at < *stored_revoked_at {
                    *stored_revoked_at = revoked_at;
                }
            })
            .or_insert((expires_at, revoked_at));
        Ok(())
    }

    fn is_subject_revoked(
        &self,
        issuer: &str,
        subject: &str,
        issued_at: i64,
    ) -> Result<bool, AppError> {
        let subjects = self
            .subjects
            .lock()
            .map_err(|_| AppError::internal("JWT subject revocation store lock poisoned"))?;
        Ok(subjects
            .get(&(issuer.to_string(), subject.to_string()))
            .is_some_and(|revoked_before| issued_at < *revoked_before))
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
        let mut subjects = self
            .subjects
            .lock()
            .map_err(|_| AppError::internal("JWT subject revocation store lock poisoned"))?;
        subjects
            .entry((issuer.to_string(), subject.to_string()))
            .and_modify(|stored| *stored = (*stored).max(revoked_before))
            .or_insert(revoked_before);
        Ok(())
    }

    fn purge_expired(&self, now: OffsetDateTime, limit: u32) -> Result<u64, AppError> {
        if limit == 0 {
            return Ok(0);
        }
        let mut rows = self
            .rows
            .lock()
            .map_err(|_| AppError::internal("JWT revocation store lock poisoned"))?;
        let doomed: Vec<(String, String)> = rows
            .iter()
            .filter(|(_, (expires_at, _))| *expires_at <= now)
            .take(limit as usize)
            .map(|(key, _)| key.clone())
            .collect();
        let count = doomed.len() as u64;
        for key in doomed {
            rows.remove(&key);
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    #[test]
    fn revocation_is_issuer_scoped_and_active_until_expiry() {
        let store = InMemoryJwtRevocationStore::new();
        let now = OffsetDateTime::now_utc();
        let expiry = now + Duration::minutes(5);
        store.revoke("issuer-a", "token-1", expiry, now).unwrap();

        assert!(store.is_revoked("issuer-a", "token-1", now).unwrap());
        assert!(!store.is_revoked("issuer-b", "token-1", now).unwrap());
        assert!(!store.is_revoked("issuer-a", "token-1", expiry).unwrap());
    }

    #[test]
    fn repeated_revocation_is_idempotent_and_never_shortens_expiry() {
        let store = InMemoryJwtRevocationStore::new();
        let now = OffsetDateTime::now_utc();
        let later = now + Duration::minutes(10);
        store.revoke("issuer", "jti", later, now).unwrap();
        store
            .revoke(
                "issuer",
                "jti",
                now + Duration::minutes(3),
                now + Duration::seconds(1),
            )
            .unwrap();
        assert!(store
            .is_revoked("issuer", "jti", later - Duration::seconds(1))
            .unwrap());
    }

    #[test]
    fn subject_revocation_invalidates_old_tokens_and_never_moves_backwards() {
        let store = InMemoryJwtRevocationStore::new();
        store
            .revoke_subject("issuer-a", "principal-1", 2_000)
            .unwrap();
        assert!(store
            .is_subject_revoked("issuer-a", "principal-1", 1_999)
            .unwrap());
        assert!(!store
            .is_subject_revoked("issuer-a", "principal-1", 2_000)
            .unwrap());
        assert!(!store
            .is_subject_revoked("issuer-b", "principal-1", 1_000)
            .unwrap());
        store
            .revoke_subject("issuer-a", "principal-1", 1_500)
            .unwrap();
        assert!(store
            .is_subject_revoked("issuer-a", "principal-1", 1_999)
            .unwrap());
    }

    #[test]
    fn cleanup_is_bounded_and_expired_rows_do_not_revoke() {
        let store = InMemoryJwtRevocationStore::new();
        let now = OffsetDateTime::now_utc();
        for index in 0..4 {
            store
                .revoke(
                    "issuer",
                    &format!("jti-{index}"),
                    now - Duration::seconds(1),
                    now - Duration::seconds(2),
                )
                .unwrap();
        }
        assert_eq!(store.purge_expired(now, 2).unwrap(), 2);
        assert_eq!(store.purge_expired(now, 10).unwrap(), 2);
    }
}
