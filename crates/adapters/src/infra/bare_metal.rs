//! Bare-Metal Private Cloud infrastructure adapter (P16.2).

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

/// Infrastructure adapter for on-premise bare-metal execution.
pub struct BareMetalPrivateAdapter {
    rack_identifier: String,
    profile: ProviderCapabilityProfile,
    resources: Arc<RwLock<HashMap<String, ObservedInfrastructureResource>>>,
}

impl BareMetalPrivateAdapter {
    pub fn new(rack_identifier: impl Into<String>) -> Self {
        let profile = ProviderCapabilityProfile {
            provider_id: ProviderId::bare_metal(),
            supported_architectures: vec![HardwareArchitecture::X86_64],
            supported_compute_kinds: vec![ComputeKind::BareMetalProcess, ComputeKind::Container],
            supported_operations: vec![
                "provision".to_string(),
                "drain".to_string(),
                "pin_numa".to_string(),
            ],
            consistency: ConsistencyModel::StronglyConsistent,
            offline_tolerant: false,
            hardware_security: HardwareSecurityLevel::Tpm2,
        };

        Self {
            rack_identifier: rack_identifier.into(),
            profile,
            resources: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl InfrastructureAdapter for BareMetalPrivateAdapter {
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
            provider_native_id: format!(
                "baremetal:{}:slot-{}",
                self.rack_identifier, spec.resource_id
            ),
            provisioned_at_epoch_ms: 1700000000,
            endpoint: Some(format!("ipc:///run/kelson/{}.sock", spec.resource_id)),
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
