use kernel::version::SemanticVersion;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionCompatibilityRule {
    pub min_supported_version: SemanticVersion,
    pub max_supported_version: SemanticVersion,
    pub allows_downgrade: bool,
}

pub struct VersionMatrix;

impl VersionMatrix {
    pub fn is_compatible(candidate: &SemanticVersion, rule: &VersionCompatibilityRule) -> bool {
        candidate.major == rule.min_supported_version.major
            && candidate.minor >= rule.min_supported_version.minor
    }
}
