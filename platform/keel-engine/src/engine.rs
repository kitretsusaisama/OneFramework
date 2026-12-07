//! The execution engine: plan validation → plane check → deadline → authorization →
//! idempotency reservation → backend.run (begin → handle → guards →
//! delta/audit/outbox + transactional replay receipt → commit). Failed runs
//! release only their still-reserved claim; non-transactional reference
//! backends complete their in-memory receipt after the in-memory commit.

use std::sync::Arc;

use keel_foundation::{
    codes, AppError, ConcurrencyStrategy, ErrorCategory, Retryability, Severity,
};
use serde_json::Value;
use time::OffsetDateTime;

use crate::concurrency::{expand_key, ConcurrencyPort, InMemoryConcurrency};
use crate::idempotency::{EngineIdempotencyGate, GateOutcome, IdempotencyKey, IdempotencyPort};
use crate::plan::ExecutionPlan;
use crate::ports::{AuthorizationPort, AuthzRequest};
#[cfg(not(target_arch = "wasm32"))]
use crate::unit::ExecutionFence;
use crate::unit::{ExecutionBackend, ExecutionPermit, RunOutcome};
use keel_context::ExecutionContext;
#[cfg(not(target_arch = "wasm32"))]
use keel_context::{ContextVerifier, SignedExecutionContextV2, VerifiedExecutionContext};

/// A business operation. One handler = one operation = one stable contract.
/// The same handler serves REST, CLI, jobs, webhooks, workflows, AI tools.
pub trait OperationHandler: Send + Sync {
    fn plan(&self) -> &ExecutionPlan;

    /// The module version this handler was built from, when that artifact is
    /// built independently of the application plan.
    ///
    /// A first-party handler is compiled into the same binary as the plan, so
    /// the two cannot disagree and there is nothing to declare. A WASM handler
    /// is a separately-built artifact activated by version, so it can serve
    /// bytes the plan pinned at another version; it overrides this and the
    /// closure check refuses the mismatch.
    fn module_version(&self) -> Option<&str> {
        None
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn crate::unit::ExecutionUnit,
    ) -> crate::unit::BoxFuture<'static, Result<Value, AppError>>;
}

#[derive(Debug, Clone)]
pub struct OperationOutcome {
    pub result: Value,
    pub receipt: crate::unit::CommitReceipt,
}

pub struct Engine {
    authz: Arc<dyn AuthorizationPort>,
    backend: Arc<dyn ExecutionBackend>,
    idem: EngineIdempotencyGate,
    concurrency: Arc<dyn ConcurrencyPort>,
    tracer: Option<Arc<dyn crate::trace::TraceStore>>,
    #[cfg(not(target_arch = "wasm32"))]
    context_verifier: Option<Arc<ContextVerifier>>,
}

impl Engine {
    pub fn new(
        authz: Arc<dyn AuthorizationPort>,
        backend: Arc<dyn ExecutionBackend>,
        idem: Arc<dyn IdempotencyPort>,
    ) -> Self {
        Self {
            authz,
            backend,
            idem: EngineIdempotencyGate::new(idem),
            concurrency: Arc::new(InMemoryConcurrency::new()),
            tracer: None,
            #[cfg(not(target_arch = "wasm32"))]
            context_verifier: None,
        }
    }

    /// Attach an execution-trace recorder (S4 diagnostics: inspect/replay/N+1).
    /// Enabling it captures the execution input into traces — dev/test only;
    /// traces stay under storage/framework/traces and never leave the env.
    pub fn with_trace_recorder(mut self, store: Arc<dyn crate::trace::TraceStore>) -> Self {
        self.tracer = Some(store);
        self
    }

    /// Override the concurrency port (e.g. durable locks from the data layer).
    pub fn with_concurrency(mut self, port: Arc<dyn ConcurrencyPort>) -> Self {
        self.concurrency = port;
        self
    }

    /// Pin the context verifier during trusted host bootstrap. The verifier's
    /// trust root and replay store must come from protected operator config, not
    /// request input. An Engine instance never accepts a caller-selected verifier
    /// on an individual execution request.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_context_verifier(mut self, verifier: Arc<ContextVerifier>) -> Self {
        self.context_verifier = Some(verifier);
        self
    }

    /// Verify a signed host context against this engine's bootstrap-pinned
    /// trust root, then execute it. This is the secure entry point for host
    /// ingress; the signed envelope cannot nominate its own verification key.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn execute_attested(
        &self,
        signed: SignedExecutionContextV2,
        handler: &dyn OperationHandler,
        input: Value,
        idempotency_key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        let verified = self.verify_context(signed).await?;
        self.execute_verified_context(&verified, handler, input, idempotency_key)
            .await
    }

    /// Verify a host-issued context once for a bounded multi-operation request.
    /// The returned value is bound to this exact Engine verifier instance; it
    /// cannot be created with a different trust root and replayed through this
    /// Engine. Its nonce is reserved once during verification and its expiry is
    /// checked again at every operation boundary.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn verify_context(
        &self,
        signed: SignedExecutionContextV2,
    ) -> Result<VerifiedExecutionContext, AppError> {
        let verifier = self
            .context_verifier
            .as_ref()
            .ok_or_else(|| AppError::denied("host context verifier is not configured"))?;
        verifier.verify_now(signed).await
    }

    /// Verify a fresh broker-issued envelope and extend an already verified
    /// context only when the immutable context/runtime snapshot is identical.
    /// The caller supplies the current durable application binding; a refreshed
    /// signature that does not bind it is rejected before the shared expiry is
    /// extended. Nonces are consumed by the configured replay guard on every
    /// refresh.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn refresh_verified_context(
        &self,
        current: &VerifiedExecutionContext,
        signed: SignedExecutionContextV2,
        expected_application_binding: &[u8],
    ) -> Result<(), AppError> {
        let verifier = self
            .context_verifier
            .as_ref()
            .ok_or_else(|| AppError::denied("host context verifier is not configured"))?;
        if !current.is_bound_to(verifier) {
            return Err(AppError::denied(
                "current context belongs to another engine trust boundary",
            ));
        }
        if !current.matches_application_binding(expected_application_binding) {
            return Err(AppError::denied(
                "current context does not attest the expected application claim",
            ));
        }
        let refreshed = verifier.verify_now(signed).await?;
        if !refreshed.is_bound_to(verifier)
            || !refreshed.matches_application_binding(expected_application_binding)
        {
            return Err(AppError::denied(
                "refreshed context does not attest the current application claim",
            ));
        }
        current.refresh_from(&refreshed)
    }

    /// Execute an operation under a context verified by this Engine. This is
    /// intended for bounded compound requests (e.g. an agent turn) that must
    /// invoke multiple tools without replaying the same one-time nonce.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn execute_verified_context(
        &self,
        verified: &VerifiedExecutionContext,
        handler: &dyn OperationHandler,
        input: Value,
        idempotency_key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        let verifier = self
            .context_verifier
            .as_ref()
            .ok_or_else(|| AppError::denied("host context verifier is not configured"))?;
        if !verified.is_bound_to(verifier) {
            return Err(AppError::denied(
                "verified execution context belongs to another engine trust boundary",
            ));
        }
        verified.context().ensure_verified_host()?;
        self.execute_inner(
            verified.shared_context(),
            handler,
            input,
            idempotency_key,
            None,
            None,
        )
        .await
    }

    /// Execute with an additional live application fence. The signed context
    /// authenticates the immutable snapshot; the fence revalidates renewable
    /// authority at backend entry and immediately before commit.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn execute_verified_context_with_fence(
        &self,
        verified: &VerifiedExecutionContext,
        handler: &dyn OperationHandler,
        input: Value,
        idempotency_key: Option<IdempotencyKey>,
        execution_fence: Arc<dyn ExecutionFence>,
    ) -> Result<OperationOutcome, AppError> {
        let verifier = self
            .context_verifier
            .as_ref()
            .ok_or_else(|| AppError::denied("host context verifier is not configured"))?;
        if !verified.is_bound_to(verifier) {
            return Err(AppError::denied(
                "verified execution context belongs to another engine trust boundary",
            ));
        }
        self.execute_inner(
            verified.shared_context(),
            handler,
            input,
            idempotency_key,
            Some(verified.clone()),
            Some(execution_fence),
        )
        .await
    }

    /// Legacy compatibility entry point. It is intentionally fail-closed and
    /// never reaches the execution pipeline. New native ingress adapters must
    /// verify a signed host context and call `execute_attested` or
    /// `execute_verified_context`.
    #[deprecated(note = "raw context execution is disabled; use execute_attested")]
    pub async fn execute(
        &self,
        _ctx: Arc<ExecutionContext>,
        _handler: &dyn OperationHandler,
        _input: Value,
        _idempotency_key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        Err(AppError::denied(
            "raw execution-context entry is disabled; submit a signed host context",
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn execute_inner(
        &self,
        ctx: Arc<ExecutionContext>,
        handler: &dyn OperationHandler,
        input: Value,
        idempotency_key: Option<IdempotencyKey>,
        verified_context: Option<VerifiedExecutionContext>,
        execution_fence: Option<Arc<dyn ExecutionFence>>,
    ) -> Result<OperationOutcome, AppError> {
        // Enforce provenance before tracing, authorization, concurrency or handler work.
        // The origin seal is private to keel-context and the expiry is retained in
        // the immutable context, so downstream clones cannot extend an admission lease.
        if execution_fence.is_none() {
            ctx.ensure_verified_host()?;
        }
        let plan = handler.plan();
        let Some(tracer) = self.tracer.clone() else {
            return self
                .run_pipeline(
                    ctx,
                    plan,
                    handler,
                    input,
                    idempotency_key,
                    verified_context,
                    execution_fence,
                )
                .await;
        };

        // Diagnostics path: capture tap boundary, run, then persist the trace.
        let mark = crate::trace::QueryTap::mark();
        let started_at = OffsetDateTime::now_utc();
        let t0 = std::time::Instant::now();
        let input_capture = input.clone();
        let outcome = self
            .run_pipeline(
                ctx.clone(),
                plan,
                handler,
                input,
                idempotency_key,
                verified_context,
                execution_fence,
            )
            .await;
        let duration_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let (authz, idempotent_replay, receipt, result_bytes, error) = match &outcome {
            Ok(o) => (
                "allowed".to_string(),
                o.receipt.replayed,
                Some(o.receipt),
                o.result.to_string().len(),
                None,
            ),
            Err(e) => (
                if e.code == codes::DENIED {
                    "denied".to_string()
                } else {
                    "allowed".to_string()
                },
                false,
                None,
                0,
                Some(e.public_message.clone()),
            ),
        };
        let trace = crate::trace::ExecutionTrace {
            execution_id: ctx.execution_id,
            operation: plan.operation.to_string(),
            profile: format!("{:?}", plan.profile),
            principal: ctx.principal.id,
            principal_display: ctx.principal.display.clone(),
            tenant: ctx.tenant.as_ref().map(|t| t.id),
            tenant_slug: ctx.tenant.as_ref().map(|t| t.slug.clone()),
            plane: ctx.plane.to_string(),
            scope_paths: ctx
                .scope
                .as_ref()
                .map(|s| s.nodes.iter().map(|n| n.path.clone()).collect())
                .unwrap_or_default(),
            capability: plan.authorization.capability.clone(),
            authz,
            idempotent_replay,
            queries: crate::trace::QueryTap::take_since(mark),
            deltas_written: receipt.map(|r| r.deltas_written).unwrap_or(0),
            audit_written: receipt.map(|r| r.audit_written).unwrap_or(0),
            outbox_queued: receipt.map(|r| r.outbox_queued).unwrap_or(0),
            result_bytes,
            error,
            input: input_capture,
            started_at,
            duration_ms,
        };
        // Diagnostics must never break the execution they observe.
        let _ = tracer.save(&trace);
        outcome
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn run_pipeline(
        &self,
        ctx: Arc<ExecutionContext>,
        plan: &ExecutionPlan,
        handler: &dyn OperationHandler,
        input: Value,
        idempotency_key: Option<IdempotencyKey>,
        verified_context: Option<VerifiedExecutionContext>,
        execution_fence: Option<Arc<dyn ExecutionFence>>,
    ) -> Result<OperationOutcome, AppError> {
        if execution_fence.is_none() {
            ctx.ensure_verified_host()?;
        }
        plan.validate()?;

        // Plane invariant: an operation runs only on its declared plane (P1/P2/P3 anchor).
        if plan.plane != ctx.plane {
            return Err(AppError::denied(format!(
                "operation {} is bound to the {} plane; context is on the {} plane",
                plan.operation, plan.plane, ctx.plane
            )));
        }

        if ctx.deadline.expired(OffsetDateTime::now_utc()) {
            return Err(AppError::new(
                codes::DEADLINE,
                ErrorCategory::Internal,
                Severity::Medium,
                Retryability::Retryable,
                "execution deadline expired before start",
            ));
        }

        // Authorization boundary.
        if plan.authorization.required {
            let decision = self.authz.authorize(
                &ctx,
                &AuthzRequest {
                    capability: plan.authorization.capability.as_deref(),
                    resource_owner_path: plan.authorization.resource_owner_path.as_deref(),
                    resource_state: plan.authorization.resource_state.as_deref(),
                    module: plan.authorization.module.as_deref(),
                    module_enabled: None,
                    attributes: None,
                },
            );
            if !decision.allowed {
                let reason = decision
                    .reason
                    .unwrap_or_else(|| format!("operation {} denied", plan.operation));
                return Err(AppError::denied(reason).with_meta("via", decision.via));
            }
        }

        // A cached idempotency replay must not bypass a renewable job's live
        // claim fence. Refresh the broker attestation before the gate, then
        // backend entry and the final commit boundary recheck it again.
        match (verified_context.as_ref(), execution_fence.as_ref()) {
            (Some(verified), Some(fence)) => {
                fence.ensure_live(verified).await?;
                verified.context().ensure_verified_host()?;
            }
            (None, None) => {}
            _ => {
                return Err(AppError::denied(
                    "execution fence was not bound to a verified context",
                ))
            }
        }

        // Concurrency boundary (S1): Serialized ops take centralized exclusive
        // sequencing before any work; the lease is held until the execution
        // completes. Optimistic/Pessimistic strategies are enforced by the data
        // layer (CAS / FOR UPDATE — see kelson-transaction locks).
        let _serialized_lease = if plan.concurrency.strategy == ConcurrencyStrategy::Serialized
            && plan.transaction.required
        {
            let key = expand_key(
                plan.concurrency
                    .serialized_key
                    .as_deref()
                    .unwrap_or("{operation}"),
                ctx.tenant_id(),
                &plan.operation,
            );
            // **MNC-033**: async acquisition — a contended key QUEUES the
            // task cooperatively instead of parking a runtime worker.
            Some(self.concurrency.acquire(&key).await?)
        } else {
            None
        };

        // Idempotency gate (execution-level, D-51): reserve before handler
        // execution; durable SQL backends lock and complete the receipt in
        // their domain transaction, while the local memory backend completes
        // its reference receipt after the in-memory commit.
        let gate = self
            .idem
            .gate(&ctx, plan, idempotency_key.as_ref(), &input)
            .await?;
        let (_hash, idempotency_claim) = match gate {
            GateOutcome::Replay(result) => {
                return Ok(OperationOutcome {
                    result,
                    receipt: crate::unit::CommitReceipt::replayed(),
                });
            }
            GateOutcome::Proceed { hash, claim } => (hash, claim),
        };

        // The opaque permit is minted only after provenance, plan, deadline,
        // authorization and idempotency checks have passed. Concrete backends
        // validate it before acquiring a connection or opening a transaction.
        let permit = match (verified_context, execution_fence) {
            (Some(verified), Some(fence)) => {
                ExecutionPermit::issue_with_fence(verified, plan, fence)
            }
            (None, None) => ExecutionPermit::issue(Arc::clone(&ctx), plan),
            _ => {
                if let Some(claim) = &idempotency_claim {
                    let _ = self.idem.abandon(&ctx, claim).await;
                }
                return Err(AppError::denied(
                    "execution fence was not bound to a verified context",
                ));
            }
        };
        let ctx_for_handler = ctx.clone();
        let backend_result: Result<RunOutcome, AppError> = self
            .backend
            .run(
                &permit,
                &ctx,
                plan,
                idempotency_claim.as_ref(),
                Box::new(move |unit| handler.handle(ctx_for_handler, input, unit)),
            )
            .await;
        let outcome = match backend_result {
            Ok(outcome) => outcome,
            Err(error) => {
                // A failed transactional run rolls back domain state and the
                // completion receipt together. Release only this still-open
                // reservation so a caller can retry immediately; DELETE is
                // fenced by its claim token and cannot erase a committed replay.
                if let Some(claim) = &idempotency_claim {
                    let _ = self.idem.abandon(&ctx, claim).await;
                }
                return Err(error.with_correlation(ctx.correlation_id));
            }
        };

        // The durable SQL backends complete the receipt before COMMIT. The
        // local reference backend completes it after its in-memory commit;
        // both paths are fenced by the claim token returned by reserve().
        if let Some(claim) = &idempotency_claim {
            if !self.backend.supports_transactional_idempotency() {
                self.idem.record(claim, &outcome.result).await?;
            }
        }
        Ok(OperationOutcome {
            result: outcome.result,
            receipt: outcome.receipt,
        })
    }
}
