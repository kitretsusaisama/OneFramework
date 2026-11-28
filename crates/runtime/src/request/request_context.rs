//! Per-request execution context carrying identity, deadlines, budgets, and cancellation.

use kernel::cancellation::CancellationToken;
use kernel::identity::{ActorId, CorrelationId, ExecutionId, PrincipalId, TenantId};
use kernel::limits::ResourceBudget;
use std::collections::BTreeSet;
use std::time::Duration;

/// Comprehensive request context for incoming HTTP, CLI, and message operations.
#[derive(Debug, Clone)]
pub struct RequestContext {
    pub execution_id: ExecutionId,
    pub correlation_id: CorrelationId,
    pub tenant_id: TenantId,
    pub principal_id: PrincipalId,
    pub actor_id: ActorId,
    pub budget: ResourceBudget,
    pub timeout: Duration,
    pub cancellation: CancellationToken,
    pub capabilities: BTreeSet<String>,
}

impl RequestContext {
    pub fn new(tenant_id: TenantId, principal_id: PrincipalId) -> Self {
        Self {
            execution_id: ExecutionId::new(),
            correlation_id: CorrelationId::new(),
            tenant_id,
            principal_id,
            actor_id: ActorId::from_uuid(*principal_id.as_uuid()),
            budget: ResourceBudget::new(),
            timeout: Duration::from_secs(30),
            cancellation: CancellationToken::new(),
            capabilities: BTreeSet::new(),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_cancellation(mut self, cancellation: CancellationToken) -> Self {
        self.cancellation = cancellation;
        self
    }

    pub fn with_capability(mut self, cap: impl Into<String>) -> Self {
        self.capabilities.insert(cap.into());
        self
    }

    pub fn with_capabilities(mut self, caps: impl IntoIterator<Item = impl Into<String>>) -> Self {
        for cap in caps {
            self.capabilities.insert(cap.into());
        }
        self
    }

    pub fn has_capability(&self, cap: &str) -> bool {
        self.capabilities.contains(cap)
    }
}
