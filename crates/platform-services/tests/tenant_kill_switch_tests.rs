//! Integration tests for Tenant Kill-Switch and Isolation Failsafe (MNC-054, TEN-004, DoS-001).

use kernel::identity::TenantId;
use platform_services::tenancy::{TenantKillSwitchRegistry, TenantStatus};

#[tokio::test]
async fn test_tenant_kill_switch_lifecycle() {
    let registry = TenantKillSwitchRegistry::new();
    let tenant_id = TenantId::new();

    // 1. Initial status is Active by default
    assert_eq!(registry.get_status(tenant_id).await, TenantStatus::Active);
    assert!(registry.assert_tenant_active(tenant_id).await.is_ok());

    // 2. Suspend tenant for fraudulent activity
    registry
        .suspend_tenant(tenant_id, "Suspected credential compromise")
        .await;

    let suspended_status = registry.get_status(tenant_id).await;
    match suspended_status {
        TenantStatus::Suspended { ref reason, .. } => {
            assert_eq!(reason, "Suspected credential compromise");
        }
        _ => panic!("Expected Suspended status"),
    }

    // Asserting active fails immediately with TENANT_FROZEN
    let err = registry
        .assert_tenant_active(tenant_id)
        .await
        .expect_err("Suspended tenant assertion must fail");
    assert_eq!(err.code, "TENANT_FROZEN");
    assert!(err.message.contains("Suspected credential compromise"));

    // 3. Reactivate tenant after clearance
    registry.reactivate_tenant(tenant_id).await;
    assert_eq!(registry.get_status(tenant_id).await, TenantStatus::Active);
    assert!(registry.assert_tenant_active(tenant_id).await.is_ok());

    // 4. Terminate tenant permanently
    registry.terminate_tenant(tenant_id).await;
    match registry.get_status(tenant_id).await {
        TenantStatus::Terminated { .. } => {}
        _ => panic!("Expected Terminated status"),
    }

    let term_err = registry
        .assert_tenant_active(tenant_id)
        .await
        .expect_err("Terminated tenant assertion must fail");
    assert_eq!(term_err.code, "TENANT_TERMINATED");
}

#[tokio::test]
async fn test_tenant_kill_switch_multi_tenant_isolation() {
    let registry = TenantKillSwitchRegistry::new();
    let victim_tenant = TenantId::new();
    let innocent_tenant = TenantId::new();

    // Suspend victim tenant
    registry
        .suspend_tenant(victim_tenant, "Payment chargeback dispute")
        .await;

    // Victim fails
    assert!(registry.assert_tenant_active(victim_tenant).await.is_err());

    // Innocent tenant remains completely unaffected and active
    assert!(registry.assert_tenant_active(innocent_tenant).await.is_ok());
}
