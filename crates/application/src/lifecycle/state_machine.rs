//! Application Lifecycle State Machine and Transactional Boot Progression (Phase 9 P9.2).
//!
//! Provides deterministic state transitions, transition validation, and
//! transactional lifecycle orchestration with compensating rollback on partial boot failures.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

use kernel::error::AppError;
use serde::{Deserialize, Serialize};

/// High-level application lifecycle states (P9.2 §7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApplicationState {
    /// Newly constructed application instance before configuration starts.
    Created = 0,
    /// Loading configuration, environment overlays, and setting parameters.
    Configuring = 1,
    /// Validating configuration, dependencies, and capability requirements.
    Validating = 2,
    /// Initializing service providers, opening connection pools, and building graphs.
    Booting = 3,
    /// Fully initialized, healthy, and ready to serve live traffic.
    Ready = 4,
    /// Actively draining in-flight requests; no new incoming requests accepted.
    Draining = 5,
    /// Terminating background workers, unmounting listeners, and closing connections.
    Stopping = 6,
    /// Completely stopped; all resources surrendered. Terminal healthy state.
    Stopped = 7,
    /// Boot or runtime lifecycle failure occurred.
    Failed = 8,
}

impl fmt::Display for ApplicationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created => write!(f, "CREATED"),
            Self::Configuring => write!(f, "CONFIGURING"),
            Self::Validating => write!(f, "VALIDATING"),
            Self::Booting => write!(f, "BOOTING"),
            Self::Ready => write!(f, "READY"),
            Self::Draining => write!(f, "DRAINING"),
            Self::Stopping => write!(f, "STOPPING"),
            Self::Stopped => write!(f, "STOPPED"),
            Self::Failed => write!(f, "FAILED"),
        }
    }
}

/// Structured error representing an invalid or illegal lifecycle transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("Invalid lifecycle transition from {from} to {to}: {reason}")]
pub struct LifecycleTransitionError {
    pub from: ApplicationState,
    pub to: ApplicationState,
    pub reason: String,
}

impl LifecycleTransitionError {
    pub fn new(from: ApplicationState, to: ApplicationState, reason: impl Into<String>) -> Self {
        Self {
            from,
            to,
            reason: reason.into(),
        }
    }
}

impl From<LifecycleTransitionError> for AppError {
    fn from(err: LifecycleTransitionError) -> Self {
        AppError::internal(err.to_string())
    }
}

/// Validates whether a state transition from `current` to `target` is permitted.
pub fn validate_transition(
    current: ApplicationState,
    target: ApplicationState,
) -> Result<(), LifecycleTransitionError> {
    let permitted = match (current, target) {
        (ApplicationState::Created, ApplicationState::Configuring) => true,
        (ApplicationState::Created, ApplicationState::Failed) => true,

        (ApplicationState::Configuring, ApplicationState::Validating) => true,
        (ApplicationState::Configuring, ApplicationState::Failed) => true,

        (ApplicationState::Validating, ApplicationState::Booting) => true,
        (ApplicationState::Validating, ApplicationState::Failed) => true,

        (ApplicationState::Booting, ApplicationState::Ready) => true,
        (ApplicationState::Booting, ApplicationState::Failed) => true,

        (ApplicationState::Ready, ApplicationState::Draining) => true,
        (ApplicationState::Ready, ApplicationState::Stopping) => true,
        (ApplicationState::Ready, ApplicationState::Failed) => true,

        (ApplicationState::Draining, ApplicationState::Stopping) => true,
        (ApplicationState::Draining, ApplicationState::Failed) => true,

        (ApplicationState::Stopping, ApplicationState::Stopped) => true,
        (ApplicationState::Stopping, ApplicationState::Failed) => true,

        (ApplicationState::Failed, ApplicationState::Stopping) => true,
        (ApplicationState::Failed, ApplicationState::Stopped) => true,

        // No transitions permitted out of Stopped
        (ApplicationState::Stopped, _) => false,

        // Disallow self-transitions
        (a, b) if a == b => false,

        // Disallow skipping states
        _ => false,
    };

    if permitted {
        Ok(())
    } else {
        Err(LifecycleTransitionError::new(
            current,
            target,
            format!("Transition from {current} to {target} violates lifecycle invariants"),
        ))
    }
}

/// Core application lifecycle contracts (P9.2 §7.4).
pub trait ApplicationLifecycle: Send + Sync {
    /// Configure environment variables, settings, and provider declarations.
    fn configure(&mut self) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Validate configuration integrity, service dependencies, and license/policy requirements.
    fn validate(&self) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Execute transactional initialization across all registered service providers.
    fn boot(&mut self) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Signal that application initialization has completed and readiness probes pass.
    fn ready(&self) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Stop accepting new work and allow in-flight requests/jobs to complete within grace period.
    fn drain(&mut self) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Terminate underlying listeners, close connection pools, and release all resources.
    fn shutdown(&mut self) -> impl std::future::Future<Output = Result<(), AppError>> + Send;
}

/// Compensating cleanup action registered during transactional boot.
pub type Compensator = Box<
    dyn FnOnce() -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<(), AppError>> + Send>,
        > + Send,
>;

/// Transactional coordinator for managing application boot and compensating rollback.
pub struct TransactionalBootCoordinator {
    current_state: Arc<RwLock<ApplicationState>>,
    compensators: Vec<Compensator>,
    boot_step_counter: AtomicUsize,
}

impl Default for TransactionalBootCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl TransactionalBootCoordinator {
    pub fn new() -> Self {
        Self {
            current_state: Arc::new(RwLock::new(ApplicationState::Created)),
            compensators: Vec::new(),
            boot_step_counter: AtomicUsize::new(0),
        }
    }

    /// Read the current application state.
    pub async fn state(&self) -> ApplicationState {
        *self.current_state.read().await
    }

    /// Attempt an atomic transition to `target` state.
    pub async fn transition_to(&self, target: ApplicationState) -> Result<(), AppError> {
        let mut state_guard = self.current_state.write().await;
        validate_transition(*state_guard, target)?;
        *state_guard = target;
        Ok(())
    }

    /// Register a compensating rollback closure to be executed in reverse order if boot fails.
    pub fn register_compensator(&mut self, compensator: Compensator) {
        self.compensators.push(compensator);
    }

    /// Increment step counter for traceability.
    pub fn record_step(&self) -> usize {
        self.boot_step_counter.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Execute compensating rollback in LIFO order upon boot failure.
    ///
    /// Ensures that any error during compensation is logged without concealing the original root error.
    pub async fn rollback_on_failure(&mut self, original_error: AppError) -> AppError {
        let mut state_guard = self.current_state.write().await;
        *state_guard = ApplicationState::Failed;

        let mut compensation_errors = Vec::new();
        while let Some(compensator) = self.compensators.pop() {
            if let Err(comp_err) = compensator().await {
                compensation_errors.push(comp_err);
            }
        }

        if compensation_errors.is_empty() {
            original_error
        } else {
            let combined_msg = format!(
                "{} (Compensating rollback encountered {} additional error(s): {})",
                original_error.message,
                compensation_errors.len(),
                compensation_errors
                    .into_iter()
                    .map(|e| e.message)
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            AppError::internal(combined_msg)
        }
    }
}
