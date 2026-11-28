//! Policy engine evaluating authorization access decisions.

use super::decision_cache::DecisionCache;
use super::permission::Permission;
use super::role::Role;
use kernel::error::AppError;
use kernel::identity::TenantId;
use std::collections::HashMap;

/// Evaluates access decisions across roles and explicit permission grants.
#[derive(Default)]
pub struct PolicyEvaluator {
    roles: HashMap<String, Role>,
    cache: DecisionCache,
}

impl PolicyEvaluator {
    pub fn new() -> Self {
        Self {
            roles: HashMap::new(),
            cache: DecisionCache::new(),
        }
    }

    pub fn register_role(&mut self, role: Role) {
        self.roles.insert(role.name.clone(), role);
        self.cache.invalidate();
    }

    pub fn check_permission(
        &self,
        assigned_roles: &[String],
        required_permission: &Permission,
    ) -> Result<(), AppError> {
        for role_name in assigned_roles {
            if let Some(role) = self.roles.get(role_name) {
                if role.allows(required_permission) {
                    return Ok(());
                }
            }
        }
        Err(AppError::forbidden(format!(
            "Missing required permission: {}",
            required_permission
        )))
    }

    /// Evaluates permission with caching by subject key.
    pub fn check_permission_cached(
        &self,
        subject: &str,
        assigned_roles: &[String],
        required_permission: &Permission,
    ) -> Result<(), AppError> {
        if let Some(allowed) = self.cache.get(subject, required_permission) {
            return if allowed {
                Ok(())
            } else {
                Err(AppError::forbidden(format!(
                    "Missing required permission: {}",
                    required_permission
                )))
            };
        }

        let result = self.check_permission(assigned_roles, required_permission);
        self.cache
            .insert(subject, required_permission.clone(), result.is_ok());
        result
    }

    /// Evaluates tenant-scoped permission ensuring caller cannot access another tenant's resource (AUTHZ-001).
    pub fn check_tenant_permission(
        &self,
        caller_tenant: &TenantId,
        target_tenant: &TenantId,
        assigned_roles: &[String],
        required_permission: &Permission,
    ) -> Result<(), AppError> {
        if caller_tenant != target_tenant {
            return Err(AppError::forbidden(format!(
                "Tenant boundary violation: caller {caller_tenant} cannot access resource of tenant {target_tenant}"
            )));
        }
        self.check_permission(assigned_roles, required_permission)
    }

    /// Invalidates all cached authorization decisions.
    pub fn invalidate_cache(&self) {
        self.cache.invalidate();
    }
}
