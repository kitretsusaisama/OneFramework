//! # KELSON Kernel
//!
//! The smallest trusted foundation of Kelson (ADR 0051).
//!
//! Strict architectural boundaries:
//! - Pure contracts, identity primitives, lifecycle state, error definitions, and limits.
//! - ZERO database clients, zero HTTP frameworks, zero cloud SDKs, zero async runtime.
//! - Small enough to audit completely.

pub mod agent;
pub mod cancellation;
pub mod clock;
pub mod data;
pub mod deadline;
pub mod digest;
pub mod domain;
pub mod error;
pub mod extension;
pub mod identity;
pub mod infra;
pub mod lifecycle;
pub mod limits;
pub mod version;

// Re-exports of foundational primitives
pub use agent::{AgentIdentity, DelegationError, DelegationGrant, DelegationGrantResolver};
pub use cancellation::CancellationToken;
pub use clock::{Clock, MonotonicInstant, SystemClock};
pub use data::{
    DataAccessDecision, DataAccessRequest, DataClassification, DataContract, DataContractId,
    DataContractSla, DataError, DataExecutionId, DataField, DataFieldType, DataFilter,
    DataProductId, DataResource, DataSchemaDefinition, DataSchemaVersion, DataSourceId, DataValue,
    DatasetId, FilterOp, LineageId, QualityRuleId, QueryId, SemanticEntityId,
};
pub use deadline::Deadline;
pub use digest::{CanonicalSerialize, ContentDigest};
pub use domain::{
    AggregateRoot, AndSpecification, DomainEvent, Entity, EventBuffer, GenericDomainEvent,
    Identifiable, NotSpecification, OrSpecification, Specification, ValueObject,
};
pub use error::{AppError, ErrorCategory, PublicError, Retryability, Severity};
pub use extension::{
    AbiVersion, ExtensionCapability, ExtensionCertificationId, ExtensionDependency, ExtensionError,
    ExtensionId, ExtensionInstanceId, ExtensionLifecycleState, ExtensionManifestSpec,
    ExtensionPermission, ExtensionRegistryId, ExtensionVersion, ManifestValidator, ManifestVersion,
    PackageDigest, PermissionScope, PublisherId,
};
pub use identity::{
    ActorId, ApplicationId, CorrelationId, EnvironmentId, ExecutionId, GenerationId, OperationId,
    OrganizationId, PrincipalId, ProjectId, RegionId, TenantId,
};
pub use infra::{
    ClusterId, ComputeKind, ConsistencyModel, HardwareArchitecture, HardwareSecurityLevel, HostId,
    InfrastructureAccountId, InfrastructureError, Jurisdiction, NetworkId,
    PlacementHardConstraints, PlacementSoftPreferences, ProviderCapabilityProfile, ProviderId,
    StorageVolumeId, WorkloadId, WorkloadPlacementRequest,
};
pub use lifecycle::{
    validate_app_transition, validate_transition, Acquisition, AppState, DynamicResourceEnvelope,
    DynamicResourceKind, LeakReport, LeakedResource, LifecycleState, OwnerKind, Phase,
    ResourceDependency, ResourceId, ResourceLedger, ResourceScope, TrustTier,
};
pub use limits::{ResourceBudget, ResourceKind};
pub use version::{AuthorizationRevision, ConfigRevision, FeatureRevision, SemVer};
