use kernel::version::SemanticVersion;

#[derive(Debug, Clone)]
pub struct MigrationStep {
    pub from_version: SemanticVersion,
    pub to_version: SemanticVersion,
    pub script_name: String,
    pub is_reversible: bool,
}

pub struct MigrationChecker;

impl MigrationChecker {
    pub fn is_continuous_path(
        current: &SemanticVersion,
        target: &SemanticVersion,
        steps: &[MigrationStep],
    ) -> bool {
        let mut curr = *current;
        while curr < *target {
            if let Some(next_step) = steps.iter().find(|s| s.from_version == curr) {
                curr = next_step.to_version;
            } else {
                return false;
            }
        }
        curr == *target
    }
}
