//! Sovereign infrastructure, data residency enforcement, and cross-border jurisdiction boundaries (P16.7).

use kernel::infra::{InfrastructureError, Jurisdiction};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Enterprise sovereignty and jurisdictional residency policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SovereigntyPolicy {
    pub tenant_id: String,
    pub mandated_jurisdiction: Jurisdiction,
    pub cross_border_export_prohibited: bool,
    pub encryption_at_rest_required: bool,
}

/// Governor enforcing that regulated data and execution never cross unauthorized jurisdictional boundaries.
#[derive(Debug, Default, Clone)]
pub struct SovereigntyGovernor {
    policies: Arc<RwLock<HashMap<String, SovereigntyPolicy>>>,
}

impl SovereigntyGovernor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets or updates a tenant's sovereign residency policy.
    pub fn set_policy(&self, policy: SovereigntyPolicy) {
        let mut map = self.policies.write().unwrap();
        map.insert(policy.tenant_id.clone(), policy);
    }

    /// Validates that a workload execution location satisfies tenant jurisdictional requirements.
    pub fn validate_workload_locality(
        &self,
        tenant_id: &str,
        attempted_jurisdiction: Jurisdiction,
        workload_id: &str,
    ) -> Result<(), InfrastructureError> {
        let map = self.policies.read().unwrap();
        let policy = match map.get(tenant_id) {
            Some(p) => p,
            None => return Ok(()), // No restrictive sovereignty policy declared
        };

        if policy.mandated_jurisdiction != Jurisdiction::GlobalUnrestricted
            && attempted_jurisdiction != policy.mandated_jurisdiction
        {
            return Err(InfrastructureError::ResidencyViolation {
                workload_id: workload_id.to_string(),
                required: policy.mandated_jurisdiction,
                attempted: attempted_jurisdiction,
            });
        }

        Ok(())
    }

    /// Validates storage volume allocation against jurisdictional and encryption constraints.
    pub fn validate_storage_locality(
        &self,
        tenant_id: &str,
        storage_jurisdiction: Jurisdiction,
        encrypted_at_rest: bool,
    ) -> Result<(), InfrastructureError> {
        let map = self.policies.read().unwrap();
        let policy = match map.get(tenant_id) {
            Some(p) => p,
            None => return Ok(()),
        };

        if policy.encryption_at_rest_required && !encrypted_at_rest {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "Tenant '{}' mandates encryption at rest for all storage volumes",
                    tenant_id
                ),
            });
        }

        if policy.mandated_jurisdiction != Jurisdiction::GlobalUnrestricted
            && storage_jurisdiction != policy.mandated_jurisdiction
        {
            return Err(InfrastructureError::ResidencyViolation {
                workload_id: format!("storage_volume:{}", tenant_id),
                required: policy.mandated_jurisdiction,
                attempted: storage_jurisdiction,
            });
        }

        Ok(())
    }
}
