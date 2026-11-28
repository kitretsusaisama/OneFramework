//! Multi-cloud disaster recovery, cross-provider failover, and RPO/RTO governance (P16.11).

use kernel::infra::{InfrastructureError, ProviderId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Pre-qualified disaster recovery plan across independent infrastructure providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisasterRecoveryPlan {
    pub plan_id: String,
    pub primary_provider: ProviderId,
    pub dr_provider: ProviderId,
    pub target_rpo_seconds: u64,
    pub target_rto_seconds: u64,
    pub dr_capacity_verified: bool,
}

/// Operational state of a managed disaster recovery lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailoverStatus {
    ActiveOnPrimary,
    FailedOverToDr {
        dr_provider: ProviderId,
        actual_rpo_lag_seconds: u64,
        initiated_at_epoch_ms: u64,
    },
    FailbackComplete,
}

/// Active record of an infrastructure DR configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisasterRecoveryRecord {
    pub plan: DisasterRecoveryPlan,
    pub status: FailoverStatus,
}

/// Coordinator orchestrating automated and operator-gated multi-cloud failover.
#[derive(Debug, Default, Clone)]
pub struct MultiCloudDisasterRecoveryCoordinator {
    plans: Arc<RwLock<HashMap<String, DisasterRecoveryRecord>>>,
}

impl MultiCloudDisasterRecoveryCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a qualified DR plan.
    pub fn register_plan(&self, plan: DisasterRecoveryPlan) {
        let mut map = self.plans.write().unwrap();
        let record = DisasterRecoveryRecord {
            plan: plan.clone(),
            status: FailoverStatus::ActiveOnPrimary,
        };
        map.insert(plan.plan_id.clone(), record);
    }

    /// Executes failover to the DR provider, strictly verifying capacity and RPO boundaries.
    pub fn execute_failover(
        &self,
        plan_id: &str,
        measured_rpo_lag_seconds: u64,
        now_epoch_ms: u64,
    ) -> Result<String, InfrastructureError> {
        let mut map = self.plans.write().unwrap();
        let record = map
            .get_mut(plan_id)
            .ok_or_else(|| InfrastructureError::ResourceNotFound {
                resource_id: plan_id.to_string(),
            })?;

        // 1. DR target capacity must be pre-verified
        if !record.plan.dr_capacity_verified {
            return Err(InfrastructureError::PermissionDenied {
                reason: format!(
                    "DR provider '{}' does not have pre-verified capacity headroom",
                    record.plan.dr_provider
                ),
            });
        }

        // 2. RPO constraint check: replication lag cannot exceed allowable RPO limit
        if measured_rpo_lag_seconds > record.plan.target_rpo_seconds {
            return Err(InfrastructureError::ProvisioningFailed {
                reason: format!(
                    "Cannot execute failover: replication lag ({}s) breaches target RPO ({}s)",
                    measured_rpo_lag_seconds, record.plan.target_rpo_seconds
                ),
            });
        }

        record.status = FailoverStatus::FailedOverToDr {
            dr_provider: record.plan.dr_provider.clone(),
            actual_rpo_lag_seconds: measured_rpo_lag_seconds,
            initiated_at_epoch_ms: now_epoch_ms,
        };

        Ok(format!(
            "Successfully failed over plan '{}' from '{}' to '{}' (RPO lag: {}s)",
            plan_id,
            record.plan.primary_provider,
            record.plan.dr_provider,
            measured_rpo_lag_seconds
        ))
    }

    /// Returns current failover status.
    pub fn get_status(&self, plan_id: &str) -> Option<FailoverStatus> {
        let map = self.plans.read().unwrap();
        map.get(plan_id).map(|r| r.status.clone())
    }
}
