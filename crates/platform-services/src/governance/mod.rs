//! Enterprise governance and dual-control approval primitives.

pub mod capacity_admission;
pub mod dual_control;

pub use capacity_admission::{
    CapacityAdmissionController, CapacityAdmissionDecision, ClusterCapacity,
    GenerationResourceDemand, HeadroomReservation,
};
pub use dual_control::{
    ApprovalSignature, CommandProposal, DualControlEngine, GovernanceError, ProposalState,
};
