//! The explicit per-request execution context (architecture plan §6).
//!
//! Created once at ingress by [`super::ServingPlane::handle`] and passed to the
//! controller alongside the pinned generation lease. It binds the verified
//! identity and tenancy, the generation the request pinned, the capabilities the
//! principal holds, and the kernel primitives that bound execution: a monotonic
//! [`Deadline`], a cooperative [`CancellationToken`] linked downward from the
//! plane's shutdown token, and a [`ResourceBudget`].
//!
//! Tenancy and capabilities here derive ONLY from the verified principal the
//! resolver produced; an anonymous request carries `None` and every protected
//! accessor fails closed (AGENTS.md §7). Nothing in this context is read from an
//! untrusted request field.

use kernel::cancellation::CancellationToken;
use kernel::error::{code, AppError};
use kernel::identity::{CorrelationId, ExecutionId, PrincipalId, TenantId};
use kernel::limits::ResourceBudget;
use kernel::{Deadline, MonotonicInstant};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

/// Immutable execution context for one in-flight request.
///
/// The deadline here is `kernel::Deadline` — **monotonic**, deliberately not
/// `serde::Serialize`. A monotonic tick has no epoch another host can decode, so
/// it must never be laundered into the persisted, absolute
/// `keel_foundation::Deadline` (`keel_core::locale::Deadline`). The two doctests
/// below pin that trajectory (RF09 item 5). They must be read together:
///
/// 1. The positive control *runs* — it builds both types through their real
///    constructors, so it proves `kernel` and `keel_foundation` resolve here and
///    neither constructor was mistyped.
/// 2. The `compile_fail` twin is byte-for-byte identical except it adds
///    `.into()`. Since everything else in the block is already known to compile,
///    the only cause left for it to fail is the absent `From<kernel::Deadline>`.
///
/// That positive control is what makes the `compile_fail` non-vacuous on this
/// toolchain (a bare `compile_fail` also "passes" for an unresolved path or a
/// typo). They live on a lib item because rustdoc only collects doctests from
/// the crate's own targets, never from integration-test files.
///
/// ```
/// let monotonic = kernel::Deadline::from_timeout(
///     kernel::MonotonicInstant::now(),
///     std::time::Duration::from_secs(1),
/// );
/// let _: kernel::Deadline = monotonic; // stays monotonic
/// let _persisted = keel_foundation::Deadline::from_timeout(time::OffsetDateTime::now_utc(), 1);
/// ```
///
/// ```compile_fail
/// let monotonic = kernel::Deadline::from_timeout(
///     kernel::MonotonicInstant::now(),
///     std::time::Duration::from_secs(1),
/// );
/// let _: keel_foundation::Deadline = monotonic.into();
/// ```
#[derive(Debug, Clone)]
pub struct ServingContext {
    pub execution_id: ExecutionId,
    pub correlation_id: CorrelationId,
    pub tenant_id: Option<TenantId>,
    pub principal_id: Option<PrincipalId>,
    pub generation: u64,
    pub capabilities: Arc<BTreeSet<String>>,
    pub deadline: Deadline,
    pub cancellation: CancellationToken,
    pub budget: ResourceBudget,
}

impl ServingContext {
    /// The verified tenant, or fail closed for an anonymous request.
    pub fn tenant(&self) -> Result<TenantId, AppError> {
        self.tenant_id.ok_or_else(|| {
            AppError::unauthorized("Authentication required").with_correlation(self.correlation_id)
        })
    }

    /// Enforces a capability at the operation boundary: anonymous fails closed as
    /// authentication, an authenticated principal lacking the capability as
    /// authorization. Controllers call this for sub-operations the route policy
    /// does not already cover.
    pub fn require_capability(&self, capability: &str) -> Result<(), AppError> {
        if self.principal_id.is_none() {
            return Err(AppError::unauthorized("Authentication required")
                .with_correlation(self.correlation_id));
        }
        if self.capabilities.contains(capability) {
            Ok(())
        } else {
            Err(
                AppError::denied(format!("Missing capability '{capability}'"))
                    .with_correlation(self.correlation_id),
            )
        }
    }

    /// Whether cancellation has been requested (shutdown or deadline cutoff).
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    /// Time left on this request's deadline, saturating at zero.
    pub fn remaining(&self) -> Duration {
        self.deadline.remaining(MonotonicInstant::now())
    }

    /// The generation this request pinned at entry.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn cancelled_error(&self) -> AppError {
        AppError::new(
            code::CANCELLED,
            "Request cancelled before completion",
            kernel::error::ErrorCategory::ResourceExhausted,
        )
        .with_correlation(self.correlation_id)
    }

    pub(crate) fn deadline_error(&self) -> AppError {
        AppError::timeout().with_correlation(self.correlation_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::error::ErrorCategory;

    fn ctx(principal: Option<(TenantId, PrincipalId)>, caps: &[&str]) -> ServingContext {
        let now = MonotonicInstant::now();
        let mut set = BTreeSet::new();
        for c in caps {
            set.insert((*c).to_string());
        }
        let (tenant_id, principal_id) = match principal {
            Some((t, p)) => (Some(t), Some(p)),
            None => (None, None),
        };
        ServingContext {
            execution_id: ExecutionId::new(),
            correlation_id: CorrelationId::new(),
            tenant_id,
            principal_id,
            generation: 7,
            capabilities: Arc::new(set),
            deadline: Deadline::from_timeout(now, Duration::from_secs(30)),
            cancellation: CancellationToken::new(),
            budget: ResourceBudget::new(),
        }
    }

    #[test]
    fn anonymous_context_fails_closed_on_tenant_and_capability() {
        let c = ctx(None, &[]);
        assert!(matches!(
            c.tenant().unwrap_err().category,
            ErrorCategory::Authentication
        ));
        assert!(matches!(
            c.require_capability("admin").unwrap_err().category,
            ErrorCategory::Authentication
        ));
    }

    #[test]
    fn authenticated_without_capability_is_authorization_denied() {
        let c = ctx(Some((TenantId::new(), PrincipalId::new())), &[]);
        assert!(c.tenant().is_ok(), "a verified principal carries a tenant");
        let err = c.require_capability("admin").unwrap_err();
        assert!(matches!(err.category, ErrorCategory::Authorization));
        assert_eq!(err.code, code::DENIED);
    }

    #[test]
    fn held_capability_passes_and_generation_is_pinned() {
        let c = ctx(Some((TenantId::new(), PrincipalId::new())), &["admin"]);
        assert!(c.require_capability("admin").is_ok());
        assert!(c.require_capability("missing").is_err());
        assert_eq!(c.generation(), 7);
        assert!(!c.is_cancelled());
        assert!(c.remaining() > Duration::ZERO);
    }

    #[test]
    fn cancellation_is_observable_and_monotonic() {
        let c = ctx(Some((TenantId::new(), PrincipalId::new())), &["admin"]);
        assert!(!c.is_cancelled());
        c.cancellation.cancel();
        assert!(c.is_cancelled());
        c.cancellation.cancel();
        assert!(c.is_cancelled(), "cancellation is idempotent and monotonic");
    }

    #[test]
    fn shutdown_cancels_child_downward_only() {
        let shutdown = CancellationToken::new();
        let child = shutdown.child();
        assert!(!child.is_cancelled());
        shutdown.cancel();
        assert!(child.is_cancelled(), "shutdown propagates to the request");

        let parent = CancellationToken::new();
        let request = parent.child();
        request.cancel();
        assert!(
            !parent.is_cancelled(),
            "a request cannot tear down the plane"
        );
    }
}
