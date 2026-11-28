//! Durable Extension Lifecycle State Machine (P18.9).

use kernel::extension::{ExtensionError, ExtensionId, ExtensionLifecycleState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Lifecycle transition record capturing historical state mutations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleRecord {
    pub extension_id: ExtensionId,
    pub previous_state: ExtensionLifecycleState,
    pub current_state: ExtensionLifecycleState,
    pub reason: String,
    pub timestamp_epoch_s: u64,
}

/// Durable coordinator governing extension lifecycle transitions.
pub struct ExtensionLifecycleManager {
    states: HashMap<ExtensionId, ExtensionLifecycleState>,
    history: Vec<LifecycleRecord>,
}

impl ExtensionLifecycleManager {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
            history: Vec::new(),
        }
    }

    pub fn get_state(&self, id: &ExtensionId) -> ExtensionLifecycleState {
        self.states
            .get(id)
            .copied()
            .unwrap_or(ExtensionLifecycleState::Draft)
    }

    /// Transition an extension to a target lifecycle state following strict transition rules.
    pub fn transition(
        &mut self,
        id: &ExtensionId,
        target: ExtensionLifecycleState,
        reason: impl Into<String>,
    ) -> Result<(), ExtensionError> {
        let current = self.get_state(id);

        let allowed = match (current, target) {
            (ExtensionLifecycleState::Draft, ExtensionLifecycleState::Staged) => true,
            (ExtensionLifecycleState::Staged, ExtensionLifecycleState::Installed) => true,
            (ExtensionLifecycleState::Installed, ExtensionLifecycleState::Activated) => true,
            (ExtensionLifecycleState::Activated, ExtensionLifecycleState::Suspended) => true,
            (ExtensionLifecycleState::Suspended, ExtensionLifecycleState::Activated) => true,
            (
                ExtensionLifecycleState::Activated
                | ExtensionLifecycleState::Suspended
                | ExtensionLifecycleState::Installed,
                ExtensionLifecycleState::Quarantined,
            ) => true,
            (ExtensionLifecycleState::Quarantined, ExtensionLifecycleState::Revoked) => true,
            (ExtensionLifecycleState::Quarantined, ExtensionLifecycleState::Suspended) => true, // unquarantine after review
            (
                ExtensionLifecycleState::Activated | ExtensionLifecycleState::Suspended,
                ExtensionLifecycleState::Retired,
            ) => true,
            (ExtensionLifecycleState::Revoked, ExtensionLifecycleState::Retired) => true,
            _ => false,
        };

        if !allowed {
            return Err(ExtensionError::InvalidStateTransition {
                from: format!("{:?}", current),
                to: format!("{:?}", target),
            });
        }

        self.states.insert(id.clone(), target);
        self.history.push(LifecycleRecord {
            extension_id: id.clone(),
            previous_state: current,
            current_state: target,
            reason: reason.into(),
            timestamp_epoch_s: 0,
        });

        Ok(())
    }
}

impl Default for ExtensionLifecycleManager {
    fn default() -> Self {
        Self::new()
    }
}
