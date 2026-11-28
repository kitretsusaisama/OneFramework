//! Infrastructure inventory, policy placement, hybrid governance, edge, and sovereignty (Phase 16).

pub mod disaster_recovery;
pub mod edge;
pub mod hybrid;
pub mod inventory;
pub mod network;
pub mod observability;
pub mod placement;
pub mod provisioning;
pub mod security;
pub mod sovereignty;
pub mod storage;

pub use disaster_recovery::{
    DisasterRecoveryPlan, DisasterRecoveryRecord, FailoverStatus,
    MultiCloudDisasterRecoveryCoordinator,
};
pub use edge::{EdgeCoordinator, EdgeNodeRecord, EdgeNodeStatus, EdgeOfflineLease};
pub use hybrid::{EnvironmentBoundaryPolicy, HybridCloudCoordinator, HybridEnvironmentKind};
pub use inventory::{
    DesiredResource, DriftReport, InfrastructureInventory, ObservedResource, ResourceDriftKind,
};
pub use network::{NetworkPolicyRule, NetworkSecurityFabric};
pub use observability::InfrastructureTelemetryCollector;
pub use placement::{PlacementCandidateHost, PlacementDecision, PolicyPlacementEngine};
pub use provisioning::{
    DurableProvisioningEngine, ProvisioningPlan, ProvisioningStep, ProvisioningStepKind,
    ProvisioningStepStatus,
};
pub use security::{InfrastructureAgentCredential, ZeroTrustInfrastructureSecurity};
pub use sovereignty::{SovereigntyGovernor, SovereigntyPolicy};
pub use storage::{
    MigrationPhase, StorageClassKind, StorageMigrationRecord, StoragePortabilityCoordinator,
    StoragePortabilitySpec,
};
