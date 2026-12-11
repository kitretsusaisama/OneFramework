//! Route-model binding for `{id}` path parameters: resolves an `Order` wire
//! record (tenant-scoped) at the HTTP edge. Registered in `route.bindings` by
//! the module provider; misses and cross-tenant lookups answer `None` (404), so
//! a neighbour's order is never confirmed to exist.

use std::sync::Arc;

use eghil_foundation::{AppError, TenantId};
use eghil_models::{Record, RouteBindingResolver};
use uuid::Uuid;

use crate::store::OrderStore;

pub struct OrderBindingResolver {
    store: Arc<OrderStore>,
}

impl OrderBindingResolver {
    pub fn new(store: Arc<OrderStore>) -> Self {
        Self { store }
    }
}

impl RouteBindingResolver for OrderBindingResolver {
    fn model(&self) -> &str {
        "Order"
    }

    fn resolve(&self, tenant: Option<TenantId>, id: Uuid) -> Result<Option<Record>, AppError> {
        self.store.find_for_binding(tenant, id)
    }

    fn resolve_trashed(
        &self,
        tenant: Option<TenantId>,
        id: Uuid,
    ) -> Result<Option<Record>, AppError> {
        self.store.find_for_binding_trashed(tenant, id)
    }
}
