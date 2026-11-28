//! Enterprise Data Catalog, Data Products, and Schema Evolution (P17.3, P17.4).

pub mod evolution;
pub mod registry;

pub use evolution::{SchemaChange, SchemaCompatibility, SchemaEvolutionEngine};
pub use registry::{DataCatalogRegistry, DataProduct, DatasetLifecycle, RegisteredDataset};
