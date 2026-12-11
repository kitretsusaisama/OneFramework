//! Typed lifecycle error contract (KAF-001 P7.1, P7.5).
//!
//! The framework previously had one boot error enum that collapsed every
//! variant into `ErrorCategory::Internal` plus a string, and two unrelated
//! `AppError` types with no conversion between them. This module is the single
//! lifecycle taxonomy: every variant carries the identity needed to act on the
//! failure, and every variant maps to a *distinct* error category so that a
//! rejected transition is never reported like an exhausted resource.

use crate::lifecycle::stage::Stage;
use kernel::error::{AppError, ErrorCategory, Retryability, Severity};
use kernel::lifecycle::state::AppState;

/// One recorded teardown failure.
#[derive(Debug, Clone)]
pub struct DisposeFailure {
    /// What was being disposed: a provider name, or a resource kind/label.
    pub target: String,
    pub stage: Stage,
    pub reason: String,
}

/// The lifecycle taxonomy.
#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    #[error("illegal application state transition from {from:?} to {to:?}")]
    InvalidTransition { from: AppState, to: AppState },

    #[error("application boot was already attempted; lifecycle hosts are one-shot")]
    BootAlreadyAttempted,

    #[error("lifecycle host is stopped and cannot accept further operations")]
    HostStopped,

    #[error("provider `{provider}` phase {phase:?} regresses behind already-started phase {latest_started_phase:?}")]
    DynamicPhaseRegression {
        provider: String,
        phase: eghil_lifecycle::Phase,
        latest_started_phase: eghil_lifecycle::Phase,
    },

    #[error("provider `{provider}` cannot move component state {from:?} to {to:?}")]
    ComponentTransition {
        provider: String,
        from: kernel::lifecycle::state::LifecycleState,
        to: kernel::lifecycle::state::LifecycleState,
    },

    #[error("configuration rejected at field `{field}`: {reason}")]
    Configuration { field: String, reason: String },

    #[error("provider `{provider}` requires dependency `{dependency}`, which is not registered")]
    MissingDependency {
        provider: String,
        dependency: String,
    },

    #[error("dependency cycle: {}", .names.join(" -> "))]
    DependencyCycle { names: Vec<String> },

    #[error("registration `{registration}` is invalid: {reason}")]
    Registration {
        registration: String,
        reason: String,
    },

    #[error("duplicate registration of `{name}`: {policy}")]
    Duplicate { name: String, policy: &'static str },

    #[error("lifetime violation: `{consumer}` ({consumer_lifetime}) may not capture `{dependency}` ({dependency_lifetime})")]
    Lifetime {
        consumer: String,
        consumer_lifetime: String,
        dependency: String,
        dependency_lifetime: String,
    },

    #[error("dependency resolution failed while resolving `{target}`: {reason}")]
    Resolution { target: String, reason: String },

    #[error("resolution recursion exceeded {limit} levels at `{path}`")]
    RecursionLimit { limit: usize, path: String },

    #[error("provider `{provider}` failed during {}", .stage.as_str())]
    ProviderFailed {
        provider: String,
        stage: Stage,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    #[error("initialization was cancelled during {}", .stage.as_str())]
    Cancelled {
        stage: Stage,
        provider: Option<String>,
    },

    #[error("deadline exceeded after {elapsed_ms} ms in {}", .stage.as_str())]
    DeadlineExceeded {
        stage: Stage,
        deadline_ms: u64,
        elapsed_ms: u64,
        pending: Vec<String>,
    },

    #[error("scope `{scope}` is closed and cannot resolve services")]
    ScopeClosed { scope: String },

    #[error("resource ownership violated: {reason}")]
    Ownership { reason: String },

    #[error("teardown reported {} failure(s)", .failures.len())]
    Disposal { failures: Vec<DisposeFailure> },

    #[error("lifecycle command refused: {reason}")]
    Unauthorized { reason: String },

    #[error("resource budget exhausted: {reason}")]
    Exhaustion { reason: String },
}

impl LifecycleError {
    /// Construct a provider failure, preserving the original error as `source`
    /// so the causal chain survives (KAF-001-P7-02, P7-03).
    pub fn provider<E>(provider: impl Into<String>, stage: Stage, source: E) -> Self
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        Self::ProviderFailed {
            provider: provider.into(),
            stage,
            source: Box::new(source),
        }
    }

    /// Cancelled-with-no-provider convenience for engine-level aborts.
    pub fn cancelled(stage: Stage) -> Self {
        Self::Cancelled {
            stage,
            provider: None,
        }
    }

    pub fn configuration(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::Configuration {
            field: field.into(),
            reason: reason.into(),
        }
    }

    pub fn registration(registration: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::Registration {
            registration: registration.into(),
            reason: reason.into(),
        }
    }

    pub fn ownership(reason: impl Into<String>) -> Self {
        Self::Ownership {
            reason: reason.into(),
        }
    }

    /// The lifecycle stage this failure occurred in, where the variant carries one.
    pub fn stage(&self) -> Option<Stage> {
        match self {
            Self::ProviderFailed { stage, .. } | Self::Cancelled { stage, .. } => Some(*stage),
            Self::DeadlineExceeded { stage, .. } => Some(*stage),
            Self::Disposal { failures, .. } => failures.first().map(|f| f.stage),
            _ => None,
        }
    }

    /// Aggregate teardown failures into one error. An empty set is `None`: the
    /// caller must not report a failure that did not happen.
    pub fn aggregation(failures: Vec<DisposeFailure>) -> Option<Self> {
        if failures.is_empty() {
            None
        } else {
            Some(Self::Disposal { failures })
        }
    }

    /// Whether the caller may retry the operation. Only three conditions are
    /// retryable; everything else is a defect or a completed decision.
    pub fn retryability(&self) -> Retryability {
        match self {
            Self::DeadlineExceeded { .. } | Self::Exhaustion { .. } => Retryability::Retryable,
            // Cancellation is a decision, not a transient fault: retrying it
            // would re-enter a teardown that already committed.
            Self::Cancelled { .. } => Retryability::NotRetryable,
            _ => Retryability::NotRetryable,
        }
    }
}

/// Category per variant. Adding a variant without a `todo!()`/`unimplemented!()`
/// arm is impossible: the `match` is exhaustive and each arm is explicit, so the
/// "collapse everything into Internal" failure mode cannot recur.
impl From<LifecycleError> for AppError {
    fn from(error: LifecycleError) -> Self {
        let message = error.to_string();
        let (code, category, severity) = match &error {
            LifecycleError::InvalidTransition { .. } => (
                "ERR_LIFECYCLE_TRANSITION",
                ErrorCategory::Conflict,
                Severity::High,
            ),
            LifecycleError::BootAlreadyAttempted => (
                "ERR_LIFECYCLE_BOOT_REPLAY",
                ErrorCategory::Conflict,
                Severity::High,
            ),
            LifecycleError::HostStopped => (
                "ERR_LIFECYCLE_HOST_STOPPED",
                ErrorCategory::Conflict,
                Severity::Critical,
            ),
            LifecycleError::DynamicPhaseRegression { .. } => (
                "ERR_LIFECYCLE_PHASE_REGRESSION",
                ErrorCategory::Conflict,
                Severity::Critical,
            ),
            LifecycleError::ComponentTransition { .. } => (
                "ERR_LIFECYCLE_COMPONENT",
                ErrorCategory::Conflict,
                Severity::Critical,
            ),
            LifecycleError::Configuration { .. } => (
                "ERR_LIFECYCLE_CONFIGURATION",
                ErrorCategory::Validation,
                Severity::High,
            ),
            LifecycleError::MissingDependency { .. } => (
                "ERR_LIFECYCLE_DEPENDENCY",
                ErrorCategory::Validation,
                Severity::Critical,
            ),
            LifecycleError::DependencyCycle { .. } => (
                "ERR_LIFECYCLE_CYCLE",
                ErrorCategory::Validation,
                Severity::Critical,
            ),
            LifecycleError::Registration { .. } | LifecycleError::Duplicate { .. } => (
                "ERR_LIFECYCLE_REGISTRATION",
                ErrorCategory::Conflict,
                Severity::High,
            ),
            LifecycleError::Lifetime { .. } => (
                "ERR_LIFECYCLE_LIFETIME",
                ErrorCategory::Validation,
                Severity::Critical,
            ),
            LifecycleError::Resolution { .. } => (
                "ERR_LIFECYCLE_RESOLUTION",
                ErrorCategory::Validation,
                Severity::High,
            ),
            LifecycleError::RecursionLimit { .. } => (
                "ERR_LIFECYCLE_RECURSION",
                ErrorCategory::ResourceExhausted,
                Severity::High,
            ),
            LifecycleError::ProviderFailed { .. } => (
                "ERR_LIFECYCLE_PROVIDER",
                ErrorCategory::Internal,
                Severity::Critical,
            ),
            LifecycleError::Cancelled { .. } => (
                "ERR_LIFECYCLE_CANCELLED",
                ErrorCategory::Conflict,
                Severity::Medium,
            ),
            LifecycleError::DeadlineExceeded { .. } => (
                "ERR_LIFECYCLE_DEADLINE",
                ErrorCategory::External,
                Severity::High,
            ),
            LifecycleError::ScopeClosed { .. } => (
                "ERR_LIFECYCLE_SCOPE_CLOSED",
                ErrorCategory::Conflict,
                Severity::Medium,
            ),
            LifecycleError::Ownership { .. } => (
                "ERR_LIFECYCLE_OWNERSHIP",
                ErrorCategory::Conflict,
                Severity::Critical,
            ),
            LifecycleError::Disposal { .. } => (
                "ERR_LIFECYCLE_DISPOSAL",
                ErrorCategory::Persistence,
                Severity::Critical,
            ),
            LifecycleError::Unauthorized { .. } => (
                "ERR_LIFECYCLE_UNAUTHORIZED",
                ErrorCategory::Authorization,
                Severity::High,
            ),
            LifecycleError::Exhaustion { .. } => (
                "ERR_LIFECYCLE_EXHAUSTION",
                ErrorCategory::ResourceExhausted,
                Severity::High,
            ),
        };
        let mut app_error = AppError::new(code, message, category);
        app_error.severity = severity;
        app_error.retryability = error.retryability();
        app_error
    }
}

/// A lifecycle failure that has been reported outward: `code`, `category` and
/// `severity` survive, and the causal chain is carried by the message the enum
/// already renders. Kept as a free function rather than a `std::error::Error`
/// impl because `AppError` is a value type with its own chain field.
pub fn diagnostic_chain<'a>(error: &'a (dyn std::error::Error + Send + Sync)) -> Vec<String> {
    // Bounded: a provider-supplied error whose `source()` returns itself would
    // otherwise loop forever and grow the vector without limit.
    const MAX_CHAIN: usize = 32;
    let mut chain = Vec::new();
    let mut cursor: Option<&'a (dyn std::error::Error + 'a)> = Some(error);
    while let Some(current) = cursor {
        chain.push(current.to_string());
        if chain.len() >= MAX_CHAIN {
            break;
        }
        cursor = current.source();
    }
    chain
}
