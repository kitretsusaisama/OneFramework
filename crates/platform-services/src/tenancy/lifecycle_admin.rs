//! Authenticated application boundary for durable tenant lifecycle operations.
//!
//! Tenant and actor identity are derived from a verified host execution
//! context. Callers can provide optimistic revisions and idempotency keys,
//! but cannot choose the tenant, actor, audit action, or database timestamp.

use std::sync::Arc;

use keel_context::ExecutionContext;
use keel_contracts::{AuthorizationPort, AuthzRequest};
use keel_foundation::{AppError, PrincipalId, SecurityPlane, TenantId};

use super::lifecycle::{
    AllocateTenantResourceCommand, CreateTenantLifecycleCommand, DurableTenantLifecycleRepository,
    ReleaseTenantQuarantineCommand, ReleaseTenantResourceCommand, TenantLifecycleError,
    TenantLifecycleState, TenantProfile, TransitionTenantLifecycleCommand,
    VersionedTenantLifecycle,
};

const LIFECYCLE_READ: &str = "tenant.lifecycle.read";
const LIFECYCLE_MANAGE: &str = "tenant.lifecycle.manage";
const RESOURCE_ALLOCATE: &str = "tenant.resources.allocate";
const RESOURCE_RELEASE: &str = "tenant.resources.release";
const QUARANTINE_RELEASE_REQUEST: &str = "tenant.quarantine.release.request";
const QUARANTINE_RELEASE_APPROVE: &str = "tenant.quarantine.release.approve";

/// Verified-context façade over the durable tenant lifecycle repository.
///
/// This service deliberately has no in-memory fallback. Production hosts must
/// inject a PostgreSQL or MySQL durable repository at construction time.
pub struct TenantLifecycleAdministrationService<R>
where
    R: DurableTenantLifecycleRepository,
{
    repository: Arc<R>,
    authorization: Arc<dyn AuthorizationPort>,
}

impl<R> TenantLifecycleAdministrationService<R>
where
    R: DurableTenantLifecycleRepository,
{
    pub fn new(repository: Arc<R>, authorization: Arc<dyn AuthorizationPort>) -> Self {
        Self {
            repository,
            authorization,
        }
    }

    fn require_actor(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        capability: &'static str,
    ) -> Result<PrincipalId, AppError> {
        context.ensure_verified_host()?;
        if target_tenant.is_system() {
            return Err(AppError::validation(
                "tenant lifecycle administration cannot target the reserved system tenant",
            ));
        }
        if context.plane != SecurityPlane::Platform {
            return Err(AppError::denied(
                "tenant lifecycle administration requires verified platform-plane execution",
            ));
        }
        let actor = context.principal.id;
        if actor.is_anonymous() || actor == PrincipalId::system() {
            return Err(AppError::denied(
                "tenant lifecycle administration requires an authenticated non-system platform principal",
            ));
        }
        let attributes = serde_json::json!({ "target_tenant": target_tenant });
        let decision = self.authorization.authorize(
            context,
            &AuthzRequest {
                capability: Some(capability),
                resource_owner_path: None,
                resource_state: None,
                module_enabled: Some(true),
                module: None,
                attributes: Some(&attributes),
            },
        );
        if !decision.allowed {
            return Err(AppError::denied(format!(
                "tenant lifecycle authorization denied: {}",
                decision.reason.unwrap_or_else(|| decision.via.to_string()),
            )));
        }
        Ok(actor)
    }

    pub async fn create_requested(
        &self,
        context: &ExecutionContext,
        profile: TenantProfile,
        operation_key: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<VersionedTenantLifecycle, AppError> {
        let actor = self.require_actor(context, profile.id, LIFECYCLE_MANAGE)?;
        self.repository
            .create_requested(CreateTenantLifecycleCommand {
                profile,
                actor,
                operation_key: operation_key.into(),
                reason: reason.into(),
            })
            .await
            .map_err(map_lifecycle_error)
    }

    pub async fn get_versioned(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
    ) -> Result<VersionedTenantLifecycle, AppError> {
        let _actor = self.require_actor(context, target_tenant, LIFECYCLE_READ)?;
        self.repository
            .get_versioned(&target_tenant)
            .await
            .map_err(map_lifecycle_error)
    }

    pub async fn transition(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        expected_revision: u64,
        target_state: TenantLifecycleState,
        operation_key: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<VersionedTenantLifecycle, AppError> {
        let actor = self.require_actor(context, target_tenant, LIFECYCLE_MANAGE)?;
        self.repository
            .transition_durable(TransitionTenantLifecycleCommand {
                tenant_id: target_tenant,
                actor,
                operation_key: operation_key.into(),
                expected_revision,
                reason: reason.into(),
                target_state,
            })
            .await
            .map_err(map_lifecycle_error)
    }

    pub async fn allocate_resource(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        expected_revision: u64,
        operation_key: impl Into<String>,
        resource: impl Into<String>,
        amount: u64,
        reason: impl Into<String>,
    ) -> Result<VersionedTenantLifecycle, AppError> {
        let actor = self.require_actor(context, target_tenant, RESOURCE_ALLOCATE)?;
        self.repository
            .allocate_resource_durable(AllocateTenantResourceCommand {
                tenant_id: target_tenant,
                actor,
                operation_key: operation_key.into(),
                expected_revision,
                resource: resource.into(),
                amount,
                reason: reason.into(),
            })
            .await
            .map_err(map_lifecycle_error)
    }

    pub async fn release_resource(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        expected_revision: u64,
        operation_key: impl Into<String>,
        resource: impl Into<String>,
        amount: u64,
        reason: impl Into<String>,
    ) -> Result<VersionedTenantLifecycle, AppError> {
        let actor = self.require_actor(context, target_tenant, RESOURCE_RELEASE)?;
        self.repository
            .release_resource_durable(ReleaseTenantResourceCommand {
                tenant_id: target_tenant,
                actor,
                operation_key: operation_key.into(),
                expected_revision,
                resource: resource.into(),
                amount,
                reason: reason.into(),
            })
            .await
            .map_err(map_lifecycle_error)
    }

    /// Clear quarantine only after two independently verified platform
    /// principals approve the release. The result is Suspended, never Active.
    pub async fn release_quarantine(
        &self,
        requester_context: &ExecutionContext,
        approver_context: &ExecutionContext,
        target_tenant: TenantId,
        expected_revision: u64,
        operation_key: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<VersionedTenantLifecycle, AppError> {
        let actor =
            self.require_actor(requester_context, target_tenant, QUARANTINE_RELEASE_REQUEST)?;
        let approver =
            self.require_actor(approver_context, target_tenant, QUARANTINE_RELEASE_APPROVE)?;
        if actor == approver {
            return Err(AppError::denied(
                "quarantine release requires an independent approver principal",
            ));
        }
        self.repository
            .release_quarantine_durable(ReleaseTenantQuarantineCommand {
                tenant_id: target_tenant,
                actor,
                approver,
                operation_key: operation_key.into(),
                expected_revision,
                reason: reason.into(),
            })
            .await
            .map_err(map_lifecycle_error)
    }
}

fn map_lifecycle_error(error: TenantLifecycleError) -> AppError {
    match error {
        TenantLifecycleError::NotFound(tenant) => {
            AppError::not_found(format!("tenant lifecycle {tenant}"))
        }
        TenantLifecycleError::InvalidTransition { .. }
        | TenantLifecycleError::InvalidResource(_) => AppError::validation(error.to_string()),
        TenantLifecycleError::RevisionConflict { .. }
        | TenantLifecycleError::IdempotencyConflict(_)
        | TenantLifecycleError::AlreadyExists(_)
        | TenantLifecycleError::ResourceUnderflow { .. } => AppError::conflict(error.to_string()),
        TenantLifecycleError::Suspended(_, _) => AppError::denied(error.to_string()),
        TenantLifecycleError::QuotaExceeded { .. } => AppError::conflict(error.to_string()),
        TenantLifecycleError::Storage(_) => {
            AppError::persistence("tenant lifecycle persistence operation failed")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_context::{PrincipalContext, TenantContext};
    use keel_contracts::AuthzDecision;
    use keel_foundation::ExecutionProfileKind;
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

    struct CountingRepository {
        calls: Arc<AtomicUsize>,
    }

    impl CountingRepository {
        fn called(&self) -> TenantLifecycleError {
            self.calls.fetch_add(1, Ordering::SeqCst);
            TenantLifecycleError::Storage("unexpected repository call in negative test".into())
        }
    }

    impl DurableTenantLifecycleRepository for CountingRepository {
        async fn create_requested(
            &self,
            _command: CreateTenantLifecycleCommand,
        ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
            Err(self.called())
        }

        async fn get_versioned(
            &self,
            _tenant_id: &TenantId,
        ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
            Err(self.called())
        }

        async fn transition_durable(
            &self,
            _command: TransitionTenantLifecycleCommand,
        ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
            Err(self.called())
        }

        async fn allocate_resource_durable(
            &self,
            _command: AllocateTenantResourceCommand,
        ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
            Err(self.called())
        }

        async fn release_resource_durable(
            &self,
            _command: ReleaseTenantResourceCommand,
        ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
            Err(self.called())
        }

        async fn release_quarantine_durable(
            &self,
            _command: ReleaseTenantQuarantineCommand,
        ) -> Result<VersionedTenantLifecycle, TenantLifecycleError> {
            Err(self.called())
        }
    }

    #[tokio::test]
    async fn builder_issued_context_cannot_reach_durable_lifecycle_repository() {
        let calls = Arc::new(AtomicUsize::new(0));
        let repository = Arc::new(CountingRepository {
            calls: calls.clone(),
        });
        let service = TenantLifecycleAdministrationService::new(repository, Arc::new(AllowAll));
        let context =
            ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
                .principal(PrincipalContext {
                    id: PrincipalId::new(),
                    display: None,
                })
                .tenant(TenantContext {
                    id: TenantId::new(),
                    slug: "tenant-test".into(),
                    plan: "test".into(),
                })
                .build()
                .expect("read context builds");

        assert!(service
            .get_versioned(&context, TenantId::new())
            .await
            .is_err());
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "unverified context must be rejected before persistence"
        );
    }
}
