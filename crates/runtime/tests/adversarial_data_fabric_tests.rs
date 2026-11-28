//! Adversarial Fault Injection & Performance Qualification for KELSON Data Fabric (P17.18).

use kernel::data::{DataFilter, DataSourceId, DataValue, DatasetId, FilterOp, QueryId};
use kernel::identity::TenantId;
use runtime::query::{
    JoinType, LogicalPlan, QueryContext, QueryOptimizer, QueryResourceBudget, QueryResourceTracker,
};
use std::time::Instant;

#[test]
fn test_adversarial_cross_tenant_injection_attack() {
    let attacker_tenant = TenantId::new();
    let victim_tenant = TenantId::new();

    let ctx = QueryContext::new(
        QueryId::new("attack-q-01").unwrap(),
        attacker_tenant,
        "guest",
    );

    // Deeply nested join attempting to slip a victim dataset scan into an intermediate buffer
    let malicious_plan = LogicalPlan::Join {
        left: Box::new(LogicalPlan::Project {
            input: Box::new(LogicalPlan::Scan {
                dataset_id: DatasetId::new("public_products").unwrap(),
                source_id: DataSourceId::new("pg-source").unwrap(),
                projections: vec!["id".to_string()],
                filters: vec![],
                tenant_id: Some(attacker_tenant),
            }),
            projections: vec!["id".to_string()],
        }),
        right: Box::new(LogicalPlan::Filter {
            input: Box::new(LogicalPlan::Scan {
                dataset_id: DatasetId::new("victim_private_salaries").unwrap(),
                source_id: DataSourceId::new("pg-source").unwrap(),
                projections: vec!["salary".to_string()],
                filters: vec![],
                tenant_id: Some(victim_tenant), // UNAUTHORIZED!
            }),
            condition: DataFilter::new("salary", FilterOp::Gt, DataValue::Int64(100_000)),
        }),
        left_key: "id".to_string(),
        right_key: "employee_id".to_string(),
        join_type: JoinType::Inner,
    };

    let result = QueryOptimizer::optimize(malicious_plan, &ctx);
    assert!(result.is_err(), "Cross-tenant injection must fail closed");
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("Pre-join authorization failed"));
}

#[test]
fn test_adversarial_memory_spill_exhaustion() {
    let budget = QueryResourceBudget {
        max_memory_bytes: 10_000,
        max_spill_bytes: 20_000,
        max_cpu_ms: 1000,
    };

    let mut tracker = QueryResourceTracker::new(budget);

    // Allocate within memory limit
    assert!(tracker.allocate(5_000).is_ok());

    // Allocate up to spill quota
    assert!(tracker.allocate(15_000).is_ok());
    assert_eq!(tracker.allocated_memory(), 10_000);
    assert_eq!(tracker.spilled_bytes(), 10_000);

    // Massive malicious allocation storm -> Must fail closed with ResourceLimitExceeded
    let overflow = tracker.allocate(50_000);
    assert!(overflow.is_err());
    let err_msg = overflow.unwrap_err().to_string();
    assert!(err_msg.contains("Resource limit exceeded"));
}

#[test]
fn test_query_optimization_performance_qualification() {
    let tenant = TenantId::new();
    let ctx = QueryContext::new(QueryId::new("bench-q").unwrap(), tenant, "analyst");

    let unoptimized = LogicalPlan::Project {
        input: Box::new(LogicalPlan::Filter {
            input: Box::new(LogicalPlan::Scan {
                dataset_id: DatasetId::new("orders").unwrap(),
                source_id: DataSourceId::new("pg-source").unwrap(),
                projections: vec![],
                filters: vec![],
                tenant_id: Some(tenant),
            }),
            condition: DataFilter::new("amount", FilterOp::Gt, DataValue::Int64(500)),
        }),
        projections: vec!["id".to_string(), "amount".to_string()],
    };

    let start = Instant::now();
    let iterations = 1000;
    for _ in 0..iterations {
        let opt =
            QueryOptimizer::optimize(unoptimized.clone(), &ctx).expect("optimization succeeds");
        assert!(matches!(opt, LogicalPlan::Scan { .. }));
    }
    let elapsed = start.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;

    println!(
        "Optimization benchmark: 1000 iterations took {:.3} ms (avg {:.4} ms/query)",
        elapsed_ms,
        elapsed_ms / iterations as f64
    );

    // Must be well within SLA (< 50.0 ms for 1000 iterations)
    assert!(
        elapsed_ms < 50.0,
        "Optimization too slow: {:.2} ms",
        elapsed_ms
    );
}
