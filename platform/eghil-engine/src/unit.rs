//! Work units + mutation/audit/outbox records + backend port.
//! Design: the backend keeps ownership of its concrete unit for the whole
//! `run()` scope — no cross-boundary downcasts, no lifetime erasure problems.

pub use eghil_foundation::futures::BoxFuture;
use eghil_foundation::{
    AppError, CorrelationId, ExecutionId, ExecutionProfile, OperationId, PrincipalId,
    SecurityPlane, StreamRef, TenantId,
};
use serde_json::Value;
use uuid::Uuid;

use crate::idempotency::IdempotencyClaim;
use crate::plan::ExecutionPlan;
use eghil_context::ExecutionContext;
#[cfg(not(target_arch = "wasm32"))]
use std::future::Future;
#[cfg(not(target_arch = "wasm32"))]
use std::pin::Pin;
use std::sync::Arc;

/// One state transition recorded by a handler. Becomes a DeltaStone at commit.
#[derive(Debug, Clone)]
pub struct MutationRecord {
    pub resource_type: String,
    pub resource_id: Option<Uuid>,
    pub resource_version: i64,
    pub before: Option<Value>,
    pub after: Value,
    /// Stream override; falls back to `plan.delta.stream`.
    pub stream: Option<StreamRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    Success,
    Denied,
    Failed,
}

/// Accountability record (who/what/when/where/authority/result). Separate from delta.
#[derive(Debug, Clone)]
pub struct AuditRecord {
    pub action: String,
    pub resource: String,
    pub authority: String,
    pub outcome: AuditOutcome,
    pub detail: Value,
}

/// Event intent, committed atomically with state, dispatched only after commit (D-53).
#[derive(Debug, Clone)]
pub struct OutboxMessage {
    pub event: String,
    pub topic: String,
    pub payload: Value,
}

/// Transactional work surface handed to handlers (backend-owned).
pub trait ExecutionUnit: Send {
    fn tenant_id(&self) -> Option<TenantId>;
    fn record_mutation(&mut self, mutation: MutationRecord);
    fn record_audit(&mut self, audit: AuditRecord);
    fn queue_outbox(&mut self, message: OutboxMessage);
    fn mutation_count(&self) -> usize;
}

/// The business closure the engine passes to the backend.
/// Contract: mutations are recorded synchronously on the unit; the returned
/// future is 'static (it may not borrow the unit), so commit sees the full
/// record set the moment the future completes.
pub type HandlerFn<'a> = Box<
    dyn FnOnce(&mut dyn ExecutionUnit) -> BoxFuture<'static, Result<Value, AppError>> + Send + 'a,
>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommitReceipt {
    pub deltas_written: usize,
    pub audit_written: usize,
    pub outbox_queued: usize,
    pub replayed: bool,
}

impl CommitReceipt {
    pub fn replayed() -> Self {
        Self {
            replayed: true,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub result: Value,
    pub receipt: CommitReceipt,
}

/// A live, application-owned execution fence. The fence is rechecked at the
/// backend entry and immediately before the backend's transactional commit.
/// Implementations may perform I/O and must not block the async executor.
#[cfg(not(target_arch = "wasm32"))]
pub type ExecutionFenceFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>>;

#[cfg(not(target_arch = "wasm32"))]
pub trait ExecutionFence: Send + Sync {
    fn ensure_live<'a>(
        &'a self,
        verified: &'a eghil_context::VerifiedExecutionContext,
    ) -> ExecutionFenceFuture<'a>;
}

/// KER-03 lineage guards (shared by all backends):
/// - a declared mutation must actually transition state
/// - a read profile may not record transitions
pub fn guard(plan: &ExecutionPlan, mutation_count: usize) -> Result<(), AppError> {
    if plan.delta.required && mutation_count == 0 {
        return Err(AppError::new(
            eghil_foundation::codes::NO_EFFECT,
            eghil_foundation::ErrorCategory::Domain,
            eghil_foundation::Severity::Medium,
            eghil_foundation::Retryability::NotRetryable,
            format!(
                "operation {} declared mutations but emitted none",
                plan.operation
            ),
        ));
    }
    if plan.profile.is_readonly() && mutation_count > 0 {
        return Err(AppError::new(
            eghil_foundation::codes::READ_MUTATED,
            eghil_foundation::ErrorCategory::Domain,
            eghil_foundation::Severity::High,
            eghil_foundation::Retryability::NotRetryable,
            format!(
                "read operation {} attempted a state transition",
                plan.operation
            ),
        ));
    }
    Ok(())
}

/// Opaque engine-issued permit required to enter a concrete backend.
///
/// The constructor is crate-private and the type is neither `Clone` nor
/// `Serialize`; application code cannot fabricate one or move it across a
/// request boundary. A backend must call `ensure_matches` before acquiring a
/// connection or beginning a transaction. This makes direct backend invocation
/// fail at the type boundary rather than relying only on context conventions.
pub struct ExecutionPermit {
    // Retain the exact immutable context allocation. Scalar comparisons alone
    // could accept a separately constructed context with copied IDs but a
    // different runtime pin or authority snapshot.
    context: Arc<ExecutionContext>,
    execution_id: ExecutionId,
    principal_id: PrincipalId,
    tenant_id: Option<TenantId>,
    plane: SecurityPlane,
    operation: OperationId,
    profile: ExecutionProfile,
    correlation_id: CorrelationId,
    #[cfg(not(target_arch = "wasm32"))]
    verified_context: Option<eghil_context::VerifiedExecutionContext>,
    #[cfg(not(target_arch = "wasm32"))]
    execution_fence: Option<Arc<dyn ExecutionFence>>,
}

impl std::fmt::Debug for ExecutionPermit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExecutionPermit")
            .field("execution_id", &self.execution_id)
            .field("tenant_id", &self.tenant_id)
            .field("operation", &self.operation)
            .field("issued", &true)
            .finish()
    }
}

impl ExecutionPermit {
    pub(crate) fn issue(ctx: Arc<ExecutionContext>, plan: &ExecutionPlan) -> Self {
        Self {
            execution_id: ctx.execution_id,
            context: Arc::clone(&ctx),
            principal_id: ctx.principal.id,
            tenant_id: ctx.tenant_id(),
            plane: ctx.plane,
            operation: plan.operation.clone(),
            profile: plan.profile.clone(),
            correlation_id: ctx.correlation_id,
            #[cfg(not(target_arch = "wasm32"))]
            verified_context: None,
            #[cfg(not(target_arch = "wasm32"))]
            execution_fence: None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn issue_with_fence(
        verified: eghil_context::VerifiedExecutionContext,
        plan: &ExecutionPlan,
        execution_fence: Arc<dyn ExecutionFence>,
    ) -> Self {
        let ctx = verified.shared_context();
        Self {
            execution_id: ctx.execution_id,
            context: ctx,
            principal_id: verified.principal.id,
            tenant_id: verified.tenant_id(),
            plane: verified.plane,
            operation: plan.operation.clone(),
            profile: plan.profile.clone(),
            correlation_id: verified.correlation_id,
            verified_context: Some(verified),
            execution_fence: Some(execution_fence),
        }
    }

    /// Check that this non-forgeable permit is being used for the exact
    /// context and plan for which the engine issued it. Expiry is rechecked at
    /// the final backend boundary, immediately before I/O begins.
    pub async fn ensure_matches(
        &self,
        ctx: &ExecutionContext,
        plan: &ExecutionPlan,
    ) -> Result<(), AppError> {
        if !std::ptr::eq(self.context.as_ref(), ctx)
            || ctx.execution_id != self.execution_id
            || ctx.principal.id != self.principal_id
            || ctx.tenant_id() != self.tenant_id
            || ctx.plane != self.plane
            || ctx.correlation_id != self.correlation_id
            || plan.operation != self.operation
            || plan.profile != self.profile
        {
            return Err(AppError::denied(
                "execution permit does not match the supplied context and plan",
            ));
        }
        self.ensure_active().await
    }

    /// Revalidate the current authority and durable application fence. This
    /// MUST be called at the start of backend work and again immediately
    /// before a transactional commit.
    pub async fn ensure_active(&self) -> Result<(), AppError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let (Some(fence), Some(verified)) = (
                self.execution_fence.as_ref(),
                self.verified_context.as_ref(),
            ) {
                fence.ensure_live(verified).await?;
            } else if self.execution_fence.is_some() || self.verified_context.is_some() {
                return Err(AppError::denied("execution fence state is incomplete"));
            }
        }
        self.context.ensure_verified_host()
    }
}

/// Backends implement transactional semantics. `run` owns the whole lifecycle:
/// begin → security context → handler → guards → delta/audit/outbox → commit.
/// The engine-issued permit is mandatory; dropping the unit without commit
/// (handler error) = rollback.
pub trait ExecutionBackend: Send + Sync {
    /// True only when the backend completes an idempotency claim inside the
    /// same transaction as domain state, audit and outbox writes.
    fn supports_transactional_idempotency(&self) -> bool {
        false
    }

    fn run<'a>(
        &'a self,
        permit: &'a ExecutionPermit,
        ctx: &'a ExecutionContext,
        plan: &'a ExecutionPlan,
        idempotency_claim: Option<&'a IdempotencyClaim>,
        handler: HandlerFn<'a>,
    ) -> BoxFuture<'a, Result<RunOutcome, AppError>>;
}
