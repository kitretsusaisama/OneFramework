//! Per-tenant module activation, read from the tenant's capability grants.
//!
//! A module is enabled for a tenant when the tenant's active authorization
//! grants include the capability `module.<name>` — the same rows
//! `capability_grants` already holds for RBAC, so there is one source of truth
//! and no second enablement table.
//!
//! # Scope
//!
//! `capability_grants` is **membership-scoped**: a grant belongs to one
//! (tenant, membership). The tenant's enablement is therefore the union over
//! its active memberships. That is exact for the request path — every
//! authenticated tenant-plane caller carries an active membership, and a
//! principal with no membership has no grants at all, so the union is empty and
//! the module is disabled (fail-closed). A service principal that must serve a
//! module without any membership needs a tenant-level grant, which does not
//! exist yet; do not paper over that with an unconditional allow.
//!
//! # Naming
//!
//! Exactly `module.<module_name>`, matching `keel_registry::ModuleManifest`'s
//! module name. One convention, no aliasing.

use keel_foundation::{AppError, TenantId};

/// The set of module names enabled for one tenant.
///
/// Returns names **without** the `module.` prefix, so a caller compares them
/// directly against a generated route's module. An empty set is a valid answer
/// (the tenant has no module grants) and means every tenant-plane module is
/// disabled.
pub trait ModuleActivation: Send + Sync {
    fn enabled_modules(&self, tenant: TenantId) -> Result<std::collections::BTreeSet<String>, AppError>;
}

/// The capability prefix that encodes module enablement.
pub const MODULE_CAPABILITY_PREFIX: &str = "module.";

/// Project a capability name onto the module it enables, if any.
pub fn module_capability(name: &str) -> Option<&str> {
    name.strip_prefix(MODULE_CAPABILITY_PREFIX)
        .filter(|module| !module.is_empty())
}

/// An activation source with no grants: every module stays disabled.
///
/// This is the fail-closed default a host gets when it has not configured a
/// durable store. It is deliberately not an "allow all" — the secure default
/// is that nothing tenant-scoped is served until enablement is provisioned.
#[derive(Debug, Default, Clone, Copy)]
pub struct DenyAllModuleActivation;

impl ModuleActivation for DenyAllModuleActivation {
    fn enabled_modules(
        &self,
        _tenant: TenantId,
    ) -> Result<std::collections::BTreeSet<String>, AppError> {
        Ok(std::collections::BTreeSet::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_capability_strips_only_a_non_empty_prefix() {
        assert_eq!(module_capability("module.billing"), Some("billing"));
        assert_eq!(module_capability("module."), None);
        assert_eq!(module_capability("modules.billing"), None);
        assert_eq!(module_capability("billing"), None);
    }

    #[test]
    fn deny_all_enables_nothing() {
        let activation = DenyAllModuleActivation;
        assert!(activation
            .enabled_modules(TenantId::new())
            .expect("infallible")
            .is_empty());
    }
}
