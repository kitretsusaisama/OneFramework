//! Linux Edge and offline-tolerant infrastructure adapter (P16.2 & P16.6).

use super::adapter::{
    InfrastructureAdapter, InfrastructureResourceSpec, ObservedInfrastructureResource,
    ProvisioningReceipt,
};
use kernel::infra::{
    ComputeKind, ConsistencyModel, HardwareArchitecture, HardwareSecurityLevel,
    InfrastructureError, ProviderCapabilityProfile, ProviderId,
};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Infrastructure adapter for Linux Edge devices and bounded offline operations.
pub struct LinuxEdgeAdapter {
    node_hardware_id: String,
    profile: ProviderCapabilityProfile,
    resources: Arc<RwLock<HashMap<String, ObservedInfrastructureResource>>>,
    offline_lease_valid_until_epoch_ms: Arc<RwLock<u64>>,
}

impl LinuxEdgeAdapter {
    pub fn new(node_hardware_id: impl Into<String>, lease_valid_until_epoch_ms: u64) -> Self {
        let profile = ProviderCapabilityProfile {
            provider_id: ProviderId::linux_edge(),
            supported_architectures: vec![
                HardwareArchitecture::Aarch64,
                HardwareArchitecture::Armv7,
                HardwareArchitecture::X86_64,
            ],
            supported_compute_kinds: vec![ComputeKind::Container, ComputeKind::WasmModule],
            supported_operations: vec![
                "provision".to_string(),
                "drain".to_string(),
                "offline_execute".to_string(),
            ],
            consistency: ConsistencyModel::Eventual,
            offline_tolerant: true,
            hardware_security: HardwareSecurityLevel::Tpm2,
        };

        Self {
            node_hardware_id: node_hardware_id.into(),
            profile,
            resources: Arc::new(RwLock::new(HashMap::new())),
            offline_lease_valid_until_epoch_ms: Arc::new(RwLock::new(lease_valid_until_epoch_ms)),
        }
    }

    /// Sets or renews the cryptographic offline authorization lease.
    pub fn update_offline_lease(&self, valid_until_epoch_ms: u64) {
        let mut lock = self.offline_lease_valid_until_epoch_ms.write().unwrap();
        *lock = valid_until_epoch_ms;
    }

    /// Validates whether the edge node is currently authorized to execute offline.
    pub fn assert_lease_validity(&self, current_epoch_ms: u64) -> Result<(), InfrastructureError> {
        let lease_expiration = *self.offline_lease_valid_until_epoch_ms.read().unwrap();
        if current_epoch_ms > lease_expiration {
            return Err(InfrastructureError::StaleEdgeAuthority {
                edge_node_id: self.node_hardware_id.clone(),
                lease_expired_at: lease_expiration,
            });
        }
        Ok(())
    }
}

impl InfrastructureAdapter for LinuxEdgeAdapter {
    fn provider_id(&self) -> ProviderId {
        self.profile.provider_id.clone()
    }

    fn capabilities(&self) -> &ProviderCapabilityProfile {
        &self.profile
    }

    fn discover_resources(
        &self,
    ) -> Result<Vec<ObservedInfrastructureResource>, InfrastructureError> {
        let lock = self.resources.read().unwrap();
        Ok(lock.values().cloned().collect())
    }

    fn validate_spec(&self, spec: &InfrastructureResourceSpec) -> Result<(), InfrastructureError> {
        if !self.profile.supports_compute_kind(spec.compute_kind) {
            return Err(InfrastructureError::UnsupportedCapability {
                provider: self.provider_id().to_string(),
                operation: format!("ComputeKind::{:?}", spec.compute_kind),
            });
        }

        if !self.profile.supports_architecture(spec.architecture) {
            return Err(InfrastructureError::UnsupportedCapability {
                provider: self.provider_id().to_string(),
                operation: format!("Architecture::{:?}", spec.architecture),
            });
        }

        // Edge hardware memory limit safeguard (e.g. max 4096 MB per single edge task)
        if spec.memory_mb > 4096 {
            return Err(InfrastructureError::QuotaExceeded {
                reason: format!(
                    "Edge node memory limit exceeded: requested {}MB > max 4096MB",
                    spec.memory_mb
                ),
            });
        }

        Ok(())
    }

    fn provision(
        &self,
        spec: &InfrastructureResourceSpec,
    ) -> Result<ProvisioningReceipt, InfrastructureError> {
        self.validate_spec(spec)?;

        let mut lock = self.resources.write().unwrap();
        let observed = ObservedInfrastructureResource {
            resource_id: spec.resource_id.clone(),
            provider_id: self.provider_id(),
            status: "Running".to_string(),
            allocated_cpu: spec.cpu_cores,
            allocated_memory_mb: spec.memory_mb,
        };

        lock.insert(spec.resource_id.clone(), observed);

        Ok(ProvisioningReceipt {
            resource_id: spec.resource_id.clone(),
            provider_native_id: format!("edge:{}:proc-{}", self.node_hardware_id, spec.resource_id),
            provisioned_at_epoch_ms: 1700000000,
            endpoint: Some(format!("unix:///run/edge/{}.sock", spec.resource_id)),
        })
    }

    fn drain_and_decommission(&self, resource_id: &str) -> Result<(), InfrastructureError> {
        let mut lock = self.resources.write().unwrap();
        if let Some(res) = lock.get_mut(resource_id) {
            res.status = "Drained".to_string();
            Ok(())
        } else {
            Err(InfrastructureError::ResourceNotFound {
                resource_id: resource_id.to_string(),
            })
        }
    }
}
