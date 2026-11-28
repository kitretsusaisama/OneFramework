//! KDEF Policy Engine Fuel Boundedness & Staleness Partition Tests (conformance/kdef-advanced-1000x-blueprint.md).
//!
//! Verifies:
//! - Domain 6 / KDEF-061: Recursive / Pathological ABAC Policy Fuel Depletion
//! - Domain 6 / KDEF-059: Stale Policy Partition Auto-Fail-Closed

use kernel::error::AppError;
use platform_services::authorization::{
    PolicyDecision, PolicyEvaluationPlan, PolicyFault, PolicyOpCode,
};
use std::time::Duration;

/// KDEF-061: Pathological Recursive ABAC Policy Fuel Depletion.
/// Invariants:
/// 1. Evaluator decrements fuel per instruction.
/// 2. Execution traps at instruction count == max_fuel with ERR_POLICY_FUEL_EXHAUSTED.
/// 3. Result fails closed; CPU core lockup is impossible.
#[test]
fn test_kdef_061_fuel_depletion_fails_closed() {
    let mut plan = PolicyEvaluationPlan::new("policy.pathological.loop", 10);

    // Push 20 instructions when fuel budget is only 10
    for _ in 0..15 {
        plan = plan
            .emit(PolicyOpCode::PushConstant("tenant_val".to_string()))
            .emit(PolicyOpCode::PushConstant("tenant_val".to_string()))
            .emit(PolicyOpCode::Equal);
    }

    let result = plan.evaluate(|_| None);

    assert_eq!(result, Err(PolicyFault::FuelExhausted));
    let app_err: AppError = result.unwrap_err().into();
    assert!(
        app_err
            .to_string()
            .contains("KDEF_ERR_POLICY_FUEL_EXHAUSTED"),
        "Must map to fuel exhausted error"
    );
}

/// KDEF-059: Stale Policy Partition Auto-Fail-Closed.
/// Invariants:
/// 1. Node disconnected from control plane by firewall partition.
/// 2. High-risk payment route specifies max_staleness = 15.0s.
/// 3. Disconnected for t = 16.0s -> authorizer refuses evaluation with ERR_POLICY_STALENESS_EXCEEDED.
/// 4. Fails closed; zero financial operations permitted during stale partition.
#[test]
fn test_kdef_059_stale_policy_partition_deny() {
    let now = time::OffsetDateTime::now_utc();
    let activated_at = now - Duration::from_secs(16);

    let plan = PolicyEvaluationPlan::new("policy.payments.high_risk", 1000)
        .with_staleness_limit(activated_at, 15.0)
        .emit(PolicyOpCode::PushConstant("admin".to_string()))
        .emit(PolicyOpCode::PushConstant("admin".to_string()))
        .emit(PolicyOpCode::Equal)
        .emit(PolicyOpCode::TerminateAllow);

    // Verification against current time (16s > 15s limit)
    let staleness_check = plan.check_staleness_at(now);
    assert_eq!(staleness_check, Err(PolicyFault::StalenessExceeded));

    let err: AppError = staleness_check.unwrap_err().into();
    assert!(
        err.to_string().contains("ERR_POLICY_STALENESS_EXCEEDED"),
        "Must contain ERR_POLICY_STALENESS_EXCEEDED"
    );

    // Fresh policy (within 10s) succeeds
    let fresh_activated = now - Duration::from_secs(5);
    let fresh_plan = PolicyEvaluationPlan::new("policy.payments.fresh", 1000)
        .with_staleness_limit(fresh_activated, 15.0)
        .emit(PolicyOpCode::PushConstant("admin".to_string()))
        .emit(PolicyOpCode::PushConstant("admin".to_string()))
        .emit(PolicyOpCode::Equal)
        .emit(PolicyOpCode::TerminateAllow);

    assert!(fresh_plan.check_staleness_at(now).is_ok());
    let decision = fresh_plan.evaluate(|_| None).expect("Fresh evaluation");
    assert_eq!(decision, PolicyDecision::Allow);
}
