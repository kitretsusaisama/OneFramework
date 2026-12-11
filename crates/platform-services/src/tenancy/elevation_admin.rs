//! Dual-control administration for durable cross-tenant support elevation.
//!
//! A grant requires two independently verified platform execution contexts:
//! the operator requesting access and a distinct approver. This service does
//! not provide an in-memory fallback and does not treat lease preflight as an
//! effect-boundary authorization; protected effects still need KF05 fencing.

use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_contracts::{AuthorizationPort, AuthzRequest};
use eghil_elevation::{
    DurableElevationRepository, ElevationLease, GrantElevationCommand, RevokeElevationCommand,
};
use eghil_foundation::{AppError, LeaseId, PrincipalId, SecurityPlane, TenantId};

const ELEVATION_REQUEST: &str = "support.elevation.request";
const ELEVATION_APPROVE: &str = "support.elevation.approve";
const ELEVATION_REVOKE: &str = "support.elevation.revoke";
const ELEVATION_USE: &str = "support.elevation.use";

pub struct TenantElevationAdministrationService<R>
where
    R: DurableElevationRepository,
{
    repository: Arc<R>,
    authorization: Arc<dyn AuthorizationPort>,
}

impl<R> TenantElevationAdministrationService<R>
where
    R: DurableElevationRepository,
{
    pub fn new(repository: Arc<R>, authorization: Arc<dyn AuthorizationPort>) -> Self {
        Self {
            repository,
            authorization,
        }
    }

    fn require_platform_actor(
        &self,
        context: &ExecutionContext,
        capability: &'static str,
        attributes: Option<&serde_json::Value>,
    ) -> Result<PrincipalId, AppError> {
        context.ensure_verified_host()?;
        if context.plane != SecurityPlane::Platform {
            return Err(AppError::denied(
                "support elevation administration requires verified platform-plane execution",
            ));
        }
        let actor = context.principal.id;
        if actor.is_anonymous() || actor == PrincipalId::system() {
            return Err(AppError::denied(
                "support elevation requires an authenticated non-system platform principal",
            ));
        }
        let decision = self.authorization.authorize(
            context,
            &AuthzRequest {
                capability: Some(capability),
                resource_owner_path: None,
                resource_state: None,
                module_enabled: Some(true),
                attributes,
            },
        );
        if !decision.allowed {
            return Err(AppError::denied(format!(
                "support elevation authorization denied: {}",
                decision.reason.unwrap_or_else(|| decision.via.to_string()),
            )));
        }
        Ok(actor)
    }

    pub async fn grant(
        &self,
        operator_context: &ExecutionContext,
        approver_context: &ExecutionContext,
        lease: ElevationLease,
        operation_key: impl Into<String>,
    ) -> Result<ElevationLease, AppError> {
        let request_attributes = serde_json::json!({
            "target_tenant": lease.target_tenant,
            "capability": lease.capability,
            "scope_paths": lease.scope_paths,
            "reason": lease.reason,
            "read_only": lease.read_only,
            "expires_at": lease.expires_at,
        });
        let operator = self.require_platform_actor(
            operator_context,
            ELEVATION_REQUEST,
            Some(&request_attributes),
        )?;
        let approver = self.require_platform_actor(
            approver_context,
            ELEVATION_APPROVE,
            Some(&request_attributes),
        )?;
        if operator == approver {
            return Err(AppError::denied(
                "support elevation requires a distinct approver principal",
            ));
        }
        if lease.operator != operator || lease.approver != approver {
            return Err(AppError::denied(
                "elevation lease operator/approver must match the independently verified contexts",
            ));
        }
        if lease.target_tenant.is_system() {
            return Err(AppError::validation(
                "support elevation cannot target the reserved system tenant",
            ));
        }
        self.repository
            .grant_durable(GrantElevationCommand {
                lease,
                actor: operator,
                operation_key: operation_key.into(),
            })
            .await
    }

    pub async fn revoke(
        &self,
        context: &ExecutionContext,
        lease_id: LeaseId,
        operation_key: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<bool, AppError> {
        let reason = reason.into();
        let revocation_attributes = serde_json::json!({
            "lease_id": lease_id,
            "reason": reason,
        });
        let actor =
            self.require_platform_actor(context, ELEVATION_REVOKE, Some(&revocation_attributes))?;
        self.repository
            .revoke_durable(RevokeElevationCommand {
                lease_id,
                actor,
                operation_key: operation_key.into(),
                reason,
            })
            .await
    }

    pub async fn active_lease(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        capability: &str,
    ) -> Result<Option<ElevationLease>, AppError> {
        let lookup_attributes = serde_json::json!({
            "target_tenant": target_tenant,
            "capability": capability,
        });
        let operator =
            self.require_platform_actor(context, ELEVATION_USE, Some(&lookup_attributes))?;
        if target_tenant.is_system() {
            return Err(AppError::validation(
                "support elevation cannot target the reserved system tenant",
            ));
        }
        self.repository
            .active_lease_durable(operator, target_tenant, capability)
            .await
    }

    /// Preflight only. Do not use the returned lease as the sole authority for
    /// an external mutation: the effect adapter must revalidate it while
    /// holding the resource-scoped KF05 fence in the same effect boundary.
    pub async fn authorize_resource_preflight(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        capability: &str,
        resource_path: &str,
        is_write: bool,
    ) -> Result<ElevationLease, AppError> {
        let effect_attributes = serde_json::json!({
            "target_tenant": target_tenant,
            "capability": capability,
            "resource_path": resource_path,
            "is_write": is_write,
        });
        let operator =
            self.require_platform_actor(context, ELEVATION_USE, Some(&effect_attributes))?;
        if target_tenant.is_system() {
            return Err(AppError::validation(
                "support elevation cannot target the reserved system tenant",
            ));
        }
        self.repository
            .authorize_resource_durable(
                operator,
                target_tenant,
                capability,
                Some(resource_path),
                is_write,
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_context::{PrincipalContext, TenantContext};
    use eghil_contracts::AuthzDecision;
    use eghil_foundation::ExecutionProfileKind;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use time::OffsetDateTime;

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

    struct CountingRepository(Arc<AtomicUsize>);
    impl CountingRepository {
        fn called(&self) -> AppError {
            self.0.fetch_add(1, Ordering::SeqCst);
            AppError::persistence("unexpected repository call in negative test")
        }
    }

    impl DurableElevationRepository for CountingRepository {
        async fn grant_durable(
            &self,
            _command: GrantElevationCommand,
        ) -> Result<ElevationLease, AppError> {
            Err(self.called())
        }

        async fn active_lease_durable(
            &self,
            _operator: PrincipalId,
            _tenant: TenantId,
            _capability: &str,
        ) -> Result<Option<ElevationLease>, AppError> {
            Err(self.called())
        }

        async fn authorize_resource_durable(
            &self,
            _operator: PrincipalId,
            _tenant: TenantId,
            _capability: &str,
            _resource_path: Option<&str>,
            _is_write: bool,
        ) -> Result<ElevationLease, AppError> {
            Err(self.called())
        }

        async fn revoke_durable(&self, _command: RevokeElevationCommand) -> Result<bool, AppError> {
            Err(self.called())
        }
    }

    fn builder_context(plane: SecurityPlane) -> Arc<ExecutionContext> {
        let tenant = TenantId::new();
        ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: None,
            })
            .tenant(TenantContext {
                id: tenant,
                slug: "operator-context".into(),
                plan: "test".into(),
            })
            // A tenant-plane *mutation* profile also requires a resolved scope
            // snapshot. Attaching one lets the test reach the repository gate it
            // names instead of stopping at the builder. The snapshot is bound to
            // the same tenant, so it cannot mask a cross-tenant bug.
            .scope(eghil_context::ScopeSnapshot {
                tenant_id: Some(tenant),
                nodes: Vec::new(),
                revision: eghil_foundation::AuthorizationRevision::ZERO,
                computed_at: OffsetDateTime::now_utc(),
            })
            .plane(plane)
            .build()
            .expect("test context builds")
    }

    #[tokio::test]
    async fn unverified_or_tenant_plane_context_cannot_reach_elevation_repository() {
        let calls = Arc::new(AtomicUsize::new(0));
        let repository = Arc::new(CountingRepository(calls.clone()));
        let service = TenantElevationAdministrationService::new(repository, Arc::new(AllowAll));
        let tenant_context = builder_context(SecurityPlane::Tenant);
        let platform_context = builder_context(SecurityPlane::Platform);

        assert!(service
            .active_lease(&tenant_context, TenantId::new(), "support.view")
            .await
            .is_err());
        assert!(service
            .active_lease(&platform_context, TenantId::new(), "support.view")
            .await
            .is_err());
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "unverified contexts must fail before persistence"
        );
    }
}
