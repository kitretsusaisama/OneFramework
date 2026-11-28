//! Hybrid cloud governance, cross-provider boundary enforcement, and environment policies (P16.5).

use kernel::infra::{InfrastructureError, ProviderId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Operational tier classification of an infrastructure environment in a hybrid fabric.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HybridEnvironmentKind {
    PublicCloud {
        provider: ProviderId,
        account_id: String,
    },
    PrivateOnPrem {
        datacenter: String,
        rack: String,
    },
    EdgeFleet {
        gateway_id: String,
    },
}

/// Boundary governance policy defining permitted providers and cross-cloud migration rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentBoundaryPolicy {
    pub environment_id: String,
    pub environment_kind: HybridEnvironmentKind,
    pub allowed_providers: Vec<ProviderId>,
    pub cross_provider_migration_allowed: bool,
    pub max_aggregate_cost_micros: u64,
}

/// Coordinator enforcing multi-environment boundaries and cross-provider isolation.
#[derive(Debug, Default, Clone)]
pub struct HybridCloudCoordinator {
    policies: Arc<RwLock<HashMap<String, EnvironmentBoundaryPolicy>>>,
}

impl HybridCloudCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or updates an environment boundary policy.
    pub fn register_environment(&self, policy: EnvironmentBoundaryPolicy) {
        let mut map = self.policies.write().unwrap();
        map.insert(policy.environment_id.clone(), policy);
    }

    /// Validates whether a workload may migrate from one provider to another within an environment.
    pub fn validate_workload_migration(
        &self,
        environment_id: &str,
        from_provider: &ProviderId,
        to_provider: &ProviderId,
    ) -> Result<(), InfrastructureError> {
        let map = self.policies.read().unwrap();
        let policy =
            map.get(environment_id)
                .ok_or_else(|| InfrastructureError::PermissionDenied {
                    reason: format!(
                        "Environment '{}' is not registered in hybrid coordinator",
                        environment_id
                    ),
                })?;

        // 1. Target provider must be in allowed providers list
        if !policy.allowed_providers.contains(to_provider) {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "Target provider '{}' is not authorized for environment '{}'",
                    to_provider, environment_id
                ),
            });
        }

        // 2. If moving between different providers, check migration policy
        if from_provider != to_provider && !policy.cross_provider_migration_allowed {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "Cross-provider migration from '{}' to '{}' is prohibited in environment '{}'",
                    from_provider, to_provider, environment_id
                ),
            });
        }

        Ok(())
    }
}
