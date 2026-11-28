//! Host-Call Capability Boundary and Security Mediator (P18.6).

use kernel::extension::{
    ExtensionCapability, ExtensionError, ExtensionId, ExtensionPermission, PermissionScope,
};
use kernel::identity::TenantId;
use std::collections::{HashMap, HashSet};

/// Intercepts and authorizes all guest-to-host execution calls.
/// Enforces fail-closed tenant boundary and capability evaluation.
pub struct HostCallMediator {
    // Granted permissions by extension and scope
    permissions: HashMap<(ExtensionId, PermissionScope), HashSet<ExtensionCapability>>,
}

impl HostCallMediator {
    pub fn new() -> Self {
        Self {
            permissions: HashMap::new(),
        }
    }

    /// Grant an explicit permission to an extension for a given tenant or global scope.
    pub fn grant_permission(&mut self, perm: ExtensionPermission) {
        if perm.granted {
            let set = self
                .permissions
                .entry((perm.extension_id.clone(), perm.scope))
                .or_default();
            set.insert(perm.capability);
        }
    }

    /// Revoke a permission immediately.
    pub fn revoke_permission(
        &mut self,
        ext_id: &ExtensionId,
        scope: &PermissionScope,
        cap: &ExtensionCapability,
    ) {
        if let Some(set) = self.permissions.get_mut(&(ext_id.clone(), scope.clone())) {
            set.remove(cap);
        }
    }

    /// Authorize a host call initiated by an extension in a tenant context.
    /// Invariant: Denies access by default if permission is absent, revoked, or tenant mismatched.
    pub fn authorize_call(
        &self,
        ext_id: &ExtensionId,
        tenant_id: Option<&TenantId>,
        requested_cap: &ExtensionCapability,
    ) -> Result<(), ExtensionError> {
        // Check for suspicious host escape patterns
        match requested_cap {
            ExtensionCapability::FilesystemRead { paths } => {
                for p in paths {
                    if p.contains("..") || p.starts_with("/etc") || p.starts_with("C:\\Windows") {
                        return Err(ExtensionError::HostEscapeAttempt(format!(
                            "Path traversal or restricted system path detected: {}",
                            p
                        )));
                    }
                }
            }
            ExtensionCapability::NetworkEgress { hosts } => {
                for h in hosts {
                    if h.starts_with("127.0.0.1")
                        || h.starts_with("localhost")
                        || h.starts_with("169.254.")
                    {
                        return Err(ExtensionError::HostEscapeAttempt(format!(
                            "Localhost or link-local SSRF attempt detected: {}",
                            h
                        )));
                    }
                }
            }
            _ => {}
        }

        // Verify granted permission in tenant or global scope
        let tenant_scope = tenant_id.map(|t| PermissionScope::Tenant(*t));
        let has_tenant_grant = tenant_scope
            .and_then(|s| self.permissions.get(&(ext_id.clone(), s)))
            .map(|set| set.contains(requested_cap))
            .unwrap_or(false);

        let has_global_grant = self
            .permissions
            .get(&(ext_id.clone(), PermissionScope::Global))
            .map(|set| set.contains(requested_cap))
            .unwrap_or(false);

        if has_tenant_grant || has_global_grant {
            Ok(())
        } else {
            Err(ExtensionError::PermissionDenied {
                capability: format!("{:?}", requested_cap),
                reason: format!(
                    "Capability not granted to extension '{}' for tenant context '{:?}'",
                    ext_id, tenant_id
                ),
            })
        }
    }
}

impl Default for HostCallMediator {
    fn default() -> Self {
        Self::new()
    }
}
