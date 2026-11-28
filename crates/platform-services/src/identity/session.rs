//! Session state, expiration, and lifecycle abstractions.

use kernel::error::AppError;
use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Unique session identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub Uuid);

impl SessionId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for SessionId {
    fn default() -> Self {
        Self::new()
    }
}

/// An authenticated interactive user session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub principal_id: PrincipalId,
    pub tenant_id: TenantId,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

impl Session {
    pub fn new(principal_id: PrincipalId, tenant_id: TenantId, ttl_seconds: i64) -> Self {
        let now = OffsetDateTime::now_utc();
        Self {
            id: SessionId::new(),
            principal_id,
            tenant_id,
            created_at: now,
            expires_at: now + time::Duration::seconds(ttl_seconds),
        }
    }

    pub fn assert_valid(&self) -> Result<(), AppError> {
        let now = OffsetDateTime::now_utc();
        if now > self.expires_at {
            return Err(AppError::unauthorized("Session has expired"));
        }
        Ok(())
    }
}
