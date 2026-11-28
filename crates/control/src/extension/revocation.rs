//! Security Intelligence, Key Revocation, and Extension Quarantine (P18.13).

use kernel::extension::{ExtensionError, ExtensionId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Revocation record with monotonically increasing sequence for distributed propagation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevocationRecord {
    pub sequence_id: u64,
    pub target_id: String, // extension_id or publisher_id or key_id
    pub reason: String,
    pub revoked_at_epoch_s: u64,
}

/// Coordinator tracking revocation lists and emergency quarantine.
pub struct ExtensionRevocationCoordinator {
    current_sequence: u64,
    quarantined_extensions: HashSet<ExtensionId>,
    revocation_log: HashMap<String, RevocationRecord>,
}

impl ExtensionRevocationCoordinator {
    pub fn new() -> Self {
        Self {
            current_sequence: 0,
            quarantined_extensions: HashSet::new(),
            revocation_log: HashMap::new(),
        }
    }

    /// Place an extension into emergency quarantine immediately.
    pub fn quarantine_extension(&mut self, id: ExtensionId, reason: impl Into<String>) {
        self.current_sequence += 1;
        self.quarantined_extensions.insert(id.clone());
        self.revocation_log.insert(
            id.to_string(),
            RevocationRecord {
                sequence_id: self.current_sequence,
                target_id: id.to_string(),
                reason: reason.into(),
                revoked_at_epoch_s: 0,
            },
        );
    }

    /// Check if an extension is permitted to execute or is currently quarantined.
    pub fn verify_execution_eligibility(&self, id: &ExtensionId) -> Result<(), ExtensionError> {
        if self.quarantined_extensions.contains(id) {
            return Err(ExtensionError::Quarantined(format!(
                "Extension '{}' is under active emergency quarantine",
                id
            )));
        }
        Ok(())
    }

    pub fn sequence_id(&self) -> u64 {
        self.current_sequence
    }
}

impl Default for ExtensionRevocationCoordinator {
    fn default() -> Self {
        Self::new()
    }
}
