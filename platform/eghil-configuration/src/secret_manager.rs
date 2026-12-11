//! Policy-enforced dynamic secret lease orchestration (KF23.21).
//!
//! This module owns provider selection and workload/tenant authorization. It
//! does not implement a Vault client or persist secret values. Provider
//! adapters remain responsible for TLS/mTLS, authentication, native lease
//! semantics and remote revocation.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use eghil_contracts::{
    DynamicSecretProvider, LeasedSecret, ProviderId, SecretError, SecretLeaseHandle,
    SecretLeaseRequest, SecretRef,
};
use eghil_foundation::{BoxFuture, TenantId};

/// Authorization context built from a verified workload identity. Never
/// construct this from tenant/provider headers supplied by an untrusted peer.
#[derive(Debug, Clone)]
pub struct SecretAccessContext {
    pub workload_id: String,
    pub tenant_scope: Option<TenantId>,
    pub allowed_providers: BTreeSet<String>,
}

impl SecretAccessContext {
    pub fn validate(&self) -> Result<(), SecretError> {
        if self.workload_id.is_empty()
            || self.workload_id.len() > 256
            || self.workload_id.chars().any(char::is_control)
            || self.allowed_providers.is_empty()
            || self.allowed_providers.iter().any(|provider| {
                provider.is_empty()
                    || provider.len() > 128
                    || provider.chars().any(char::is_control)
            })
        {
            return Err(SecretError::PermissionDenied(
                "verified secret access context is invalid".into(),
            ));
        }
        Ok(())
    }

    fn authorize(&self, secret_ref: &SecretRef) -> Result<(), SecretError> {
        self.validate()?;
        if !self.allowed_providers.contains(&secret_ref.provider.0) {
            return Err(SecretError::PermissionDenied(
                "workload is not authorized for this secret provider".into(),
            ));
        }
        if self.tenant_scope != secret_ref.tenant_scope {
            return Err(SecretError::PermissionDenied(
                "secret tenant scope does not match the verified workload".into(),
            ));
        }
        Ok(())
    }
}

/// One manager instance per runtime trust domain. Provider registration is
/// immutable after application startup in production; replacing a provider
/// requires constructing and atomically activating a new manager generation.
pub struct SecretManager {
    providers: RwLock<HashMap<String, Arc<dyn DynamicSecretProvider>>>,
}

impl Default for SecretManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretManager {
    pub fn new() -> Self {
        Self {
            providers: RwLock::new(HashMap::new()),
        }
    }

    pub fn register_provider(
        &self,
        id: ProviderId,
        provider: Arc<dyn DynamicSecretProvider>,
    ) -> Result<(), SecretError> {
        if id.0.is_empty() || id.0.len() > 128 || id.0.chars().any(char::is_control) {
            return Err(SecretError::InvalidRef(
                "secret provider identifier is invalid".into(),
            ));
        }
        let mut providers = self.providers.write().map_err(|_| {
            SecretError::Unavailable("secret provider registry is unavailable".into())
        })?;
        if providers.contains_key(&id.0) {
            return Err(SecretError::InvalidRef(
                "secret provider is already registered".into(),
            ));
        }
        providers.insert(id.0, provider);
        Ok(())
    }

    fn provider_for(
        &self,
        secret_ref: &SecretRef,
    ) -> Result<Arc<dyn DynamicSecretProvider>, SecretError> {
        self.providers
            .read()
            .map_err(|_| {
                SecretError::Unavailable("secret provider registry is unavailable".into())
            })?
            .get(&secret_ref.provider.0)
            .cloned()
            .ok_or_else(|| {
                SecretError::Unavailable("configured secret provider is unavailable".into())
            })
    }

    /// Issues a provider-managed credential only after workload/provider/tenant
    /// authorization and TTL checks. A provider response exceeding the caller's
    /// requested TTL is rejected rather than accepted as a broader lease.
    pub fn issue<'a>(
        &'a self,
        access: &'a SecretAccessContext,
        request: &'a SecretLeaseRequest,
    ) -> BoxFuture<'a, Result<LeasedSecret, SecretError>> {
        Box::pin(async move {
            request.validate()?;
            access.authorize(&request.secret_ref)?;
            let provider = self.provider_for(&request.secret_ref)?;
            let lease = provider.issue(request).await?;
            if let Err(policy_error) =
                validate_issued_lease(&lease, request.requested_ttl, request.renewable)
            {
                // A provider may already have created a live remote credential
                // before returning an over-broad lease. Never merely discard
                // the handle: revoke it and require confirmed revocation.
                if provider.revoke(&lease.handle).await.is_err() {
                    return Err(SecretError::Unavailable(
                        "provider returned an unauthorized lease and remote revocation could not be confirmed".into(),
                    ));
                }
                return Err(policy_error);
            }
            Ok(lease)
        })
    }

    /// Renews an existing lease under the same provider and workload scope.
    /// Renewal cannot make a non-renewable lease renewable or silently extend
    /// beyond the requested TTL.
    pub fn renew<'a>(
        &'a self,
        access: &'a SecretAccessContext,
        secret_ref: &'a SecretRef,
        lease: &'a LeasedSecret,
        requested_ttl: Duration,
    ) -> BoxFuture<'a, Result<LeasedSecret, SecretError>> {
        Box::pin(async move {
            access.authorize(secret_ref)?;
            if !lease.handle.renewable
                || requested_ttl < Duration::from_secs(1)
                || requested_ttl > Duration::from_secs(24 * 60 * 60)
            {
                return Err(SecretError::PermissionDenied(
                    "secret lease cannot be renewed under this request".into(),
                ));
            }
            let provider = self.provider_for(secret_ref)?;
            let renewed = provider.renew(lease, requested_ttl).await?;
            let validation = validate_issued_lease(&renewed, requested_ttl, true).and_then(|_| {
                if renewed.handle.id == lease.handle.id {
                    Ok(())
                } else {
                    Err(SecretError::PermissionDenied(
                        "provider returned a different lease identity during renewal".into(),
                    ))
                }
            });
            if let Err(policy_error) = validation {
                // A malformed renewal can leave either the original or a
                // provider-created replacement credential active. Revoke both
                // identities when they differ; only report a normal policy
                // rejection when remote revocation was confirmed.
                let mut revoked = provider.revoke(&renewed.handle).await.is_ok();
                if renewed.handle.id != lease.handle.id {
                    revoked &= provider.revoke(&lease.handle).await.is_ok();
                }
                if !revoked {
                    return Err(SecretError::Unavailable(
                        "provider returned an unauthorized renewal and remote revocation could not be confirmed".into(),
                    ));
                }
                return Err(policy_error);
            }
            Ok(renewed)
        })
    }

    /// Revocation is delegated to the provider and must be idempotent there.
    /// The manager never treats local cache expiry as remote revocation.
    pub fn revoke<'a>(
        &'a self,
        access: &'a SecretAccessContext,
        secret_ref: &'a SecretRef,
        lease: &'a SecretLeaseHandle,
    ) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async move {
            access.authorize(secret_ref)?;
            let provider = self.provider_for(secret_ref)?;
            provider.revoke(lease).await
        })
    }
}

fn validate_issued_lease(
    lease: &LeasedSecret,
    requested_ttl: Duration,
    requested_renewable: bool,
) -> Result<(), SecretError> {
    if lease.handle.ttl < Duration::from_secs(1)
        || lease.handle.ttl > requested_ttl
        || (lease.handle.renewable && !requested_renewable)
    {
        return Err(SecretError::PermissionDenied(
            "secret provider returned a lease outside the authorized TTL/policy".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_contracts::{SecretLeaseId, SecretVersion};
    use eghil_foundation::TenantId;

    fn context(tenant: TenantId) -> SecretAccessContext {
        SecretAccessContext {
            workload_id: "service:orders-api".into(),
            tenant_scope: Some(tenant),
            allowed_providers: ["vault".to_string()].into_iter().collect(),
        }
    }

    #[test]
    fn secret_access_requires_provider_and_exact_tenant_scope() {
        let tenant = TenantId::new();
        let ctx = context(tenant);
        let good = SecretRef::new("vault", "database/orders").with_tenant(tenant);
        assert!(ctx.authorize(&good).is_ok());

        let wrong_provider = SecretRef::new("env", "database/orders").with_tenant(tenant);
        assert!(ctx.authorize(&wrong_provider).is_err());

        let unscoped = SecretRef::new("vault", "database/orders");
        assert!(ctx.authorize(&unscoped).is_err());
    }

    #[test]
    fn provider_lease_cannot_expand_ttl_or_renewability() {
        let lease = LeasedSecret::new(
            SecretLeaseHandle {
                id: SecretLeaseId::new("lease-1").unwrap(),
                version: Some(SecretVersion("v1".into())),
                ttl: Duration::from_secs(301),
                renewable: true,
            },
            eghil_foundation::Secret::new("not-for-debug"),
        );
        assert!(validate_issued_lease(&lease, Duration::from_secs(300), true).is_err());
        assert!(validate_issued_lease(&lease, Duration::from_secs(600), false).is_err());
    }
}
