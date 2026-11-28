//! Verification test for KDEF-101 / KDEF-105 Prepare-Swap-Drain Lifecycle.

use adapters::database::{ConnectionPool, InMemoryConnectionPool, PoolConfig, ResourceManager};
use kernel::identity::TenantId;

struct FailingHealthPool {
    is_healthy: bool,
}

impl ConnectionPool for FailingHealthPool {
    async fn acquire_for_tenant(&self, _tenant_id: &TenantId) -> Result<(), String> {
        Ok(())
    }

    async fn check_health(&self) -> bool {
        self.is_healthy
    }

    fn active_connections(&self) -> u32 {
        0
    }
}

#[tokio::test]
async fn test_prepare_swap_drain_successful_transition() {
    let pool_v1 = InMemoryConnectionPool::new(PoolConfig {
        max_connections: 10,
        min_idle_connections: 2,
        connection_timeout_ms: 3000,
    });
    let manager = ResourceManager::new(pool_v1);

    // Initial pool active
    assert_eq!(manager.active_pool().config().max_connections, 10);

    // Candidate replacement pool v2
    let pool_v2 = InMemoryConnectionPool::new(PoolConfig {
        max_connections: 50,
        min_idle_connections: 5,
        connection_timeout_ms: 1000,
    });

    let new_resource = manager.prepare_swap_drain(pool_v2).await.unwrap();
    assert_eq!(new_resource.pool().config().max_connections, 50);
    assert_eq!(manager.active_pool().config().max_connections, 50);
    assert!(!new_resource.is_draining());
}

#[tokio::test]
async fn test_prepare_failure_preserves_serving_state() {
    let pool_v1 = FailingHealthPool { is_healthy: true };
    let manager = ResourceManager::new(pool_v1);

    // Candidate with unhealthy endpoint
    let candidate = FailingHealthPool { is_healthy: false };
    let result = manager.prepare_swap_drain(candidate).await;
    assert!(result.is_err());

    // Incumbent pool remains active and serving
    assert!(manager.active_pool().is_healthy);
}

#[tokio::test]
async fn test_in_memory_connection_pool_unconditional_acquire_refused() {
    let pool = InMemoryConnectionPool::new(PoolConfig::default());
    let arbitrary_tenant = TenantId::new();

    // DEF-07 / CX-1.5: Unregistered tenant acquire must fail closed
    let result = pool.acquire_for_tenant(&arbitrary_tenant).await;
    assert!(
        result.is_err(),
        "unconditional tenant acquire must be refused"
    );

    // Once registered, acquire succeeds
    let pool_with_tenant =
        InMemoryConnectionPool::with_tenants(PoolConfig::default(), [arbitrary_tenant]);
    assert!(pool_with_tenant
        .acquire_for_tenant(&arbitrary_tenant)
        .await
        .is_ok());
    assert_eq!(pool_with_tenant.active_connections(), 1);
}
