//! Request-scoped state and resource allocation tracking.

use kernel::error::AppError;
use kernel::identity::TenantId;
use kernel::limits::ResourceKind;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Tracks consumption of bounded resources and tenant context within a single request scope.
#[derive(Default)]
pub struct RequestScope {
    tenant_id: Option<TenantId>,
    allocations: HashMap<ResourceKind, Arc<AtomicU64>>,
}

impl RequestScope {
    pub fn new() -> Self {
        Self {
            tenant_id: None,
            allocations: HashMap::new(),
        }
    }

    /// Creates a request scope bound to a specific authenticated tenant.
    pub fn for_tenant(tenant_id: TenantId) -> Self {
        Self {
            tenant_id: Some(tenant_id),
            allocations: HashMap::new(),
        }
    }

    /// Retrieves the tenant bound to this request scope.
    pub fn tenant_id(&self) -> Option<&TenantId> {
        self.tenant_id.as_ref()
    }

    /// Records resource consumption.
    pub fn record_usage(&mut self, kind: ResourceKind, amount: u64) -> Result<(), AppError> {
        let counter = self
            .allocations
            .entry(kind)
            .or_insert_with(|| Arc::new(AtomicU64::new(0)));
        counter.fetch_add(amount, Ordering::SeqCst);
        Ok(())
    }

    /// Retrieves current consumption for a resource kind.
    pub fn usage(&self, kind: ResourceKind) -> u64 {
        self.allocations
            .get(&kind)
            .map(|c| c.load(Ordering::SeqCst))
            .unwrap_or(0)
    }
}
