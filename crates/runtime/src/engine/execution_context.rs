//! Execution context passed across runtime execution boundaries.

use kernel::identity::{ActorId, CorrelationId, ExecutionId, PrincipalId, TenantId};
use kernel::limits::ResourceBudget;

/// Runtime-local invocation metadata. It is not the host-authenticated
/// `eghil_context::ExecutionContext` transport envelope and is deliberately
/// not serializable or deserializable.
#[derive(Debug, Clone)]
pub struct RuntimeInvocationContext {
    pub execution_id: ExecutionId,
    pub correlation_id: CorrelationId,
    pub tenant_id: TenantId,
    pub principal_id: PrincipalId,
    pub actor_id: ActorId,
    pub budget: ResourceBudget,
}

impl RuntimeInvocationContext {
    pub fn new(tenant_id: TenantId, principal_id: PrincipalId) -> Self {
        Self {
            execution_id: ExecutionId::new(),
            correlation_id: CorrelationId::new(),
            tenant_id,
            principal_id,
            actor_id: ActorId::from_uuid(*principal_id.as_uuid()),
            budget: ResourceBudget::new(),
        }
    }

    pub fn with_actor(mut self, actor_id: ActorId) -> Self {
        self.actor_id = actor_id;
        self
    }

    pub fn with_correlation(mut self, correlation_id: CorrelationId) -> Self {
        self.correlation_id = correlation_id;
        self
    }

    pub fn with_budget(mut self, budget: ResourceBudget) -> Self {
        self.budget = budget;
        self
    }
}
