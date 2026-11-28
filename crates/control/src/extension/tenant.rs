//! Multi-Tenant Extension Governance, Allowlists, and Capability Ceilings (P18.11).

use kernel::extension::{ExtensionCapability, ExtensionError, ExtensionId};
use kernel::identity::TenantId;
use std::collections::{HashMap, HashSet};

/// Policy governing extension admission and capability ceilings for a tenant.
#[derive(Debug, Clone, Default)]
pub struct TenantExtensionPolicy {
    pub allowlist: HashSet<ExtensionId>,
    pub denylist: HashSet<ExtensionId>,
    pub capability_ceiling: HashSet<ExtensionCapability>,
}

/// Governor enforcing tenant isolation and authorization ceilings.
pub struct TenantExtensionGovernor {
    policies: HashMap<TenantId, TenantExtensionPolicy>,
}

impl TenantExtensionGovernor {
    pub fn new() -> Self {
        Self {
            policies: HashMap::new(),
        }
    }

    pub fn set_policy(&mut self, tenant_id: TenantId, policy: TenantExtensionPolicy) {
        self.policies.insert(tenant_id, policy);
    }

    /// Check if a tenant is permitted to run an extension with the requested capability.
    /// Invariant: Denylist takes precedence over allowlist; capability must not exceed ceiling.
    pub fn authorize_tenant_extension(
        &self,
        tenant_id: &TenantId,
        ext_id: &ExtensionId,
        requested_cap: &ExtensionCapability,
    ) -> Result<(), ExtensionError> {
        if let Some(policy) = self.policies.get(tenant_id) {
            if policy.denylist.contains(ext_id) {
                return Err(ExtensionError::PermissionDenied {
                    capability: format!("{:?}", requested_cap),
                    reason: format!(
                        "Extension '{}' is explicitly denylisted for tenant '{}'",
                        ext_id, tenant_id
                    ),
                });
            }

            if !policy.allowlist.is_empty() && !policy.allowlist.contains(ext_id) {
                return Err(ExtensionError::PermissionDenied {
                    capability: format!("{:?}", requested_cap),
                    reason: format!(
                        "Extension '{}' is not in tenant '{}' allowlist",
                        ext_id, tenant_id
                    ),
                });
            }

            if !policy.capability_ceiling.is_empty()
                && !policy.capability_ceiling.contains(requested_cap)
            {
                return Err(ExtensionError::PermissionDenied {
                    capability: format!("{:?}", requested_cap),
                    reason: format!(
                        "Capability {:?} exceeds maximum capability ceiling for tenant '{}'",
                        requested_cap, tenant_id
                    ),
                });
            }
        }

        Ok(())
    }
}

impl Default for TenantExtensionGovernor {
    fn default() -> Self {
        Self::new()
    }
}
