//! Who belongs to which tenant. A port: `platform-services` may depend on nothing
//! but `kernel` (deps-policy.toml), so the store lives behind it in `crates/adapters`.

pub use kernel::error::AppError;
pub use kernel::identity::{PrincipalId, TenantId};

/// The authority that says whether a principal may act inside a tenant at all.
///
/// `confirm` in `tenant_resolver` narrows a *claim* to the credential's tenant.
/// This checks the credential's tenant is one the principal actually holds: a
/// token issued to a user who has since been removed must stop working, and the
/// tenant id inside the token does not tell you that.
pub trait MembershipAuthority: Send + Sync {
    fn is_member(&self, principal: &PrincipalId, tenant: TenantId) -> Result<bool, AppError>;
}

/// Fail closed. `Ok(())` only when the authority affirms the membership; an
/// authority that errors is a 503-shaped denial, never a default allow.
pub fn require_membership(
    authority: &dyn MembershipAuthority,
    principal: &PrincipalId,
    tenant: TenantId,
) -> Result<(), AppError> {
    let member = authority.is_member(principal, tenant)?;
    if !member {
        return Err(AppError::forbidden(
            "the verified principal is not a member of this tenant",
        ));
    }
    Ok(())
}

