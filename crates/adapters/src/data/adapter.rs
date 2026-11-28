//! Core Data Adapter Contracts and Capability Profiles (P17.2).

pub use kernel::data::{DataError, DataFilter, DataSourceId, DataValue, DatasetId, FilterOp};
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Profile declaring an adapter's verified data capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataAdapterCapabilityProfile {
    pub supports_predicate_pushdown: bool,
    pub supports_projection_pushdown: bool,
    pub supports_streaming_reads: bool,
    pub supports_transactions: bool,
    pub supports_acid: bool,
    pub supports_snapshot_isolation: bool,
    pub supports_vector_search: bool,
    pub supports_graph_traversal: bool,
    pub supports_partition_pruning: bool,
    pub max_batch_size: usize,
}

impl Default for DataAdapterCapabilityProfile {
    fn default() -> Self {
        Self {
            supports_predicate_pushdown: false,
            supports_projection_pushdown: false,
            supports_streaming_reads: false,
            supports_transactions: false,
            supports_acid: false,
            supports_snapshot_isolation: false,
            supports_vector_search: false,
            supports_graph_traversal: false,
            supports_partition_pruning: false,
            max_batch_size: 1000,
        }
    }
}

/// A single structured data record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataRecord {
    pub fields: BTreeMap<String, DataValue>,
}

impl DataRecord {
    pub fn new() -> Self {
        Self {
            fields: BTreeMap::new(),
        }
    }

    pub fn insert(&mut self, key: impl Into<String>, val: DataValue) {
        self.fields.insert(key.into(), val);
    }

    pub fn get(&self, key: &str) -> Option<&DataValue> {
        self.fields.get(key)
    }
}

impl Default for DataRecord {
    fn default() -> Self {
        Self::new()
    }
}

/// Query specification submitted to a DataAdapter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataQuerySpec {
    pub dataset_id: DatasetId,
    pub projections: Vec<String>,
    pub filters: Vec<DataFilter>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub tenant_id: Option<TenantId>,
}

impl DataQuerySpec {
    pub fn new(dataset_id: DatasetId) -> Self {
        Self {
            dataset_id,
            projections: Vec::new(),
            filters: Vec::new(),
            limit: None,
            offset: None,
            tenant_id: None,
        }
    }

    pub fn with_projections(mut self, projections: Vec<String>) -> Self {
        self.projections = projections;
        self
    }

    pub fn with_filter(mut self, filter: DataFilter) -> Self {
        self.filters.push(filter);
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }
}

/// Execution outcome returned by a DataAdapter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataQueryResult {
    pub records: Vec<DataRecord>,
    pub total_matched: Option<usize>,
    pub scanned_bytes: u64,
    pub pushdown_applied: bool,
}

/// Trait defining the contract for storage, search, and database adapters.
pub trait DataAdapter: Send + Sync {
    /// Unique identifier for this data source.
    fn source_id(&self) -> &DataSourceId;

    /// Verifiable capabilities supported by this adapter.
    fn capabilities(&self) -> &DataAdapterCapabilityProfile;

    /// Execute a query according to specification.
    fn execute_query(&self, spec: &DataQuerySpec) -> Result<DataQueryResult, DataError>;

    /// Health check to confirm connectivity and responsiveness.
    fn health_check(&self) -> Result<(), DataError>;
}
