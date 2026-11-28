//! P9b.4: PR-first upgrade planner (`MNC-P9b-3`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const UPGRADE_HONESTY_DISCLAIMER: &str =
    "Upgrade analysis uses declared delta graphs and advisories and must not claim all breaking changes detected.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeChange {
    pub file: String,
    pub reason: String,
    pub confidence: String,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradePlan {
    pub schema: String,
    pub from_version: String,
    pub to_version: String,
    pub honesty_notice: String,
    pub declared_changes: Vec<UpgradeChange>,
    pub advisory_refs: Vec<String>,
    pub pr_created: bool,
}

pub fn plan_upgrade(
    from_version: impl Into<String>,
    to_version: impl Into<String>,
    declared_changes: Vec<UpgradeChange>,
    advisory_refs: Vec<String>,
) -> UpgradePlan {
    UpgradePlan {
        schema: "keel.upgrade-plan/1".to_string(),
        from_version: from_version.into(),
        to_version: to_version.into(),
        honesty_notice: UPGRADE_HONESTY_DISCLAIMER.to_string(),
        declared_changes,
        advisory_refs,
        pr_created: false,
    }
}

/// Enforce `MNC-P9b-3`: upgrade automation may never edit files outside `plan.declared_changes`.
pub fn validate_edit_set(plan: &UpgradePlan, attempted_files: &[String]) -> Result<(), String> {
    let allowed: BTreeSet<&str> = plan
        .declared_changes
        .iter()
        .map(|c| c.file.as_str())
        .collect();
    for f in attempted_files {
        if !allowed.contains(f.as_str()) {
            return Err(format!(
                "MNC-P9b-3 refusal: attempted edit to {f:?} outside UpgradePlan declared_changes"
            ));
        }
    }
    Ok(())
}

