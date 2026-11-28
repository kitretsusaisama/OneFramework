//! Universal infrastructure adapter port and specification contracts (P16.2).

use kernel::infra::{
    ComputeKind, HardwareArchitecture, InfrastructureError, ProviderCapabilityProfile, ProviderId,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Declarative specification for an infrastructure compute/network resource.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfrastructureResourceSpec {
    pub resource_id: String,
    pub compute_kind: ComputeKind,
    pub architecture: HardwareArchitecture,
    pub cpu_cores: u32,
    pub memory_mb: u64,
    pub network_isolated: bool,
    pub tags: HashMap<String, String>,
}

/// Observed physical or virtual resource discovered in an infrastructure environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedInfrastructureResource {
    pub resource_id: String,
    pub provider_id: ProviderId,
    pub status: String,
    pub allocated_cpu: u32,
    pub allocated_memory_mb: u64,
}

/// Authoritative receipt issued upon successful resource provisioning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisioningReceipt {
    pub resource_id: String,
    pub provider_native_id: String,
    pub provisioned_at_epoch_ms: u64,
    pub endpoint: Option<String>,
}

/// Universal port implemented by all qualified infrastructure adapters.
pub trait InfrastructureAdapter: Send + Sync {
    /// Identifies the underlying infrastructure provider.
    fn provider_id(&self) -> ProviderId;

    /// Declares the explicit capabilities, architectures, and operations supported.
    fn capabilities(&self) -> &ProviderCapabilityProfile;

    /// Discovers currently observed active resources.
    fn discover_resources(
        &self,
    ) -> Result<Vec<ObservedInfrastructureResource>, InfrastructureError>;

    /// Pre-validates a resource specification against provider capability and quota constraints.
    fn validate_spec(&self, spec: &InfrastructureResourceSpec) -> Result<(), InfrastructureError>;

    /// Provisions the specified resource idempotently.
    fn provision(
        &self,
        spec: &InfrastructureResourceSpec,
    ) -> Result<ProvisioningReceipt, InfrastructureError>;

    /// Initiates graceful draining and decommissioning of an allocated resource.
    fn drain_and_decommission(&self, resource_id: &str) -> Result<(), InfrastructureError>;
}
