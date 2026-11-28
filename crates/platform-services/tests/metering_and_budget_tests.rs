use kernel::identity::TenantId;
use platform_services::metering::{
    BudgetStatus, MeteredResource, MeteringEngine, MeteringError, TenantBudget,
};
use std::time::SystemTime;

#[test]
fn test_resource_cost_calculation_and_budget_states() {
    let mut engine = MeteringEngine::new();
    let tenant_id = TenantId::new();
    let now = SystemTime::now();

    // 100,000 µ$ ($0.10) budget, 150,000 µ$ ($0.15) hard cap
    let budget = TenantBudget::new(tenant_id, 100_000, 150_000);
    engine.set_tenant_budget(budget);

    // 1. Initial usage: 5,000,000 ms compute = 50,000 µ$ (50% of budget)
    let status1 = engine
        .record_usage(
            tenant_id,
            MeteredResource::ComputeMs(5_000_000),
            now,
        )
        .unwrap();

    assert!(matches!(status1, BudgetStatus::WithinBudget { .. }));
    if let BudgetStatus::WithinBudget { percentage, .. } = status1 {
        assert_eq!(percentage, 50.0);
    }

    // 2. Add 35,000 api requests = 35,000 µ$. Total = 85,000 µ$ (85% -> Warning tier >= 80%)
    let status2 = engine
        .record_usage(
            tenant_id,
            MeteredResource::ApiRequests(35_000),
            now,
        )
        .unwrap();

    assert!(matches!(status2, BudgetStatus::Warning { .. }));
    if let BudgetStatus::Warning { percentage, .. } = status2 {
        assert_eq!(percentage, 85.0);
    }

    // 3. Add 20,000 api requests = 20,000 µ$. Total = 105,000 µ$ (105% -> Exhausted tier >= 100%)
    let status3 = engine
        .record_usage(
            tenant_id,
            MeteredResource::ApiRequests(20_000),
            now,
        )
        .unwrap();

    assert!(matches!(status3, BudgetStatus::Exhausted { .. }));

    // 4. Add 50,000 api requests = 50,000 µ$. Total = 155,000 µ$ (Breaches hard cap of 150,000 µ$)
    // Engine must fail closed!
    let err = engine
        .record_usage(
            tenant_id,
            MeteredResource::ApiRequests(50_000),
            now,
        )
        .unwrap_err();

    assert!(matches!(
        err,
        MeteringError::HardBudgetCapExceeded { .. }
    ));
}
