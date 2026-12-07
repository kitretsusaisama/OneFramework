//! Bridges claimed `DurableJob`s onto the verified `keel_execution::Engine` (P4.1.1 / P4.1.2).
//!
//! Claiming, leasing, backoff, and batch/chain DAG orchestration stay in
//! `keel-jobs`; leaf job execution converges onto `Engine::execute_verified_context` so every
//! job inherits `ExecutionProfile`, `IdempotencyGate`, `AuthorizationPort`,
//! and pinned `Arc<RuntimeSnapshot>` (`RUN-002` extension).

use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use keel_context::SignedExecutionContextV2;
use keel_context::{ExecutionContext, PrincipalContext, ScopeSnapshot, TenantContext};
#[cfg(not(target_arch = "wasm32"))]
use keel_execution::ExecutionFence;
use keel_execution::{
    AuthorizationPort, AuthzDecision, AuthzRequest, BoxFuture as EngineBoxFuture, Engine,
    ExecutionPlan, ExecutionUnit, IdempotencyKey, InMemoryBackend, InMemoryIdempotency,
    MutationRecord, OperationHandler, OperationOutcome,
};
use keel_foundation::{
    AppError, AuthorizationRevision, Deadline, ExecutionProfile, ExecutionProfileKind, OperationId,
    PrincipalId, SecurityPlane,
};
use keel_runtime_data_plane::{RuntimeSnapshot, SnapshotCell};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{DurableJob, JobHandler, JobStatus};

/// Conservative local-clock margin applied to claim-bounded attestations.
pub const CLAIM_LEASE_ATTESTATION_SKEW_SECS: u64 = 30;

/// Immutable durable claim identity covered by the host-context signature.
/// The renewable `lease_expires_at` is deliberately excluded: its authority is
/// checked against the live store on every fence. All immutable job/claim fields
/// (including payload, deadline, tenant, owner and generation) remain signed.
#[derive(Serialize)]
struct JobExecutionBindingV2<'a> {
    schema_version: u16,
    kind: &'static str,
    job: &'a DurableJob,
}

pub(crate) fn job_execution_binding(job: &DurableJob) -> Result<Vec<u8>, AppError> {
    let mut immutable_claim = job.clone();
    immutable_claim.lease_expires_at = None;
    serde_json::to_vec(&JobExecutionBindingV2 {
        schema_version: 2,
        kind: "kelson.durable_job.execution_binding.v2",
        job: &immutable_claim,
    })
    .map_err(|_| AppError::validation("durable job execution binding cannot be encoded"))
}

/// Captured execution trace for jobs->engine parity verification (`4.1.1a`/`4.1.1d`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobExecutionTrace {
    pub job_id: Uuid,
    pub attempt: u32,
    pub claimed_at: OffsetDateTime,
    pub handler: String,
    pub effect_ids: Vec<String>,
    pub retry_decision: String,
    pub backoff_duration_secs: i64,
    pub final_state: JobStatus,
    pub snapshot_generation: u64,
}

/// Default system authorization port for background job execution.
#[derive(Debug, Default)]
pub struct SystemJobAuthz;

impl AuthorizationPort for SystemJobAuthz {
    fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
        AuthzDecision::allow("jobs.system")
    }
}

struct JobOperationAdapter {
    job: DurableJob,
    handler: Arc<dyn JobHandler>,
    plan: ExecutionPlan,
}

impl OperationHandler for JobOperationAdapter {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        _ctx: Arc<ExecutionContext>,
        _input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> EngineBoxFuture<'static, Result<Value, AppError>> {
        unit.record_mutation(MutationRecord {
            resource_type: format!("job.{}", self.job.name),
            resource_id: Some(self.job.id),
            resource_version: self.job.attempt as i64,
            before: Some(json!({ "status": "running", "attempt": self.job.attempt })),
            after: json!({ "status": "succeeded", "attempt": self.job.attempt }),
            stream: None,
        });
        let handler = Arc::clone(&self.handler);
        let job = self.job.clone();
        Box::pin(async move {
            // A panicking handler must fail the attempt, not unwind the worker
            // (F-25). The engine path is the only place a job handler runs on
            // this host, so the boundary belongs here — before it, the panic
            // escaped to the caller's task and killed the worker.
            crate::panic_boundary::panic_boundary(handler.handle(&job)).await?;            Ok(json!({
                "job_id": job.id,
                "attempt": job.attempt,
                "status": "succeeded",
            }))
        })
    }
}

/// Executes claimed durable jobs through the verified `keel_execution::Engine` path.
pub struct JobEngineRunner {
    engine: Arc<Engine>,
    snapshot_cell: Option<Arc<SnapshotCell>>,
}

impl JobEngineRunner {
    /// Construct an execution-only runner. It deliberately owns no context
    /// signing key: only the authenticated `JobClaimBroker` may mint the
    /// application-bound execution attestation accepted below.
    pub fn new(engine: Arc<Engine>, snapshot_cell: Option<Arc<SnapshotCell>>) -> Self {
        Self {
            engine,
            snapshot_cell,
        }
    }

    /// Construct a runner backed by `Engine::new` with `InMemoryBackend`,
    /// `InMemoryIdempotency`, and `SystemJobAuthz`.
    pub fn default_in_memory(snapshot_cell: Option<Arc<SnapshotCell>>) -> Self {
        let engine = Arc::new(Engine::new(
            Arc::new(SystemJobAuthz),
            Arc::new(InMemoryBackend::new()),
            Arc::new(InMemoryIdempotency::new()),
        ));
        Self::new(engine, snapshot_cell)
    }

    /// [`JobEngineRunner::default_in_memory`] with the host trust root installed.
    ///
    /// The engine refuses a broker-attested claim unless it can verify the
    /// signed context (`verify_context` → "host context verifier is not
    /// configured"). A host executing claims it claimed itself must use this
    /// constructor, passing the verifier built from the same trust root its
    /// issuer signs under.
    pub fn default_in_memory_with_verifier(
        verifier: Arc<keel_context::ContextVerifier>,
        snapshot_cell: Option<Arc<SnapshotCell>>,
    ) -> Self {
        let engine = Arc::new(
            Engine::new(
                Arc::new(SystemJobAuthz),
                Arc::new(InMemoryBackend::new()),
                Arc::new(InMemoryIdempotency::new()),
            )
            .with_context_verifier(verifier),
        );
        Self::new(engine, snapshot_cell)
    }

    /// Build the canonical `ExecutionPlan` for a claimed job.
    pub fn plan_for_job(job: &DurableJob) -> ExecutionPlan {
        let op = OperationId::parse(format!("job.{}", job.name))
            .unwrap_or_else(|_| OperationId::from_static("job.unknown"));
        let mut plan = ExecutionPlan::new(op, ExecutionProfileKind::System);
        if job.tenant_id.is_some() {
            plan = plan.with_plane(SecurityPlane::Tenant);
        } else {
            plan = plan.with_plane(SecurityPlane::Platform);
        }
        plan
    }

    /// Build a snapshot-pinned `ExecutionContext` after the durable claim has
    /// been authenticated by the worker ingress (`4.1.2a`).
    pub fn context_for_job(
        &self,
        job: &DurableJob,
        now: OffsetDateTime,
    ) -> Result<Arc<ExecutionContext>, AppError> {
        let snapshot = self
            .snapshot_cell
            .as_ref()
            .map(|cell| cell.pin_guard())
            .unwrap_or_else(|| Arc::new(RuntimeSnapshot::boot()));
        self.context_for_job_with_snapshot(job, now, snapshot)
    }

    /// Build an `ExecutionContext` using an already-pinned `RuntimeSnapshot`.
    pub fn context_for_job_with_snapshot(
        &self,
        job: &DurableJob,
        now: OffsetDateTime,
        snapshot: Arc<RuntimeSnapshot>,
    ) -> Result<Arc<ExecutionContext>, AppError> {
        // Preserve both limits: the durable job's persisted hard deadline
        // and the System profile's maximum operation budget. Heartbeat
        // re-attestation may refresh only the short signer TTL; it cannot
        // widen this immutable context deadline.
        let profile_deadline = now
            + time::Duration::seconds(
                ExecutionProfile::resolve(ExecutionProfileKind::System).timeout_secs as i64,
            );
        let effective_deadline = job.deadline.min(profile_deadline);
        let mut builder = ExecutionContext::builder(ExecutionProfileKind::System, now)
            .deadline(Deadline {
                at: effective_deadline,
            })
            .execution_id(job.execution_id)
            .runtime(snapshot)
            .principal(PrincipalContext {
                id: PrincipalId::from_uuid(job.id),
                display: Some(format!("worker:{}", job.name)),
            });

        if let Some(corr) = job.correlation_id {
            builder = builder.correlation_id(corr);
        }
        if let Some(tenant_id) = job.tenant_id {
            builder = builder
                .plane(SecurityPlane::Tenant)
                .tenant(TenantContext {
                    id: tenant_id,
                    slug: "job-tenant".to_string(),
                    plan: "default".to_string(),
                })
                .scope(ScopeSnapshot {
                    nodes: Vec::new(),
                    tenant_id: None,
                    revision: AuthorizationRevision(1),
                    computed_at: now,
                });
        } else {
            builder = builder.plane(SecurityPlane::Platform);
        }

        builder.build()
    }

    /// Execute a claimed job through the engine's pinned host-context verifier.
    /// The signed context must be issued by the trusted job ingress after the
    /// job claim, tenant, system principal and pinned runtime have been resolved.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) async fn verify_claimed_attestation(
        &self,
        job: &DurableJob,
        signed: SignedExecutionContextV2,
    ) -> Result<keel_context::VerifiedExecutionContext, AppError> {
        let verified = self.engine.verify_context(signed).await?;
        let binding = job_execution_binding(job)?;
        if !verified.matches_application_binding(&binding) {
            return Err(AppError::denied(
                "host attestation does not bind the exact durable job claim and payload",
            ));
        }
        let context = verified.context();
        let expected_plane = if job.tenant_id.is_some() {
            SecurityPlane::Tenant
        } else {
            SecurityPlane::Platform
        };
        if context.profile.kind != ExecutionProfileKind::System
            || context.execution_id != job.execution_id
            || context.principal.id != PrincipalId::from_uuid(job.id)
            || context.tenant_id() != job.tenant_id
            || context.plane != expected_plane
        {
            return Err(AppError::denied(
                "verified execution context does not match the claimed job identity",
            ));
        }
        Ok(verified)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) async fn run_claimed_verified(
        &self,
        job: &DurableJob,
        handler: Arc<dyn JobHandler>,
        verified: &keel_context::VerifiedExecutionContext,
        execution_fence: Arc<dyn ExecutionFence>,
    ) -> Result<OperationOutcome, AppError> {
        let binding = job_execution_binding(job)?;
        if !verified.matches_application_binding(&binding) {
            return Err(AppError::denied(
                "verified execution context does not bind the exact durable job claim and payload",
            ));
        }
        let adapter = JobOperationAdapter {
            job: job.clone(),
            handler,
            plan: Self::plan_for_job(job),
        };
        let key = IdempotencyKey(format!("job:{}", job.id));
        self.engine
            .execute_verified_context_with_fence(
                verified,
                &adapter,
                job.payload.clone(),
                Some(key),
                execution_fence,
            )
            .await
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn engine_handle(&self) -> Arc<Engine> {
        Arc::clone(&self.engine)
    }
}

#[cfg(test)]
mod binding_tests {
    use super::*;
    use crate::{build_from_def, JobDef};
    use serde_json::json;

    fn claimed_job() -> DurableJob {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let mut job = build_from_def(&JobDef::new("binding.test"), json!({"record": 41}), now);
        job.status = JobStatus::Running;
        job.attempt = 2;
        job.claimed_by = Some("worker-a".to_string());
        job.claimed_at = Some(now);
        job.lease_expires_at = Some(std::cmp::min(
            now + time::Duration::seconds(crate::DEFAULT_CLAIM_LEASE_SECS as i64),
            job.deadline,
        ));
        job
    }

    #[test]
    fn binding_covers_payload_attempt_and_worker_claim_metadata() {
        let mut job = claimed_job();
        let original = job_execution_binding(&job).unwrap();

        job.payload["record"] = json!(42);
        assert_ne!(job_execution_binding(&job).unwrap(), original);
        job.payload["record"] = json!(41);

        job.attempt += 1;
        assert_ne!(job_execution_binding(&job).unwrap(), original);
        job.attempt -= 1;

        job.claim_generation += 1;
        assert_ne!(job_execution_binding(&job).unwrap(), original);
        job.claim_generation -= 1;

        job.claimed_by = Some("worker-b".to_string());
        assert_ne!(job_execution_binding(&job).unwrap(), original);
        job.claimed_by = Some("worker-a".to_string());

        // Lease expiry is renewable authority, not immutable claim identity.
        // Its live value is checked by LeaseExecutionFence against the store.
        job.lease_expires_at = Some(job.deadline - time::Duration::seconds(5));
        assert_eq!(job_execution_binding(&job).unwrap(), original);
        job.lease_expires_at = None;

        job.claimed_at = Some(job.claimed_at.unwrap() + time::Duration::seconds(1));
        assert_ne!(job_execution_binding(&job).unwrap(), original);
    }

    #[test]
    fn binding_changes_when_tenant_or_execution_identity_changes() {
        let mut job = claimed_job();
        let original = job_execution_binding(&job).unwrap();
        job.execution_id = keel_foundation::ExecutionId::new();
        assert_ne!(job_execution_binding(&job).unwrap(), original);
    }

    #[test]
    fn context_deadline_is_minimum_of_job_and_system_profile_budget() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let mut job = claimed_job();
        job.deadline = now + time::Duration::seconds(300);
        job.lease_expires_at = Some(now + time::Duration::seconds(900));
        let runner = JobEngineRunner::default_in_memory(None);
        let context = runner
            .context_for_job_with_snapshot(&job, now, Arc::new(RuntimeSnapshot::boot()))
            .unwrap();
        assert_eq!(context.deadline.at, now + time::Duration::seconds(60));

        job.deadline = now + time::Duration::seconds(10);
        let context = runner
            .context_for_job_with_snapshot(&job, now, Arc::new(RuntimeSnapshot::boot()))
            .unwrap();
        assert_eq!(context.deadline.at, job.deadline);
    }
}
