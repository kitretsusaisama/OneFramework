//! Infrastructure identity, capability profiles, placement contracts, and typed errors (P16.1).

pub mod capability;
pub mod error;
pub mod identity;
pub mod placement;

pub use capability::{
    ComputeKind, ConsistencyModel, HardwareArchitecture, HardwareSecurityLevel,
    ProviderCapabilityProfile,
};
pub use error::InfrastructureError;
pub use identity::{
    ClusterId, HostId, InfrastructureAccountId, NetworkId, ProviderId, StorageVolumeId, WorkloadId,
};
pub use placement::{
    Jurisdiction, PlacementHardConstraints, PlacementSoftPreferences, WorkloadPlacementRequest,
};
