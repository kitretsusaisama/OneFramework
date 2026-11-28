//! Recovery and restore planner with strict multi-tenant boundary checks (P10.9).

use crate::recovery::backup_manifest::{BackupManifest, BackupManifestId, BackupScope};
use crate::recovery::error::RecoveryError;
use kernel::identity::{EnvironmentId, OrganizationId, TenantId};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;
use uuid::Uuid;

/// Target scope of a recovery operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestoreType {
    OrganizationRestore {
        target_organization_id: OrganizationId,
        target_environment_id: EnvironmentId,
    },
    TenantRestore {
        target_tenant_id: TenantId,
        isolation_fence: bool,
    },
}

/// Ordered sequence of recovery execution phases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestorePhase {
    Preflight,
    FreezeTarget,
    RestoreData,
    VerifyIntegrity,
    ReplayLogs,
    Unfreeze,
    Completed,
    Failed { reason: String },
}

/// An immutable plan for executing disaster recovery or point-in-time restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryPlan {
    pub plan_id: Uuid,
    pub manifest_id: BackupManifestId,
    pub restore_type: RestoreType,
    pub point_in_time: Option<SystemTime>,
    pub current_phase: RestorePhase,
    pub enforce_isolation_boundary: bool,
    pub created_at: SystemTime,
}

impl RecoveryPlan {
    /// Advances the recovery phase validating monotonic transition order.
    pub fn advance_to(&mut self, next_phase: RestorePhase) -> Result<(), RecoveryError> {
        let valid = match (&self.current_phase, &next_phase) {
            (RestorePhase::Preflight, RestorePhase::FreezeTarget) => true,
            (RestorePhase::FreezeTarget, RestorePhase::RestoreData) => true,
            (RestorePhase::RestoreData, RestorePhase::VerifyIntegrity) => true,
            (RestorePhase::VerifyIntegrity, RestorePhase::ReplayLogs) => true,
            (RestorePhase::ReplayLogs, RestorePhase::Unfreeze) => true,
            (RestorePhase::Unfreeze, RestorePhase::Completed) => true,
            (_, RestorePhase::Failed { .. }) => true,
            _ => false,
        };

        if !valid {
            return Err(RecoveryError::InvalidStateTransition {
                from: format!("{:?}", self.current_phase),
                to: format!("{:?}", next_phase),
            });
        }

        self.current_phase = next_phase;
        Ok(())
    }
}

/// Planner for enterprise recovery operations.
pub struct RecoveryPlanner;

impl RecoveryPlanner {
    /// Plans a full organization restoration from an organization-scoped backup.
    pub fn plan_organization_restore(
        manifest: &BackupManifest,
        target_org: OrganizationId,
        target_env: EnvironmentId,
        point_in_time: Option<SystemTime>,
        now: SystemTime,
    ) -> Result<RecoveryPlan, RecoveryError> {
        if manifest.is_expired(now) {
            return Err(RecoveryError::BackupExpired {
                manifest_id: manifest.manifest_id.to_string(),
                expired_at: format!("{:?}", manifest.expires_at),
            });
        }

        manifest.verify_manifest_integrity()?;

        match &manifest.scope {
            BackupScope::Organization {
                organization_id, ..
            } => {
                if organization_id != &target_org {
                    return Err(RecoveryError::IncompatibleRestoreScope {
                        reason: format!(
                            "Manifest organization {organization_id} does not match target organization {target_org}"
                        ),
                    });
                }
            }
            BackupScope::Tenant { .. } => {
                return Err(RecoveryError::IncompatibleRestoreScope {
                    reason:
                        "Cannot perform organization restore from a tenant-scoped backup manifest"
                            .to_string(),
                });
            }
        }

        Ok(RecoveryPlan {
            plan_id: Uuid::now_v7(),
            manifest_id: manifest.manifest_id,
            restore_type: RestoreType::OrganizationRestore {
                target_organization_id: target_org,
                target_environment_id: target_env,
            },
            point_in_time,
            current_phase: RestorePhase::Preflight,
            enforce_isolation_boundary: true,
            created_at: now,
        })
    }

    /// Plans a single-tenant restoration, enforcing fail-closed tenant isolation.
    pub fn plan_tenant_restore(
        manifest: &BackupManifest,
        target_tenant: TenantId,
        point_in_time: Option<SystemTime>,
        now: SystemTime,
    ) -> Result<RecoveryPlan, RecoveryError> {
        if manifest.is_expired(now) {
            return Err(RecoveryError::BackupExpired {
                manifest_id: manifest.manifest_id.to_string(),
                expired_at: format!("{:?}", manifest.expires_at),
            });
        }

        manifest.verify_manifest_integrity()?;

        match &manifest.scope {
            BackupScope::Tenant { tenant_id, .. } => {
                if tenant_id != &target_tenant {
                    return Err(RecoveryError::TenantBoundaryViolation {
                        manifest_tenant: tenant_id.to_string(),
                        target_tenant: target_tenant.to_string(),
                    });
                }
            }
            BackupScope::Organization { .. } => {
                // An org backup can be used to restore a single tenant IF the tenant partition exists
                let has_tenant_partition = manifest.components.iter().any(|c| {
                    matches!(&c.component_type, crate::recovery::backup_manifest::BackupComponentType::TenantPartition { tenant_id } if tenant_id == &target_tenant)
                });

                if !has_tenant_partition {
                    return Err(RecoveryError::IncompatibleRestoreScope {
                        reason: format!(
                            "Organization backup manifest does not contain partition for tenant {target_tenant}"
                        ),
                    });
                }
            }
        }

        Ok(RecoveryPlan {
            plan_id: Uuid::now_v7(),
            manifest_id: manifest.manifest_id,
            restore_type: RestoreType::TenantRestore {
                target_tenant_id: target_tenant,
                isolation_fence: true,
            },
            point_in_time,
            current_phase: RestorePhase::Preflight,
            enforce_isolation_boundary: true,
            created_at: now,
        })
    }
}
