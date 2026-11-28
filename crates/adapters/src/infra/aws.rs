//! AWS Cloud infrastructure adapter (P16.2).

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

/// Infrastructure adapter for AWS Cloud execution (ECS / Fargate / MicroVM).
pub struct AwsCloudAdapter {
    region: String,
    profile: ProviderCapabilityProfile,
    resources: Arc<RwLock<HashMap<String, ObservedInfrastructureResource>>>,
}

impl AwsCloudAdapter {
    pub fn new(region: impl Into<String>) -> Self {
        let profile = ProviderCapabilityProfile {
            provider_id: ProviderId::aws(),
            supported_architectures: vec![
                HardwareArchitecture::X86_64,
                HardwareArchitecture::Aarch64,
            ],
            supported_compute_kinds: vec![ComputeKind::Container, ComputeKind::MicroVM],
            supported_operations: vec![
                "provision".to_string(),
                "drain".to_string(),
                "snapshot".to_string(),
                "scale".to_string(),
            ],
            consistency: ConsistencyModel::ReadAfterWrite,
            offline_tolerant: false,
            hardware_security: HardwareSecurityLevel::SecureEnclave,
        };

        Self {
            region: region.into(),
            profile,
            resources: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl InfrastructureAdapter for AwsCloudAdapter {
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

        // AWS requires network isolation (VPC integration) for production
        if !spec.network_isolated {
            return Err(InfrastructureError::PermissionDenied {
                reason:
                    "AWS provider requires network_isolated = true (VPC security group mapping)"
                        .to_string(),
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
            provider_native_id: format!("arn:aws:ecs:{}:task/{}", self.region, spec.resource_id),
            provisioned_at_epoch_ms: 1700000000,
            endpoint: Some(format!(
                "https://{}.ecs.{}.amazonaws.com",
                spec.resource_id, self.region
            )),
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
