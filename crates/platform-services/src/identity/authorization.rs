//! Authenticated administration of tenant roles and capability grants.
//!
//! Mutation attribution is derived exclusively from a verified host execution
//! context. Caller-supplied principal IDs, tenant IDs, actor IDs and timestamps
//! are never accepted as authority.

use std::sync::Arc;

use keel_context::ExecutionContext;
use keel_contracts::{AuthorizationPort, AuthzRequest};
use keel_foundation::{AppError, PrincipalId, TenantId};
use keel_identity::authorization::{
    AuthorizationGrantStore, AuthorizationRole, DirectCapabilityGrant, MembershipRoleAssignment,
    RoleCapabilityGrant,
};
use time::OffsetDateTime;
use uuid::Uuid;

const ROLE_MANAGE: &str = "identity.roles.manage";
const CAPABILITY_GRANT: &str = "identity.capabilities.grant";
const ROLE_ASSIGN: &str = "identity.roles.assign";

pub struct AuthorizationAdministrationService {
    store: Arc<dyn AuthorizationGrantStore>,
    authorization: Arc<dyn AuthorizationPort>,
}

impl AuthorizationAdministrationService {
    pub fn new(
        store: Arc<dyn AuthorizationGrantStore>,
        authorization: Arc<dyn AuthorizationPort>,
    ) -> Self {
        Self {
            store,
            authorization,
        }
    }

    fn require_actor(
        &self,
        context: &ExecutionContext,
        capability: &'static str,
    ) -> Result<(PrincipalId, TenantId), AppError> {
        context.ensure_verified_host()?;
        let tenant = context.tenant_id().ok_or_else(|| {
            AppError::denied("tenant authorization administration requires a tenant context")
        })?;
        let decision = self.authorization.authorize(
            context,
            &AuthzRequest {
                capability: Some(capability),
                resource_owner_path: None,
                resource_state: None,
                module_enabled: Some(true),
                module: None,
                attributes: None,
            },
        );
        if !decision.allowed {
            return Err(AppError::denied(format!(
                "authorization administration denied: {}",
                decision.reason.unwrap_or_else(|| decision.via.to_string()),
            )));
        }
        Ok((context.principal.id, tenant))
    }

    pub fn create_role(
        &self,
        context: &ExecutionContext,
        mut role: AuthorizationRole,
    ) -> Result<AuthorizationRole, AppError> {
        let (actor, tenant) = self.require_actor(context, ROLE_MANAGE)?;
        if role.tenant_id != tenant {
            return Err(AppError::denied(
                "role tenant differs from authenticated execution tenant",
            ));
        }
        role.created_by = Some(actor);
        let now = OffsetDateTime::now_utc();
        role.created_at = now;
        role.updated_at = now;
        self.store.create_role(role)
    }

    pub fn set_role_active(
        &self,
        context: &ExecutionContext,
        role_id: Uuid,
        active: bool,
    ) -> Result<(), AppError> {
        let (actor, tenant) = self.require_actor(context, ROLE_MANAGE)?;
        self.store.set_role_active(tenant, role_id, active, actor)
    }

    pub fn grant_role_capability(
        &self,
        context: &ExecutionContext,
        mut grant: RoleCapabilityGrant,
    ) -> Result<(), AppError> {
        let (actor, tenant) = self.require_actor(context, CAPABILITY_GRANT)?;
        if grant.tenant_id != tenant {
            return Err(AppError::denied(
                "role capability tenant differs from authenticated execution tenant",
            ));
        }
        grant.granted_by = Some(actor);
        grant.created_at = OffsetDateTime::now_utc();
        grant.revoked_at = None;
        self.store.grant_role_capability(grant)
    }

    pub fn assign_role(
        &self,
        context: &ExecutionContext,
        mut assignment: MembershipRoleAssignment,
    ) -> Result<MembershipRoleAssignment, AppError> {
        let (actor, tenant) = self.require_actor(context, ROLE_ASSIGN)?;
        if assignment.tenant_id != tenant {
            return Err(AppError::denied(
                "role assignment tenant differs from authenticated execution tenant",
            ));
        }
        assignment.assigned_by = Some(actor);
        assignment.assigned_at = OffsetDateTime::now_utc();
        assignment.revoked_at = None;
        self.store.assign_role(assignment)
    }

    pub fn grant_capability(
        &self,
        context: &ExecutionContext,
        mut grant: DirectCapabilityGrant,
    ) -> Result<DirectCapabilityGrant, AppError> {
        let (actor, tenant) = self.require_actor(context, CAPABILITY_GRANT)?;
        if grant.tenant_id != tenant {
            return Err(AppError::denied(
                "capability grant tenant differs from authenticated execution tenant",
            ));
        }
        grant.granted_by = Some(actor);
        grant.granted_at = OffsetDateTime::now_utc();
        grant.revoked_at = None;
        self.store.grant_capability(grant)
    }

    pub fn revoke_role_capability(
        &self,
        context: &ExecutionContext,
        grant_id: Uuid,
        reason: &str,
    ) -> Result<bool, AppError> {
        let (actor, tenant) = self.require_actor(context, CAPABILITY_GRANT)?;
        keel_identity::authorization::validate_revocation_reason(reason)?;
        self.store
            .revoke_role_capability(tenant, grant_id, actor, reason)
    }

    pub fn revoke_role_assignment(
        &self,
        context: &ExecutionContext,
        assignment_id: Uuid,
        reason: &str,
    ) -> Result<bool, AppError> {
        let (actor, tenant) = self.require_actor(context, ROLE_ASSIGN)?;
        keel_identity::authorization::validate_revocation_reason(reason)?;
        self.store
            .revoke_role_assignment(tenant, assignment_id, actor, reason)
    }

    pub fn revoke_capability(
        &self,
        context: &ExecutionContext,
        grant_id: Uuid,
        reason: &str,
    ) -> Result<bool, AppError> {
        let (actor, tenant) = self.require_actor(context, CAPABILITY_GRANT)?;
        keel_identity::authorization::validate_revocation_reason(reason)?;
        self.store
            .revoke_capability(tenant, grant_id, actor, reason)
    }

    pub fn current_revision(&self) -> Result<u64, AppError> {
        self.store.current_revision()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_context::{PrincipalContext, TenantContext};
    use keel_contracts::{AuthorizationPort, AuthzDecision};
    use keel_foundation::ExecutionProfileKind;
    use keel_identity::authorization::AuthorizationRevisionReader;

    struct AllowAll;
    impl AuthorizationPort for AllowAll {
        fn authorize(
            &self,
            _context: &ExecutionContext,
            _request: &AuthzRequest<'_>,
        ) -> AuthzDecision {
            AuthzDecision::allow("test.allow")
        }
    }

    #[test]
    fn builder_issued_context_cannot_mutate_authorization_even_with_permissive_policy() {
        let store = Arc::new(keel_identity::InMemoryAuthorizationGrantStore::new());
        let service = AuthorizationAdministrationService::new(store.clone(), Arc::new(AllowAll));
        let tenant = TenantId::new();
        let principal = PrincipalId::new();
        let context =
            ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
                .principal(PrincipalContext {
                    id: principal,
                    display: None,
                })
                .tenant(TenantContext {
                    id: tenant,
                    slug: "tenant-test".into(),
                    plan: "test".into(),
                })
                .build()
                .expect("read context builds");
        let role = AuthorizationRole {
            id: Uuid::now_v7(),
            tenant_id: tenant,
            role_key: "billing-admin".into(),
            display_name: "Billing Admin".into(),
            created_by: None,
            is_active: true,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        };
        let error = service
            .create_role(&context, role)
            .expect_err("unverified context must be rejected");
        assert!(error.to_string().contains("verified host"));
        assert_eq!(service.current_revision().expect("revision is readable"), 0);
    }
}
