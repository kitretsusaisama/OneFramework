//! Durable authorization-grant domain model and store port.
//!
//! A membership is not an authorization grant. Capabilities are granted either
//! directly to a membership or through an explicitly assigned tenant role.
//! All rows are tenant-scoped; database adapters must validate the active
//! membership and bump the global authorization revision in the same tx.

use std::collections::{BTreeMap, BTreeSet};

use eghil_foundation::{AppError, MembershipId, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub const MAX_ROLE_KEY_LEN: usize = 96;
pub const MAX_ROLE_NAME_LEN: usize = 160;
pub const MAX_CAPABILITY_LEN: usize = 128;
pub const MAX_GRANT_CONDITIONS_BYTES: usize = 16 * 1024;

pub const MAX_AUTHORIZATION_REVOCATION_REASON_BYTES: usize = 512;

pub fn validate_revocation_reason(reason: &str) -> Result<(), AppError> {
    let trimmed = reason.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_AUTHORIZATION_REVOCATION_REASON_BYTES
        || trimmed.chars().any(char::is_control)
    {
        return Err(AppError::validation(
            "authorization revocation reason must be non-empty, control-free and at most 512 bytes",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizationRole {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub role_key: String,
    pub display_name: String,
    pub created_by: Option<PrincipalId>,
    pub is_active: bool,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleCapabilityGrant {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub role_id: Uuid,
    pub capability: String,
    /// Principal that authorized this grant; system bootstrap may be NULL.
    pub granted_by: Option<PrincipalId>,
    /// JSON array of ABAC conditions. An empty array means unconditional.
    pub conditions: serde_json::Value,
    pub created_at: OffsetDateTime,
    pub revoked_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MembershipRoleAssignment {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub membership_id: MembershipId,
    pub role_id: Uuid,
    pub assigned_by: Option<PrincipalId>,
    pub assigned_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
    pub revoked_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectCapabilityGrant {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub membership_id: MembershipId,
    pub capability: String,
    /// JSON array of ABAC conditions. An empty array means unconditional.
    pub conditions: serde_json::Value,
    pub granted_by: Option<PrincipalId>,
    pub granted_at: OffsetDateTime,
    pub expires_at: Option<OffsetDateTime>,
    pub revoked_at: Option<OffsetDateTime>,
}

/// One effective capability may have multiple independent grant paths. Each
/// condition array is an OR branch; conditions within a branch are ANDed.
/// An empty branch grants the capability without ABAC restrictions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EffectiveAuthorization {
    pub capabilities: BTreeMap<String, Vec<Vec<serde_json::Value>>>,
    pub scope_paths: BTreeSet<String>,
    pub authorization_revision: u64,
    pub next_expiry: Option<OffsetDateTime>,
}

impl AuthorizationRole {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.role_key.is_empty()
            || self.role_key.len() > MAX_ROLE_KEY_LEN
            || !self.role_key.as_bytes()[0].is_ascii_lowercase()
            || !self
                .role_key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(AppError::validation(
                "role_key must match [a-z][a-z0-9_-]* and fit the configured bound",
            ));
        }
        if self.display_name.trim().is_empty() || self.display_name.len() > MAX_ROLE_NAME_LEN {
            return Err(AppError::validation(
                "role display name is empty or exceeds its bound",
            ));
        }
        if self.updated_at < self.created_at {
            return Err(AppError::validation(
                "role updated_at cannot precede created_at",
            ));
        }
        Ok(())
    }
}

impl RoleCapabilityGrant {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_capability(&self.capability)?;
        validate_conditions(&self.conditions)?;
        if self
            .revoked_at
            .is_some_and(|revoked| revoked < self.created_at)
        {
            return Err(AppError::validation(
                "role capability revocation cannot precede grant creation",
            ));
        }
        Ok(())
    }
}

impl DirectCapabilityGrant {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_capability(&self.capability)?;
        validate_conditions(&self.conditions)?;
        if self
            .expires_at
            .is_some_and(|expiry| expiry <= self.granted_at)
        {
            return Err(AppError::validation(
                "capability grant expiry must be after grant time",
            ));
        }
        if self
            .revoked_at
            .is_some_and(|revoked| revoked < self.granted_at)
        {
            return Err(AppError::validation(
                "capability grant revocation cannot precede grant time",
            ));
        }
        Ok(())
    }
}

impl MembershipRoleAssignment {
    pub fn validate(&self) -> Result<(), AppError> {
        if self
            .expires_at
            .is_some_and(|expiry| expiry <= self.assigned_at)
        {
            return Err(AppError::validation(
                "role assignment expiry must be after assignment time",
            ));
        }
        if self
            .revoked_at
            .is_some_and(|revoked| revoked < self.assigned_at)
        {
            return Err(AppError::validation(
                "role revocation cannot precede assignment time",
            ));
        }
        Ok(())
    }
}

fn validate_capability(capability: &str) -> Result<(), AppError> {
    if capability.is_empty()
        || capability.len() > MAX_CAPABILITY_LEN
        || !capability.as_bytes()[0].is_ascii_lowercase()
        || !capability.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-' | b':')
        })
    {
        return Err(AppError::validation(
            "capability must be a bounded canonical lowercase identifier",
        ));
    }
    if !capability.contains('.') {
        return Err(AppError::validation(
            "capability must use resource.operation form",
        ));
    }
    Ok(())
}

fn validate_conditions(conditions: &serde_json::Value) -> Result<(), AppError> {
    let encoded = serde_json::to_vec(conditions)
        .map_err(|_| AppError::validation("capability conditions are not serializable"))?;
    if encoded.len() > MAX_GRANT_CONDITIONS_BYTES || !conditions.is_array() {
        return Err(AppError::validation(
            "capability conditions must be a bounded JSON array",
        ));
    }
    if let Some(items) = conditions.as_array() {
        if items.len() > 32
            || items.iter().any(|item| {
                let Some(object) = item.as_object() else {
                    return true;
                };
                object.len() != 3
                    || !object.contains_key("field")
                    || !object.contains_key("op")
                    || !object.contains_key("value")
                    || object
                        .get("field")
                        .and_then(serde_json::Value::as_str)
                        .is_none_or(|field| {
                            field.is_empty()
                                || field.len() > 96
                                || !field.bytes().all(|b| {
                                    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')
                                })
                        })
                    || object
                        .get("op")
                        .and_then(serde_json::Value::as_str)
                        .is_none_or(|op| !matches!(op, "eq" | "in" | "lte" | "gte"))
            })
        {
            return Err(AppError::validation(
                "capability conditions contain an invalid or excessive predicate",
            ));
        }
    }
    Ok(())
}

/// Persistence contract for tenant-scoped roles and membership grants.
/// Implementations must perform membership/role validation, mutation, and the
/// authorization-revision increment atomically. `hydrate` must use the DB
/// clock, never a caller-supplied timestamp.
pub trait AuthorizationRevisionReader: Send + Sync {
    /// Global monotonic authorization revision from the authoritative database.
    fn current_revision(&self) -> Result<u64, AppError>;
}

pub trait AuthorizationGrantStore: AuthorizationRevisionReader {
    fn create_role(&self, role: AuthorizationRole) -> Result<AuthorizationRole, AppError>;
    fn set_role_active(
        &self,
        tenant: TenantId,
        role_id: Uuid,
        active: bool,
        actor: PrincipalId,
    ) -> Result<(), AppError>;
    fn grant_role_capability(&self, grant: RoleCapabilityGrant) -> Result<(), AppError>;
    fn assign_role(
        &self,
        assignment: MembershipRoleAssignment,
    ) -> Result<MembershipRoleAssignment, AppError>;
    fn revoke_role_capability(
        &self,
        tenant: TenantId,
        grant_id: Uuid,
        actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError>;
    fn revoke_role_assignment(
        &self,
        tenant: TenantId,
        assignment_id: Uuid,
        actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError>;
    fn grant_capability(
        &self,
        grant: DirectCapabilityGrant,
    ) -> Result<DirectCapabilityGrant, AppError>;
    fn revoke_capability(
        &self,
        tenant: TenantId,
        grant_id: Uuid,
        actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError>;
    fn hydrate(
        &self,
        tenant: TenantId,
        membership: MembershipId,
    ) -> Result<EffectiveAuthorization, AppError>;
}

/// Small in-memory implementation for tests only. Production host wiring must
/// use the PostgreSQL or MySQL adapters.
#[derive(Debug, Default)]
pub struct InMemoryAuthorizationGrantStore {
    roles: std::sync::RwLock<Vec<AuthorizationRole>>,
    role_capabilities: std::sync::RwLock<Vec<RoleCapabilityGrant>>,
    assignments: std::sync::RwLock<Vec<MembershipRoleAssignment>>,
    direct_grants: std::sync::RwLock<Vec<DirectCapabilityGrant>>,
    scope_paths: std::sync::RwLock<Vec<(TenantId, MembershipId, String)>>,
    active_memberships: std::sync::RwLock<BTreeSet<(TenantId, MembershipId)>>,
    revision: std::sync::RwLock<u64>,
}

impl InMemoryAuthorizationGrantStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_membership_active(&self, tenant: TenantId, membership: MembershipId, active: bool) {
        let mut rows = self
            .active_memberships
            .write()
            .expect("membership lock poisoned");
        if active {
            rows.insert((tenant, membership));
        } else {
            rows.remove(&(tenant, membership));
        }
    }

    pub fn add_scope_path(
        &self,
        tenant: TenantId,
        membership: MembershipId,
        path: String,
    ) -> Result<(), AppError> {
        if path.is_empty() || path.len() > 512 || path.contains("..") {
            return Err(AppError::validation("invalid authorization scope path"));
        }
        self.require_active_membership(tenant, membership)?;
        self.scope_paths
            .write()
            .expect("scope lock poisoned")
            .push((tenant, membership, path));
        self.bump_revision();
        Ok(())
    }

    fn require_active_membership(
        &self,
        tenant: TenantId,
        membership: MembershipId,
    ) -> Result<(), AppError> {
        if self
            .active_memberships
            .read()
            .expect("membership lock poisoned")
            .contains(&(tenant, membership))
        {
            Ok(())
        } else {
            Err(AppError::denied(
                "authorization grant requires an active membership in the same tenant",
            ))
        }
    }

    fn bump_revision(&self) {
        let mut revision = self.revision.write().expect("revision lock poisoned");
        *revision = revision.saturating_add(1);
    }
}

impl AuthorizationRevisionReader for InMemoryAuthorizationGrantStore {
    fn current_revision(&self) -> Result<u64, AppError> {
        Ok(*self.revision.read().expect("revision lock poisoned"))
    }
}

impl AuthorizationGrantStore for InMemoryAuthorizationGrantStore {
    fn create_role(&self, role: AuthorizationRole) -> Result<AuthorizationRole, AppError> {
        role.validate()?;
        let mut roles = self.roles.write().expect("role lock poisoned");
        if !role.is_active {
            return Err(AppError::validation(
                "new authorization roles must be created active",
            ));
        }
        if roles.iter().any(|existing| {
            existing.tenant_id == role.tenant_id
                && (existing.id == role.id || existing.role_key == role.role_key)
        }) {
            return Err(AppError::conflict(
                "role id or role key already exists in tenant",
            ));
        }
        roles.push(role.clone());
        drop(roles);
        self.bump_revision();
        Ok(role)
    }

    fn set_role_active(
        &self,
        tenant: TenantId,
        role_id: Uuid,
        active: bool,
        _actor: PrincipalId,
    ) -> Result<(), AppError> {
        let mut roles = self.roles.write().expect("role lock poisoned");
        let role = roles
            .iter_mut()
            .find(|role| role.tenant_id == tenant && role.id == role_id)
            .ok_or_else(|| AppError::not_found("authorization role"))?;
        if role.is_active != active {
            role.is_active = active;
            role.updated_at = OffsetDateTime::now_utc();
            drop(roles);
            self.bump_revision();
        }
        Ok(())
    }

    fn grant_role_capability(&self, grant: RoleCapabilityGrant) -> Result<(), AppError> {
        grant.validate()?;
        if grant.revoked_at.is_some() {
            return Err(AppError::validation(
                "new role capability grant cannot start revoked",
            ));
        }
        let roles = self.roles.read().expect("role lock poisoned");
        if !roles.iter().any(|role| {
            role.tenant_id == grant.tenant_id && role.id == grant.role_id && role.is_active
        }) {
            return Err(AppError::denied(
                "role capability requires an active role in the same tenant",
            ));
        }
        drop(roles);
        let mut grants = self
            .role_capabilities
            .write()
            .expect("role-capability lock poisoned");
        if grants.iter().any(|row| {
            row.tenant_id == grant.tenant_id
                && row.role_id == grant.role_id
                && row.capability == grant.capability
                && row.revoked_at.is_none()
        }) {
            return Err(AppError::conflict("role capability already exists"));
        }
        grants.push(grant);
        drop(grants);
        self.bump_revision();
        Ok(())
    }

    fn assign_role(
        &self,
        assignment: MembershipRoleAssignment,
    ) -> Result<MembershipRoleAssignment, AppError> {
        assignment.validate()?;
        self.require_active_membership(assignment.tenant_id, assignment.membership_id)?;
        let roles = self.roles.read().expect("role lock poisoned");
        if !roles.iter().any(|role| {
            role.tenant_id == assignment.tenant_id
                && role.id == assignment.role_id
                && role.is_active
        }) {
            return Err(AppError::denied(
                "role assignment requires an active role in the same tenant",
            ));
        }
        drop(roles);
        let mut assignments = self.assignments.write().expect("assignment lock poisoned");
        if assignments.iter().any(|row| {
            row.tenant_id == assignment.tenant_id
                && row.membership_id == assignment.membership_id
                && row.role_id == assignment.role_id
                && row.revoked_at.is_none()
        }) {
            return Err(AppError::conflict("active role assignment already exists"));
        }
        assignments.push(assignment.clone());
        drop(assignments);
        self.bump_revision();
        Ok(assignment)
    }

    fn revoke_role_capability(
        &self,
        tenant: TenantId,
        grant_id: Uuid,
        _actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError> {
        validate_revocation_reason(reason)?;
        let mut grants = self
            .role_capabilities
            .write()
            .expect("role-capability lock poisoned");
        let Some(row) = grants
            .iter_mut()
            .find(|row| row.tenant_id == tenant && row.id == grant_id)
        else {
            return Ok(false);
        };
        if row.revoked_at.is_some() {
            return Ok(false);
        }
        row.revoked_at = Some(OffsetDateTime::now_utc());
        drop(grants);
        self.bump_revision();
        Ok(true)
    }

    fn revoke_role_assignment(
        &self,
        tenant: TenantId,
        assignment_id: Uuid,
        _actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError> {
        validate_revocation_reason(reason)?;
        let mut assignments = self.assignments.write().expect("assignment lock poisoned");
        let Some(row) = assignments
            .iter_mut()
            .find(|row| row.tenant_id == tenant && row.id == assignment_id)
        else {
            return Ok(false);
        };
        if row.revoked_at.is_some() {
            return Ok(false);
        }
        let at = OffsetDateTime::now_utc();
        if at < row.assigned_at {
            return Err(AppError::validation("role revocation precedes assignment"));
        }
        row.revoked_at = Some(at);
        drop(assignments);
        self.bump_revision();
        Ok(true)
    }

    fn grant_capability(
        &self,
        grant: DirectCapabilityGrant,
    ) -> Result<DirectCapabilityGrant, AppError> {
        grant.validate()?;
        if grant.revoked_at.is_some() {
            return Err(AppError::validation(
                "new direct capability grant cannot start revoked",
            ));
        }
        self.require_active_membership(grant.tenant_id, grant.membership_id)?;
        let mut grants = self
            .direct_grants
            .write()
            .expect("direct-grant lock poisoned");
        if grants
            .iter()
            .any(|row| row.tenant_id == grant.tenant_id && row.id == grant.id)
        {
            return Err(AppError::conflict("capability grant id already exists"));
        }
        grants.push(grant.clone());
        drop(grants);
        self.bump_revision();
        Ok(grant)
    }

    fn revoke_capability(
        &self,
        tenant: TenantId,
        grant_id: Uuid,
        _actor: PrincipalId,
        reason: &str,
    ) -> Result<bool, AppError> {
        validate_revocation_reason(reason)?;
        let mut grants = self
            .direct_grants
            .write()
            .expect("direct-grant lock poisoned");
        let Some(row) = grants
            .iter_mut()
            .find(|row| row.tenant_id == tenant && row.id == grant_id)
        else {
            return Ok(false);
        };
        if row.revoked_at.is_some() {
            return Ok(false);
        }
        let at = OffsetDateTime::now_utc();
        if at < row.granted_at {
            return Err(AppError::validation("capability revocation precedes grant"));
        }
        row.revoked_at = Some(at);
        drop(grants);
        self.bump_revision();
        Ok(true)
    }

    fn hydrate(
        &self,
        tenant: TenantId,
        membership: MembershipId,
    ) -> Result<EffectiveAuthorization, AppError> {
        self.require_active_membership(tenant, membership)?;
        let now = OffsetDateTime::now_utc();
        let mut result = EffectiveAuthorization::default();
        for grant in self
            .direct_grants
            .read()
            .expect("direct-grant lock poisoned")
            .iter()
            .filter(|grant| {
                grant.tenant_id == tenant
                    && grant.membership_id == membership
                    && grant.revoked_at.is_none()
                    && grant.expires_at.is_none_or(|expiry| expiry > now)
            })
        {
            result
                .capabilities
                .entry(grant.capability.clone())
                .or_default()
                .push(grant.conditions.as_array().cloned().unwrap_or_default());
            retain_earliest_expiry(&mut result.next_expiry, grant.expires_at);
        }
        let role_ids: BTreeSet<Uuid> = self
            .assignments
            .read()
            .expect("assignment lock poisoned")
            .iter()
            .filter(|assignment| {
                assignment.tenant_id == tenant
                    && assignment.membership_id == membership
                    && assignment.revoked_at.is_none()
                    && assignment.expires_at.is_none_or(|expiry| expiry > now)
            })
            .filter(|assignment| {
                self.roles
                    .read()
                    .expect("role lock poisoned")
                    .iter()
                    .any(|role| {
                        role.tenant_id == tenant && role.id == assignment.role_id && role.is_active
                    })
            })
            .map(|assignment| assignment.role_id)
            .collect();
        for assignment in self
            .assignments
            .read()
            .expect("assignment lock poisoned")
            .iter()
            .filter(|assignment| {
                assignment.tenant_id == tenant
                    && assignment.membership_id == membership
                    && assignment.revoked_at.is_none()
                    && assignment.expires_at.is_none_or(|expiry| expiry > now)
                    && role_ids.contains(&assignment.role_id)
            })
        {
            retain_earliest_expiry(&mut result.next_expiry, assignment.expires_at);
        }
        for grant in self
            .role_capabilities
            .read()
            .expect("role-capability lock poisoned")
            .iter()
            .filter(|grant| {
                grant.tenant_id == tenant
                    && role_ids.contains(&grant.role_id)
                    && grant.revoked_at.is_none()
            })
        {
            result
                .capabilities
                .entry(grant.capability.clone())
                .or_default()
                .push(grant.conditions.as_array().cloned().unwrap_or_default());
        }
        result.scope_paths = self
            .scope_paths
            .read()
            .expect("scope lock poisoned")
            .iter()
            .filter(|(scope_tenant, scope_membership, _)| {
                *scope_tenant == tenant && *scope_membership == membership
            })
            .map(|(_, _, path)| path.clone())
            .collect();
        result.authorization_revision = *self.revision.read().expect("revision lock poisoned");
        Ok(result)
    }
}

fn retain_earliest_expiry(current: &mut Option<OffsetDateTime>, candidate: Option<OffsetDateTime>) {
    if let Some(candidate) = candidate {
        if current.is_none_or(|existing| candidate < existing) {
            *current = Some(candidate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(tenant: TenantId, key: &str) -> AuthorizationRole {
        let now = OffsetDateTime::now_utc();
        AuthorizationRole {
            id: Uuid::now_v7(),
            tenant_id: tenant,
            role_key: key.into(),
            display_name: key.into(),
            created_by: None,
            is_active: true,
            created_at: now,
            updated_at: now,
        }
    }

    fn empty_conditions() -> serde_json::Value {
        serde_json::json!([])
    }

    #[test]
    fn condition_operator_must_be_supported_before_persisting() {
        let invalid = serde_json::json!([{"field":"invoice.total","op":"contains","value":10}]);
        let result = validate_conditions(&invalid);
        assert!(result.is_err());
    }

    #[test]
    fn condition_field_must_be_canonical_and_bounded() {
        let invalid =
            serde_json::json!([{"field":"invoice.total;DROP TABLE users","op":"eq","value":10}]);
        assert!(validate_conditions(&invalid).is_err());
    }

    #[test]
    fn revoked_role_capability_does_not_block_regrant() {
        let store = InMemoryAuthorizationGrantStore::new();
        let tenant = TenantId::new();
        let role = role(tenant, "billing-reader");
        let role_id = role.id;
        store.create_role(role).unwrap();
        let first = RoleCapabilityGrant {
            id: Uuid::now_v7(),
            tenant_id: tenant,
            role_id,
            capability: "invoice.read".into(),
            granted_by: None,
            conditions: empty_conditions(),
            created_at: OffsetDateTime::now_utc(),
            revoked_at: None,
        };
        let first_id = first.id;
        store.grant_role_capability(first).unwrap();
        assert!(store
            .revoke_role_capability(
                tenant,
                first_id,
                PrincipalId::new(),
                "operator requested revocation"
            )
            .unwrap());
        let second = RoleCapabilityGrant {
            id: Uuid::now_v7(),
            tenant_id: tenant,
            role_id,
            capability: "invoice.read".into(),
            granted_by: None,
            conditions: empty_conditions(),
            created_at: OffsetDateTime::now_utc(),
            revoked_at: None,
        };
        assert!(store.grant_role_capability(second).is_ok());
    }

    #[test]
    fn membership_must_be_active_before_any_grant() {
        let store = InMemoryAuthorizationGrantStore::new();
        let tenant = TenantId::new();
        let membership = MembershipId::new();
        let grant = DirectCapabilityGrant {
            id: Uuid::now_v7(),
            tenant_id: tenant,
            membership_id: membership,
            capability: "invoice.read".into(),
            conditions: empty_conditions(),
            granted_by: None,
            granted_at: OffsetDateTime::now_utc(),
            expires_at: None,
            revoked_at: None,
        };
        assert!(store.grant_capability(grant).is_err());
    }

    #[test]
    fn direct_grant_revocation_is_tombstoned_and_bumps_revision() {
        let store = InMemoryAuthorizationGrantStore::new();
        let tenant = TenantId::new();
        let membership = MembershipId::new();
        store.set_membership_active(tenant, membership, true);
        let grant = DirectCapabilityGrant {
            id: Uuid::now_v7(),
            tenant_id: tenant,
            membership_id: membership,
            capability: "invoice.read".into(),
            conditions: empty_conditions(),
            granted_by: None,
            granted_at: OffsetDateTime::now_utc(),
            expires_at: None,
            revoked_at: None,
        };
        let id = grant.id;
        store.grant_capability(grant).unwrap();
        assert!(store
            .hydrate(tenant, membership)
            .unwrap()
            .capabilities
            .contains_key("invoice.read"));
        assert!(store
            .revoke_capability(
                tenant,
                id,
                PrincipalId::new(),
                "operator requested revocation"
            )
            .unwrap());
        assert!(!store
            .hydrate(tenant, membership)
            .unwrap()
            .capabilities
            .contains_key("invoice.read"));
        assert!(!store
            .revoke_capability(
                tenant,
                id,
                PrincipalId::new(),
                "operator requested revocation"
            )
            .unwrap());
        assert_eq!(
            store
                .hydrate(tenant, membership)
                .unwrap()
                .authorization_revision,
            2
        );
    }

    #[test]
    fn role_grant_requires_same_tenant_active_membership_and_is_hydrated() {
        let store = InMemoryAuthorizationGrantStore::new();
        let tenant = TenantId::new();
        let membership = MembershipId::new();
        store.set_membership_active(tenant, membership, true);
        let role = role(tenant, "billing-reader");
        let role_id = role.id;
        store.create_role(role).unwrap();
        store
            .grant_role_capability(RoleCapabilityGrant {
                id: Uuid::now_v7(),
                tenant_id: tenant,
                role_id,
                capability: "invoice.read".into(),
                granted_by: None,
                conditions: empty_conditions(),
                created_at: OffsetDateTime::now_utc(),
                revoked_at: None,
            })
            .unwrap();
        store
            .assign_role(MembershipRoleAssignment {
                id: Uuid::now_v7(),
                tenant_id: tenant,
                membership_id: membership,
                role_id,
                assigned_by: None,
                assigned_at: OffsetDateTime::now_utc(),
                expires_at: None,
                revoked_at: None,
            })
            .unwrap();
        assert!(store
            .hydrate(tenant, membership)
            .unwrap()
            .capabilities
            .contains_key("invoice.read"));
        assert!(store.hydrate(TenantId::new(), membership).is_err());
    }

    #[test]
    fn expired_role_assignment_does_not_hydrate() {
        let store = InMemoryAuthorizationGrantStore::new();
        let tenant = TenantId::new();
        let membership = MembershipId::new();
        store.set_membership_active(tenant, membership, true);
        let role = role(tenant, "auditor");
        let role_id = role.id;
        store.create_role(role).unwrap();
        store
            .grant_role_capability(RoleCapabilityGrant {
                id: Uuid::now_v7(),
                tenant_id: tenant,
                role_id,
                capability: "audit.read".into(),
                granted_by: None,
                conditions: empty_conditions(),
                created_at: OffsetDateTime::now_utc(),
                revoked_at: None,
            })
            .unwrap();
        let now = OffsetDateTime::now_utc();
        store
            .assign_role(MembershipRoleAssignment {
                id: Uuid::now_v7(),
                tenant_id: tenant,
                membership_id: membership,
                role_id,
                assigned_by: None,
                assigned_at: now - time::Duration::minutes(2),
                expires_at: Some(now - time::Duration::minutes(1)),
                revoked_at: None,
            })
            .unwrap();
        assert!(!store
            .hydrate(tenant, membership)
            .unwrap()
            .capabilities
            .contains_key("audit.read"));
    }
}
