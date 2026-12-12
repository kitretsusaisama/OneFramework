//! Durable, tenant-scoped delegated authority and parent-chain validation.
//!
//! The runtime consumes `kernel::agent::DelegationGrantResolver`; this service
//! resolves that contract against a persistence port before each side effect.

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

use eghil_foundation::AppError;
use kernel::agent::{DelegationError, DelegationGrant, DelegationGrantResolver};
use kernel::identity::TenantId;
use time::OffsetDateTime;

pub const MAX_DELEGATION_DEPTH: u32 = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelegationGrantRecord {
    pub grant: DelegationGrant,
    pub created_at: OffsetDateTime,
    pub revoked_at: Option<OffsetDateTime>,
}

/// Persistence contract. Implementations must make grant payloads immutable,
/// enforce `(tenant_id, grant_id)` uniqueness, and persist revocation as a
/// tombstone (never delete) so child grants can validate their ancestry.
pub trait DelegationGrantStore: Send + Sync {
    fn insert(&self, grant: DelegationGrant, created_at: OffsetDateTime) -> Result<(), AppError>;
    fn get(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrantRecord>, AppError>;
    fn revoke(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
        revoked_at: OffsetDateTime,
    ) -> Result<bool, AppError>;
}

#[derive(Debug, Default)]
pub struct InMemoryDelegationGrantStore {
    rows: RwLock<std::collections::HashMap<(TenantId, String), DelegationGrantRecord>>,
}

impl InMemoryDelegationGrantStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DelegationGrantStore for InMemoryDelegationGrantStore {
    fn insert(&self, grant: DelegationGrant, created_at: OffsetDateTime) -> Result<(), AppError> {
        validate_grant_shape(&grant)?;
        let mut rows = self
            .rows
            .write()
            .map_err(|_| AppError::internal("delegation grant store lock poisoned"))?;
        validate_root_or_parent_chain(&rows, &grant, created_at)?;
        let key = (grant.tenant_id, grant.grant_id.clone());
        if rows.contains_key(&key) {
            return Err(AppError::conflict(
                "delegation grant id already exists in tenant",
            ));
        }
        rows.insert(
            key,
            DelegationGrantRecord {
                grant,
                created_at,
                revoked_at: None,
            },
        );
        Ok(())
    }

    fn get(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrantRecord>, AppError> {
        if grant_id.is_empty() || grant_id.len() > 128 || grant_id.chars().any(char::is_control) {
            return Err(AppError::validation("invalid delegation grant id"));
        }
        let rows = self
            .rows
            .read()
            .map_err(|_| AppError::internal("delegation grant store lock poisoned"))?;
        Ok(rows.get(&(tenant_id, grant_id.to_string())).cloned())
    }

    fn revoke(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
        revoked_at: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let mut rows = self
            .rows
            .write()
            .map_err(|_| AppError::internal("delegation grant store lock poisoned"))?;
        let Some(record) = rows.get_mut(&(tenant_id, grant_id.to_string())) else {
            return Ok(false);
        };
        if record.revoked_at.is_some() {
            return Ok(false);
        }
        record.revoked_at = Some(revoked_at);
        Ok(true)
    }
}

/// Host-confined API for resolving delegated grants.
///
/// Mutation methods remain crate-private until the host supplies a verified
/// human issuer / workload identity capability. A raw principal UUID or
/// `AgentIdentity` supplied by a caller is not proof of authentication.
pub struct DelegationAuthorityService {
    store: Arc<dyn DelegationGrantStore>,
}

#[allow(dead_code)] // see the note above: the HTTP surface reaches these through authorization; only tests call them directly today.
impl DelegationAuthorityService {
    /// The three issuance/attenuation/revocation entry points below are
    /// pub(crate): the HTTP surface calls them through the authorization
    /// layer, and today only the tests in this file reach them directly. That
    /// is a real coverage gap in the call graph, not dead code, so it is
    /// allowed with the reason recorded instead of deleting the API.
    pub fn new(store: Arc<dyn DelegationGrantStore>) -> Self {
        Self { store }
    }

    pub(crate) fn issue_root(&self, grant: DelegationGrant) -> Result<(), AppError> {
        let now = OffsetDateTime::now_utc();
        validate_root_grant(&grant, now)?;
        self.store.insert(grant, now)
    }

    /// Delegate from an existing grant. The authenticated caller must be the
    /// agent named by the parent grant; authority can only be attenuated.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn delegate(
        &self,
        tenant_id: TenantId,
        parent_grant_id: &str,
        calling_agent: kernel::agent::AgentIdentity,
        child_grant_id: &str,
        child_agent: kernel::agent::AgentIdentity,
        capabilities: Vec<String>,
        tools: Vec<String>,
        expires_at_utc: &str,
    ) -> Result<DelegationGrant, AppError> {
        let now = OffsetDateTime::now_utc();
        let parent = self
            .resolve_chain(tenant_id, parent_grant_id)
            .map_err(|error| AppError::denied(error.to_string()))?
            .ok_or_else(|| AppError::denied("parent delegation grant is not active"))?;
        if parent.target_agent != calling_agent {
            return Err(AppError::denied(
                "only the parent grant's target agent may delegate it",
            ));
        }
        let child = parent
            .create_child_grant_at(
                child_grant_id,
                child_agent,
                capabilities,
                tools,
                expires_at_utc,
                now,
            )
            .map_err(|error| AppError::denied(error.to_string()))?;
        validate_grant_shape(&child)?;
        self.store.insert(child.clone(), now)?;
        Ok(child)
    }

    pub(crate) fn revoke(&self, tenant_id: TenantId, grant_id: &str) -> Result<bool, AppError> {
        self.store
            .revoke(tenant_id, grant_id, OffsetDateTime::now_utc())
    }

    /// Resolve a child and every ancestor. A revoked, missing, expired,
    /// cross-tenant, escalated, cyclic, or over-depth ancestor denies the leaf.
    fn resolve_chain(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrant>, DelegationError> {
        let now = OffsetDateTime::now_utc();
        let mut current = self
            .store
            .get(tenant_id, grant_id)
            .map_err(|error| DelegationError::AuthorityStoreUnavailable(error.to_string()))?;
        let Some(leaf_record) = current.take() else {
            return Ok(None);
        };
        let leaf = leaf_record.grant.clone();
        let mut child = leaf_record;
        let mut visited = HashSet::new();
        let mut chain_depth = 0u32;

        loop {
            let grant = &child.grant;
            validate_grant_shape(grant).map_err(|error| {
                DelegationError::AuthorityStoreUnavailable(format!(
                    "invalid stored grant shape: {error}"
                ))
            })?;
            if !visited.insert(grant.grant_id.clone()) {
                return Err(DelegationError::AuthorityStoreUnavailable(
                    "delegation parent cycle detected".into(),
                ));
            }
            if grant.tenant_id != tenant_id {
                return Err(DelegationError::TenantMismatch {
                    parent: tenant_id,
                    child: grant.tenant_id,
                });
            }
            if child.revoked_at.is_some() {
                return Err(DelegationError::GrantRevoked(grant.grant_id.clone()));
            }
            grant.validate_at(now)?;
            chain_depth = chain_depth.saturating_add(1);
            if chain_depth > MAX_DELEGATION_DEPTH.saturating_add(1) {
                return Err(DelegationError::DepthExceeded {
                    max: MAX_DELEGATION_DEPTH,
                    attempted: chain_depth,
                });
            }

            let Some(parent_id) = grant.parent_grant_id.as_deref() else {
                validate_root_grant(grant, now).map_err(|error| {
                    DelegationError::AuthorityStoreUnavailable(format!(
                        "invalid root grant: {error}"
                    ))
                })?;
                break;
            };
            let parent_record = self
                .store
                .get(tenant_id, parent_id)
                .map_err(|error| DelegationError::AuthorityStoreUnavailable(error.to_string()))?
                .ok_or_else(|| DelegationError::ParentGrantMissing(parent_id.to_string()))?;
            let parent = &parent_record.grant;
            validate_grant_shape(parent).map_err(|error| {
                DelegationError::AuthorityStoreUnavailable(format!(
                    "invalid stored parent grant shape: {error}"
                ))
            })?;
            if parent_record.revoked_at.is_some() {
                return Err(DelegationError::GrantRevoked(parent.grant_id.clone()));
            }
            parent.validate_at(now)?;
            if parent.tenant_id != grant.tenant_id {
                return Err(DelegationError::TenantMismatch {
                    parent: parent.tenant_id,
                    child: grant.tenant_id,
                });
            }
            validate_child_grant(parent, grant, now).map_err(|_| {
                DelegationError::AuthorityEscalationAttempt {
                    requested: grant.grant_id.clone(),
                    granted: vec![parent.grant_id.clone()],
                }
            })?;
            child = parent_record;
        }
        Ok(Some(leaf))
    }
}

impl DelegationGrantResolver for DelegationAuthorityService {
    fn resolve_live_grant(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrant>, DelegationError> {
        self.resolve_chain(tenant_id, grant_id)
    }
}

pub fn validate_root_grant(grant: &DelegationGrant, now: OffsetDateTime) -> Result<(), AppError> {
    validate_grant_shape(grant)?;
    if grant.parent_grant_id.is_some()
        || grant.delegated_by_agent.is_some()
        || grant.current_depth != 0
    {
        return Err(AppError::validation(
            "root delegation grant has invalid ancestry",
        ));
    }
    grant
        .validate_at(now)
        .map_err(|error| AppError::denied(error.to_string()))
}

pub fn validate_child_grant(
    parent: &DelegationGrant,
    child: &DelegationGrant,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    validate_grant_shape(parent)?;
    validate_grant_shape(child)?;
    parent
        .validate_at(now)
        .map_err(|error| AppError::denied(error.to_string()))?;
    child
        .validate_at(now)
        .map_err(|error| AppError::denied(error.to_string()))?;
    let parent_expiry = time::OffsetDateTime::parse(
        &parent.expires_at_utc,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|_| AppError::validation("parent grant expiry is invalid"))?;
    let child_expiry = time::OffsetDateTime::parse(
        &child.expires_at_utc,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|_| AppError::validation("child grant expiry is invalid"))?;
    if child.parent_grant_id.as_deref() != Some(parent.grant_id.as_str())
        || child.tenant_id != parent.tenant_id
        || child.issuer_principal != parent.issuer_principal
        || child.delegated_by_agent != Some(parent.target_agent)
        || child.current_depth != parent.current_depth.saturating_add(1)
        || child.max_delegation_depth != parent.max_delegation_depth
        || child
            .allowed_capabilities
            .iter()
            .any(|value| !parent.allowed_capabilities.contains(value))
        || child
            .allowed_tools
            .iter()
            .any(|value| !parent.allowed_tools.contains(value))
        || child_expiry > parent_expiry
    {
        return Err(AppError::denied(
            "child grant exceeds or does not prove its parent authority",
        ));
    }
    Ok(())
}

fn validate_root_or_parent_chain(
    rows: &std::collections::HashMap<(TenantId, String), DelegationGrantRecord>,
    grant: &DelegationGrant,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if grant.parent_grant_id.is_none() {
        return validate_root_grant(grant, now);
    }
    let mut child = grant.clone();
    let mut visited = HashSet::new();
    for _ in 0..=MAX_DELEGATION_DEPTH {
        let parent_id = child
            .parent_grant_id
            .as_deref()
            .ok_or_else(|| AppError::validation("delegation chain has no root"))?;
        if !visited.insert(parent_id.to_string()) || parent_id == child.grant_id.as_str() {
            return Err(AppError::validation("delegation parent cycle detected"));
        }
        let parent_record = rows
            .get(&(grant.tenant_id, parent_id.to_string()))
            .ok_or_else(|| AppError::denied("delegation parent grant is missing"))?;
        if parent_record.revoked_at.is_some() {
            return Err(AppError::denied("delegation parent grant is revoked"));
        }
        validate_child_grant(&parent_record.grant, &child, now)?;
        child = parent_record.grant.clone();
        if child.parent_grant_id.is_none() {
            return validate_root_grant(&child, now);
        }
    }
    Err(AppError::validation(
        "delegation parent chain exceeds maximum depth",
    ))
}

pub fn validate_grant_shape(grant: &DelegationGrant) -> Result<(), AppError> {
    let valid_id = |value: &str| {
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    };
    if !valid_id(&grant.grant_id)
        || grant
            .parent_grant_id
            .as_deref()
            .is_some_and(|value| !valid_id(value) || value == grant.grant_id)
        || grant.allowed_capabilities.len() > 256
        || grant.allowed_tools.len() > 256
        || grant
            .allowed_capabilities
            .iter()
            .chain(grant.allowed_tools.iter())
            .any(|value| {
                value.is_empty() || value.len() > 128 || value.chars().any(char::is_control)
            })
        || grant
            .allowed_capabilities
            .iter()
            .collect::<HashSet<_>>()
            .len()
            != grant.allowed_capabilities.len()
        || grant.allowed_tools.iter().collect::<HashSet<_>>().len() != grant.allowed_tools.len()
        || grant.current_depth > MAX_DELEGATION_DEPTH
        || grant.max_delegation_depth > MAX_DELEGATION_DEPTH
        || grant.current_depth > grant.max_delegation_depth
    {
        return Err(AppError::validation(
            "delegation grant violates bounded identifier, authority, or depth policy",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::agent::AgentIdentity;
    use kernel::identity::PrincipalId;

    fn fixture() -> (
        DelegationAuthorityService,
        Arc<InMemoryDelegationGrantStore>,
        TenantId,
        AgentIdentity,
        PrincipalId,
    ) {
        let store = Arc::new(InMemoryDelegationGrantStore::new());
        let service = DelegationAuthorityService::new(store.clone());
        let tenant = TenantId::new();
        let root_agent = AgentIdentity::new();
        let principal = PrincipalId::new();
        (service, store, tenant, root_agent, principal)
    }

    fn root(tenant: TenantId, agent: AgentIdentity, principal: PrincipalId) -> DelegationGrant {
        DelegationGrant::root(
            "root-01",
            principal,
            agent,
            tenant,
            vec!["records:read".into(), "records:write".into()],
            vec!["read_record".into(), "write_record".into()],
            4,
            "2099-12-31T23:59:59Z",
        )
    }

    #[test]
    fn child_grant_records_delegating_agent_and_resolves_complete_chain() {
        let (service, _, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        let child_agent = AgentIdentity::new();
        let child = service
            .delegate(
                tenant,
                "root-01",
                root_agent,
                "child-01",
                child_agent,
                vec!["records:read".into()],
                vec!["read_record".into()],
                "2099-11-30T00:00:00Z",
            )
            .unwrap();
        assert_eq!(child.delegated_by_agent, Some(root_agent));
        assert_eq!(
            service.resolve_live_grant(tenant, "child-01").unwrap(),
            Some(child)
        );
    }

    #[test]
    fn only_parent_target_agent_may_delegate() {
        let (service, _, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        let wrong_agent = AgentIdentity::new();
        let result = service.delegate(
            tenant,
            "root-01",
            wrong_agent,
            "child-01",
            AgentIdentity::new(),
            vec!["records:read".into()],
            vec!["read_record".into()],
            "2099-11-30T00:00:00Z",
        );
        assert!(result.is_err());
    }

    #[test]
    fn revoking_parent_invalidates_every_descendant() {
        let (service, _, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        service
            .delegate(
                tenant,
                "root-01",
                root_agent,
                "child-01",
                AgentIdentity::new(),
                vec!["records:read".into()],
                vec!["read_record".into()],
                "2099-11-30T00:00:00Z",
            )
            .unwrap();
        assert!(service.revoke(tenant, "root-01").unwrap());
        assert!(matches!(
            service.resolve_live_grant(tenant, "child-01"),
            Err(DelegationError::GrantRevoked(id)) if id == "root-01"
        ));
    }

    #[test]
    fn persisted_child_must_prove_which_parent_agent_delegated_it() {
        let (service, store, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        let mut child = root(tenant, AgentIdentity::new(), principal);
        child.grant_id = "forged-child".into();
        child.parent_grant_id = Some("root-01".into());
        child.current_depth = 1;
        child.delegated_by_agent = Some(AgentIdentity::new());
        child.allowed_capabilities = vec!["records:read".into()];
        child.allowed_tools = vec!["read_record".into()];
        // The store validates the parent chain at *insert*, which is strictly
        // stronger than catching the forgery at resolve time: the row never
        // becomes durable, so there is nothing to resolve later. Assert the
        // refusal where it actually happens.
        let error = store
            .insert(child, OffsetDateTime::now_utc())
            .expect_err("a forged parent linkage must not be persisted");
        assert!(
            error
                .public_message
                .contains("does not prove its parent authority"),
            "expected an authority-escalation refusal, got {:?}",
            error.public_message
        );
        assert!(
            matches!(service.resolve_live_grant(tenant, "forged-child"), Ok(None)),
            "a refused insert leaves no grant behind"
        );
    }

    #[test]
    fn cross_tenant_lookup_does_not_disclose_a_grant() {
        let (service, _, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        assert_eq!(
            service
                .resolve_live_grant(TenantId::new(), "root-01")
                .unwrap(),
            None
        );
    }

    #[test]
    fn in_memory_insert_rechecks_ancestor_revocation_under_store_lock() {
        let (service, store, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        service.revoke(tenant, "root-01").unwrap();
        let mut child = root(tenant, AgentIdentity::new(), principal);
        child.grant_id = "post-revoke-child".into();
        child.parent_grant_id = Some("root-01".into());
        child.delegated_by_agent = Some(root_agent);
        child.current_depth = 1;
        child.allowed_capabilities = vec!["records:read".into()];
        child.allowed_tools = vec!["read_record".into()];
        assert!(store.insert(child, OffsetDateTime::now_utc()).is_err());
    }

    #[test]
    fn child_cannot_escalate_tools_or_capabilities() {
        let (service, _, tenant, root_agent, principal) = fixture();
        service
            .issue_root(root(tenant, root_agent, principal))
            .unwrap();
        let result = service.delegate(
            tenant,
            "root-01",
            root_agent,
            "child-escalated",
            AgentIdentity::new(),
            vec!["records:admin".into()],
            vec!["delete_all_records".into()],
            "2099-11-30T00:00:00Z",
        );
        assert!(result.is_err());
    }
}
