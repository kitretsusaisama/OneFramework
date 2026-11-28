//! Integration Tests for Governed RAG and Pre-Model Document Filtering (P13.6, P13-RAG-001, P13-RAG-002).

use kernel::data::DataClassification;
use kernel::identity::{PrincipalId, TenantId};
use platform_services::ai::{GovernedRetrievalEngine, KnowledgeDocument, RetrievalQuery};

#[tokio::test]
async fn test_pre_model_tenant_isolation_and_authorization_filtering() {
    let engine = GovernedRetrievalEngine::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    // 1. Index document for Tenant A (Confidential, requires role "finance_analyst")
    engine
        .index_document(KnowledgeDocument {
            document_id: "doc-fin-1".to_string(),
            tenant_id: tenant_a,
            classification: DataClassification::Confidential,
            title: "Q3 Financial Earnings Report".to_string(),
            content: "Net quarterly revenue increased by 14 percent".to_string(),
            required_role: "finance_analyst".to_string(),
            residency_region: Some("us-east-1".to_string()),
        })
        .await;

    // 2. Index document for Tenant B (Internal)
    engine
        .index_document(KnowledgeDocument {
            document_id: "doc-hr-b".to_string(),
            tenant_id: tenant_b,
            classification: DataClassification::Internal,
            title: "Tenant B Internal Memo".to_string(),
            content: "Holiday schedule update".to_string(),
            required_role: "employee".to_string(),
            residency_region: None,
        })
        .await;

    // Query from Tenant A with correct clearance and role
    let query_ok = RetrievalQuery {
        tenant_id: tenant_a,
        principal_id: PrincipalId::new(),
        max_classification: DataClassification::Confidential,
        caller_roles: vec!["finance_analyst".to_string()],
        caller_region: Some("us-east-1".to_string()),
        query_text: "earnings revenue".to_string(),
        max_results: 5,
    };
    let results_ok = engine.retrieve(&query_ok).await;
    assert_eq!(results_ok.len(), 1);
    assert_eq!(results_ok[0].document_id, "doc-fin-1");

    // Query from Tenant B: must NEVER see Tenant A's financial doc!
    let query_tenant_b = RetrievalQuery {
        tenant_id: tenant_b,
        principal_id: PrincipalId::new(),
        max_classification: DataClassification::Regulated,
        caller_roles: vec!["finance_analyst".to_string(), "admin".to_string()],
        caller_region: Some("us-east-1".to_string()),
        query_text: "earnings revenue".to_string(),
        max_results: 5,
    };
    let results_tenant_b = engine.retrieve(&query_tenant_b).await;
    assert!(
        results_tenant_b.is_empty(),
        "Cross-tenant documents must never be returned"
    );

    // Query from Tenant A caller lacking required role: excluded
    let query_wrong_role = RetrievalQuery {
        tenant_id: tenant_a,
        principal_id: PrincipalId::new(),
        max_classification: DataClassification::Confidential,
        caller_roles: vec!["engineer".to_string()], // Lacks "finance_analyst"
        caller_region: Some("us-east-1".to_string()),
        query_text: "earnings revenue".to_string(),
        max_results: 5,
    };
    let results_wrong_role = engine.retrieve(&query_wrong_role).await;
    assert!(results_wrong_role.is_empty());

    // Query from Tenant A caller with lower clearance (Internal): excluded
    let query_low_clearance = RetrievalQuery {
        tenant_id: tenant_a,
        principal_id: PrincipalId::new(),
        max_classification: DataClassification::Internal, // Document is Confidential
        caller_roles: vec!["finance_analyst".to_string()],
        caller_region: Some("us-east-1".to_string()),
        query_text: "earnings revenue".to_string(),
        max_results: 5,
    };
    let results_low_clearance = engine.retrieve(&query_low_clearance).await;
    assert!(results_low_clearance.is_empty());
}
