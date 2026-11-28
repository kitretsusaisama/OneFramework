//! Generic lifecycle states for boot phases and modules.

use serde::{Deserialize, Serialize};

/// Strictly ordered platform boot phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Phase {
    /// Config, logging, foundation primitives.
    Foundation = 0,
    /// Core engine ports, data access, authorization.
    Kernel = 1,
    /// Framework services (caches, buses, jobs).
    Platform = 2,
    /// Application modules.
    Modules = 3,
    /// Freeze and active readiness.
    Ready = 4,
}

/// Component (module/provider/service) lifecycle states.
///
/// This is the canonical component machine (KAF-001 P6.1, ADR-0053 §2). It is
/// the union of the two machines this programme inherited: the boot progression
/// both owners agreed on, the drain/stop tail that only `kernel` had, and the
/// degraded/disable tail that only the live host had. `AppState` tracks the
/// application instance; this tracks one owned component inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LifecycleState {
    Discovered = 0,
    Validated = 1,
    Registered = 2,
    Initialized = 3,
    /// Boot complete; serving.
    Active = 4,
    /// Serving with reduced capability (dependency unavailable, breaker open).
    Degraded = 5,
    /// Draining: still finishing work, refusing new work.
    Draining = 6,
    /// Stopping: drain finished, teardown running.
    Stopping = 7,
    Stopped = 8,
    /// Explicitly disabled; all operations refused.
    Disabled = 9,
    Failed = 10,
}

impl LifecycleState {
    /// True if the component is currently serving or finishing served work.
    ///
    /// `Degraded` counts as serving (reduced capability, still answering);
    /// `Draining` counts as serving because in-flight work is still owned.
    pub fn is_serving(&self) -> bool {
        matches!(self, Self::Active | Self::Degraded | Self::Draining)
    }

    /// True if the state is terminal: no transition out, including to `Failed`.
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Stopped | Self::Disabled | Self::Failed)
    }

    /// True while the component can still be driven forward or torn down.
    pub fn is_live(&self) -> bool {
        !self.is_terminal()
    }
}

/// The application-instance axis (KAF-001 P6.1).
///
/// Distinct from [`LifecycleState`], which tracks one component *inside* an
/// application. Merging the two axes into a single enum was rejected: an
/// application cannot be `Degraded` in the same sense a provider can, and a
/// provider cannot be `Composed`. The machine is the one contract the bootstrap,
/// the DI container, the provider lifecycle and graceful shutdown all have to
/// agree on, so it is explicit and executable rather than inferred from which
/// `Arc<AtomicBool>` happens to be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AppState {
    /// Constructed; nothing validated yet.
    Created = 0,
    /// Configuration loaded, validated and frozen.
    Configured = 1,
    /// Modules and providers composed; dependency graph validated.
    Composed = 2,
    /// Providers initializing and booting.
    Initializing = 3,
    /// Frozen and serving. Readiness is only ever published from here.
    Ready = 4,
    /// Shutdown requested: refusing new work, finishing in-flight work.
    Draining = 5,
    /// Drain finished or deadline expired: providers and resources tearing down.
    Stopping = 6,
    /// Terminal: fully stopped, all owned resources released.
    Stopped = 7,
    /// Terminal: a mandatory stage failed. Never reachable from `Ready`.
    Failed = 8,
    /// Terminal: initialization was cancelled before readiness was published.
    Cancelled = 9,
}

impl AppState {
    /// True only while the application serves requests.
    pub fn is_serving(&self) -> bool {
        matches!(self, Self::Ready)
    }

    /// True once no further transition is possible.
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Stopped | Self::Failed | Self::Cancelled)
    }

    /// True while shutdown has begun but has not completed.
    pub fn is_tearing_down(&self) -> bool {
        matches!(self, Self::Draining | Self::Stopping)
    }

    /// The ordered forward path a successful application traverses.
    pub fn forward_path() -> [AppState; 5] {
        [
            Self::Created,
            Self::Configured,
            Self::Composed,
            Self::Initializing,
            Self::Ready,
        ]
    }
}
