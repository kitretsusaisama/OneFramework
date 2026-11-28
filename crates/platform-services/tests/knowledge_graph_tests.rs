//! Tests for Enterprise Knowledge Graph & Bounded Security Traversals (P17.7).

use kernel::data::{DataClassification, DataValue, SemanticEntityId};
use kernel::identity::TenantId;
use platform_services::knowledge::{EnterpriseKnowledgeGraph, KnowledgeEdge, KnowledgeEntity};

#[test]
fn test_knowledge_graph_bounded_traversal_and_tenant_pruning() {
    let mut graph = EnterpriseKnowledgeGraph::new();

    let tenant_alpha = TenantId::new();
    let tenant_beta = TenantId::new();

    let e1_id = SemanticEntityId::new("entity-org-alpha").unwrap();
    let e2_id = SemanticEntityId::new("entity-dept-alpha").unwrap();
    let e3_id = SemanticEntityId::new("entity-secret-beta").unwrap();

    let e1 = KnowledgeEntity::new(e1_id.clone(), "Organization")
        .with_property("name", DataValue::String("Alpha Corp".to_string()))
        .with_tenant(tenant_alpha);

    let e2 = KnowledgeEntity::new(e2_id.clone(), "Department")
        .with_property("name", DataValue::String("Engineering".to_string()))
        .with_tenant(tenant_alpha);

    // Cross-tenant restricted node
    let e3 = KnowledgeEntity::new(e3_id.clone(), "Department")
        .with_property("name", DataValue::String("Beta Secret Lab".to_string()))
        .with_tenant(tenant_beta)
        .with_classification(DataClassification::Restricted);

    graph.add_entity(e1);
    graph.add_entity(e2);
    graph.add_entity(e3);

    // Alpha Org -> Alpha Dept -> Beta Secret Lab (malicious edge attempt)
    graph.add_edge(KnowledgeEdge::new(
        e1_id.clone(),
        "HAS_DEPARTMENT",
        e2_id.clone(),
    ));
    graph.add_edge(KnowledgeEdge::new(
        e2_id.clone(),
        "AFFILIATED_WITH",
        e3_id.clone(),
    ));

    // When caller is tenant_alpha, traversal must return e1 and e2, but PRUNE e3
    let results = graph.traverse(&e1_id, 3, Some(&tenant_alpha));
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].id, e1_id);
    assert_eq!(results[1].id, e2_id);

    // Verify e3 is never revealed in results
    assert!(!results.iter().any(|e| e.id == e3_id));
}
