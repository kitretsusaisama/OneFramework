//! Engine-facing contracts: policy, the async carrier, and the mapping that
//! keeps `BootError` detail from collapsing into one opaque string.

use std::time::Duration;

use kernel::lifecycle::state::AppState;

use crate::lifecycle::errors::{DisposeFailure, LifecycleError};
use crate::lifecycle::stage::Stage;

/// Owned async future carrier.
///
/// Declared here rather than imported from `futures`: `crates/application` keeps
/// its dependency set at what `deps-policy.toml` allows, and this is exactly the
/// alias the foundation plane already uses for its provider trait
/// (`eghil_foundation::futures::BoxFuture`), so the two are interchangeable at
/// call sites.
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// A resource teardown action the engine owns on a provider's behalf.
pub type Disposer =
    std::sync::Arc<dyn Fn() -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

/// Bounds for one application instance. Every field is validated in
/// `LifecycleEngine::configure`; a zero deadline is refused rather than treated
/// as "no limit", which is how an unbounded wait usually ships.
#[derive(Debug, Clone)]
pub struct LifecyclePolicy {
    /// Ceiling for the whole start sequence (register + boot + ready).
    pub start_deadline: Duration,
    /// How long in-flight work gets to finish before forced stop.
    pub drain_deadline: Duration,
    /// Ceiling for provider shutdown.
    pub stop_deadline: Duration,
    /// Ceiling for resource disposal.
    pub dispose_deadline: Duration,
    /// Ceiling on dependency-chain depth walked during resolution and validation.
    pub max_dependency_depth: usize,
}

impl Default for LifecyclePolicy {
    fn default() -> Self {
        Self {
            // Matches the ceiling the host demo had been carrying as an
            // application-local constant (DRAIN_CEILING = 30s); it is now a
            // framework default that operators can change (KAF-001 P6.3).
            start_deadline: Duration::from_secs(120),
            drain_deadline: Duration::from_secs(30),
            stop_deadline: Duration::from_secs(30),
            dispose_deadline: Duration::from_secs(30),
            max_dependency_depth: 64,
        }
    }
}

impl LifecyclePolicy {
    /// Field-by-field validation. Deterministic order so a config with several
    /// problems reports the same first failure every run.
    pub fn validate(&self) -> Result<(), LifecycleError> {
        for (field, value) in [
            ("start_deadline", self.start_deadline),
            ("drain_deadline", self.drain_deadline),
            ("stop_deadline", self.stop_deadline),
            ("dispose_deadline", self.dispose_deadline),
        ] {
            if value.is_zero() {
                return Err(LifecycleError::configuration(
                    field,
                    "deadline must be non-zero; a zero deadline would either hang or skip the stage",
                ));
            }
            if value > Duration::from_secs(86_400) {
                return Err(LifecycleError::configuration(
                    field,
                    "deadline exceeds the 24h ceiling permitted for one lifecycle stage",
                ));
            }
        }
        if self.max_dependency_depth == 0 {
            return Err(LifecycleError::configuration(
                "max_dependency_depth",
                "must be at least 1",
            ));
        }
        if self.max_dependency_depth > 4_096 {
            return Err(LifecycleError::configuration(
                "max_dependency_depth",
                "must stay within the 4096 recursion ceiling",
            ));
        }
        Ok(())
    }
}

/// Maps a foundation-plane `BootError` into the lifecycle taxonomy **without
/// discarding which variant occurred**.
///
/// This is the fix for KAF-001-P7-05: the previous conversion turned all nine
/// variants into one `ErrorCategory::Internal` plus a string, so a cycle and a
/// frozen-registry mutation were indistinguishable to a caller. Each variant now
/// keeps its own identity, and `ProviderFailed` keeps its `source` text as the
/// error chain rather than as prose.
pub fn lifecycle_error_from_boot(
    provider: &str,
    stage: Stage,
    error: eghil_lifecycle::BootError,
) -> LifecycleError {
    use eghil_lifecycle::BootError as B;
    match error {
        B::MissingService(name) => LifecycleError::MissingDependency {
            provider: provider.to_string(),
            dependency: name,
        },
        B::UnknownDependency {
            provider: p,
            depends_on,
        } => LifecycleError::MissingDependency {
            provider: p,
            dependency: depends_on,
        },
        B::DuplicateService(name) => LifecycleError::Duplicate {
            name,
            policy: "one service instance per type; overrides must be explicit",
        },
        B::DuplicateProvider(name) => LifecycleError::Duplicate {
            name,
            policy: "provider names are unique within one composition",
        },
        B::DependencyCycle(names) => LifecycleError::DependencyCycle { names },
        B::ProviderFailed { provider, source } => {
            LifecycleError::provider(provider, stage, BootCause(source))
        }
        B::Frozen => LifecycleError::registration(
            provider,
            "registry is frozen; post-ready mutation is refused",
        ),
        B::NotFrozen => LifecycleError::registration(
            provider,
            "operation requires a frozen registry (start not completed)",
        ),
        B::NotBooted => LifecycleError::InvalidTransition {
            from: AppState::Initializing,
            to: AppState::Ready,
        },
        B::AlreadyBooted => LifecycleError::BootAlreadyAttempted,
        B::Stopped => LifecycleError::HostStopped,
        B::ShutdownFailures(failures) => LifecycleError::Disposal {
            failures: failures
                .into_iter()
                .map(|failure| {
                    let (target, reason) = failure
                        .split_once(": ")
                        .map(|(target, reason)| (target.to_owned(), reason.to_owned()))
                        .unwrap_or_else(|| (provider.to_owned(), failure));
                    DisposeFailure {
                        target,
                        stage,
                        reason,
                    }
                })
                .collect(),
        },
        B::DynamicPhaseRegression {
            provider,
            phase,
            latest_started_phase,
        } => LifecycleError::DynamicPhaseRegression {
            provider,
            phase,
            latest_started_phase,
        },
    }
}

/// Carrier for the cause text a `BootError::ProviderFailed` already held.
///
/// A dedicated type rather than `std::io::Error` keeps the workspace MSRV
/// unchanged (`io::Error::other` is newer than this crate's declared
/// `rust-version`) and lets `ProviderFailed` keep a real `source` in the chain
/// instead of re-flattening the cause into prose.
#[derive(Debug)]
pub struct BootCause(pub String);

impl std::fmt::Display for BootCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BootCause {}
