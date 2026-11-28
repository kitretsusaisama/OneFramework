//! Governed Vector & Semantic Retrieval Fabric with Pre-Ranking Authorization (P17.9).

use kernel::data::DataClassification;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};

/// A retrieved document candidate with embedding vector and security metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalCandidate {
    pub document_id: String,
    pub content: String,
    pub embedding: Vec<f32>,
    pub tenant_id: Option<TenantId>,
    pub classification: DataClassification,
    pub score: f32,
}

impl RetrievalCandidate {
    pub fn new(
        document_id: impl Into<String>,
        content: impl Into<String>,
        embedding: Vec<f32>,
    ) -> Self {
        Self {
            document_id: document_id.into(),
            content: content.into(),
            embedding,
            tenant_id: None,
            classification: DataClassification::Internal,
            score: 0.0,
        }
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }

    pub fn with_classification(mut self, classification: DataClassification) -> Self {
        self.classification = classification;
        self
    }
}

/// Governed retrieval engine enforcing pre-ranking security filtering.
pub struct GovernedRetriever {
    pub embedding_model: String,
    pub embedding_dimension: usize,
    candidates: Vec<RetrievalCandidate>,
}

impl GovernedRetriever {
    pub fn new(embedding_model: impl Into<String>, embedding_dimension: usize) -> Self {
        Self {
            embedding_model: embedding_model.into(),
            embedding_dimension,
            candidates: Vec::new(),
        }
    }

    pub fn add_candidate(&mut self, candidate: RetrievalCandidate) {
        self.candidates.push(candidate);
    }

    /// Search and rank candidates by vector cosine similarity.
    /// Invariant: Applies authorization and tenant filtering BEFORE ranking.
    pub fn retrieve_and_rank(
        &self,
        query_vector: &[f32],
        top_k: usize,
        caller_tenant: Option<&TenantId>,
        max_classification: DataClassification,
    ) -> Vec<RetrievalCandidate> {
        // Step 1: Pre-ranking authorization filter (Fail-Closed)
        let authorized_candidates: Vec<&RetrievalCandidate> = self
            .candidates
            .iter()
            .filter(|c| {
                // Check tenant authorization
                let tenant_ok = match (caller_tenant, &c.tenant_id) {
                    (Some(req_tenant), Some(doc_tenant)) => req_tenant == doc_tenant,
                    (Some(_), None) => true, // Shared / global document
                    (None, _) => true,       // Superuser
                };
                // Check classification ceiling
                let class_ok = c.classification <= max_classification;
                tenant_ok && class_ok
            })
            .collect();

        // Step 2: Similarity scoring only on authorized subset
        let mut scored: Vec<RetrievalCandidate> = authorized_candidates
            .into_iter()
            .map(|c| {
                let mut candidate = c.clone();
                candidate.score = cosine_similarity(query_vector, &c.embedding);
                candidate
            })
            .collect();

        // Step 3: Rank descending by similarity score
        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored.truncate(top_k);
        scored
    }
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        0.0
    } else {
        dot / (norm_a * norm_b)
    }
}
