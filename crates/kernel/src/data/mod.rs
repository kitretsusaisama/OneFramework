//! Enterprise Data Governance, Contracts, and Intelligence Primitives (P13.1, P17.1).

pub mod classification;
pub mod contract;
pub mod error;
pub mod identity;
pub mod query;
pub mod schema;

pub use classification::{
    DataAccessDecision, DataAccessRequest, DataClassification, DataResource,
};
pub use contract::{DataContract, DataContractSla};
pub use error::DataError;
pub use identity::{
    DataContractId, DataExecutionId, DataProductId, DataSchemaVersion, DataSourceId, DatasetId,
    LineageId, QualityRuleId, QueryId, SemanticEntityId,
};
pub use query::{DataFilter, DataValue, FilterOp};
pub use schema::{DataField, DataFieldType, DataSchemaDefinition};
