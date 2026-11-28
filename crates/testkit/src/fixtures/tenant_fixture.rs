use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantFixture {
    pub tenant_id: TenantId,
    pub name: String,
    pub plan_tier: String,
}

impl TenantFixture {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            tenant_id: TenantId::new(),
            name: name.into(),
            plan_tier: "enterprise".to_string(),
        }
    }
}
