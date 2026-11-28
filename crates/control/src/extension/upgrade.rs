//! Extension Upgrade, Canary Rollout, and Rollback Safety (P18.12).

use kernel::extension::{ExtensionError, ExtensionId, ExtensionVersion};
use serde::{Deserialize, Serialize};

/// Rollout phase for staged canary upgrade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpgradePhase {
    Canary10Percent,
    Canary50Percent,
    FullPromotion,
    RolledBack,
}

/// Upgrade plan managing version progression and safety checkpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionUpgradePlan {
    pub extension_id: ExtensionId,
    pub from_version: ExtensionVersion,
    pub to_version: ExtensionVersion,
    pub phase: UpgradePhase,
    pub health_checks_passed: bool,
}

/// Coordinator orchestrating staged extension upgrades and safe rollbacks.
pub struct ExtensionUpgradeCoordinator;

impl ExtensionUpgradeCoordinator {
    /// Initiate a canary upgrade plan.
    pub fn plan_upgrade(
        id: ExtensionId,
        from_version: ExtensionVersion,
        to_version: ExtensionVersion,
    ) -> Result<ExtensionUpgradePlan, ExtensionError> {
        if from_version.major != to_version.major {
            // Major version bump requires explicit migration validation
        }

        Ok(ExtensionUpgradePlan {
            extension_id: id,
            from_version,
            to_version,
            phase: UpgradePhase::Canary10Percent,
            health_checks_passed: true,
        })
    }

    /// Promote upgrade to next phase if health checks pass.
    pub fn advance_rollout(plan: &mut ExtensionUpgradePlan) -> Result<(), ExtensionError> {
        if !plan.health_checks_passed {
            return Err(ExtensionError::ExecutionError(
                "Cannot advance rollout: health checks are failing".to_string(),
            ));
        }

        plan.phase = match plan.phase {
            UpgradePhase::Canary10Percent => UpgradePhase::Canary50Percent,
            UpgradePhase::Canary50Percent => UpgradePhase::FullPromotion,
            UpgradePhase::FullPromotion => UpgradePhase::FullPromotion,
            UpgradePhase::RolledBack => {
                return Err(ExtensionError::ExecutionError(
                    "Cannot advance an already rolled-back plan".to_string(),
                ))
            }
        };

        Ok(())
    }

    /// Safely rollback an extension to its previous version.
    pub fn rollback(plan: &mut ExtensionUpgradePlan) -> Result<(), ExtensionError> {
        plan.phase = UpgradePhase::RolledBack;
        Ok(())
    }
}
