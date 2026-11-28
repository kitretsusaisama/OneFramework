//! Tests for Governed Vector & Semantic Retrieval Fabric (P17.9).

use kernel::data::DataClassification;
use kernel::identity::TenantId;
use platform_services::retrieval::{GovernedRetriever, RetrievalCandidate};

#[test]
fn test_governed_retriever_pre_ranking_authorization() {
    let mut retriever = GovernedRetriever::new("text-embedding-3-small", 3);

    let tenant_alpha = TenantId::new();
    let tenant_beta = TenantId::new();

    // Doc 1: Tenant Alpha, Internal
    let doc1 = RetrievalCandidate::new("doc-1", "Alpha architecture guide", vec![1.0, 0.0, 0.0])
        .with_tenant(tenant_alpha)
        .with_classification(DataClassification::Internal);

    // Doc 2: Tenant Alpha, Regulated (Requires higher clearance)
    let doc2 = RetrievalCandidate::new("doc-2", "Alpha financial audit", vec![0.9, 0.1, 0.0])
        .with_tenant(tenant_alpha)
        .with_classification(DataClassification::Regulated);

    // Doc 3: Tenant Beta, Internal (Different tenant!)
    let doc3 = RetrievalCandidate::new("doc-3", "Beta confidential roadmap", vec![0.95, 0.05, 0.0])
        .with_tenant(tenant_beta)
        .with_classification(DataClassification::Internal);

    retriever.add_candidate(doc1);
    retriever.add_candidate(doc2);
    retriever.add_candidate(doc3);

    let query_vector = vec![1.0, 0.0, 0.0];

    // Query as tenant_alpha with clearance up to Confidential
    // Doc 1 is Internal -> OK
    // Doc 2 is Regulated -> Exceeds clearance -> Pruned!
    // Doc 3 is Tenant Beta -> Wrong tenant -> Pruned!
    let ranked = retriever.retrieve_and_rank(
        &query_vector,
        10,
        Some(&tenant_alpha),
        DataClassification::Confidential,
    );

    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].document_id, "doc-1");
}
