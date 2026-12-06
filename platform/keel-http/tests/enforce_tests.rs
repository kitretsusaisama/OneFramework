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
