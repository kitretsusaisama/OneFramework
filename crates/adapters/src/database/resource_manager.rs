//! Resource manager implementing the prepare-swap-drain lifecycle for dynamic resources (KDEF-101 / KDEF-105).

use super::connection_pool::{ConnectionPool, InMemoryConnectionPool};
use kernel::error::AppError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

/// Managed runtime resource instance with health probing and active lease tracking.
pub struct ManagedResource<P: ConnectionPool> {
    pool: Arc<P>,
    is_draining: AtomicBool,
}

impl<P: ConnectionPool> ManagedResource<P> {
    pub fn new(pool: Arc<P>) -> Self {
        Self {
            pool,
            is_draining: AtomicBool::new(false),
        }
    }

    pub fn pool(&self) -> &Arc<P> {
        &self.pool
    }

    pub fn is_draining(&self) -> bool {
        self.is_draining.load(Ordering::Relaxed)
    }

    pub fn mark_draining(&self) {
        self.is_draining.store(true, Ordering::SeqCst);
    }
}

/// Resource manager coordinating non-blocking hot swaps of pools and provider adapters.
pub struct ResourceManager<P: ConnectionPool = InMemoryConnectionPool> {
    active_resource: Arc<RwLock<Arc<ManagedResource<P>>>>,
}

impl<P: ConnectionPool> ResourceManager<P> {
    pub fn new(initial_pool: P) -> Self {
        let managed = Arc::new(ManagedResource::new(Arc::new(initial_pool)));
        Self {
            active_resource: Arc::new(RwLock::new(managed)),
        }
    }

    /// Read the currently serving active pool.
    pub fn active_pool(&self) -> Arc<P> {
        let guard = self.active_resource.read().unwrap();
        Arc::clone(guard.pool())
    }

    /// Prepares a candidate replacement resource, probes health, swaps pointer, and drains the previous.
    pub async fn prepare_swap_drain(
        &self,
        candidate_pool: P,
    ) -> Result<Arc<ManagedResource<P>>, AppError> {
        // 1. Prepare & probe candidate
        if !candidate_pool.check_health().await {
            return Err(AppError::persistence(
                "KDEF_ERR_PREPARE_HEALTH_FAILED: candidate resource probe returned false",
            ));
        }

        let new_managed = Arc::new(ManagedResource::new(Arc::new(candidate_pool)));

        // 2. Atomic swap
        let old_managed: Arc<ManagedResource<P>> = {
            let mut write_guard = self.active_resource.write().unwrap();
            let old = Arc::clone(&*write_guard);
            *write_guard = Arc::clone(&new_managed);
            old
        };

        // 3. Mark old resource as draining
        old_managed.mark_draining();

        Ok(new_managed)
    }
}
