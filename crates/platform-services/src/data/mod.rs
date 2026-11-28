//! Enterprise Data Intelligence, Lineage, Quality, and Governance (P17.10, P17.11, P17.13, P17.14, P17.15).

pub mod lifecycle;
pub mod lineage;
pub mod observability;
pub mod quality;
pub mod sovereignty;
pub mod streaming;

pub use lifecycle::{DeletionPropagationCoordinator, GovernedStoreTarget, LegalHold};
pub use lineage::{LineageEdge, LineageGraph, LineageNode, LineageNodeType};
pub use observability::{DataTelemetryCollector, DataTelemetryRecord};
pub use quality::{DataQualityEngine, DataQualityRule, QualityCheckResult, QualityRuleType};
pub use sovereignty::{DataSovereigntyGovernor, DataSovereigntyPolicy};
pub use streaming::{CdcEvent, CdcOperation, IncrementalMaterializer};
