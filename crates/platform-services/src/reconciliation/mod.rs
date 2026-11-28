//! Distributed reconciliation, side-effect classification, and governed historical replay (P14.11).

pub mod reconciler;
pub mod replay;

pub use reconciler::{IndeterminateReconciler, ProbeResult, ReconciliationError};
pub use replay::{
    HistoricalReplayEngine, ReplayFilter, ReplayMode, ReplayReport, SideEffectClassification,
    SideEffectClassifier,
};
