//! Data Sovereignty, Regional Residency, and Default-Deny Security (P17.14).

use kernel::data::DataError;
use kernel::infra::Jurisdiction;
use serde::{Deserialize, Serialize};

/// Policy governing data residency and cross-border data transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSovereigntyPolicy {
    pub dataset_name: String,
    pub primary_jurisdiction: Jurisdiction,
    pub allow_cross_border_analytics: bool,
    pub require_spill_encryption: bool,
}

/// Governor enforcing geographical residency and spill security rules.
pub struct DataSovereigntyGovernor {
    policies: Vec<DataSovereigntyPolicy>,
}

impl DataSovereigntyGovernor {
    pub fn new() -> Self {
        Self {
            policies: Vec::new(),
        }
    }

    pub fn add_policy(&mut self, policy: DataSovereigntyPolicy) {
        self.policies.push(policy);
    }

    /// Evaluates if data stored in `source_jurisdiction` can be processed or transferred to `target_jurisdiction`.
    /// Default-Deny rule applies if jurisdictions do not match and cross-border analytics is disabled.
    pub fn validate_data_transfer(
        &self,
        dataset: &str,
        target_jurisdiction: &Jurisdiction,
    ) -> Result<(), DataError> {
        if let Some(policy) = self.policies.iter().find(|p| p.dataset_name == dataset) {
            if &policy.primary_jurisdiction != target_jurisdiction
                && !policy.allow_cross_border_analytics
            {
                return Err(DataError::SovereigntyViolation(format!(
                    "Cross-border transfer rejected for '{}': Primary jurisdiction is {:?}, target is {:?}",
                    dataset, policy.primary_jurisdiction, target_jurisdiction
                )));
            }
        }
        Ok(())
    }

    /// Verifies if spill-file encryption is required for intermediate query stages.
    pub fn requires_spill_encryption(&self, dataset: &str) -> bool {
        self.policies
            .iter()
            .find(|p| p.dataset_name == dataset)
            .map(|p| p.require_spill_encryption)
            .unwrap_or(true) // Default to true for secure posture
    }
}

impl Default for DataSovereigntyGovernor {
    fn default() -> Self {
        Self::new()
    }
}
