//! Enterprise compatibility graph and multi-dimensional contract evolution engine (P15.5).

use super::schema_compatibility::{
    CompatibilityMode, SchemaCompatibilityChecker, SchemaDefinition,
};
use super::version_matrix::VersionCompatibilityRule;
use kernel::version::SemanticVersion;
use serde::{Deserialize, Serialize};

/// High-fidelity decision outcome of release compatibility evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilityStatus {
    /// Fully compatible across binary, API, and storage contracts.
    FullyCompatible { evidence: String },
    /// Compatible provided an expand migration is executed prior to runtime activation.
    CompatibleWithMigration {
        migration_version: String,
        evidence: String,
    },
    /// Incompatible breaking change requiring coordinated downtime or manual major migration.
    BreakingChange {
        reason: String,
        required_major_upgrade: bool,
    },
    /// Promotion strictly blocked due to known security advisory or revoked baseline.
    SecurityBlocked {
        reason: String,
        advisory_id: Option<String>,
    },
}

/// Known security advisory or vulnerability block entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityAdvisoryBlock {
    pub advisory_id: String,
    pub affected_version: SemanticVersion,
    pub reason: String,
}

/// Evaluator across version constraints, database schemas, and security advisories.
pub struct CompatibilityEngine;

impl CompatibilityEngine {
    /// Evaluates a candidate release version and schema against active environment constraints.
    pub fn evaluate(
        candidate_version: &SemanticVersion,
        active_version: &SemanticVersion,
        rule: &VersionCompatibilityRule,
        candidate_schema: Option<&SchemaDefinition>,
        active_schema: Option<&SchemaDefinition>,
        active_security_blocks: &[SecurityAdvisoryBlock],
    ) -> CompatibilityStatus {
        // 1. Security check: is candidate version blocked by an active security advisory?
        for block in active_security_blocks {
            if block.affected_version == *candidate_version {
                return CompatibilityStatus::SecurityBlocked {
                    reason: block.reason.clone(),
                    advisory_id: Some(block.advisory_id.clone()),
                };
            }
        }

        // 2. Semantic version compatibility
        if candidate_version.major != rule.min_supported_version.major {
            return CompatibilityStatus::BreakingChange {
                reason: format!(
                    "Major version boundary crossing: candidate major {} != supported major {}",
                    candidate_version.major, rule.min_supported_version.major
                ),
                required_major_upgrade: true,
            };
        }

        if candidate_version.minor < rule.min_supported_version.minor {
            return CompatibilityStatus::BreakingChange {
                reason: format!(
                    "Candidate minor version {} is below minimum supported {}",
                    candidate_version.minor, rule.min_supported_version.minor
                ),
                required_major_upgrade: false,
            };
        }

        // Ceiling check. The rule declares a maximum supported version; a
        // candidate above it was never qualified against this deployment, and
        // advertising compatibility would claim a level that was not tested
        // (RF17 acceptance). This mirrors `VersionMatrix::is_compatible`.
        if candidate_version > &rule.max_supported_version {
            return CompatibilityStatus::BreakingChange {
                reason: format!(
                    "Candidate {} is above the maximum supported {}",
                    candidate_version, rule.max_supported_version
                ),
                required_major_upgrade: false,
            };
        }

        // Downgrade protection: candidate version < active version
        if !rule.allows_downgrade && candidate_version < active_version {
            return CompatibilityStatus::BreakingChange {
                reason: format!(
                    "Downgrades not allowed: candidate {} < active {}",
                    candidate_version, active_version
                ),
                required_major_upgrade: false,
            };
        }

        // 3. Schema compatibility evaluation
        if let (Some(cand_s), Some(act_s)) = (candidate_schema, active_schema) {
            // Check backward compatibility
            let is_backward_compat =
                SchemaCompatibilityChecker::check(act_s, cand_s, CompatibilityMode::Backward);
            if !is_backward_compat {
                return CompatibilityStatus::BreakingChange {
                    reason: format!(
                        "Database schema in candidate (v{}) removes active fields required by v{}",
                        cand_s.version, act_s.version
                    ),
                    required_major_upgrade: false,
                };
            }

            if cand_s.version > act_s.version {
                return CompatibilityStatus::CompatibleWithMigration {
                    migration_version: format!("v{}", cand_s.version),
                    evidence: format!(
                        "Candidate schema v{} safely extends active schema v{} with {} new fields",
                        cand_s.version,
                        act_s.version,
                        cand_s.fields.len().saturating_sub(act_s.fields.len())
                    ),
                };
            }
        }

        CompatibilityStatus::FullyCompatible {
            evidence: format!(
                "Candidate {} satisfies all version and schema constraints against active {}",
                candidate_version, active_version
            ),
        }
    }
}
