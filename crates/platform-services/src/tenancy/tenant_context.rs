//! Per-request tenant resolution and boundary enforcement.

use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};

/// Immutable tenant boundary context attached to request scopes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantContext {
    pub tenant_id: TenantId,
    pub slug: String,
    pub plan: String,
    pub isolated_database: bool,
}

impl TenantContext {
    pub fn new(tenant_id: TenantId, slug: impl Into<String>) -> Self {
        Self {
            tenant_id,
            slug: slug.into(),
            plan: "standard".into(),
            isolated_database: false,
        }
    }

    pub fn with_plan(mut self, plan: impl Into<String>) -> Self {
        self.plan = plan.into();
        self
    }

    pub fn with_isolated_database(mut self, isolated: bool) -> Self {
        self.isolated_database = isolated;
        self
    }
}
