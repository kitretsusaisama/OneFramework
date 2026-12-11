//! Verified-execution-bound tenant object-storage capability.
//!
//! This adapter keeps the physical `StoragePort` at the platform layer and
//! exposes only tenant-prefixed operations minted from a verified context.

use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_foundation::{AppError, TenantId};
use eghil_storage::{ObjectRef, StoragePort, TenantStoragePort, TenantStorageShard};

#[derive(Clone)]
pub struct VerifiedTenantStorageHandle {
    tenant_id: TenantId,
    execution: Arc<ExecutionContext>,
    inner: Arc<dyn TenantStoragePort>,
}

impl std::fmt::Debug for VerifiedTenantStorageHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedTenantStorageHandle")
            .field("tenant_id", &self.tenant_id)
            .finish_non_exhaustive()
    }
}

impl VerifiedTenantStorageHandle {
    fn ensure_context_live(&self) -> Result<(), AppError> {
        self.execution.ensure_verified_tenant_is(self.tenant_id)
    }

    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    pub fn put(&self, bucket: &str, key: &str, bytes: Vec<u8>) -> Result<ObjectRef, AppError> {
        self.ensure_context_live()?;
        self.inner.put(self.tenant_id, bucket, key, bytes)
    }

    pub fn get(&self, object: &ObjectRef) -> Result<Vec<u8>, AppError> {
        self.ensure_context_live()?;
        self.inner.get(self.tenant_id, object)
    }

    pub fn get_capped(&self, object: &ObjectRef, max_bytes: u64) -> Result<Vec<u8>, AppError> {
        self.ensure_context_live()?;
        self.inner.get_capped(self.tenant_id, object, max_bytes)
    }

    pub fn delete(&self, object: &ObjectRef) -> Result<(), AppError> {
        self.ensure_context_live()?;
        self.inner.delete(self.tenant_id, object)
    }

    pub fn presigned_url(&self, object: &ObjectRef, ttl_secs: u64) -> Result<String, AppError> {
        self.ensure_context_live()?;
        self.inner.presigned_url(self.tenant_id, object, ttl_secs)
    }

    pub fn list(&self, prefix: &str) -> Result<Vec<ObjectRef>, AppError> {
        self.ensure_context_live()?;
        self.inner.list(self.tenant_id, prefix)
    }

    pub fn make_dir(&self, prefix: &str) -> Result<(), AppError> {
        self.ensure_context_live()?;
        self.inner.make_dir(self.tenant_id, prefix)
    }

    /// Recursive deletion is deliberately a separate operation so callers
    /// cannot accidentally select the unbounded storage namespace.
    fn validate_delete_prefix(prefix: &str) -> Result<(), AppError> {
        if prefix.is_empty() {
            return Err(AppError::validation(
                "tenant storage directory deletion requires a non-empty prefix",
            ));
        }
        Ok(())
    }

    pub fn delete_dir(&self, prefix: &str) -> Result<(), AppError> {
        self.ensure_context_live()?;
        Self::validate_delete_prefix(prefix)?;
        self.inner.delete_dir(self.tenant_id, prefix)
    }
}

#[derive(Clone)]
pub struct VerifiedTenantStorageResolver {
    inner: Arc<dyn TenantStoragePort>,
}

impl std::fmt::Debug for VerifiedTenantStorageResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedTenantStorageResolver")
            .finish_non_exhaustive()
    }
}

impl VerifiedTenantStorageResolver {
    pub fn new(platform_storage: Arc<dyn StoragePort>) -> Self {
        let shard: Arc<dyn TenantStoragePort> = Arc::new(TenantStorageShard::new(platform_storage));
        Self { inner: shard }
    }

    pub fn resolve_for_execution(
        &self,
        execution: Arc<ExecutionContext>,
    ) -> Result<VerifiedTenantStorageHandle, AppError> {
        let tenant_id = execution.ensure_verified_tenant()?;
        execution.ensure_verified_tenant_is(tenant_id)?;
        Ok(VerifiedTenantStorageHandle {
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
    use time::OffsetDateTime;

    #[derive(Default)]
    struct FakeStorage;

    impl StoragePort for FakeStorage {
        fn put(&self, _bucket: &str, _key: &str, _bytes: Vec<u8>) -> Result<ObjectRef, AppError> {
            Err(AppError::not_implemented("fake put"))
        }
        fn get(&self, _obj: &ObjectRef) -> Result<Vec<u8>, AppError> {
            Err(AppError::not_implemented("fake get"))
        }
        fn delete(&self, _obj: &ObjectRef) -> Result<(), AppError> {
            Err(AppError::not_implemented("fake delete"))
        }
        fn presigned_url(&self, _obj: &ObjectRef, _ttl_secs: u64) -> Result<String, AppError> {
            Err(AppError::not_implemented("fake presigned_url"))
        }
    }

    #[test]
    fn resolver_rejects_unverified_context_before_storage_access() {
        let storage: Arc<dyn StoragePort> = Arc::new(FakeStorage);
        let resolver = VerifiedTenantStorageResolver::new(storage);
        // A valid tenant-plane context that carries no host attestation: the
        // builder's own preconditions must not be what refuses this request, or
        // the test proves nothing about the resolver.
        let tenant = TenantId::new();
        let context =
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
                .expect("unverified test context builds");
        assert!(resolver.resolve_for_execution(context).is_err());
    }

    #[test]
    fn empty_directory_delete_prefix_is_rejected() {
        assert!(VerifiedTenantStorageHandle::validate_delete_prefix("").is_err());
        assert!(VerifiedTenantStorageHandle::validate_delete_prefix("uploads/archive/").is_ok());
    }
}
