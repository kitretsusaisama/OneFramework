//! # kelson-elevation
//! Cross-plane elevation (11-SPEC §3.19, invariants P4/P5). Never
//! `platform_admin == tenant_all_access`: every elevated platform→tenant operation
//! carries reason + capability + scope + approval + expiry + audit.

use std::sync::RwLock;

use eghil_foundation::{AppError, LeaseId, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Maximum lease lifetime the platform permits (defense in depth).
pub const MAX_LEASE_MINUTES: i64 = 240;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevationLease {
    pub id: LeaseId,
    pub operator: PrincipalId,
    pub target_tenant: TenantId,
    pub capability: String,
    /// Scope paths the lease is limited to (empty = read-only tenant-wide).
    pub scope_paths: Vec<String>,
    pub reason: String,
    pub approver: PrincipalId,
    pub read_only: bool,
    #[serde(with = "time::serde::iso8601")]
    pub granted_at: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub expires_at: OffsetDateTime,
    #[serde(default, with = "time::serde::iso8601::option")]
    pub revoked_at: Option<OffsetDateTime>,
}

impl ElevationLease {
    /// P5 completeness check: reason, capability, scope, expiry must all be real.
    pub fn validate(&self, now: OffsetDateTime) -> Result<(), AppError> {
        if self.revoked_at.is_some() {
            return Err(AppError::validation(
                "a revoked elevation lease cannot be granted",
            ));
        }
        if self.reason.trim().len() < 8
            || self.reason.len() > 2048
            || self.reason.chars().any(char::is_control)
        {
            return Err(AppError::validation(
                "elevation lease reason must be 8..2048 printable characters",
            ));
        }
        if self.capability.is_empty()
            || self.capability.len() > 128
            || self.capability.trim() != self.capability
            || self.capability.chars().any(char::is_control)
        {
            return Err(AppError::validation(
                "elevation lease requires a valid capability of at most 128 characters",
            ));
        }
        if self.approver == self.operator {
            return Err(AppError::validation(
                "elevation lease requires an independent approver",
            ));
        }
        if self.granted_at > now {
            return Err(AppError::validation(
                "elevation lease cannot be granted in the future",
            ));
        }
        if self.expires_at <= self.granted_at {
            return Err(AppError::validation(
                "elevation lease expiry must be after grant time",
            ));
        }
        if self.expires_at <= now {
            return Err(AppError::new(
                eghil_foundation::codes::ELEVATION,
                eghil_foundation::ErrorCategory::Authorization,
                eghil_foundation::Severity::Medium,
                eghil_foundation::Retryability::NotRetryable,
                "elevation lease expired",
            ));
        }
        if (self.expires_at - self.granted_at) > time::Duration::minutes(MAX_LEASE_MINUTES) {
            return Err(AppError::validation(format!(
                "elevation lease exceeds platform maximum of {MAX_LEASE_MINUTES} minutes"
            )));
        }
        if self.scope_paths.len() > 128
            || self
                .scope_paths
                .iter()
                .any(|path| path.len() > 512 || !valid_scope_path(path))
        {
            return Err(AppError::validation(
                "elevation lease contains an invalid or excessive scope path set",
            ));
        }
        let mut unique_scopes = self.scope_paths.clone();
        unique_scopes.sort();
        unique_scopes.dedup();
        if unique_scopes.len() != self.scope_paths.len() {
            return Err(AppError::validation(
                "elevation lease contains duplicate scope paths",
            ));
        }
        // Empty scope means tenant-wide read-only only. There is deliberately
        // no tenant-wide write lease in this API.
        if self.scope_paths.is_empty() && !self.read_only {
            return Err(AppError::validation(
                "write elevation requires an explicit non-empty scope",
            ));
        }
        Ok(())
    }

    pub fn expired(&self, now: OffsetDateTime) -> bool {
        self.revoked_at.is_some() || now >= self.expires_at
    }

    /// Authorize a concrete elevated operation. A lease being active is not
    /// itself permission to write: scope and read-only constraints are checked
    /// for every operation.
    pub fn authorize_resource(
        &self,
        resource_path: Option<&str>,
        is_write: bool,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.validate(now)?;
        if self.expired(now) {
            return Err(AppError::validation(
                "elevation lease is expired or revoked",
            ));
        }
        if is_write && self.read_only {
            return Err(AppError::validation(
                "read-only elevation cannot authorize writes",
            ));
        }
        let Some(resource_path) = resource_path else {
            return Err(AppError::validation(
                "elevated access requires a resource scope path",
            ));
        };
        if !valid_scope_path(resource_path) {
            return Err(AppError::validation("resource scope path is malformed"));
        }
        if self.scope_paths.is_empty() {
            if self.read_only {
                return Ok(());
            }
            return Err(AppError::validation(
                "tenant-wide write elevation is forbidden",
            ));
        }
        if self
            .scope_paths
            .iter()
            .any(|scope| resource_path == scope || resource_path.starts_with(&format!("{scope}|")))
        {
            Ok(())
        } else {
            Err(AppError::validation(
                "resource is outside elevation lease scope",
            ))
        }
    }
}

fn valid_scope_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('|').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

#[derive(Debug, Default)]
pub struct ElevationStore {
    leases: RwLock<Vec<ElevationLease>>,
}

impl ElevationStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant(&self, lease: ElevationLease, now: OffsetDateTime) -> Result<LeaseId, AppError> {
        lease.validate(now)?;
        let mut leases = self.leases.write().unwrap();
        if leases.iter().any(|existing| existing.id == lease.id) {
            return Err(AppError::validation("duplicate elevation lease id"));
        }
        leases.push(lease.clone());
        Ok(lease.id)
    }

    /// Active lease for (operator, tenant) covering the requested capability.
    pub fn active_lease(
        &self,
        operator: PrincipalId,
        tenant: TenantId,
        capability: &str,
        now: OffsetDateTime,
    ) -> Option<ElevationLease> {
        self.leases
            .read()
            .unwrap()
            .iter()
            .find(|l| {
                l.operator == operator
                    && l.target_tenant == tenant
                    && l.capability == capability
                    && !l.expired(now)
            })
            .cloned()
    }

    pub fn authorize_resource(
        &self,
        operator: PrincipalId,
        tenant: TenantId,
        capability: &str,
        resource_path: Option<&str>,
        is_write: bool,
        now: OffsetDateTime,
    ) -> Result<ElevationLease, AppError> {
        let lease = self
            .active_lease(operator, tenant, capability, now)
            .ok_or_else(|| AppError::validation("no active elevation lease"))?;
        lease.authorize_resource(resource_path, is_write, now)?;
        Ok(lease)
    }

    /// Revocation is retained as a tombstone in this in-memory store. A durable
    /// append-only audit store is still required for cross-process production use.
    pub fn revoke(&self, id: LeaseId) -> bool {
        let mut leases = self.leases.write().unwrap();
        if let Some(lease) = leases.iter_mut().find(|lease| lease.id == id) {
            if lease.revoked_at.is_some() {
                return false;
            }
            lease.revoked_at = Some(OffsetDateTime::now_utc());
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn lease(read_only: bool, minutes: i64, reason: &str) -> ElevationLease {
        lease_at(read_only, minutes, reason, OffsetDateTime::now_utc())
    }

    /// A lease granted at a caller-supplied instant.
    ///
    /// `validate` rejects a lease granted in the future, and the tests below
    /// each take their own `now` *before* calling the helper. Reading the clock
    /// inside the helper made the grant a few nanoseconds later than the
    /// caller's `now`, so a perfectly valid lease was refused for being "from
    /// the future" — a clock-ordering artefact, not a policy violation.
    fn lease_at(
        read_only: bool,
        minutes: i64,
        reason: &str,
        granted_at: OffsetDateTime,
    ) -> ElevationLease {
        ElevationLease {
            id: LeaseId::new(),
            operator: PrincipalId::new(),
            target_tenant: TenantId::new(),
            capability: "support.view".into(),
            scope_paths: vec![],
            reason: reason.into(),
            approver: PrincipalId::new(),
            read_only,
            granted_at,
            expires_at: granted_at + Duration::minutes(minutes),
            revoked_at: None,
        }
    }

    #[test]
    fn valid_lease_grants_and_is_found() {
        let store = ElevationStore::new();
        let now = OffsetDateTime::now_utc();
        let l = lease_at(true, 60, "customer incident #123", now);
        let op = l.operator;
        let t = l.target_tenant;
        store.grant(l, now).unwrap();
        assert!(store.active_lease(op, t, "support.view", now).is_some());
    }

    #[test]
    fn empty_reason_rejected() {
        let store = ElevationStore::new();
        let now = OffsetDateTime::now_utc();
        let l = lease_at(true, 60, "   ", now);
        assert!(store.grant(l, now).is_err());
    }

    #[test]
    fn overlong_lease_rejected() {
        let store = ElevationStore::new();
        let now = OffsetDateTime::now_utc();
        let l = lease_at(true, MAX_LEASE_MINUTES + 1, "too long", now);
        assert!(store.grant(l, now).is_err());
    }

    #[test]
    fn expired_lease_not_returned() {
        let store = ElevationStore::new();
        let now = OffsetDateTime::now_utc();
        let l = lease_at(true, 30, "incident", now);
        let op = l.operator;
        let t = l.target_tenant;
        store.grant(l, now).unwrap();
        let later = now + Duration::minutes(31);
        assert!(store.active_lease(op, t, "support.view", later).is_none());
    }

    #[test]
    fn self_approval_is_rejected() {
        let now = OffsetDateTime::now_utc();
        let mut l = lease_at(true, 60, "incident", now);
        l.approver = l.operator;
        assert!(l.validate(now).is_err());
    }

    #[test]
    fn duration_uses_exact_precision_not_whole_minutes() {
        let now = OffsetDateTime::now_utc();
        let mut l = lease_at(true, MAX_LEASE_MINUTES, "incident", now);
        l.expires_at += Duration::seconds(59);
        assert!(l.validate(now).is_err());
    }

    #[test]
    fn read_only_tenant_wide_lease_cannot_write() {
        let now = OffsetDateTime::now_utc();
        let l = lease_at(true, 60, "support incident", now);
        assert!(l.authorize_resource(Some("LE1|BR1"), true, now).is_err());
        assert!(l.authorize_resource(Some("LE1|BR1"), false, now).is_ok());
    }

    #[test]
    fn scoped_write_requires_path_containment() {
        let now = OffsetDateTime::now_utc();
        let mut l = lease_at(false, 60, "approved remediation", now);
        l.scope_paths = vec!["LE1|BR1".into()];
        assert!(l.validate(now).is_ok());
        assert!(l
            .authorize_resource(Some("LE1|BR1|DEPT2"), true, now)
            .is_ok());
        assert!(l.authorize_resource(Some("LE1|BR10"), true, now).is_err());
    }

    #[test]
    fn rejects_traversal_and_malformed_scope_segments() {
        let now = OffsetDateTime::now_utc();
        let mut l = lease_at(false, 30, "incident", now);
        l.scope_paths = vec!["LE1|..|ADMIN".into()];
        assert!(l.validate(now).is_err());
        l.scope_paths = vec!["LE1|LOC/5".into()];
        assert!(l.validate(now).is_err());
    }

    #[test]
    fn rejects_resource_path_outside_scope_syntax() {
        let now = OffsetDateTime::now_utc();
        let mut l = lease_at(false, 30, "incident", now);
        l.scope_paths = vec!["LE1|LOC5".into()];
        assert!(l
            .authorize_resource(Some("LE1|..|ADMIN"), true, now)
            .is_err());
    }

    #[test]
    fn cannot_regrant_a_revoked_lease() {
        let now = OffsetDateTime::now_utc();
        let mut l = lease_at(true, 30, "incident", now);
        l.revoked_at = Some(now);
        assert!(l.validate(now).is_err());
    }

    #[test]
    fn revoked_lease_remains_tombstoned_and_cannot_be_reused() {
        let store = ElevationStore::new();
        let now = OffsetDateTime::now_utc();
        let l = lease_at(true, 60, "incident", now);
        let id = l.id;
        let op = l.operator;
        let tenant = l.target_tenant;
        store.grant(l, now).unwrap();
        assert!(store.revoke(id));
        assert!(!store.revoke(id));
        assert!(store
            .active_lease(op, tenant, "support.view", now)
            .is_none());
    }
}

/// Actor-attributed command for durable elevation issuance. `actor` must be
/// the same principal as `lease.operator`; approval is independently recorded
/// in `lease.approver` and self-approval remains forbidden.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrantElevationCommand {
    pub lease: ElevationLease,
    pub actor: PrincipalId,
    pub operation_key: String,
}

/// Actor-attributed, reason-bearing durable lease revocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevokeElevationCommand {
    pub lease_id: LeaseId,
    pub actor: PrincipalId,
    pub operation_key: String,
    pub reason: String,
}

/// Persistence port for platform-controlled cross-tenant elevation. Stores
/// must atomically commit lease state and append-only event evidence; active
/// lookup must always exclude expired or revoked leases using database time.
#[allow(async_fn_in_trait)]
pub trait DurableElevationRepository: Send + Sync {
    async fn grant_durable(
        &self,
        command: GrantElevationCommand,
    ) -> Result<ElevationLease, AppError>;

    async fn active_lease_durable(
        &self,
        operator: PrincipalId,
        tenant: TenantId,
        capability: &str,
    ) -> Result<Option<ElevationLease>, AppError>;

    async fn authorize_resource_durable(
        &self,
        operator: PrincipalId,
        tenant: TenantId,
        capability: &str,
        resource_path: Option<&str>,
        is_write: bool,
    ) -> Result<ElevationLease, AppError>;

    async fn revoke_durable(&self, command: RevokeElevationCommand) -> Result<bool, AppError>;
}

/// Reject malformed event keys and unauthenticated platform actors before
/// either SQL driver opens a transaction.
pub fn validate_elevation_operation(
    operation_key: &str,
    reason: &str,
    actor: PrincipalId,
) -> Result<(), AppError> {
    let valid_key = !operation_key.is_empty()
        && operation_key.len() <= 128
        && operation_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
    if !valid_key {
        return Err(AppError::validation(
            "elevation operation key must be 1..128 safe ASCII characters",
        ));
    }
    if reason.trim().len() < 8 || reason.len() > 2048 || reason.chars().any(char::is_control) {
        return Err(AppError::validation(
            "elevation event reason must be 8..2048 printable characters",
        ));
    }
    if actor.is_anonymous() || actor == PrincipalId::system() {
        return Err(AppError::validation(
            "elevation operation requires an authenticated non-system actor",
        ));
    }
    Ok(())
}

/// Revocation reasons have a tighter bound because the current revocation
/// columns are VARCHAR(512), while immutable event reasons allow 2048 bytes.
pub fn validate_elevation_revocation_operation(
    operation_key: &str,
    reason: &str,
    actor: PrincipalId,
) -> Result<(), AppError> {
    validate_elevation_operation(operation_key, reason, actor)?;
    if reason.len() > 512 {
        return Err(AppError::validation(
            "elevation revocation reason must not exceed 512 characters",
        ));
    }
    Ok(())
}
