//! Context provided to application modules at runtime.

use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleContext {
    pub module_name: String,
    pub tenant_id: Option<TenantId>,
}

impl ModuleContext {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            module_name: name.into(),
            tenant_id: None,
        }
    }

    pub fn for_tenant(name: impl Into<String>, tenant_id: TenantId) -> Self {
        Self {
            module_name: name.into(),
            tenant_id: Some(tenant_id),
        }
    }
}
