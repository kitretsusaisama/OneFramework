//! Multi-region control plane architecture, command sequencing, and reconciliation (P10.2).

pub mod command;
pub mod consistency;
pub mod coordinator;
pub mod error;
pub mod reconciliation;
pub mod region;

pub use command::{
    CommandPayload, CommandReceipt, CommandStatus, ControlCommand, ControlCommandId, RegionEpoch,
};
pub use consistency::{ConsistencyTier, MultiRegionEventRouter, RoutingDecision};
pub use coordinator::{MultiRegionCoordinator, RegionalControlPlane};
pub use error::ControlPlaneError;
pub use reconciliation::{ReconciliationReport, ReconciliationStatus};
pub use region::{RegionRecord, RegionStatus};
