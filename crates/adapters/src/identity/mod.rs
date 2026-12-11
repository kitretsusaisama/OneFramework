//! Identity and membership adapters.

use std::collections::HashSet;
use std::sync::RwLock;

use kernel::error::AppError;
use kernel::identity::{PrincipalId, TenantId};
use platform_services::tenancy::MembershipAuthority;

/// In-memory membership authority for testing and standalone operation.
#[derive(Debug, Default)]
pub struct InMemoryMembershipAuthority {
    memberships: RwLock<HashSet<(PrincipalId, TenantId)>>,
}

impl InMemoryMembershipAuthority {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&self, principal: PrincipalId, tenant: TenantId) {
        self.memberships
            .write()
            .expect("lock poisoned")
            .insert((principal, tenant));
    }

    pub fn remove(&self, principal: PrincipalId, tenant: TenantId) {
        self.memberships
            .write()
            .expect("lock poisoned")
            .remove(&(principal, tenant));
    }
}

impl MembershipAuthority for InMemoryMembershipAuthority {
    fn is_member(&self, principal: &PrincipalId, tenant: TenantId) -> Result<bool, AppError> {
        let set = self.memberships.read().expect("lock poisoned");
        Ok(set.contains(&(*principal, tenant)))
    }
}

#[cfg(feature = "identity")]
pub struct StoreMembershipAuthority<S> {
    store: std::sync::Arc<S>,
}

#[cfg(feature = "identity")]
impl<S> StoreMembershipAuthority<S> {
    pub fn new(store: std::sync::Arc<S>) -> Self {
        Self { store }
    }
}

#[cfg(feature = "identity")]
impl<S: eghil_identity::MembershipStore> MembershipAuthority for StoreMembershipAuthority<S> {
    fn is_member(&self, principal: &PrincipalId, tenant: TenantId) -> Result<bool, AppError> {
        let f_principal = eghil_foundation::PrincipalId::from_uuid(*principal.as_uuid());
        let f_tenant = eghil_foundation::TenantId::from_uuid(*tenant.as_uuid());
        match self.store.active_for(f_principal, f_tenant) {
            Ok(Some(_)) => Ok(true),
            Ok(None) => Ok(false),
            Err(e) => Err(AppError::new(
                e.code,
                e.public_message,
                kernel::error::ErrorCategory::Internal,
            )),
        }
    }
}
