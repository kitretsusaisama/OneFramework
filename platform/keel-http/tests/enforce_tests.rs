use keel_http::enforce::{EnforcementError, EnforcementOutcome};
use platform_services::authorization::{Permission, PolicyEvaluator};

#[test]
fn missing_ability_is_denied_by_default() {
    let evaluator = PolicyEvaluator::new();
    let perm = Permission::new("appointment", "create");
    let outcome = keel_http::enforce::decide(&evaluator, &[], &perm);
    assert_eq!(outcome, EnforcementOutcome::Denied);
    let _ = EnforcementError::Denied;
}

use keel_http::enforce::TenantBudget;

#[test]
fn reservation_releases_on_drop_and_enforces_limit() {
    let budget = TenantBudget::new(2);
    let t = "tenant-7".to_string();
    let r1 = budget.try_reserve(&t).expect("first under limit");
    let _r2 = budget.try_reserve(&t).expect("second under limit");
    assert!(budget.try_reserve(&t).is_none(), "third exceeds limit");
    drop(r1); // releases
    assert!(budget.try_reserve(&t).is_some(), "slot freed after drop");
}

#[test]
fn separate_tenants_have_separate_budgets() {
    let budget = TenantBudget::new(1);
    let _a = budget.try_reserve("a").unwrap();
    assert!(budget.try_reserve("b").is_some(), "b is not limited by a");
}
