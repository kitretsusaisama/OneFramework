//! Governed Enterprise Retrieval, Pre-Model Authorization, and Knowledge Isolation (P13.6).

use kernel::data::DataClassification;
use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// An enterprise knowledge document stored with strict classification and authorization bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeDocument {
    pub document_id: String,
    pub tenant_id: TenantId,
    pub classification: DataClassification,
    pub title: String,
    pub content: String,
    pub required_role: String,
    pub residency_region: Option<String>,
}

/// A retrieval query initiated by an agent or principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetrievalQuery {
    pub tenant_id: TenantId,
    pub principal_id: PrincipalId,
    pub max_classification: DataClassification,
    pub caller_roles: Vec<String>,
    pub caller_region: Option<String>,
    pub query_text: String,
    pub max_results: usize,
}

/// An authorized document snippet returned to the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalResult {
    pub document_id: String,
    pub title: String,
    pub content: String,
    pub classification: DataClassification,
    pub relevance_score: f32,
}

/// Governed retrieval engine guaranteeing pre-model authorization filtering.
#[derive(Clone, Default)]
pub struct GovernedRetrievalEngine {
    documents: Arc<RwLock<HashMap<String, KnowledgeDocument>>>,
}

impl GovernedRetrievalEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Indexes a document into the knowledge base.
    pub async fn index_document(&self, doc: KnowledgeDocument) {
        let mut lock = self.documents.write().await;
        lock.insert(doc.document_id.clone(), doc);
    }

    /// Retrieves relevant documents applying pre-model authorization filtering.
    /// Invariant: An unauthorized document is NEVER returned or exposed to model prompts.
    pub async fn retrieve(&self, query: &RetrievalQuery) -> Vec<RetrievalResult> {
        let lock = self.documents.read().await;
        let query_terms: Vec<String> = query
            .query_text
            .to_lowercase()
            .split_whitespace()
            .map(|s| s.to_string())
            .collect();

        let mut results = Vec::new();

        for doc in lock.values() {
            // 1. Strict tenant isolation
            if doc.tenant_id != query.tenant_id {
                continue;
            }

            // 2. Classification ceiling check: doc must be <= caller's max clearance
            if doc.classification > query.max_classification {
                continue;
            }

            // 3. Role-based authorization check
            if !query.caller_roles.iter().any(|r| r == &doc.required_role) {
                continue;
            }

            // 4. Geographic residency check
            if let (Some(doc_region), Some(caller_region)) =
                (&doc.residency_region, &query.caller_region)
            {
                if doc_region != caller_region {
                    continue;
                }
            }

            // 5. Compute basic relevance score
            let doc_text = format!("{} {}", doc.title, doc.content).to_lowercase();
            let mut matches = 0;
            for term in &query_terms {
                if doc_text.contains(term) {
                    matches += 1;
                }
            }

            let score = if query_terms.is_empty() {
                1.0
            } else {
                matches as f32 / query_terms.len() as f32
            };

            if score > 0.0 {
                results.push(RetrievalResult {
                    document_id: doc.document_id.clone(),
                    title: doc.title.clone(),
                    content: doc.content.clone(),
                    classification: doc.classification,
                    relevance_score: score,
                });
            }
        }

        // Sort descending by relevance score and truncate to max_results
        results.sort_by(|a, b| {
            b.relevance_score
                .partial_cmp(&a.relevance_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        results.truncate(query.max_results);
        results
    }
}
