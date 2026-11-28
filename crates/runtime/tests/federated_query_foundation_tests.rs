//! Tests for KELSON Federated Query Foundation & Explain Plans (P17.5).

use kernel::data::{DataFilter, DataSourceId, DataValue, DatasetId, FilterOp, QueryId};
use kernel::identity::TenantId;
use runtime::query::{JoinType, LogicalPlan, QueryContext, QueryValidator};

#[test]
fn test_logical_plan_validation_and_tenant_boundary() {
    let tenant_alpha = TenantId::new();
    let tenant_beta = TenantId::new();

    let ctx = QueryContext::new(QueryId::new("q-001").unwrap(), tenant_alpha, "analyst");

    // Plan with matching tenant scan is valid
    let valid_plan = LogicalPlan::Scan {
        dataset_id: DatasetId::new("alpha.metrics").unwrap(),
        source_id: DataSourceId::new("pg-cluster").unwrap(),
        projections: vec!["cpu".to_string(), "memory".to_string()],
        filters: vec![],
        tenant_id: Some(tenant_alpha),
    };
    assert!(QueryValidator::validate(&valid_plan, &ctx).is_ok());

    // Plan with cross-tenant scan must fail validation immediately
    let invalid_plan = LogicalPlan::Scan {
        dataset_id: DatasetId::new("beta.metrics").unwrap(),
        source_id: DataSourceId::new("pg-cluster").unwrap(),
        projections: vec![],
        filters: vec![],
        tenant_id: Some(tenant_beta),
    };
    assert!(QueryValidator::validate(&invalid_plan, &ctx).is_err());
}

#[test]
fn test_logical_plan_explain_formatting() {
    let tenant = TenantId::new();
    let plan = LogicalPlan::Join {
        left: Box::new(LogicalPlan::Scan {
            dataset_id: DatasetId::new("customers").unwrap(),
            source_id: DataSourceId::new("pg-source").unwrap(),
            projections: vec!["id".to_string(), "name".to_string()],
            filters: vec![DataFilter::new(
                "active",
                FilterOp::Eq,
                DataValue::Bool(true),
            )],
            tenant_id: Some(tenant),
        }),
        right: Box::new(LogicalPlan::Scan {
            dataset_id: DatasetId::new("orders").unwrap(),
            source_id: DataSourceId::new("s3-lake").unwrap(),
            projections: vec!["customer_id".to_string(), "total".to_string()],
            filters: vec![],
            tenant_id: Some(tenant),
        }),
        left_key: "id".to_string(),
        right_key: "customer_id".to_string(),
        join_type: JoinType::Inner,
    };

    let explain_str = plan.explain();
    assert!(explain_str.contains("Join: Inner on id = customer_id"));
    assert!(explain_str.contains("Scan: dataset=customers"));
    assert!(explain_str.contains("Scan: dataset=orders"));
}
