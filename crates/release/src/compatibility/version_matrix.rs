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
    /// True if `candidate` falls inside the rule's supported window.
    ///
    /// Both bounds are enforced. An earlier form checked only the lower bound
    /// and the major, which let a candidate above `max_supported_version`
    /// advertise compatibility — a release could then claim a level never
    /// tested against its declared ceiling (RF17 acceptance).
    pub fn is_compatible(candidate: &SemanticVersion, rule: &VersionCompatibilityRule) -> bool {
        candidate.major == rule.min_supported_version.major
            && candidate.minor >= rule.min_supported_version.minor
            && candidate <= &rule.max_supported_version
    }
}
