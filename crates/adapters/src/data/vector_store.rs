//! Reference Vector Store Data Adapter (pgvector, Qdrant, Pinecone semantics) (P17.2).

use crate::data::adapter::{
    DataAdapter, DataAdapterCapabilityProfile, DataQueryResult, DataQuerySpec, DataRecord,
};
use kernel::data::{DataError, DataSourceId};
use std::sync::RwLock;

/// Vector database adapter supporting embedding index searches and similarity ranking.
pub struct VectorStoreDataAdapter {
    source_id: DataSourceId,
    capabilities: DataAdapterCapabilityProfile,
    vectors: RwLock<Vec<(Vec<f32>, DataRecord)>>,
}

impl VectorStoreDataAdapter {
    pub fn new(source_id: DataSourceId) -> Self {
        let capabilities = DataAdapterCapabilityProfile {
            supports_predicate_pushdown: true,
            supports_projection_pushdown: true,
            supports_streaming_reads: false,
            supports_transactions: false,
            supports_acid: false,
            supports_snapshot_isolation: false,
            supports_vector_search: true,
            supports_graph_traversal: false,
            supports_partition_pruning: false,
            max_batch_size: 500,
        };
        Self {
            source_id,
            capabilities,
            vectors: RwLock::new(Vec::new()),
        }
    }

    pub fn insert_vector(&self, embedding: Vec<f32>, metadata: DataRecord) {
        let mut lock = self.vectors.write().expect("lock acquired");
        lock.push((embedding, metadata));
    }

    /// Query vector nearest neighbors using cosine similarity.
    pub fn search_similarity(&self, query_vector: &[f32], top_k: usize) -> Vec<DataRecord> {
        let lock = self.vectors.read().expect("lock acquired");
        let mut scored: Vec<(f32, DataRecord)> = lock
            .iter()
            .map(|(emb, rec)| {
                let score = cosine_similarity(query_vector, emb);
                (score, rec.clone())
            })
            .collect();

        // Sort descending by score
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().take(top_k).map(|(_, rec)| rec).collect()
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

impl DataAdapter for VectorStoreDataAdapter {
    fn source_id(&self) -> &DataSourceId {
        &self.source_id
    }

    fn capabilities(&self) -> &DataAdapterCapabilityProfile {
        &self.capabilities
    }

    fn execute_query(&self, spec: &DataQuerySpec) -> Result<DataQueryResult, DataError> {
        let lock = self
            .vectors
            .read()
            .map_err(|e| DataError::AdapterError(e.to_string()))?;
        let limit = spec.limit.unwrap_or(10);
        let records: Vec<DataRecord> = lock.iter().take(limit).map(|(_, r)| r.clone()).collect();

        Ok(DataQueryResult {
            records,
            total_matched: Some(lock.len()),
            scanned_bytes: (lock.len() * 64) as u64,
            pushdown_applied: true,
        })
    }

    fn health_check(&self) -> Result<(), DataError> {
        Ok(())
    }
}
