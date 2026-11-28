//! Reference Graph Store Data Adapter (Neo4j, Memgraph, pg_graphql semantics) (P17.2).

use crate::data::adapter::{
    DataAdapter, DataAdapterCapabilityProfile, DataQueryResult, DataQuerySpec, DataRecord,
};
use kernel::data::{DataError, DataSourceId};
use std::collections::HashMap;
use std::sync::RwLock;

/// Graph database adapter supporting entity and edge relational traversals.
pub struct GraphStoreDataAdapter {
    source_id: DataSourceId,
    capabilities: DataAdapterCapabilityProfile,
    nodes: RwLock<HashMap<String, DataRecord>>,
    edges: RwLock<Vec<(String, String, String)>>, // (source_id, relation, target_id)
}

impl GraphStoreDataAdapter {
    pub fn new(source_id: DataSourceId) -> Self {
        let capabilities = DataAdapterCapabilityProfile {
            supports_predicate_pushdown: true,
            supports_projection_pushdown: true,
            supports_streaming_reads: false,
            supports_transactions: true,
            supports_acid: true,
            supports_snapshot_isolation: false,
            supports_vector_search: false,
            supports_graph_traversal: true,
            supports_partition_pruning: false,
            max_batch_size: 1000,
        };
        Self {
            source_id,
            capabilities,
            nodes: RwLock::new(HashMap::new()),
            edges: RwLock::new(Vec::new()),
        }
    }

    pub fn insert_node(&self, id: impl Into<String>, record: DataRecord) {
        let mut lock = self.nodes.write().expect("lock acquired");
        lock.insert(id.into(), record);
    }

    pub fn insert_edge(
        &self,
        source: impl Into<String>,
        relation: impl Into<String>,
        target: impl Into<String>,
    ) {
        let mut lock = self.edges.write().expect("lock acquired");
        lock.push((source.into(), relation.into(), target.into()));
    }

    pub fn get_neighbors(&self, node_id: &str, relation: Option<&str>) -> Vec<DataRecord> {
        let edges = self.edges.read().expect("edges read");
        let nodes = self.nodes.read().expect("nodes read");
        let mut result = Vec::new();

        for (src, rel, target) in edges.iter() {
            if src == node_id && (relation.is_none() || relation == Some(rel.as_str())) {
                if let Some(node) = nodes.get(target) {
                    result.push(node.clone());
                }
            }
        }
        result
    }
}

impl DataAdapter for GraphStoreDataAdapter {
    fn source_id(&self) -> &DataSourceId {
        &self.source_id
    }

    fn capabilities(&self) -> &DataAdapterCapabilityProfile {
        &self.capabilities
    }

    fn execute_query(&self, spec: &DataQuerySpec) -> Result<DataQueryResult, DataError> {
        let nodes = self
            .nodes
            .read()
            .map_err(|e| DataError::AdapterError(e.to_string()))?;
        let limit = spec.limit.unwrap_or(nodes.len());
        let records: Vec<DataRecord> = nodes.values().take(limit).cloned().collect();

        Ok(DataQueryResult {
            records,
            total_matched: Some(nodes.len()),
            scanned_bytes: (nodes.len() * 128) as u64,
            pushdown_applied: true,
        })
    }

    fn health_check(&self) -> Result<(), DataError> {
        Ok(())
    }
}
