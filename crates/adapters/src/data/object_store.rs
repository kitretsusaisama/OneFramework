//! Reference Object Store Data Adapter (S3 / GCS / Azure Blob semantics) (P17.2).

use crate::data::adapter::{
    DataAdapter, DataAdapterCapabilityProfile, DataQueryResult, DataQuerySpec, DataRecord,
};
use kernel::data::{DataError, DataSourceId};
use std::sync::RwLock;

/// Object storage data adapter supporting high-throughput partition scans and streaming.
pub struct ObjectStoreDataAdapter {
    source_id: DataSourceId,
    capabilities: DataAdapterCapabilityProfile,
    objects: RwLock<Vec<DataRecord>>,
}

impl ObjectStoreDataAdapter {
    pub fn new(source_id: DataSourceId) -> Self {
        let capabilities = DataAdapterCapabilityProfile {
            supports_predicate_pushdown: false, // Relies on client-side filtering unless lakehouse
            supports_projection_pushdown: false,
            supports_streaming_reads: true,
            supports_transactions: false,
            supports_acid: false,
            supports_snapshot_isolation: false,
            supports_vector_search: false,
            supports_graph_traversal: false,
            supports_partition_pruning: true,
            max_batch_size: 10000,
        };
        Self {
            source_id,
            capabilities,
            objects: RwLock::new(Vec::new()),
        }
    }

    pub fn put_object(&self, record: DataRecord) {
        let mut lock = self.objects.write().expect("lock acquired");
        lock.push(record);
    }
}

impl DataAdapter for ObjectStoreDataAdapter {
    fn source_id(&self) -> &DataSourceId {
        &self.source_id
    }

    fn capabilities(&self) -> &DataAdapterCapabilityProfile {
        &self.capabilities
    }

    fn execute_query(&self, spec: &DataQuerySpec) -> Result<DataQueryResult, DataError> {
        let lock = self
            .objects
            .read()
            .map_err(|e| DataError::AdapterError(e.to_string()))?;
        let scanned_bytes = (lock.len() * 512) as u64;
        let mut records = lock.clone();

        if let Some(limit) = spec.limit {
            records.truncate(limit);
        }

        Ok(DataQueryResult {
            records,
            total_matched: Some(lock.len()),
            scanned_bytes,
            pushdown_applied: false,
        })
    }

    fn health_check(&self) -> Result<(), DataError> {
        Ok(())
    }
}
