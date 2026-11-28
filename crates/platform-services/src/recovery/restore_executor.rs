//! Recovery and disaster recovery drill execution (P10.9).

use crate::recovery::backup_manifest::BackupManifest;
use crate::recovery::error::RecoveryError;
use crate::recovery::restore_planner::{RecoveryPlan, RestorePhase, RestoreType};
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Result of executing a recovery plan or drill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreExecutionResult {
    pub plan_id: Uuid,
    pub elapsed_duration: Duration,
    pub rto_target_seconds: u32,
    pub rto_achieved: bool,
    pub restored_bytes: u64,
    pub phases_completed: Vec<RestorePhase>,
}

/// Simulated data payload representing actual component contents for a drill.
pub struct DrillComponentData {
    pub component_type: crate::recovery::backup_manifest::BackupComponentType,
    pub data: Vec<u8>,
    pub touched_tenant: Option<TenantId>,
}

/// Point-in-time recovery and disaster recovery verification drill.
pub struct PointInTimeRecoveryDrill;

impl PointInTimeRecoveryDrill {
    /// Executes a point-in-time disaster recovery drill under strict multi-tenant fail-closed guarantees.
    pub fn execute_drill(
        mut plan: RecoveryPlan,
        manifest: &BackupManifest,
        component_data: &[DrillComponentData],
    ) -> Result<RestoreExecutionResult, RecoveryError> {
        let start_time = Instant::now();
        let mut phases_completed = Vec::new();
        let mut restored_bytes = 0u64;

        // 1. Preflight
        manifest.verify_manifest_integrity()?;
        phases_completed.push(plan.current_phase.clone());

        // 2. FreezeTarget
        plan.advance_to(RestorePhase::FreezeTarget)?;
        phases_completed.push(plan.current_phase.clone());

        // 3. RestoreData
        plan.advance_to(RestorePhase::RestoreData)?;

        // Map component data by component_type
        let data_map: HashMap<_, _> = component_data
            .iter()
            .map(|d| (&d.component_type, d))
            .collect();

        for component in &manifest.components {
            // Verify component existence in drill data
            let drill_data = data_map.get(&component.component_type).ok_or_else(|| {
                RecoveryError::ComponentNotFound {
                    component: format!("{}", component.component_type),
                }
            })?;

            // If tenant restore, verify tenant boundary isolation
            if let RestoreType::TenantRestore {
                target_tenant_id, ..
            } = &plan.restore_type
            {
                if let Some(touched) = &drill_data.touched_tenant {
                    if touched != target_tenant_id {
                        let err = RecoveryError::CrossTenantContamination {
                            detail: format!(
                                "Tenant restore for {target_tenant_id} attempted to restore data belonging to {touched}"
                            ),
                        };
                        let _ = plan.advance_to(RestorePhase::Failed {
                            reason: format!("{err}"),
                        });
                        return Err(err);
                    }
                }
            }

            restored_bytes += drill_data.data.len() as u64;
        }
        phases_completed.push(plan.current_phase.clone());

        // 4. VerifyIntegrity
        plan.advance_to(RestorePhase::VerifyIntegrity)?;
        for component in &manifest.components {
            let drill_data = data_map.get(&component.component_type).unwrap();
            manifest.verify_component_checksum(&component.component_type, &drill_data.data)?;
        }
        phases_completed.push(plan.current_phase.clone());

        // 5. ReplayLogs
        plan.advance_to(RestorePhase::ReplayLogs)?;
        phases_completed.push(plan.current_phase.clone());

        // 6. Unfreeze
        plan.advance_to(RestorePhase::Unfreeze)?;
        phases_completed.push(plan.current_phase.clone());

        // 7. Completed
        plan.advance_to(RestorePhase::Completed)?;
        phases_completed.push(plan.current_phase.clone());

        let elapsed = start_time.elapsed();
        let rto_achieved = elapsed.as_secs() <= manifest.policy.rto_target_seconds as u64;

        Ok(RestoreExecutionResult {
            plan_id: plan.plan_id,
            elapsed_duration: elapsed,
            rto_target_seconds: manifest.policy.rto_target_seconds,
            rto_achieved,
            restored_bytes,
            phases_completed,
        })
    }
}
