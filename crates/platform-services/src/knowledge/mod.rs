//! Enterprise Knowledge Graph, Entity Modeling, and Resolution (P17.7, P17.8).

pub mod graph;
pub mod resolution;

pub use graph::{EnterpriseKnowledgeGraph, KnowledgeEdge, KnowledgeEntity};
pub use resolution::{ConflictRecord, EntityMergeResult, EntityResolutionEngine};
