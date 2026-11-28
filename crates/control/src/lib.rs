//! Kelson control plane: activation coordination, desired state,
//! generation management, fleet reconciliation, and rollout.

pub mod activation;
pub mod application_registry;
pub mod catalog;
pub mod cli;
pub mod deployment;
pub mod extension;
pub mod fencing;
pub mod fleet;
pub mod infrastructure;
pub mod marketplace;
pub mod organization;
pub mod regions;
pub mod remediation;
pub mod rollout;

pub use activation::{
    ActivationPhase, ActivationProtocol, ActivationRequest, ActivationResponse, CommitOrder,
    CutoverCoordinator, CutoverState, DeltaTransportCoordinator, DeltaUpdateEnvelope,
    DurableIntentJournal, GenerationBarrier, NodeActivatedReport, NodePreparedAck,
    SignatureEnvelope, SigningKey, TrustRoot,
};
pub use application_registry::{
    Application, ApplicationRegistryError, ApplicationRegistryService, Environment,
    EnvironmentType, InMemoryApplicationRegistry,
};
pub use catalog::{
    DataCatalogRegistry, DataProduct, DatasetLifecycle, RegisteredDataset, SchemaChange,
    SchemaCompatibility, SchemaEvolutionEngine,
};
pub use cli::{CommandParser, ControlClient, ControlCommand};
pub use deployment::{
    DeploymentApproval, DeploymentError, DeploymentExecutor, DeploymentId, DeploymentPlan,
    DeploymentRecord, DeploymentState, DeploymentStrategy, InMemoryDeploymentExecutor,
    InfrastructureError, InfrastructureSpec, TargetPlatform,
};
pub use extension::{
    DependencyNode, DependencyResolver, EnterpriseExtensionRegistry, ExtensionLifecycleManager,
    ExtensionPackage, ExtensionRevocationCoordinator, ExtensionUpgradeCoordinator,
    ExtensionUpgradePlan, LifecycleRecord, RevocationRecord, TenantExtensionGovernor,
    TenantExtensionPolicy, UpgradePhase,
};
pub use fencing::{FencingError, FencingToken, StaleWriterGuard};
pub use fleet::{
    ConvergenceStatus, DesiredFleetState, EnvironmentGenerationState, FleetGenerationCoordinator,
    FleetGenerationError, FleetNode, FleetReconciler, FleetRolloutStatus, GenerationConvergence,
    HeartbeatMonitor, NodeRegistry,
};
pub use infrastructure::{
    DesiredResource, DisasterRecoveryPlan, DisasterRecoveryRecord, DriftReport,
    DurableProvisioningEngine, EdgeCoordinator, EdgeNodeRecord, EdgeNodeStatus, EdgeOfflineLease,
    EnvironmentBoundaryPolicy, FailoverStatus, HybridCloudCoordinator, HybridEnvironmentKind,
    InfrastructureAgentCredential, InfrastructureInventory, InfrastructureTelemetryCollector,
    MigrationPhase, MultiCloudDisasterRecoveryCoordinator, NetworkPolicyRule,
    NetworkSecurityFabric, ObservedResource, PlacementCandidateHost, PlacementDecision,
    PolicyPlacementEngine, ProvisioningPlan, ProvisioningStep, ProvisioningStepKind,
    ProvisioningStepStatus, ResourceDriftKind, SovereigntyGovernor, SovereigntyPolicy,
    StorageClassKind, StorageMigrationRecord, StoragePortabilityCoordinator,
    StoragePortabilitySpec, ZeroTrustInfrastructureSecurity,
};
pub use marketplace::{
    DistributionChannel, DistributionPackage, ExtensionCapability, ExtensionManifest,
    ExtensionRelease, ExtensionRevocationList, FleetExtensionDistributor, MarketplaceCatalog,
    MarketplaceError, PublisherId, PublisherRecord, PublisherState,
};
pub use organization::{
    InMemoryOrganizationRepository, Organization, OrganizationError, OrganizationRole,
    OrganizationService, OrganizationState,
};
pub use regions::{
    CommandPayload, CommandReceipt, CommandStatus, ControlCommand as RegionalControlCommand,
    ControlCommandId, ControlPlaneError, MultiRegionCoordinator, ReconciliationReport,
    ReconciliationStatus, RegionEpoch, RegionRecord, RegionStatus, RegionalControlPlane,
};
pub use remediation::{
    RemediationAction, RemediationEngine, RemediationError, RemediationRecord,
    RemediationSafetyPolicy, RemediationSignal,
};
pub use rollout::{
    CanaryEvaluator, CanaryMetrics, CanaryThresholds, RollbackTrigger, RolloutStrategy,
    RolloutStrategyKind,
};
