//! Typed Action Registry and monotonic revision CAS execution for Kelson MVVC (Area 2).
//!
//! Enforces:
//! 1. Typed action registration: Only explicitly declared actions for a view model can be invoked.
//! 2. Per-action authorization: Evaluates required capabilities / roles before execution.
//! 3. Monotonic revision CAS: Incoming actions must match the session's exact current revision.
//!    Stale actions (from concurrent browser tabs or delayed networks) are rejected immediately.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::engine::ViewError;
use crate::live_wire::{state_diff, DiffEntry};

pub const ACTION_UNREGISTERED: &str = "ACTION-UNREGISTERED";
pub const ACTION_UNAUTHORIZED: &str = "ACTION-UNAUTHORIZED";
pub const ACTION_STALE_REVISION: &str = "ACTION-STALE-REVISION";
pub const ACTION_EXECUTION_FAILED: &str = "ACTION-EXECUTION-FAILED";

/// Incoming reactive action payload from client transport (WebSocket or HTTP POST).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MvvcAction {
    pub action_id: String,
    pub view_model: String,
    pub action_name: String,
    pub payload: Value,
    pub expected_revision: u64,
}

/// Result of an action execution containing new revision, diff, and optional response data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MvvcActionResult {
    pub action_id: String,
    pub previous_revision: u64,
    pub new_revision: u64,
    pub diff: Vec<DiffEntry>,
    pub response: Value,
}

pub type ActionHandlerFn = Arc<
    dyn Fn(&mut Value, &Value) -> Result<Value, ViewError> + Send + Sync + 'static,
>;

/// Registration entry for a typed action.
#[derive(Clone)]
pub struct ActionSpec {
    pub name: String,
    pub required_capability: Option<String>,
    pub handler: ActionHandlerFn,
}

/// Central registry of authorized, typed ViewModel actions.
#[derive(Default, Clone)]
pub struct ActionRegistry {
    /// Maps "view_model:action_name" -> ActionSpec
    actions: HashMap<String, ActionSpec>,
}

impl ActionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a typed action on a ViewModel with an optional required capability.
    pub fn register<F>(
        &mut self,
        view_model: &str,
        action_name: &str,
        required_capability: Option<&str>,
        handler: F,
    ) where
        F: Fn(&mut Value, &Value) -> Result<Value, ViewError> + Send + Sync + 'static,
    {
        let key = format!("{}:{}", view_model, action_name);
        self.actions.insert(
            key,
            ActionSpec {
                name: action_name.to_string(),
                required_capability: required_capability.map(str::to_string),
                handler: Arc::new(handler),
            },
        );
    }

    /// Lookup an action specification.
    pub fn get(&self, view_model: &str, action_name: &str) -> Option<&ActionSpec> {
        let key = format!("{}:{}", view_model, action_name);
        self.actions.get(&key)
    }

    /// Validates authorization and executes an action against a serialised state Value.
    pub fn dispatch(
        &self,
        action: &MvvcAction,
        current_revision: u64,
        state: &mut Value,
        capabilities: &BTreeSet<String>,
    ) -> Result<MvvcActionResult, ViewError> {
        // 1. Revision CAS check
        if action.expected_revision != current_revision {
            return Err(ViewError::new(
                ACTION_STALE_REVISION,
                format!(
                    "Stale action: expected revision {}, current revision is {}",
                    action.expected_revision, current_revision
                ),
            ));
        }

        // 2. Action registration check
        let spec = self
            .get(&action.view_model, &action.action_name)
            .ok_or_else(|| {
                ViewError::new(
                    ACTION_UNREGISTERED,
                    format!(
                        "Action '{}' is not registered on ViewModel '{}'",
                        action.action_name, action.view_model
                    ),
                )
            })?;

        // 3. Per-action capability / authorization check
        if let Some(required) = &spec.required_capability {
            if !capabilities.contains(required) {
                return Err(ViewError::new(
                    ACTION_UNAUTHORIZED,
                    format!(
                        "Caller missing required capability '{required}' for action '{}'",
                        action.action_name
                    ),
                ));
            }
        }

        // 4. Capture before state for diff calculation
        let before = state.clone();

        // 5. Execute typed handler
        let response = (spec.handler)(state, &action.payload)?;

        // 6. Compute minimal wire diff
        let diff = state_diff(&before, state);

        Ok(MvvcActionResult {
            action_id: action.action_id.clone(),
            previous_revision: current_revision,
            new_revision: current_revision + 1,
            diff,
            response,
        })
    }
}
