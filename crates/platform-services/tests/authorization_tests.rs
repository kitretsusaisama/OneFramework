//! Multi-tenant authorization and policy evaluation tests (AUTHZ-001).

use kernel::identity::TenantId;
use platform_services::authorization::{Permission, PolicyEvaluator, Role};

#[test]
fn test_multi_tenant_authorization_isolation() {
    let mut evaluator = PolicyEvaluator::new();
    let manage_orders = Permission::new("orders", "manage");
    let role = Role::new("order_manager").with_permission(manage_orders.clone());
    evaluator.register_role(role);

    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let roles = vec!["order_manager".to_string()];

    // Same tenant access succeeds
    let allowed = evaluator.check_tenant_permission(&tenant_a, &tenant_a, &roles, &manage_orders);
    assert!(allowed.is_ok(), "Same tenant operation must be permitted");

    // Cross-tenant access fails closed with tenant boundary violation
    let denied = evaluator.check_tenant_permission(&tenant_a, &tenant_b, &roles, &manage_orders);
    assert!(denied.is_err(), "Cross-tenant access must be rejected");
    let err = denied.unwrap_err();
    assert!(
        err.message.contains("Tenant boundary violation"),
        "Error message must specify tenant boundary violation, got: {}",
        err.message
    );
}

#[test]
fn test_policy_evaluator_cached_permission_checks() {
    let mut evaluator = PolicyEvaluator::new();
    let read_reports = Permission::new("reports", "read");
    let analyst = Role::new("analyst").with_permission(read_reports.clone());
    evaluator.register_role(analyst);

    let roles = vec!["analyst".to_string()];

    // First call populates cache
    let res1 = evaluator.check_permission_cached("user-42", &roles, &read_reports);
    assert!(res1.is_ok());

    // Second call hits cache
    let res2 = evaluator.check_permission_cached("user-42", &roles, &read_reports);
    assert!(res2.is_ok());

    // Unassigned role cached denial
    let write_reports = Permission::new("reports", "write");
    let denied1 = evaluator.check_permission_cached("user-42", &roles, &write_reports);
    assert!(denied1.is_err());

    let denied2 = evaluator.check_permission_cached("user-42", &roles, &write_reports);
    assert!(denied2.is_err());
}

#[test]
fn test_policy_evaluator_cache_invalidation_on_role_update() {
    let mut evaluator = PolicyEvaluator::new();
    let export_data = Permission::new("data", "export");
    let roles = vec!["auditor".to_string()];

    // Initially auditor lacks export_data permission
    let auditor = Role::new("auditor");
    evaluator.register_role(auditor);

    let denied = evaluator.check_permission_cached("auditor-1", &roles, &export_data);
    assert!(denied.is_err());

    // Now update auditor role with export_data permission
    let updated_auditor = Role::new("auditor").with_permission(export_data.clone());
    evaluator.register_role(updated_auditor);

    // After re-registration, cache is invalidated and check passes
    let allowed = evaluator.check_permission_cached("auditor-1", &roles, &export_data);
    assert!(allowed.is_ok(), "Cache must be invalidated on role update");
}

#[test]
fn test_unassigned_role_permission_denial() {
    let evaluator = PolicyEvaluator::new();
    let perm = Permission::new("system", "reboot");
    let roles = vec!["guest".to_string()];

    let res = evaluator.check_permission(&roles, &perm);
    assert!(res.is_err());
    assert!(res
        .unwrap_err()
        .message
        .contains("Missing required permission"));
}
