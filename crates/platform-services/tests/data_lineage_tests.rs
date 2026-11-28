//! Tests for Data Lineage Tracking and Impact Analysis (P17.10).

use kernel::data::identity::LineageId;
use platform_services::data::{LineageGraph, LineageNode, LineageNodeType};

#[test]
fn test_lineage_graph_impact_analysis() {
    let mut graph = LineageGraph::new();

    let src_id = LineageId::new("raw_clickstream").unwrap();
    let transform_id = LineageId::new("etl_sessionize").unwrap();
    let product_id = LineageId::new("user_engagement_product").unwrap();
    let dashboard_id = LineageId::new("executive_kpi_dashboard").unwrap();

    let n_src = LineageNode::new(
        src_id.clone(),
        "Raw Clickstream",
        LineageNodeType::SourceDataset,
    );
    let n_tx = LineageNode::new(
        transform_id.clone(),
        "Sessionize Job",
        LineageNodeType::TransformationJob,
    );
    let n_prod = LineageNode::new(
        product_id.clone(),
        "User Engagement",
        LineageNodeType::ExposedProduct,
    );
    let n_dash = LineageNode::new(dashboard_id.clone(), "Exec KPI", LineageNodeType::Dashboard);

    graph.add_node(n_src);
    graph.add_node(n_tx);
    graph.add_node(n_prod);
    graph.add_node(n_dash);

    // Clickstream -> Sessionize -> Product -> Dashboard
    graph.add_edge(
        src_id.clone(),
        transform_id.clone(),
        Some("Nightly batch".to_string()),
    );
    graph.add_edge(
        transform_id.clone(),
        product_id.clone(),
        Some("Aggregation".to_string()),
    );
    graph.add_edge(
        product_id.clone(),
        dashboard_id.clone(),
        Some("Direct query".to_string()),
    );

    // Impact analysis from raw_clickstream should reach all 3 downstream nodes
    let impacted = graph.get_downstream_impact(&src_id);
    assert_eq!(impacted.len(), 3);
    assert!(impacted.iter().any(|n| n.id == transform_id));
    assert!(impacted.iter().any(|n| n.id == product_id));
    assert!(impacted.iter().any(|n| n.id == dashboard_id));

    // Upstream dependencies of dashboard should be product
    let upstream = graph.get_upstream(&dashboard_id);
    assert_eq!(upstream.len(), 1);
    assert_eq!(upstream[0].id, product_id);
}
