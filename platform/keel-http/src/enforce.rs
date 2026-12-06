//! The kernel enforcement point (K06): every routed operation passes
//! identity -> tenant -> capability -> policy -> admission before a handler
//! runs. Fail-closed: an absent decision is a denial.

use platform_services::authorization::{Permission, PolicyEvaluator};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnforcementOutcome {
    Allowed,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnforcementError {
    Unauthenticated,
    Denied,
    TenantBudgetExhausted,
}

pub fn decide(
    evaluator: &PolicyEvaluator,
    assigned_roles: &[String],
    required: &Permission,
) -> EnforcementOutcome {
    match evaluator.check_permission(assigned_roles, required) {
        Ok(()) => EnforcementOutcome::Allowed,
        Err(_) => EnforcementOutcome::Denied,
    }
}
