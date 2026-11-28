//! Verification test for KDEF D1 Bytecode Policy DAG.

use platform_services::authorization::{
    PolicyDecision, PolicyEvaluationPlan, PolicyFault, PolicyOpCode,
};
use std::collections::HashMap;

#[test]
fn test_policy_dag_evaluation_allow() {
    let plan = PolicyEvaluationPlan::new("policy.finance.transfer", 50)
        .emit(PolicyOpCode::PushAttribute("user.role".to_string()))
        .emit(PolicyOpCode::PushConstant("finance_admin".to_string()))
        .emit(PolicyOpCode::Equal)
        .emit(PolicyOpCode::DenyIfFalse)
        .emit(PolicyOpCode::TerminateAllow);

    let mut attrs = HashMap::new();
    attrs.insert("user.role", "finance_admin".to_string());

    let decision = plan.evaluate(|key| attrs.get(key).cloned()).unwrap();
    assert_eq!(decision, PolicyDecision::Allow);
}

#[test]
fn test_policy_dag_evaluation_deny() {
    let plan = PolicyEvaluationPlan::new("policy.finance.transfer", 50)
        .emit(PolicyOpCode::PushAttribute("user.role".to_string()))
        .emit(PolicyOpCode::PushConstant("finance_admin".to_string()))
        .emit(PolicyOpCode::Equal)
        .emit(PolicyOpCode::DenyIfFalse)
        .emit(PolicyOpCode::TerminateAllow);

    let mut attrs = HashMap::new();
    attrs.insert("user.role", "auditor".to_string());

    let decision = plan.evaluate(|key| attrs.get(key).cloned()).unwrap();
    assert_eq!(decision, PolicyDecision::Deny);
}

#[test]
fn test_policy_dag_fuel_exhaustion() {
    // Fuel limit is 3, but plan requires 4 operations
    let plan = PolicyEvaluationPlan::new("policy.pathological", 3)
        .emit(PolicyOpCode::PushConstant("a".to_string()))
        .emit(PolicyOpCode::PushConstant("b".to_string()))
        .emit(PolicyOpCode::Equal)
        .emit(PolicyOpCode::TerminateAllow);

    let result = plan.evaluate(|_| None);
    assert_eq!(result, Err(PolicyFault::FuelExhausted));
}
