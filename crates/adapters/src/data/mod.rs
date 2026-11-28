//! Enterprise Data Access Adapters and Reference Implementations (P17.2).

pub mod adapter;
pub mod graph_store;
pub mod lakehouse;
pub mod object_store;
pub mod relational;
pub mod vector_store;

pub use adapter::{
    DataAdapter, DataAdapterCapabilityProfile, DataFilter, DataQueryResult, DataQuerySpec,
    DataRecord, DataValue, FilterOp,
};
pub use graph_store::GraphStoreDataAdapter;
pub use lakehouse::{LakehouseEngineAdapter, PartitionManifest};
pub use object_store::ObjectStoreDataAdapter;
pub use relational::PostgresDataAdapter;
pub use vector_store::VectorStoreDataAdapter;
