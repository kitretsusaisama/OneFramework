//! Explicit lifecycle transition validation for both lifecycle axes.

use super::state::AppState;
use super::state::LifecycleState;
use crate::error::AppError;

/// Validates a component (module/provider) state transition.
///
/// The forward path is `Discovered → Validated → Registered → Initialized →
/// Active`. From `Active` a component may degrade, begin draining, be disabled
/// directly, or fail. Every non-terminal state may reach `Failed`; no terminal
/// state may reach anything.
pub fn validate_transition(
    current: LifecycleState,
    target: LifecycleState,
) -> Result<(), AppError> {
    if current.can_transition_to(target) {
        Ok(())
    } else {
        Err(AppError::conflict(format!(
            "Illegal lifecycle transition from {current:?} to {target:?}"
        )))
    }
}

impl LifecycleState {
    /// Whether this component state permits the given target state.
    pub fn can_transition_to(self, target: Self) -> bool {
        use LifecycleState::*;
        // Every non-terminal state may fail. Stated once instead of repeated in
        // each arm so adding a state cannot silently forget the failure edge.
        if matches!(target, Failed) {
            return !self.is_terminal();
        }
        match (self, target) {
            // Boot progression.
            (Discovered, Validated) => true,
            (Validated, Registered) => true,
            (Registered, Initialized) => true,
            (Initialized, Active) => true,
            // Capability changes while serving.
            (Active, Degraded) => true,
            (Degraded, Active) => true,
            // Teardown. `Active → Stopped` is the no-work-to-drain shortcut;
            // `Draining → Stopped` is the drain-completed-without-provider-stop
            // shortcut both previously allowed elsewhere in the framework.
            (Active, Draining) => true,
            (Active, Stopped) => true,
            (Degraded, Draining) => true,
            (Draining, Stopping) => true,
            (Draining, Stopped) => true,
            (Stopping, Stopped) => true,
            // Explicit disablement: permitted while serving, refused mid-drain
            // (teardown is already owed to the drain path).
            (Active, Disabled) => true,
            (Degraded, Disabled) => true,
            _ => false,
        }
    }

    /// Transition to `target`, or a typed conflict describing the refusal.
    pub fn transition(self, target: Self) -> Result<Self, AppError> {
        validate_transition(self, target)?;
        Ok(target)
    }
}

/// Validates an application-instance state transition.
pub fn validate_app_transition(current: AppState, target: AppState) -> Result<(), AppError> {
    if current.can_transition_to(target) {
        Ok(())
    } else {
        Err(AppError::conflict(format!(
            "Illegal application state transition from {current:?} to {target:?}"
        )))
    }
}

impl AppState {
    /// Whether this application state permits the given target state.
    ///
    /// `Failed` is reachable from any pre-terminal state, `Cancelled` only from
    /// the states where initialization can still be aborted (before readiness is
    /// published) — a running application that is asked to stop is *stopping*,
    /// not cancelled, and reporting it as cancelled would misstate the outcome.
    pub fn can_transition_to(self, target: AppState) -> bool {
        use AppState::*;
        if matches!(target, Failed) {
            return !self.is_terminal();
        }
        if matches!(target, Cancelled) {
            return matches!(self, Created | Configured | Composed | Initializing);
        }
        match (self, target) {
            (Created, Configured) => true,
            (Configured, Composed) => true,
            (Composed, Initializing) => true,
            (Initializing, Ready) => true,
            (Ready, Draining) => true,
            (Draining, Stopping) => true,
            (Stopping, Stopped) => true,
            // A Ready application may be stopped without an observable drain
            // window (no in-flight work); the deadline path uses this edge.
            (Ready, Stopping) => true,
            _ => false,
        }
    }

    /// Transition to `target`, or a typed conflict describing the refusal.
    pub fn transition(self, target: Self) -> Result<Self, AppError> {
        validate_app_transition(self, target)?;
        Ok(target)
    }
}
