//! Tests for Query Optimizer, Pre-Join Auth, and Resource Governance (P17.6).

use kernel::data::{
    DataFilter, DataSourceId, DataValue, DatasetId, FilterOp, QueryId,
};
use kernel::identity::TenantId;
use runtime::query::{
    JoinType, LogicalPlan, QueryContext, QueryOptimizer, QueryResourceBudget, QueryResourceTracker,
};

#[test]
fn test_query_optimizer_predicate_and_projection_pushdown() {
    let tenant = TenantId::new();
    let ctx = QueryContext::new(QueryId::new("q-opt").unwrap(), tenant, "analyst");

    // Unoptimized plan: Project -> Filter -> Scan
    let unoptimized = LogicalPlan::Project {
        input: Box::new(LogicalPlan::Filter {
            input: Box::new(LogicalPlan::Scan {
                dataset_id: DatasetId::new("orders").unwrap(),
                source_id: DataSourceId::new("pg-source").unwrap(),
                projections: vec![],
                filters: vec![],
                tenant_id: Some(tenant),
            }),
            condition: DataFilter::new("amount", FilterOp::Gt, DataValue::Int64(100)),
        }),
        projections: vec!["id".to_string(), "amount".to_string()],
    };

    let optimized = QueryOptimizer::optimize(unoptimized, &ctx).expect("optimization succeeds");

    match optimized {
        LogicalPlan::Scan {
            projections,
            filters,
            ..
        } => {
            assert_eq!(projections, vec!["id".to_string(), "amount".to_string()]);
            assert_eq!(filters.len(), 1);
            assert_eq!(filters[0].field, "amount");
        }
        _ => panic!("Expected Scan with pushed down projections and filters"),
    }
}

#[test]
fn test_pre_join_authorization_gating() {
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let ctx = QueryContext::new(QueryId::new("q-join").unwrap(), tenant_a, "analyst");

    // Attempt to join caller's dataset with another tenant's dataset
    let leak_join_plan = LogicalPlan::Join {
        left: Box::new(LogicalPlan::Scan {
            dataset_id: DatasetId::new("alpha.users").unwrap(),
            source_id: DataSourceId::new("pg-source").unwrap(),
            projections: vec![],
            filters: vec![],
            tenant_id: Some(tenant_a),
        }),
        right: Box::new(LogicalPlan::Scan {
            dataset_id: DatasetId::new("beta.secrets").unwrap(),
            source_id: DataSourceId::new("pg-source").unwrap(),
            projections: vec![],
            filters: vec![],
            tenant_id: Some(tenant_b), // Cross-tenant!
        }),
        left_key: "id".to_string(),
        right_key: "user_id".to_string(),
        join_type: JoinType::Inner,
    };

    // Pre-join authorization MUST fail closed before join buffers are created
    let result = QueryOptimizer::optimize(leak_join_plan, &ctx);
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("Pre-join authorization failed"));
}

#[test]
fn test_query_resource_budget_and_spill_governance() {
    let budget = QueryResourceBudget {
        max_memory_bytes: 1000,
        max_spill_bytes: 2000,
        max_cpu_ms: 5000,
    };

    let mut tracker = QueryResourceTracker::new(budget);

    // 1. Within memory limit
    assert!(tracker.allocate(800).is_ok());
    assert_eq!(tracker.allocated_memory(), 800);
    assert_eq!(tracker.spilled_bytes(), 0);

    // 2. Exceeds memory, spills to disk gracefully
    assert!(tracker.allocate(500).is_ok()); // total requested 1300 -> memory: 1000, spill: 300
    assert_eq!(tracker.allocated_memory(), 1000);
    assert_eq!(tracker.spilled_bytes(), 300);

    // 3. Exceeds maximum spill quota -> fails closed
    assert!(tracker.allocate(2000).is_err());

    // 4. Cancellation check
    tracker.cancel();
    assert!(tracker.allocate(10).is_err());
}
