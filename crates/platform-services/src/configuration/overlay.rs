//! Tenant and environment dynamic configuration overlays.

use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Key-value dynamic overrides for a tenant.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConfigOverlay {
    pub tenant_id: Option<TenantId>,
    pub values: HashMap<String, String>,
}

impl ConfigOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_tenant(tenant_id: TenantId) -> Self {
        Self {
            tenant_id: Some(tenant_id),
            values: HashMap::new(),
        }
    }

    pub fn set(&mut self, key: impl Into<String>, val: impl Into<String>) {
        self.values.insert(key.into(), val.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(|s| s.as_str())
    }
}
