//! Membership edge associating principals with tenant scopes and roles.

use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Represents a principal's membership in a tenant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Membership {
    pub principal_id: PrincipalId,
    pub tenant_id: TenantId,
    pub roles: BTreeSet<String>,
    pub is_active: bool,
}

impl Membership {
    pub fn new(principal_id: PrincipalId, tenant_id: TenantId) -> Self {
        Self {
            principal_id,
            tenant_id,
            roles: BTreeSet::new(),
            is_active: true,
        }
    }

    pub fn with_role(mut self, role: impl Into<String>) -> Self {
        self.roles.insert(role.into());
        self
    }
}
