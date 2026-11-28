use kernel::identity::TenantId;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct PoolConfig {
    pub max_connections: u32,
    pub min_idle_connections: u32,
    pub connection_timeout_ms: u64,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            max_connections: 16,
            min_idle_connections: 2,
            connection_timeout_ms: 5000,
        }
    }
}

pub trait ConnectionPool: Send + Sync {
    fn acquire_for_tenant(
        &self,
        tenant_id: &TenantId,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    fn check_health(&self) -> impl std::future::Future<Output = bool> + Send;
    fn active_connections(&self) -> u32;
}

#[derive(Debug, Clone)]
pub struct InMemoryConnectionPool {
    config: PoolConfig,
    healthy: bool,
    allowed_tenants: BTreeSet<TenantId>,
    active_leases: Arc<AtomicU32>,
}

impl InMemoryConnectionPool {
    pub fn new(config: PoolConfig) -> Self {
        Self {
            config,
            healthy: true,
            allowed_tenants: BTreeSet::new(),
            active_leases: Arc::new(AtomicU32::new(0)),
        }
    }

    pub fn with_tenants(config: PoolConfig, tenants: impl IntoIterator<Item = TenantId>) -> Self {
        Self {
            config,
            healthy: true,
            allowed_tenants: tenants.into_iter().collect(),
            active_leases: Arc::new(AtomicU32::new(0)),
        }
    }

    pub fn allow_tenant(&mut self, tenant_id: TenantId) {
        self.allowed_tenants.insert(tenant_id);
    }

    pub fn set_healthy(&mut self, healthy: bool) {
        self.healthy = healthy;
    }

    pub fn config(&self) -> &PoolConfig {
        &self.config
    }
}

impl ConnectionPool for InMemoryConnectionPool {
    async fn acquire_for_tenant(&self, tenant_id: &TenantId) -> Result<(), String> {
        // DEF-07 / CX-1.5: Reject unauthenticated or unregistered tenant acquisition.
        if !self.healthy {
            return Err("InMemoryConnectionPool is unhealthy".to_string());
        }
        if !self.allowed_tenants.contains(tenant_id) {
            return Err(format!(
                "DEF-07: tenant `{tenant_id}` is not registered in InMemoryConnectionPool; refusing unauthenticated acquire"
            ));
        }
        self.active_leases.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn check_health(&self) -> bool {
        self.healthy
    }

    fn active_connections(&self) -> u32 {
        self.active_leases.load(Ordering::SeqCst)
    }
}

// `TenantGuardedPool` used to live here as well, under the same name as the
// reviewed one in `postgres::TenantGuardedPool`, and `database::mod` published
// THIS copy - so applications inherited the version that interpolated the tenant
// into `SET LOCAL kelson.tenant_id = '<uuid>'`, never verified the GUC landed, and
// returned the connection to the pool without `DISCARD ALL`. That is ADR 0050 §2
// described but not enforced. The conformant implementation is now the exported
// type; this file keeps only the driver-agnostic pools.
