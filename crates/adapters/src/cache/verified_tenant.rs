//! Verified-execution-bound tenant cache capability.
//!
//! The physical `CachePort` remains a platform capability. This resolver
//! derives the tenant namespace only from a host-attested `ExecutionContext`
//! and returns a handle with no caller-supplied tenant parameter.

use std::sync::Arc;

use eghil_caching::{CachePort, TenantCachePort, TenantCacheShard};
use eghil_context::ExecutionContext;
use eghil_foundation::{AppError, TenantId};

/// Cache operations scoped to one tenant and one immutable verified context.
///
/// This handle enforces tenant namespace selection. Application authorization
/// (whether the principal may access a particular key/value) remains the
/// responsibility of the calling service and its policy boundary.
#[derive(Clone)]
pub struct VerifiedTenantCacheHandle {
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    inner: Arc<dyn TenantCachePort>,
}

impl std::fmt::Debug for VerifiedTenantCacheHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedTenantCacheHandle")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl VerifiedTenantCacheHandle {
    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    /// The tenant selected by the verified host attestation.
    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    pub fn get(&self, key: &str) -> Result<Option<Vec<u8>>, AppError> {
        self.ensure_context_live()?;
        Ok(self.inner.get(self.tenant_id, key))
    }

    pub fn put(&self, key: &str, value: Vec<u8>, ttl_secs: Option<u64>) -> Result<(), AppError> {
        self.ensure_context_live()?;
        self.inner.put(self.tenant_id, key, value, ttl_secs);
        Ok(())
    }

    pub fn delete(&self, key: &str) -> Result<(), AppError> {
        self.ensure_context_live()?;
        self.inner.delete(self.tenant_id, key);
        Ok(())
    }

    /// Invalidate a non-empty prefix within this tenant only. Empty prefixes
    /// are denied because they would erase the tenant's complete cache shard.
    fn validate_invalidation_prefix(prefix: &str) -> Result<(), AppError> {
        if prefix.is_empty() {
            return Err(AppError::validation(
                "tenant cache invalidation requires a non-empty prefix",
            ));
        }
        Ok(())
    }

    pub fn invalidate_prefix(&self, prefix: &str) -> Result<(), AppError> {
        self.ensure_context_live()?;
        Self::validate_invalidation_prefix(prefix)?;
        self.inner.invalidate_prefix(self.tenant_id, prefix);
        Ok(())
    }

    pub fn put_if_absent(
        &self,
        key: &str,
        value: Vec<u8>,
        ttl_secs: Option<u64>,
    ) -> Result<bool, AppError> {
        self.ensure_context_live()?;
        Ok(self
            .inner
            .put_if_absent(self.tenant_id, key, value, ttl_secs))
    }

    pub fn delete_if_equals(&self, key: &str, expected: &[u8]) -> Result<bool, AppError> {
        self.ensure_context_live()?;
        Ok(self.inner.delete_if_equals(self.tenant_id, key, expected))
    }
}

/// Mints tenant cache handles from a platform cache driver. The resolver owns
/// the `TenantCacheShard`, so every handle uses the same canonical namespace
/// implementation regardless of the selected memory/Redis driver.
#[derive(Clone)]
pub struct VerifiedTenantCacheResolver {
    inner: Arc<dyn TenantCachePort>,
}

impl std::fmt::Debug for VerifiedTenantCacheResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedTenantCacheResolver")
            .finish_non_exhaustive()
    }
}

impl VerifiedTenantCacheResolver {
    pub fn new(platform_cache: Arc<dyn CachePort>) -> Self {
        let shard: Arc<dyn TenantCachePort> = Arc::new(TenantCacheShard::new(platform_cache));
        Self { inner: shard }
    }

    pub fn resolve_for_execution(
        &self,
        execution: Arc<ExecutionContext>,
    ) -> Result<VerifiedTenantCacheHandle, AppError> {
        let tenant_id = execution.ensure_verified_tenant()?;
        execution.ensure_verified_tenant_is(tenant_id)?;
        Ok(VerifiedTenantCacheHandle {
            tenant_id,
            execution,
            inner: self.inner.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_foundation::{ExecutionProfileKind, PrincipalId};
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use time::OffsetDateTime;

    #[derive(Default)]
    struct FakeCache(Mutex<BTreeMap<String, Vec<u8>>>);

    impl CachePort for FakeCache {
        fn get(&self, key: &str) -> Option<Vec<u8>> {
            self.0.lock().unwrap().get(key).cloned()
        }
        fn put(&self, key: &str, value: Vec<u8>, _ttl_secs: Option<u64>) {
            self.0.lock().unwrap().insert(key.to_owned(), value);
        }
        fn delete(&self, key: &str) {
            self.0.lock().unwrap().remove(key);
        }
        fn invalidate_prefix(&self, prefix: &str) {
            self.0
                .lock()
                .unwrap()
                .retain(|key, _| !key.starts_with(prefix));
        }
        fn put_if_absent(&self, key: &str, value: Vec<u8>, _ttl_secs: Option<u64>) -> bool {
            use std::collections::btree_map::Entry;
            match self.0.lock().unwrap().entry(key.to_owned()) {
                Entry::Vacant(entry) => {
                    entry.insert(value);
                    true
                }
                Entry::Occupied(_) => false,
            }
        }
        fn delete_if_equals(&self, key: &str, expected: &[u8]) -> bool {
            let mut values = self.0.lock().unwrap();
            if values
                .get(key)
                .is_some_and(|value| value.as_slice() == expected)
            {
                values.remove(key);
                true
            } else {
                false
            }
        }
    }

    /// A structurally *valid* tenant-plane context that carries no host
    /// attestation.
    ///
    /// The builder refuses a tenant-plane context with no principal or tenant,
    /// so omitting them made this fixture fail for the wrong reason: the test
    /// must reach the resolver's attestation check, not the builder's
    /// preconditions.
    fn unverified_context() -> Arc<ExecutionContext> {
        let tenant = TenantId::new();
        ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .principal(eghil_context::PrincipalContext {
                id: PrincipalId::new(),
                display: Some("test-principal".into()),
            })
            .tenant(eghil_context::TenantContext {
                id: tenant,
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .build()
            .expect("unverified test context builds")
    }

    #[test]
    fn resolver_rejects_builder_context_without_host_attestation() {
        let cache: Arc<dyn CachePort> = Arc::new(FakeCache::default());
        let resolver = VerifiedTenantCacheResolver::new(cache);
        assert!(resolver
            .resolve_for_execution(unverified_context())
            .is_err());
    }

    #[test]
    fn empty_prefix_invalidation_is_rejected() {
        assert!(VerifiedTenantCacheHandle::validate_invalidation_prefix("").is_err());
        assert!(VerifiedTenantCacheHandle::validate_invalidation_prefix("profile:").is_ok());
    }
}
