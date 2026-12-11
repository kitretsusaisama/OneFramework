//! Verified-context-bound facade over the shared MySQL durable job queue.
//!
//! The physical queue is a control-plane service partitioned by `tenant_id`.
//! This facade is a request/worker capability: it retains the immutable
//! execution context that minted it, revalidates the host attestation for each
//! operation, derives worker identity from the authenticated principal, and
//! authorizes enqueue and worker effects separately.

use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_contracts::{AuthorizationPort, AuthzRequest};
use eghil_foundation::{AppError, TenantId};
use eghil_jobs::{DurableJob, JobStatus, JobStoreAdmin, TenantJobStore};
use time::OffsetDateTime;
use uuid::Uuid;

use super::jobstore::MySqlJobStore;

#[derive(Clone)]
pub struct MySqlTenantJobStore {
    inner: MySqlJobStore,
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    authorization: Arc<dyn AuthorizationPort>,
}

impl std::fmt::Debug for MySqlTenantJobStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlTenantJobStore")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl MySqlTenantJobStore {
    pub(crate) fn new_bound(
        inner: MySqlJobStore,
        tenant_id: TenantId,
        execution: Arc<ExecutionContext>,
        authorization: Arc<dyn AuthorizationPort>,
    ) -> Self {
        Self {
            inner,
            tenant_id,
            execution,
            authorization,
        }
    }

    /// The immutable tenant selected by the verified execution context.
    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    /// The queue owner is the authenticated principal, never a worker string
    /// supplied by an application caller.
    fn worker_id(&self) -> String {
        self.execution.principal.id.as_uuid().to_string()
    }

    fn require_capability(&self, capability: &'static str) -> Result<(), AppError> {
        self.ensure_context_live()?;
        let worker_id = self.worker_id();
        let attributes = serde_json::json!({
            "tenant_id": self.tenant_id,
            "worker_principal_id": worker_id,
        });
        let decision = self.authorization.authorize(
            &self.execution,
            &AuthzRequest {
                capability: Some(capability),
                resource_owner_path: None,
                resource_state: None,
                module_enabled: Some(true),
                attributes: Some(&attributes),
            },
        );
        if !decision.allowed {
            return Err(AppError::denied(format!(
                "tenant job operation authorization denied: {}",
                decision.reason.unwrap_or_else(|| decision.via.to_string()),
            )));
        }
        // Authorization can involve remote policy state in implementations;
        // never return success if the source request attestation expired while
        // that decision was being evaluated.
        self.ensure_context_live()
    }

    /// Enqueue into the bound tenant namespace. The adapter stamps the row's
    /// tenant id and rejects a pre-populated different tenant.
    pub fn enqueue(&self, job: DurableJob) -> Result<Uuid, AppError> {
        if matches!(job.tenant_id, Some(requested) if requested != self.tenant_id) {
            return Err(AppError::denied(
                "job tenant does not match the verified tenant queue capability",
            ));
        }
        self.require_capability("jobs.tenant.enqueue")?;
        self.inner.enqueue_for(self.tenant_id, job)
    }

    /// Claim only from this tenant's queue. The worker identity is derived
    /// from the context principal and is included in the SQL claim fence.
    pub fn claim(&self) -> Result<Option<DurableJob>, AppError> {
        self.require_capability("jobs.tenant.worker")?;
        let worker_id = self.worker_id();
        let job = self.inner.claim_for(self.tenant_id, &worker_id)?;
        // A claim operation bridges to SQL and can outlive the attestation's
        // short admission lease. Never hand the claim to an expired context.
        if self.ensure_context_live().is_err() {
            if let Some(claimed) = job.as_ref().filter(|claimed| {
                claimed.tenant_id == Some(self.tenant_id)
                    && claimed.claim_generation > 0
                    && claimed.claimed_by.as_deref() == Some(worker_id.as_str())
            }) {
                if self
                    .inner
                    .defer_claim(
                        claimed.id,
                        claimed.claim_generation,
                        &worker_id,
                        OffsetDateTime::now_utc(),
                    )
                    .is_err()
                {
                    return Err(AppError::internal(
                        "tenant worker attestation expired after claim and fenced claim release failed; lease recovery is required",
                    ));
                }
            }
            return Err(AppError::denied(
                "tenant worker attestation expired while acquiring a job claim",
            ));
        }
        match job {
            Some(job)
                if job.tenant_id == Some(self.tenant_id)
                    && job.claimed_by.as_deref() == Some(worker_id.as_str()) =>
            {
                Ok(Some(job))
            }
            Some(_) => Err(AppError::internal(
                "MySQL tenant queue returned a claim outside its tenant or worker binding",
            )),
            None => Ok(None),
        }
    }

    /// Renew only a claim made by this authenticated worker. The SQL adapter
    /// independently checks tenant, generation, owner and live lease.
    pub fn renew_claim(
        &self,
        claimed: &DurableJob,
        lease_secs: u64,
    ) -> Result<OffsetDateTime, AppError> {
        self.validate_claimed_job(claimed)?;
        self.require_capability("jobs.tenant.worker")?;
        let owner = self.worker_id();
        self.inner.renew_claim_for(
            self.tenant_id,
            claimed.id,
            claimed.claim_generation,
            &owner,
            lease_secs,
        )
    }

    /// Complete only a claim owned by this authenticated worker and protected
    /// by the existing generation/owner/live-lease SQL fence.
    pub fn complete_claim(&self, claimed: &DurableJob) -> Result<(), AppError> {
        self.validate_claimed_job(claimed)?;
        self.require_capability("jobs.tenant.worker")?;
        let owner = self.worker_id();
        self.inner
            .complete_claim_for(self.tenant_id, claimed.id, claimed.claim_generation, &owner)
    }

    /// Fail only a claim owned by this authenticated worker and protected by
    /// the same durable claim fence.
    pub fn fail_claim(&self, claimed: &DurableJob, error: &str) -> Result<JobStatus, AppError> {
        self.validate_claimed_job(claimed)?;
        self.require_capability("jobs.tenant.worker")?;
        let owner = self.worker_id();
        self.inner.fail_claim_for(
            self.tenant_id,
            claimed.id,
            claimed.claim_generation,
            &owner,
            error,
        )
    }

    fn validate_claimed_job(&self, claimed: &DurableJob) -> Result<(), AppError> {
        if claimed.tenant_id != Some(self.tenant_id)
            || claimed.claim_generation == 0
            || claimed.claimed_by.as_deref() != Some(self.worker_id().as_str())
        {
            return Err(AppError::not_found("job"));
        }
        Ok(())
    }
}

/// A small resolver retained by the host service graph. It derives tenant
/// identity from the verified context and transfers that context into each
/// facade so a cached facade cannot outlive its originating attestation.
#[derive(Clone)]
pub struct MySqlTenantJobStoreResolver {
    inner: MySqlJobStore,
    authorization: Arc<dyn AuthorizationPort>,
}

impl std::fmt::Debug for MySqlTenantJobStoreResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlTenantJobStoreResolver")
            .finish_non_exhaustive()
    }
}

impl MySqlTenantJobStoreResolver {
    pub fn new(inner: MySqlJobStore, authorization: Arc<dyn AuthorizationPort>) -> Self {
        Self {
            inner,
            authorization,
        }
    }

    pub fn resolve_for_execution(
        &self,
        execution: Arc<ExecutionContext>,
    ) -> Result<MySqlTenantJobStore, AppError> {
        let tenant_id = execution.ensure_verified_tenant()?;
        execution.ensure_verified_tenant_is(tenant_id)?;
        Ok(MySqlTenantJobStore::new_bound(
            self.inner.clone(),
            tenant_id,
            execution,
            self.authorization.clone(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_foundation::{CorrelationId, ExecutionId, ExecutionProfileKind, PrincipalId};

    /// A pool that is structurally valid but can never dial.
    ///
    /// `connect_lazy` is lazy about *dialling*, not about the runtime: sqlx
    /// still spawns its idle reaper at construction, which panics outside a
    /// Tokio context. Disabling both lifetimes and the connection floor takes
    /// the reaper's early-return path, so these synchronous, pre-SQL tests do
    /// not need an async runtime they never use.
    fn lazy_store() -> MySqlJobStore {
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .min_connections(0)
            .max_lifetime(None)
            .idle_timeout(None)
            .connect_lazy("mysql://nobody@127.0.0.1:3306/control_test")
            .expect("lazy pool must not dial");
        MySqlJobStore::new(pool)
    }

    fn context_for(tenant: TenantId) -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .principal(eghil_context::PrincipalContext {
                id: PrincipalId::new(),
                display: Some("test-principal".into()),
            })
            .tenant(eghil_context::TenantContext {
                id: tenant,
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .build()
            .expect("test context builds")
    }

    fn pending_job(tenant_id: Option<TenantId>) -> DurableJob {
        let now = OffsetDateTime::now_utc();
        DurableJob {
            id: Uuid::new_v4(),
            execution_id: ExecutionId::new(),
            name: "test.job".into(),
            schema_version: 1,
            payload: serde_json::json!({}),
            queue: "default".into(),
            attempt: 0,
            claim_generation: 0,
            max_attempts: 3,
            deadline: now + time::Duration::minutes(5),
            available_at: now,
            status: JobStatus::Pending,
            priority: 0,
            claimed_by: None,
            claimed_at: None,
            lease_expires_at: None,
            causation_id: None,
            correlation_id: Some(CorrelationId::new()),
            last_error: None,
            enqueued_at: now,
            finished_at: None,
            tenant_id,
        }
    }

    struct DenyAuthz;
    impl AuthorizationPort for DenyAuthz {
        fn authorize(
            &self,
            _context: &ExecutionContext,
            _request: &AuthzRequest<'_>,
        ) -> eghil_contracts::AuthzDecision {
            eghil_contracts::AuthzDecision::deny("test.deny", "deny")
        }
    }

    #[test]
    fn resolver_rejects_builder_issued_context_without_host_attestation() {
        let tenant = TenantId::new();
        let resolver = MySqlTenantJobStoreResolver::new(lazy_store(), Arc::new(DenyAuthz));
        assert!(resolver.resolve_for_execution(context_for(tenant)).is_err());
    }

    #[test]
    fn facade_rejects_claims_from_another_tenant_or_worker_before_sql() {
        let tenant_a = TenantId::new();
        let tenant_b = TenantId::new();
        let execution = context_for(tenant_a);
        let worker = execution.principal.id.as_uuid().to_string();
        let store =
            MySqlTenantJobStore::new_bound(lazy_store(), tenant_a, execution, Arc::new(DenyAuthz));
        let mut foreign_tenant = pending_job(Some(tenant_b));
        foreign_tenant.claim_generation = 1;
        foreign_tenant.claimed_by = Some(worker.clone());
        assert!(store.complete_claim(&foreign_tenant).is_err());
        assert!(store.renew_claim(&foreign_tenant, 30).is_err());
        assert!(store.fail_claim(&foreign_tenant, "failure").is_err());

        let mut foreign_worker = pending_job(Some(tenant_a));
        foreign_worker.claim_generation = 1;
        foreign_worker.claimed_by = Some("another-worker".into());
        assert!(store.complete_claim(&foreign_worker).is_err());
    }

    #[test]
    fn enqueue_rejects_foreign_tenant_before_authorization_or_sql() {
        let tenant_a = TenantId::new();
        let tenant_b = TenantId::new();
        let store = MySqlTenantJobStore::new_bound(
            lazy_store(),
            tenant_a,
            context_for(tenant_a),
            Arc::new(DenyAuthz),
        );
        assert!(store.enqueue(pending_job(Some(tenant_b))).is_err());
    }

    #[test]
    fn live_attestation_is_required_for_same_tenant_queue_effects() {
        let tenant = TenantId::new();
        let store = MySqlTenantJobStore::new_bound(
            lazy_store(),
            tenant,
            context_for(tenant),
            Arc::new(DenyAuthz),
        );
        assert!(store.enqueue(pending_job(None)).is_err());
        assert!(store.claim().is_err());
    }
}
