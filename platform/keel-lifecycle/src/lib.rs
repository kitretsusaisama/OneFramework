//! # kelson-lifecycle
//! `LifecycleBoot` + `Provider` lifecycle (G03/G04). Providers declare
//! `dependencies()`; the host registers, topo-sorts (cycle = boot refusal, S1),
//! boots in dependency order, then freezes the registry. Missing/duplicate
//! services are boot errors with precise messages (fail fast).

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

use keel_foundation::{AppError, ErrorCategory, Retryability, Severity};

/// Boot phases, strictly ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// Config, logging, secrets.
    Foundation = 0,
    /// Core engine ports (db pool, execution backend, authorization).
    Kernel = 1,
    /// Framework services (buses, caches, notifications).
    Platform = 2,
    /// Domain modules and their registrations.
    Modules = 3,
    /// Freeze + readiness.
    Ready = 4,
}

/// Module lifecycle states (docs/15-EXTENSION §Modules).
///
/// The seven states represent the full lifecycle of a module from discovery
/// to disablement. The first five (`Discovered` through `Ready`) are the
/// normal boot progression; `Degraded` and `Disabled` are operational
/// states that can be entered at runtime.
///
/// - `Discovered` — module.toml found on disk (graph compiler input)
/// - `Validated` — manifest passes GRAPH gates (ABI, capability, etc.)
/// - `Registered` — ModuleProvider registered in ServiceRegistry
/// - `Initialized` — provider.init() ran, services registered
/// - `Ready` — provider.boot() completed, module serving
/// - `Degraded` — module serving but with reduced capability (e.g. a
///   dependency unavailable, circuit breaker open)
/// - `Disabled` — module explicitly disabled; all operations refused
/// - `Stopped` — provider teardown completed after shutdown or rollback
/// - `Failed` — startup/readiness/teardown failed; no serving is permitted
///
/// Transitions: Discovered -> Validated -> Registered -> Initialized -> Ready.
/// Ready may degrade, disable, stop or fail. Degraded may recover, disable,
/// stop or fail. Failed may transition only to Stopped; Disabled and Stopped
/// are terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModuleState {
    Discovered = 0,
    Validated = 1,
    Registered = 2,
    Initialized = 3,
    Ready = 4,
    Degraded = 5,
    Disabled = 6,
    /// Provider resources were stopped after successful shutdown or rollback.
    Stopped = 7,
    /// Provider boot/readiness/teardown failed; no serving is permitted.
    Failed = 8,
}

impl ModuleState {
    /// Whether this state represents a module that is actively serving.
    pub fn is_serving(self) -> bool {
        matches!(self, Self::Ready | Self::Degraded)
    }

    /// Whether no further state transition is permitted.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Disabled | Self::Stopped)
    }

    /// Whether this state allows transitioning to the given state.
    pub fn can_transition_to(self, target: Self) -> bool {
        use ModuleState::*;
        match (self, target) {
            // Normal boot progression
            (Discovered, Validated) => true,
            (Validated, Registered) => true,
            (Registered, Initialized) => true,
            (Initialized, Ready) => true,
            // Failure and rollback transitions before readiness.
            (Discovered, Failed | Stopped) => true,
            (Validated, Failed | Stopped) => true,
            (Registered, Failed | Stopped) => true,
            (Initialized, Failed | Stopped) => true,
            // Operational transitions from Ready.
            (Ready, Degraded | Disabled | Stopped | Failed) => true,
            // Recovery from Degraded.
            (Degraded, Ready | Disabled | Stopped | Failed) => true,
            // A failed startup can still finish teardown.
            (Failed, Stopped) => true,
            // Disabled and Stopped are terminal.
            _ => false,
        }
    }

    /// Transition to a new state, returning an error if the transition is invalid.
    pub fn transition(&mut self, target: Self) -> Result<(), &'static str> {
        if self.can_transition_to(target) {
            *self = target;
            Ok(())
        } else {
            Err("invalid module state transition")
        }
    }
}

impl serde::Serialize for ModuleState {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(match self {
            ModuleState::Discovered => "Discovered",
            ModuleState::Validated => "Validated",
            ModuleState::Registered => "Registered",
            ModuleState::Initialized => "Initialized",
            ModuleState::Ready => "Ready",
            ModuleState::Degraded => "Degraded",
            ModuleState::Disabled => "Disabled",
            ModuleState::Stopped => "Stopped",
            ModuleState::Failed => "Failed",
        })
    }
}

impl<'de> serde::Deserialize<'de> for ModuleState {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ModuleStateVisitor;

        impl<'de> serde::de::Visitor<'de> for ModuleStateVisitor {
            type Value = ModuleState;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a module lifecycle state")
            }

            fn visit_str<E>(self, value: &str) -> Result<ModuleState, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "Discovered" => Ok(ModuleState::Discovered),
                    "Validated" => Ok(ModuleState::Validated),
                    "Registered" => Ok(ModuleState::Registered),
                    "Initialized" => Ok(ModuleState::Initialized),
                    "Ready" => Ok(ModuleState::Ready),
                    "Degraded" => Ok(ModuleState::Degraded),
                    "Disabled" => Ok(ModuleState::Disabled),
                    "Stopped" => Ok(ModuleState::Stopped),
                    "Failed" => Ok(ModuleState::Failed),
                    _ => Err(serde::de::Error::unknown_variant(
                        value,
                        &[
                            "Discovered",
                            "Validated",
                            "Registered",
                            "Initialized",
                            "Ready",
                            "Degraded",
                            "Disabled",
                            "Stopped",
                            "Failed",
                        ],
                    )),
                }
            }

            fn visit_u64<E>(self, value: u64) -> Result<ModuleState, E>
            where
                E: serde::de::Error,
            {
                match value {
                    0 => Ok(ModuleState::Discovered),
                    1 => Ok(ModuleState::Validated),
                    2 => Ok(ModuleState::Registered),
                    3 => Ok(ModuleState::Initialized),
                    4 => Ok(ModuleState::Ready),
                    5 => Ok(ModuleState::Degraded),
                    6 => Ok(ModuleState::Disabled),
                    7 => Ok(ModuleState::Stopped),
                    8 => Ok(ModuleState::Failed),
                    _ => Err(serde::de::Error::invalid_value(
                        serde::de::Unexpected::Unsigned(value),
                        &"0-8",
                    )),
                }
            }
        }

        deserializer.deserialize_any(ModuleStateVisitor)
    }
}

/// Runtime module state tracking (docs/15-EXTENSION §Modules).
/// Tracks each module through the lifecycle: Discovered → Validated →
/// Registered → Initialized → Ready, then Degraded/Disabled at runtime.
/// LifecycleBoot calls into this during boot and register_module;
/// operators or health checks can degrade/recover/disable at runtime.
#[derive(Debug, Clone, Default)]
pub struct ModuleRegistry {
    states: std::collections::HashMap<String, ModuleState>,
}

impl ModuleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a module at Discovered exactly once.
    /// Re-discovery is refused rather than resetting a live module to an earlier state.
    pub fn discover(&mut self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("module name must not be empty".to_string());
        }
        if self.states.contains_key(name) {
            return Err(format!("module {name}: already discovered"));
        }
        self.states
            .insert(name.to_string(), ModuleState::Discovered);
        Ok(())
    }

    /// Advance a module one step along the boot path.
    /// Unknown modules and invalid transitions are both refused.
    pub fn advance(&mut self, name: &str, to: ModuleState) -> Result<(), String> {
        let Some(from) = self.states.get(name).copied() else {
            return Err(format!(
                "module {name}: must be discovered before transition"
            ));
        };
        if from.can_transition_to(to) {
            self.states.insert(name.to_string(), to);
            Ok(())
        } else {
            Err(format!(
                "module {name}: invalid transition {from:?} -> {to:?}"
            ))
        }
    }

    /// Transition Ready → Degraded. Only valid from Ready.
    pub fn degrade(&mut self, name: &str) -> Result<(), String> {
        let from = self
            .states
            .get(name)
            .copied()
            .ok_or_else(|| format!("module {name}: must be discovered before degradation"))?;
        match from {
            ModuleState::Ready => {
                self.states.insert(name.to_string(), ModuleState::Degraded);
                Ok(())
            }
            _ => Err(format!("module {name}: cannot degrade from {from:?}")),
        }
    }

    /// Transition Degraded → Ready (recovery). Only valid from Degraded.
    pub fn recover(&mut self, name: &str) -> Result<(), String> {
        let from = self
            .states
            .get(name)
            .copied()
            .ok_or_else(|| format!("module {name}: must be discovered before recovery"))?;
        match from {
            ModuleState::Degraded => {
                self.states.insert(name.to_string(), ModuleState::Ready);
                Ok(())
            }
            _ => Err(format!("module {name}: cannot recover from {from:?}")),
        }
    }

    /// Transition to Disabled (terminal). Valid from Ready or Degraded.
    pub fn disable(&mut self, name: &str) -> Result<(), String> {
        let from = self
            .states
            .get(name)
            .copied()
            .ok_or_else(|| format!("module {name}: must be discovered before disablement"))?;
        match from {
            ModuleState::Ready | ModuleState::Degraded => {
                self.states.insert(name.to_string(), ModuleState::Disabled);
                Ok(())
            }
            _ => Err(format!("module {name}: cannot disable from {from:?}")),
        }
    }

    /// Look up a module's current state.
    pub fn state(&self, name: &str) -> Option<ModuleState> {
        self.states.get(name).copied()
    }

    /// Whether a module is currently in a serving state (Ready or Degraded).
    pub fn is_serving(&self, name: &str) -> bool {
        matches!(
            self.states.get(name),
            Some(ModuleState::Ready) | Some(ModuleState::Degraded)
        )
    }

    /// Snapshot of all tracked modules (name → state).
    pub fn snapshot(&self) -> std::collections::HashMap<String, ModuleState> {
        self.states.clone()
    }
}

/// Service lifetimes understood by the container (STAGE-0-SPEC §6).
/// Recorded per registration for diagnostics and future scoped containers;
/// constructor injection everywhere — no reflection magic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceLifetime {
    /// Pools, caches, clocks — outlive any one application boot.
    Process,
    /// Config, registry, buses — tied to the LifecycleBoot (default).
    #[default]
    Application,
    /// Per HTTP request (S3 REQUEST scope).
    Request,
    /// Per execution (ExecutionContext carriers).
    Execution,
    /// Per tenant session (S3 TENANT scope).
    Tenant,
    /// Per transaction scope.
    Transaction,
}

#[derive(Debug, Clone)]
pub enum BootError {
    MissingService(String),
    DuplicateService(String),
    DuplicateProvider(String),
    UnknownDependency {
        provider: String,
        depends_on: String,
    },
    DependencyCycle(Vec<String>),
    ProviderFailed {
        provider: String,
        source: String,
    },
    Frozen,
    NotFrozen,
    NotBooted,
    AlreadyBooted,
    Stopped,
    ShutdownFailures(Vec<String>),
    DynamicPhaseRegression {
        provider: String,
        phase: Phase,
        latest_started_phase: Phase,
    },
}

impl std::fmt::Display for BootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BootError::MissingService(name) => write!(f, "boot: required service missing: {name}"),
            BootError::DuplicateService(name) => {
                write!(f, "boot: service registered twice: {name}")
            }
            BootError::DuplicateProvider(name) => {
                write!(f, "boot: provider name registered twice: {name}")
            }
            BootError::UnknownDependency {
                provider,
                depends_on,
            } => {
                write!(
                    f,
                    "boot: provider {provider} depends on unknown provider {depends_on}"
                )
            }
            BootError::DependencyCycle(names) => {
                write!(f, "boot: provider dependency cycle: {}", names.join(" -> "))
            }
            BootError::ProviderFailed { provider, source } => {
                write!(f, "boot: provider {provider} failed: {source}")
            }
            BootError::Frozen => write!(
                f,
                "boot: registry is frozen (post-Ready mutation attempted)"
            ),
            BootError::NotFrozen => write!(f, "boot: operation requires a frozen registry"),
            BootError::NotBooted => write!(f, "boot: host not yet booted"),
            BootError::AlreadyBooted => write!(f, "boot: host boot is a one-shot operation"),
            BootError::Stopped => write!(f, "boot: host has already stopped"),
            BootError::ShutdownFailures(failures) => write!(
                f,
                "boot: {} provider shutdown failure(s): {}",
                failures.len(),
                failures.join("; ")
            ),
            BootError::DynamicPhaseRegression { provider, phase, latest_started_phase } => write!(
                f,
                "boot: dynamically registered provider {provider} is in phase {phase:?}, before already-started phase {latest_started_phase:?}"
            ),
        }
    }
}

impl std::error::Error for BootError {}

impl From<BootError> for AppError {
    fn from(e: BootError) -> Self {
        AppError::new(
            keel_foundation::codes::BOOT,
            ErrorCategory::Internal,
            Severity::Critical,
            Retryability::NotRetryable,
            e.to_string(),
        )
    }
}

/// Typed service map. One instance per concrete type; names are diagnostics.
/// Each registration records its `ServiceLifetime` (S1).
#[derive(Default, Clone)]
pub struct ServiceRegistry {
    services: HashMap<TypeId, (String, ServiceLifetime, Arc<dyn Any + Send + Sync>)>,
    frozen: bool,
}

impl ServiceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register with the default (Application) lifetime.
    pub fn insert<T: Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        service: Arc<T>,
    ) -> Result<(), BootError> {
        self.insert_with_lifetime(name, ServiceLifetime::Application, service)
    }

    pub fn insert_with_lifetime<T: Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        lifetime: ServiceLifetime,
        service: Arc<T>,
    ) -> Result<(), BootError> {
        if self.frozen {
            return Err(BootError::Frozen);
        }
        let name = name.into();
        let type_id = TypeId::of::<T>();
        // Validate before mutation. `HashMap::insert` replaces an existing
        // entry, so checking its return value afterwards would report a
        // duplicate only after destroying the previously published service.
        if self.services.contains_key(&type_id) {
            return Err(BootError::DuplicateService(name));
        }
        self.services.insert(type_id, (name, lifetime, service));
        Ok(())
    }

    pub fn get<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, BootError> {
        let (name, _, any) = self
            .services
            .get(&TypeId::of::<T>())
            .ok_or_else(|| BootError::MissingService(std::any::type_name::<T>().to_string()))?;
        any.clone()
            .downcast::<T>()
            .map_err(|_| BootError::ProviderFailed {
                provider: name.clone(),
                source: "service downcast failed".into(),
            })
    }

    /// Recorded lifetime of a registered service (S1 diagnostics/scoping).
    pub fn lifetime_of<T: Send + Sync + 'static>(&self) -> Result<ServiceLifetime, BootError> {
        self.services
            .get(&TypeId::of::<T>())
            .map(|(_, lifetime, _)| *lifetime)
            .ok_or_else(|| BootError::MissingService(std::any::type_name::<T>().to_string()))
    }

    pub fn contains<T: Send + Sync + 'static>(&self) -> bool {
        self.services.contains_key(&TypeId::of::<T>())
    }

    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    /// Create an isolated registration candidate from a published registry.
    /// Existing service values remain shared through `Arc`; new registrations
    /// are staged in a separate map and become visible only after a successful
    /// provider boot/readiness sequence.
    fn staging_clone(&self) -> Self {
        let mut candidate = self.clone();
        candidate.frozen = false;
        candidate
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    pub fn service_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.services.values().map(|(n, _, _)| n.clone()).collect();
        names.sort();
        names
    }
}

/// A lifecycle unit: declares its phase + dependencies, registers services
/// (init), then starts (boot), reports readiness, and shuts down. Dependencies
/// are provider **names** and are resolved by the host into a boot order (S1).
///
/// `ready` and `shutdown` are the KAF-001 P3.1 additions: before them this trait
/// had no teardown hook at all, so a provider that opened a pool, spawned a task
/// or took a file descriptor had no way to release it. Both default to
/// "nothing to report / nothing to release", which is the correct meaning for a
/// provider that owns nothing — it is a default, not a stub. The obligation is
/// enforced independently: resources acquired through
/// `application::lifecycle::LifecycleEngine::own_resource` must be released by
/// the time the engine reaches `Stopped`, and an outstanding one is a
/// `LifecycleError::Ownership` the test suite asserts on (KAF-001-P3-05,
/// P6-07..P6-12). A provider that acquires through the engine therefore cannot
/// hide behind these defaults.
pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn phase(&self) -> Phase;
    /// Provider names this one needs booted first (topo-sorted, S1).
    fn dependencies(&self) -> Vec<&'static str> {
        vec![]
    }
    /// Synchronous registration. Must not perform I/O.
    fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError>;
    /// Async startup (connections, warm-up). Default: nothing.
    fn boot<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move { Ok(()) })
    }
    /// Async readiness probe, run after `boot` and before readiness is
    /// published. Default: ready. A provider that must confirm a connection,
    /// a schema version or a quorum overrides this; refusing here prevents any
    /// dependent provider from starting (KAF-001-P3-13).
    fn ready<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move { Ok(()) })
    }
    /// Declares optional-provider intent: a failure in `init`, `boot` or
    /// `ready` is recorded and the boot continues with the provider marked
    /// `Failed`, rather than failing the whole boot closed.
    ///
    /// This matches `application::lifecycle::LifecycleEngine`, which has always
    /// honoured the flag. Two consequences are deliberate:
    ///
    /// * The failed provider is **not serving**, so `/readyz` reports the host
    ///   unready (503) — an optional dependency is reduced capability, not a
    ///   healthy boot. [`LifecycleBoot::failed_optional`] names the providers
    ///   that caused it.
    /// * Dependents are still started, exactly as in the engine: dependency
    ///   propagation is *not* performed, and a dependent must detect a missing
    ///   service itself. That is the ratified trade-off — refusing to start
    ///   dependents would make "optional" mean "mandatory for anything that
    ///   needs it", which callers cannot reason about from the flag alone.
    fn is_optional(&self) -> bool {
        false
    }
    /// Async teardown. Runs in reverse startup/dependency order when the host
    /// invokes shutdown. The serving host must drain ingress before invoking
    /// this hook; `LifecycleBoot` itself does not own a request-drain window.
    /// Default: the provider holds nothing to release.
    fn shutdown<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move { Ok(()) })
    }
}

/// Kahn topological sort over declared provider dependencies. Deterministic:
/// among ready providers, lowest (phase, name) goes first.
///
/// Published (KAF-001 P3.2) so `application::lifecycle::LifecycleEngine` orders
/// providers with THIS function rather than carrying a second implementation:
/// one sort, one tie-break rule, one cycle-report format for the whole
/// framework. Generic over the handle type so both `Box<dyn Provider>` (the
/// legacy host) and `Arc<dyn Provider>` (the engine) order identically.
pub fn topo_order<P>(providers: &[P]) -> Result<Vec<usize>, BootError>
where
    P: std::ops::Deref<Target = dyn Provider>,
{
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (i, p) in providers.iter().enumerate() {
        if by_name.insert(p.name(), i).is_some() {
            return Err(BootError::DuplicateProvider(p.name().to_string()));
        }
    }
    let n = providers.len();
    let mut indegree = vec![0usize; n];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, p) in providers.iter().enumerate() {
        for dep in p.dependencies() {
            let Some(&j) = by_name.get(dep) else {
                return Err(BootError::UnknownDependency {
                    provider: p.name().to_string(),
                    depends_on: dep.to_string(),
                });
            };
            dependents[j].push(i);
            indegree[i] += 1;
        }
    }
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n);
    loop {
        let ready: Vec<usize> = (0..n).filter(|&i| !done[i] && indegree[i] == 0).collect();
        if ready.is_empty() {
            if order.len() == n {
                return Ok(order);
            }
            let cycle: Vec<String> = (0..n)
                .filter(|&i| !done[i])
                .map(|i| providers[i].name().to_string())
                .collect();
            return Err(BootError::DependencyCycle(cycle));
        }
        let next = ready
            .iter()
            .min_by_key(|&&i| (providers[i].phase(), providers[i].name().to_string()))
            .copied()
            .unwrap();
        done[next] = true;
        order.push(next);
        for &m in &dependents[next] {
            indegree[m] -= 1;
        }
    }
}

/// One provider's readiness at probe time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderReadiness {
    pub name: String,
    pub ready: bool,
    pub reason: Option<String>,
}

/// Aggregate of a readiness re-probe. `ready` is true iff every required
/// provider is ready; `degraded` lists optional providers that are not ready.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadinessSnapshot {
    pub ready: bool,
    pub unready: Vec<String>,
    pub degraded: Vec<String>,
    pub providers: Vec<ProviderReadiness>,
}

/// A cloneable handle that re-runs provider readiness without owning the boot
/// engine, so a router can outlive the `Host` borrow.
#[derive(Clone)]
pub struct ReadinessProbeHandle {
    providers: Arc<Vec<Arc<dyn Provider>>>,
    registry: ServiceRegistry,
    modules: Arc<std::sync::RwLock<ModuleRegistry>>,
    started_order: Arc<Vec<usize>>,
}

impl ReadinessProbeHandle {
    /// Re-run every provider's `ready()` and aggregate. Same contract as
    /// [`LifecycleBoot::reprobe_readiness`], evaluated against the inputs
    /// snapshotted by [`LifecycleBoot::readiness_probe`].
    pub async fn reprobe(&self) -> ReadinessSnapshot {
        let mut snap = ReadinessSnapshot::default();
        let states = self.modules.read().unwrap().snapshot();
        for index in self.started_order.iter() {
            let p = &self.providers[*index];
            let name = p.name().to_string();
            let optional = p.is_optional();
            let state = states.get(&name).copied();
            let (ready, reason) = if state == Some(ModuleState::Failed) {
                (false, Some("failed".to_string()))
            } else {
                match p.ready(&self.registry).await {
                    Ok(()) => (true, None),
                    Err(e) => (false, Some(e.to_string())),
                }
            };
            snap.providers.push(ProviderReadiness {
                name: name.clone(),
                ready,
                reason,
            });
            if !ready {
                if optional {
                    snap.degraded.push(name);
                } else {
                    snap.unready.push(name);
                }
            }
        }
        snap.ready = snap.unready.is_empty();
        snap
    }
}

pub struct LifecycleBoot {
    providers: Vec<Arc<dyn Provider>>,
    registry: ServiceRegistry,
    /// Runtime module states (docs/15-EXTENSION). Shared (not owned outright)
    /// so a runtime can hold the SAME registry the host populated: the health
    /// edge reads it, admin surfaces and config pollers drive
    /// degrade/recover/disable through it. Row 16 wiring.
    modules: Arc<std::sync::RwLock<ModuleRegistry>>,
    booted: bool,
    boot_attempted: bool,
    stopped: bool,
    started_order: Vec<usize>,
    /// Optional providers whose init/boot/ready failed during `boot`. They are
    /// terminal `Failed`, not serving, and named here so degradation is visible
    /// rather than inferred from a `Failed` module state alone.
    failed_optional: Vec<String>,
    /// Wave 7 P3 (docs/19 L340): the injectable clock on the host. Default =
    /// wall clock; tests inject a `FixedClock` so scheduler `next_run` and
    /// every host-captured instant read the SAME frozen time.
    clock: Arc<dyn keel_foundation::Clock>,
}

impl LifecycleBoot {
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
            registry: ServiceRegistry::new(),
            modules: Arc::new(std::sync::RwLock::new(ModuleRegistry::new())),
            booted: false,
            boot_attempted: false,
            stopped: false,
            started_order: Vec::new(),
            failed_optional: Vec::new(),
            clock: Arc::new(keel_foundation::SystemClock),
        }
    }

    /// Wave 7 P3: inject the time source (tests freeze it, then `travel`).
    pub fn with_clock(mut self, clock: Arc<dyn keel_foundation::Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// Register an immutable bootstrap input before provider initialization.
    /// This is intended for application-wide contracts such as the canonical
    /// ApplicationPlan. Providers can read it during `init`; after the first
    /// boot attempt, bootstrap registration is permanently refused.
    pub fn insert_bootstrap_service<T: Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        service: Arc<T>,
    ) -> Result<(), BootError> {
        if self.boot_attempted || self.booted || self.stopped {
            return Err(BootError::AlreadyBooted);
        }
        self.registry.insert(name, service)
    }

    /// The host's injected clock — spawn sites read `clock.now()` instead of
    /// `OffsetDateTime::now_utc()`.
    pub fn clock(&self) -> &Arc<dyn keel_foundation::Clock> {
        &self.clock
    }

    pub fn add_provider(&mut self, provider: Box<dyn Provider>) {
        self.providers.push(Arc::from(provider));
    }

    /// register → dependency topo-sort → init → boot → readiness → FREEZE.
    /// The first attempt consumes this host even on failure; retrying a partially
    /// initialized lifecycle would otherwise duplicate registrations and leak resources.
    pub async fn boot(&mut self) -> Result<(), BootError> {
        if self.stopped {
            return Err(BootError::Stopped);
        }
        if self.boot_attempted {
            return Err(BootError::AlreadyBooted);
        }
        self.boot_attempted = true;

        self.providers
            .sort_by_key(|provider| (provider.phase(), provider.name().to_string()));
        let order = topo_order(&self.providers)?;
        let mut initialized = Vec::with_capacity(order.len());

        // Register every provider before starting any provider. The shared module
        // registry is updated as states advance; failures are marked terminal.
        for &index in &order {
            let name = self.providers[index].name().to_string();
            self.modules
                .write()
                .unwrap()
                .discover(&name)
                .map_err(|source| BootError::DuplicateProvider(format!("{name}: {source}")))?;
            self.advance_module(&name, ModuleState::Validated)?;

            initialized.push(index); // init may partially register; include it in rollback.
            if let Err(error) = self.providers[index].init(&mut self.registry) {
                let rollback = self.rollback_providers(&initialized).await;
                let source = combine_failure(error.to_string(), rollback);
                return Err(BootError::ProviderFailed {
                    provider: name,
                    source,
                });
            }
            self.advance_module(&name, ModuleState::Registered)?;
        }

        // Boot all providers in dependency order before readiness is considered.
        // An optional provider that fails here is recorded and skipped, not
        // fatal (RF10-007); `init` is not skipped — it mutates the shared
        // registry and a partial registration cannot be undone.
        for &index in &order {
            let name = self.providers[index].name().to_string();
            self.advance_module(&name, ModuleState::Initialized)?;
            if let Err(error) = self.providers[index].boot(&self.registry).await {
                if self.providers[index].is_optional() {
                    self.degrade_optional(&name)?;
                    continue;
                }
                let rollback = self.rollback_providers(&initialized).await;
                let source = combine_failure(error.to_string(), rollback);
                return Err(BootError::ProviderFailed {
                    provider: name,
                    source,
                });
            }
        }

        // Readiness is a separate contract from successful startup. A provider
        // that cannot prove readiness must not be published as Ready.
        for &index in &order {
            let name = self.providers[index].name().to_string();
            // A provider already marked Failed by the boot loop is not probed
            // again and is not published Ready.
            if self.modules.read().unwrap().state(&name) == Some(ModuleState::Failed) {
                continue;
            }
            if let Err(error) = self.providers[index].ready(&self.registry).await {
                if self.providers[index].is_optional() {
                    self.degrade_optional(&name)?;
                    continue;
                }
                let rollback = self.rollback_providers(&initialized).await;
                let source = combine_failure(error.to_string(), rollback);
                return Err(BootError::ProviderFailed {
                    provider: name,
                    source,
                });
            }
            self.advance_module(&name, ModuleState::Ready)?;
        }

        self.registry.freeze();
        self.started_order = order;
        self.booted = true;
        Ok(())
    }

    /// Register a provider after boot using a private registry/module-state
    /// candidate. The frozen live registry is never temporarily unfrozen.
    /// A failed init, boot or readiness probe is rolled back and not published.
    pub async fn register_module(&mut self, provider: Box<dyn Provider>) -> Result<(), BootError> {
        if self.stopped {
            return Err(BootError::Stopped);
        }
        if !self.booted {
            return Err(BootError::NotBooted);
        }

        let name = provider.name().to_string();
        if self
            .providers
            .iter()
            .any(|existing| existing.name() == name)
        {
            return Err(BootError::DuplicateProvider(name));
        }
        for dependency in provider.dependencies() {
            if !self
                .providers
                .iter()
                .any(|existing| existing.name() == dependency)
            {
                return Err(BootError::UnknownDependency {
                    provider: name,
                    depends_on: dependency.to_string(),
                });
            }
        }
        if let Some(latest_started_phase) = self
            .started_order
            .iter()
            .map(|&index| self.providers[index].phase())
            .max()
        {
            if provider.phase() < latest_started_phase {
                return Err(BootError::DynamicPhaseRegression {
                    provider: name,
                    phase: provider.phase(),
                    latest_started_phase,
                });
            }
        }

        let mut candidate_registry = self.registry.staging_clone();
        let mut candidate_modules = self.modules.read().unwrap().clone();
        candidate_modules
            .discover(&name)
            .map_err(|source| BootError::DuplicateProvider(format!("{name}: {source}")))?;
        candidate_modules
            .advance(&name, ModuleState::Validated)
            .map_err(|source| BootError::ProviderFailed {
                provider: name.clone(),
                source,
            })?;

        let init = provider.init(&mut candidate_registry);
        if let Err(error) = init {
            let shutdown = provider
                .shutdown(&candidate_registry)
                .await
                .err()
                .map(|e| e.to_string());
            let _ = candidate_modules.advance(&name, ModuleState::Failed);
            *self.modules.write().unwrap() = candidate_modules;
            return Err(BootError::ProviderFailed {
                provider: name,
                source: combine_optional_failure(error.to_string(), shutdown),
            });
        }
        candidate_modules
            .advance(&name, ModuleState::Registered)
            .map_err(|source| BootError::ProviderFailed {
                provider: name.clone(),
                source,
            })?;
        candidate_modules
            .advance(&name, ModuleState::Initialized)
            .map_err(|source| BootError::ProviderFailed {
                provider: name.clone(),
                source,
            })?;

        if let Err(error) = provider.boot(&candidate_registry).await {
            let shutdown = provider
                .shutdown(&candidate_registry)
                .await
                .err()
                .map(|e| e.to_string());
            let _ = candidate_modules.advance(&name, ModuleState::Failed);
            *self.modules.write().unwrap() = candidate_modules;
            return Err(BootError::ProviderFailed {
                provider: name,
                source: combine_optional_failure(error.to_string(), shutdown),
            });
        }
        if let Err(error) = provider.ready(&candidate_registry).await {
            let shutdown = provider
                .shutdown(&candidate_registry)
                .await
                .err()
                .map(|e| e.to_string());
            let _ = candidate_modules.advance(&name, ModuleState::Failed);
            *self.modules.write().unwrap() = candidate_modules;
            return Err(BootError::ProviderFailed {
                provider: name,
                source: combine_optional_failure(error.to_string(), shutdown),
            });
        }

        candidate_modules
            .advance(&name, ModuleState::Ready)
            .map_err(|source| BootError::ProviderFailed {
                provider: name.clone(),
                source,
            })?;
        candidate_registry.freeze();

        // Commit is synchronous and occurs only after init + boot + readiness.
        self.registry = candidate_registry;
        *self.modules.write().unwrap() = candidate_modules;
        self.providers.push(Arc::from(provider));
        self.started_order.push(self.providers.len() - 1);
        Ok(())
    }

    /// Stop providers in reverse startup/dependency order. Every provider is
    /// attempted even when an earlier shutdown fails. Repeated shutdown is safe.
    pub async fn shutdown(&mut self) -> Result<(), BootError> {
        if self.stopped {
            return Ok(());
        }
        if !self.booted {
            return Err(BootError::NotBooted);
        }

        let order = self.started_order.clone();
        let failures = self.rollback_providers(&order).await;
        self.stopped = true;
        self.booted = false;
        self.started_order.clear();

        if failures.is_empty() {
            Ok(())
        } else {
            Err(BootError::ShutdownFailures(failures))
        }
    }

    async fn rollback_providers(&self, indices: &[usize]) -> Vec<String> {
        let mut failures = Vec::new();
        for &index in indices.iter().rev() {
            let provider = &self.providers[index];
            let name = provider.name().to_string();
            match provider.shutdown(&self.registry).await {
                Ok(()) => {
                    let current_state = { self.modules.read().unwrap().state(&name) };
                    if let Some(state) = current_state {
                        if state != ModuleState::Stopped && state != ModuleState::Disabled {
                            let _ = self
                                .modules
                                .write()
                                .unwrap()
                                .advance(&name, ModuleState::Stopped);
                        }
                    }
                }
                Err(error) => {
                    failures.push(format!("{name}: {error}"));
                    let _ = self
                        .modules
                        .write()
                        .unwrap()
                        .advance(&name, ModuleState::Failed);
                }
            }
        }
        failures
    }

    pub fn registry(&self) -> &ServiceRegistry {
        &self.registry
    }

    /// Mark an optional provider Failed and record it. Boot continues; the
    /// provider is not serving, so `/readyz` reports unready.
    fn degrade_optional(&mut self, name: &str) -> Result<(), BootError> {
        self.advance_module(name, ModuleState::Failed)?;
        self.failed_optional.push(name.to_string());
        Ok(())
    }

    /// Providers declared optional whose init/boot/ready failed. Empty means a
    /// clean boot. This is the degradation signal `/readyz` and admin surfaces
    /// read; it is also why `boot()` returning `Ok` does not imply "healthy".
    pub fn failed_optional(&self) -> &[String] {
        &self.failed_optional
    }

    /// Advance one module's tracked state along the boot path. A failed
    /// transition is an invariant violation (the caller drives the
    /// documented Discovered → Validated → Registered → Initialized → Ready
    /// path), so it fails closed as a provider-boot error instead of being
    /// silently swallowed.
    fn advance_module(&self, name: &str, to: ModuleState) -> Result<(), BootError> {
        self.modules
            .write()
            .unwrap()
            .advance(name, to)
            .map_err(|source| BootError::ProviderFailed {
                provider: name.to_string(),
                source,
            })
    }

    /// Access the runtime module state registry.
    pub fn modules(&self) -> std::sync::RwLockReadGuard<'_, ModuleRegistry> {
        self.modules.read().unwrap()
    }

    /// Mutable access to the runtime module state registry (degrade/recover/disable).
    pub fn modules_mut(&self) -> std::sync::RwLockWriteGuard<'_, ModuleRegistry> {
        self.modules.write().unwrap()
    }

    /// Share the module state registry with the rest of the runtime (health
    /// checks, admin surfaces, config pollers): the handle aliases the very
    /// registry boot populated, so a transition made here is visible through
    /// it and vice versa.
    pub fn modules_shared(&self) -> Arc<std::sync::RwLock<ModuleRegistry>> {
        Arc::clone(&self.modules)
    }

    pub fn is_booted(&self) -> bool {
        self.booted
    }

    /// Snapshot the probe inputs. Cheap: shares provider/module Arcs, clones the
    /// (Arc-of-values) service registry and the small started_order vector.
    pub fn readiness_probe(&self) -> ReadinessProbeHandle {
        ReadinessProbeHandle {
            providers: Arc::new(self.providers.clone()),
            registry: self.registry.clone(),
            modules: Arc::clone(&self.modules),
            started_order: Arc::new(self.started_order.clone()),
        }
    }

    /// Re-run every provider's `ready()` and aggregate. Live readiness behind
    /// `/readyz`: a Failed or not-ready provider makes a required layer unready;
    /// an unready OPTIONAL provider is `degraded`, not blocking.
    pub async fn reprobe_readiness(&self) -> ReadinessSnapshot {
        self.readiness_probe().reprobe().await
    }
}

fn combine_failure(primary: String, rollback_failures: Vec<String>) -> String {
    if rollback_failures.is_empty() {
        primary
    } else {
        format!(
            "{primary}; rollback failure(s): {}",
            rollback_failures.join("; ")
        )
    }
}

fn combine_optional_failure(primary: String, cleanup_failure: Option<String>) -> String {
    match cleanup_failure {
        Some(cleanup) => format!("{primary}; cleanup failure: {cleanup}"),
        None => primary,
    }
}

impl Default for LifecycleBoot {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct P1;
    impl Provider for P1 {
        fn name(&self) -> &str {
            "p1"
        }
        fn phase(&self) -> Phase {
            Phase::Kernel
        }
        fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
            r.insert("svc-u64", Arc::new(42u64))
        }
    }

    struct P0;
    impl Provider for P0 {
        fn name(&self) -> &str {
            "p0"
        }
        fn phase(&self) -> Phase {
            Phase::Foundation
        }
        fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
            r.insert_with_lifetime(
                "svc-string",
                ServiceLifetime::Process,
                Arc::new(String::from("foundation")),
            )
        }
    }

    /// Wave 7 P3 (docs/19 L340): the host clock is injectable — the default
    /// tracks wall time, an injected `FixedClock` is what spawn sites read.
    #[test]
    fn host_clock_is_injectable() {
        let wall = LifecycleBoot::new();
        let seen = wall.clock().now();
        assert!(
            seen.unix_timestamp() > 0,
            "default host clock reads wall time"
        );

        let frozen =
            LifecycleBoot::new().with_clock(Arc::new(keel_foundation::FixedClock::new(seen)));
        assert_eq!(
            frozen.clock().now(),
            seen,
            "injected clock wins over the wall clock"
        );
    }

    #[tokio::test]
    async fn bootstrap_service_is_visible_to_provider_init_and_cannot_be_added_after_boot() {
        struct PlanConsumer;
        impl Provider for PlanConsumer {
            fn name(&self) -> &str {
                "plan-consumer"
            }
            fn phase(&self) -> Phase {
                Phase::Foundation
            }
            fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
                let value = registry.get::<String>()?;
                if value.as_str() != "compiled-plan" {
                    return Err(BootError::ProviderFailed {
                        provider: self.name().into(),
                        source: "wrong bootstrap value".into(),
                    });
                }
                registry.insert("consumer-ready", Arc::new(true))
            }
        }

        let mut host = LifecycleBoot::new();
        host.insert_bootstrap_service("application.plan", Arc::new(String::from("compiled-plan")))
            .expect("bootstrap plan registers before boot");
        host.add_provider(Box::new(PlanConsumer));
        host.boot()
            .await
            .expect("provider reads immutable bootstrap input");
        assert!(*host
            .registry()
            .get::<bool>()
            .expect("provider registered readiness"));
        assert!(matches!(
            host.insert_bootstrap_service("late", Arc::new(42u64)),
            Err(BootError::AlreadyBooted)
        ));
    }

    #[tokio::test]
    async fn providers_boot_in_phase_order_and_freeze() {
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(P1));
        host.add_provider(Box::new(P0));
        host.boot().await.unwrap();
        assert!(host.registry().is_frozen());
        assert_eq!(host.registry().get::<u64>().unwrap().as_ref(), &42);
        assert_eq!(
            host.registry().get::<String>().unwrap().as_str(),
            "foundation"
        );
        assert_eq!(
            host.registry().lifetime_of::<String>().unwrap(),
            ServiceLifetime::Process
        );
        assert_eq!(
            host.registry().lifetime_of::<u64>().unwrap(),
            ServiceLifetime::Application
        );
    }

    #[test]
    fn duplicate_service_registration_does_not_replace_the_original_value() {
        let mut registry = ServiceRegistry::new();
        registry
            .insert("original", Arc::new(String::from("first")))
            .unwrap();
        let error = registry
            .insert("replacement", Arc::new(String::from("second")))
            .expect_err("duplicate concrete types must be refused");
        assert!(matches!(error, BootError::DuplicateService(_)));
        assert_eq!(registry.get::<String>().unwrap().as_str(), "first");
        assert_eq!(registry.service_names(), vec!["original".to_string()]);
    }

    #[tokio::test]
    async fn frozen_registry_rejects_inserts() {
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(P0));
        host.boot().await.unwrap();
        let err = host.registry().get::<u64>().unwrap_err();
        assert!(matches!(err, BootError::MissingService(_)));
    }

    #[tokio::test]
    async fn duplicate_service_is_boot_error() {
        struct DupA;
        impl Provider for DupA {
            fn name(&self) -> &str {
                "dup-a"
            }
            fn phase(&self) -> Phase {
                Phase::Platform
            }
            fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
                r.insert("x", Arc::new(1u64))?;
                r.insert("x2", Arc::new(2u64))
            }
        }
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(DupA));
        let err = host.boot().await.unwrap_err();
        assert!(matches!(err, BootError::ProviderFailed { .. }));
    }

    // --- S1: typed provider graph ---

    static BOOT_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct A;
    impl Provider for A {
        fn name(&self) -> &str {
            "a"
        }
        fn phase(&self) -> Phase {
            Phase::Platform
        }
        fn init(&self, _: &mut ServiceRegistry) -> Result<(), BootError> {
            Ok(())
        }
        fn boot<'s>(
            &'s self,
            _: &'s ServiceRegistry,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), BootError>> + Send + 's>>
        {
            Box::pin(async move {
                BOOT_LOG.lock().unwrap().push("a".into());
                Ok(())
            })
        }
    }

    /// Declared in an EARLIER phase but depends on A → must boot AFTER A.
    struct B;
    impl Provider for B {
        fn name(&self) -> &str {
            "b"
        }
        fn phase(&self) -> Phase {
            Phase::Kernel
        }
        fn dependencies(&self) -> Vec<&'static str> {
            vec!["a"]
        }
        fn init(&self, _: &mut ServiceRegistry) -> Result<(), BootError> {
            Ok(())
        }
        fn boot<'s>(
            &'s self,
            _: &'s ServiceRegistry,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), BootError>> + Send + 's>>
        {
            Box::pin(async move {
                BOOT_LOG.lock().unwrap().push("b".into());
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn dependencies_override_phase_order() {
        BOOT_LOG.lock().unwrap().clear();
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(B));
        host.add_provider(Box::new(A));
        host.boot().await.unwrap();
        assert_eq!(
            *BOOT_LOG.lock().unwrap(),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[tokio::test]
    async fn cycle_is_boot_refusal() {
        struct X;
        impl Provider for X {
            fn name(&self) -> &str {
                "x"
            }
            fn phase(&self) -> Phase {
                Phase::Platform
            }
            fn dependencies(&self) -> Vec<&'static str> {
                vec!["y"]
            }
            fn init(&self, _: &mut ServiceRegistry) -> Result<(), BootError> {
                Ok(())
            }
        }
        struct Y;
        impl Provider for Y {
            fn name(&self) -> &str {
                "y"
            }
            fn phase(&self) -> Phase {
                Phase::Platform
            }
            fn dependencies(&self) -> Vec<&'static str> {
                vec!["x"]
            }
            fn init(&self, _: &mut ServiceRegistry) -> Result<(), BootError> {
                Ok(())
            }
        }
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(X));
        host.add_provider(Box::new(Y));
        let err = host.boot().await.unwrap_err();
        assert!(matches!(err, BootError::DependencyCycle(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn unknown_dependency_is_boot_refusal() {
        struct Z;
        impl Provider for Z {
            fn name(&self) -> &str {
                "z"
            }
            fn phase(&self) -> Phase {
                Phase::Platform
            }
            fn dependencies(&self) -> Vec<&'static str> {
                vec!["ghost"]
            }
            fn init(&self, _: &mut ServiceRegistry) -> Result<(), BootError> {
                Ok(())
            }
        }
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(Z));
        let err = host.boot().await.unwrap_err();
        assert!(
            matches!(err, BootError::UnknownDependency { .. }),
            "got {err:?}"
        );
    }

    // --- ModuleState lifecycle ---

    #[test]
    fn module_state_normal_boot_progression() {
        let mut s = ModuleState::Discovered;
        assert!(s.transition(ModuleState::Validated).is_ok());
        assert_eq!(s, ModuleState::Validated);
        assert!(s.transition(ModuleState::Registered).is_ok());
        assert_eq!(s, ModuleState::Registered);
        assert!(s.transition(ModuleState::Initialized).is_ok());
        assert_eq!(s, ModuleState::Initialized);
        assert!(s.transition(ModuleState::Ready).is_ok());
        assert_eq!(s, ModuleState::Ready);
    }

    #[test]
    fn module_state_ready_can_go_degraded_or_disable() {
        let mut s = ModuleState::Ready;
        assert!(s.transition(ModuleState::Degraded).is_ok());
        assert_eq!(s, ModuleState::Degraded);

        // Recovery from Degraded
        assert!(s.transition(ModuleState::Ready).is_ok());
        assert_eq!(s, ModuleState::Ready);

        // Then disable
        assert!(s.transition(ModuleState::Disabled).is_ok());
        assert_eq!(s, ModuleState::Disabled);
    }

    #[test]
    fn module_state_degraded_can_recover_or_disable() {
        let mut s = ModuleState::Degraded;
        assert!(s.transition(ModuleState::Ready).is_ok());
        assert_eq!(s, ModuleState::Ready);

        assert!(s.transition(ModuleState::Degraded).is_ok());
        assert_eq!(s, ModuleState::Degraded);

        assert!(s.transition(ModuleState::Disabled).is_ok());
        assert_eq!(s, ModuleState::Disabled);
    }

    #[test]
    fn module_state_disabled_is_terminal() {
        let mut s = ModuleState::Disabled;
        assert!(s.transition(ModuleState::Ready).is_err());
        assert!(s.transition(ModuleState::Degraded).is_err());
        assert!(s.transition(ModuleState::Discovered).is_err());
        assert_eq!(s, ModuleState::Disabled);
    }

    #[test]
    fn module_state_invalid_transitions_rejected() {
        let mut s = ModuleState::Discovered;
        // Can't skip states
        assert!(s.transition(ModuleState::Registered).is_err());
        assert!(s.transition(ModuleState::Ready).is_err());

        s = ModuleState::Validated;
        assert!(s.transition(ModuleState::Initialized).is_err());
        assert!(s.transition(ModuleState::Disabled).is_err());

        s = ModuleState::Ready;
        assert!(s.transition(ModuleState::Validated).is_err());
    }

    #[test]
    fn module_state_is_serving() {
        assert!(!ModuleState::Discovered.is_serving());
        assert!(!ModuleState::Validated.is_serving());
        assert!(!ModuleState::Registered.is_serving());
        assert!(!ModuleState::Initialized.is_serving());
        assert!(ModuleState::Ready.is_serving());
        assert!(ModuleState::Degraded.is_serving());
        assert!(!ModuleState::Disabled.is_serving());
    }

    #[test]
    fn module_state_serde_roundtrip() {
        use serde_json;

        for state in [
            ModuleState::Discovered,
            ModuleState::Validated,
            ModuleState::Registered,
            ModuleState::Initialized,
            ModuleState::Ready,
            ModuleState::Degraded,
            ModuleState::Disabled,
            ModuleState::Stopped,
            ModuleState::Failed,
        ] {
            let json = serde_json::to_string(&state).unwrap();
            let deserialized: ModuleState = serde_json::from_str(&json).unwrap();
            assert_eq!(state, deserialized);
        }
    }

    #[test]
    fn module_registry_discover_starts_discovered() {
        let mut reg = ModuleRegistry::new();
        reg.discover("orders").unwrap();
        assert_eq!(reg.state("orders"), Some(ModuleState::Discovered));
        assert!(!reg.is_serving("orders"));
    }

    #[test]
    fn module_registry_boot_path_reaches_ready() {
        let mut reg = ModuleRegistry::new();
        reg.discover("payments").unwrap();
        reg.advance("payments", ModuleState::Validated).unwrap();
        reg.advance("payments", ModuleState::Registered).unwrap();
        reg.advance("payments", ModuleState::Initialized).unwrap();
        reg.advance("payments", ModuleState::Ready).unwrap();
        assert_eq!(reg.state("payments"), Some(ModuleState::Ready));
        assert!(reg.is_serving("payments"));
    }

    #[test]
    fn module_registry_degrade_and_recover() {
        let mut reg = ModuleRegistry::new();
        reg.discover("notifications").unwrap();
        reg.advance("notifications", ModuleState::Validated)
            .unwrap();
        reg.advance("notifications", ModuleState::Registered)
            .unwrap();
        reg.advance("notifications", ModuleState::Initialized)
            .unwrap();
        reg.advance("notifications", ModuleState::Ready).unwrap();

        reg.degrade("notifications").unwrap();
        assert_eq!(reg.state("notifications"), Some(ModuleState::Degraded));
        // Degraded still counts as serving (docs/15-EXTENSION).
        assert!(reg.is_serving("notifications"));

        reg.recover("notifications").unwrap();
        assert_eq!(reg.state("notifications"), Some(ModuleState::Ready));
    }

    #[test]
    fn module_registry_disable_is_terminal() {
        let mut reg = ModuleRegistry::new();
        reg.discover("legacy").unwrap();
        reg.advance("legacy", ModuleState::Validated).unwrap();
        reg.advance("legacy", ModuleState::Registered).unwrap();
        reg.advance("legacy", ModuleState::Initialized).unwrap();
        reg.advance("legacy", ModuleState::Ready).unwrap();

        reg.disable("legacy").unwrap();
        assert_eq!(reg.state("legacy"), Some(ModuleState::Disabled));
        assert!(!reg.is_serving("legacy"));

        // Disabled is terminal: no recovery.
        assert!(reg.recover("legacy").is_err());
        assert!(reg.degrade("legacy").is_err());
    }

    #[test]
    fn module_registry_rejects_invalid_transition() {
        let mut reg = ModuleRegistry::new();
        reg.discover("broken").unwrap();
        // Skips Validated → Registered: should fail.
        assert!(reg.advance("broken", ModuleState::Registered).is_err());
    }

    #[test]
    fn module_registry_snapshot_copies_all_states() {
        let mut reg = ModuleRegistry::new();
        reg.discover("a").unwrap();
        reg.discover("b").unwrap();
        reg.advance("a", ModuleState::Validated).unwrap();
        let snap = reg.snapshot();
        assert_eq!(snap.len(), 2);
        assert_eq!(snap.get("a"), Some(&ModuleState::Validated));
        assert_eq!(snap.get("b"), Some(&ModuleState::Discovered));
    }

    #[tokio::test]
    async fn host_boot_tracks_module_states() {
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(P1));
        host.add_provider(Box::new(P0));
        host.boot().await.unwrap();

        assert_eq!(host.modules().state("p0"), Some(ModuleState::Ready));
        assert_eq!(host.modules().state("p1"), Some(ModuleState::Ready));
        assert!(host.modules().is_serving("p0"));
        assert!(host.modules().is_serving("p1"));
    }

    #[tokio::test]
    async fn host_shared_module_handle_sees_boot_states_and_runtime_transitions() {
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(P1));
        host.add_provider(Box::new(P0));
        let shared = host.modules_shared();
        host.boot().await.unwrap();

        // The shared handle aliases the very registry boot populated.
        assert_eq!(shared.read().unwrap().state("p0"), Some(ModuleState::Ready));
        assert_eq!(shared.read().unwrap().state("p1"), Some(ModuleState::Ready));

        // A runtime transition through the shared handle is visible via the
        // host accessor, and vice versa (one registry, not two copies).
        shared.write().unwrap().degrade("p0").unwrap();
        assert_eq!(host.modules().state("p0"), Some(ModuleState::Degraded));
        host.modules_mut().recover("p0").unwrap();
        assert_eq!(shared.read().unwrap().state("p0"), Some(ModuleState::Ready));
    }

    struct LifecycleProbe {
        name: &'static str,
        events: Arc<Mutex<Vec<String>>>,
        fail_ready: bool,
        /// RF10-002: a teardown hook that refuses must not abort the others.
        fail_shutdown: bool,
    }

    impl Provider for LifecycleProbe {
        fn name(&self) -> &str {
            self.name
        }
        fn phase(&self) -> Phase {
            Phase::Platform
        }
        fn init(&self, _registry: &mut ServiceRegistry) -> Result<(), BootError> {
            self.events
                .lock()
                .unwrap()
                .push(format!("init:{}", self.name));
            Ok(())
        }
        fn boot<'a>(
            &'a self,
            _registry: &'a ServiceRegistry,
        ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("boot:{}", self.name));
                Ok(())
            })
        }
        fn ready<'a>(
            &'a self,
            _registry: &'a ServiceRegistry,
        ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("ready:{}", self.name));
                if self.fail_ready {
                    Err(BootError::ProviderFailed {
                        provider: self.name.to_string(),
                        source: "readiness refused".into(),
                    })
                } else {
                    Ok(())
                }
            })
        }
        fn shutdown<'a>(
            &'a self,
            _registry: &'a ServiceRegistry,
        ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
            Box::pin(async move {
                self.events
                    .lock()
                    .unwrap()
                    .push(format!("shutdown:{}", self.name));
                if self.fail_shutdown {
                    Err(BootError::ProviderFailed {
                        provider: self.name.to_string(),
                        source: "teardown refused".into(),
                    })
                } else {
                    Ok(())
                }
            })
        }
    }

    #[tokio::test]
    async fn provider_readiness_is_required_and_failed_boot_rolls_back() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(LifecycleProbe {
            name: "unready",
            events: Arc::clone(&events),
            fail_ready: true,
            fail_shutdown: false,
        }));

        let error = host
            .boot()
            .await
            .expect_err("readiness failure must fail startup");
        assert!(matches!(error, BootError::ProviderFailed { .. }));
        assert!(!host.is_booted());
        assert_eq!(host.modules().state("unready"), Some(ModuleState::Stopped));
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                "init:unready",
                "boot:unready",
                "ready:unready",
                "shutdown:unready"
            ]
        );
        assert!(matches!(host.boot().await, Err(BootError::AlreadyBooted)));
    }

    #[tokio::test]
    async fn successful_shutdown_runs_in_reverse_order_and_is_idempotent() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(LifecycleProbe {
            name: "b",
            events: Arc::clone(&events),
            fail_ready: false,
            fail_shutdown: false,
        }));
        host.add_provider(Box::new(LifecycleProbe {
            name: "a",
            events: Arc::clone(&events),
            fail_ready: false,
            fail_shutdown: false,
        }));

        host.boot().await.expect("all providers become ready");
        assert!(host.registry().is_frozen());
        host.shutdown().await.expect("all providers stop");
        host.shutdown().await.expect("repeat shutdown is harmless");
        assert!(!host.is_booted());
        assert_eq!(host.modules().state("a"), Some(ModuleState::Stopped));
        assert_eq!(host.modules().state("b"), Some(ModuleState::Stopped));

        let events = events.lock().unwrap();
        let shutdowns: Vec<&str> = events
            .iter()
            .filter(|event| event.starts_with("shutdown:"))
            .map(String::as_str)
            .collect();
        assert_eq!(shutdowns, vec!["shutdown:b", "shutdown:a"]);
    }

    #[tokio::test]
    async fn a_failing_shutdown_hook_does_not_abort_the_remaining_teardown() {
        // RF10-002: one provider's teardown refusal must not strand the
        // providers behind it — the one failing is the *first* torn down, so a
        // fail-fast implementation would skip "b" and "a" entirely.
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(LifecycleProbe {
            name: "a",
            events: Arc::clone(&events),
            fail_ready: false,
            fail_shutdown: false,
        }));
        host.add_provider(Box::new(LifecycleProbe {
            name: "b",
            events: Arc::clone(&events),
            fail_ready: false,
            fail_shutdown: false,
        }));
        host.add_provider(Box::new(LifecycleProbe {
            name: "c",
            events: Arc::clone(&events),
            fail_ready: false,
            fail_shutdown: true,
        }));

        host.boot().await.expect("all providers become ready");

        let error = host
            .shutdown()
            .await
            .expect_err("a torn-down provider refusal must surface");
        let BootError::ShutdownFailures(failures) = error else {
            panic!("expected ShutdownFailures, got {error:?}");
        };
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].starts_with("c: "), "{failures:?}");

        // Every hook still ran, in reverse order, despite c's refusal.
        let events = events.lock().unwrap();
        let shutdowns: Vec<&str> = events
            .iter()
            .filter(|event| event.starts_with("shutdown:"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            shutdowns,
            vec!["shutdown:c", "shutdown:b", "shutdown:a"],
            "a failed hook must not abort the remaining teardown"
        );

        // The failing provider is Failed and the ones behind it are Stopped.
        assert_eq!(host.modules().state("c"), Some(ModuleState::Failed));
        assert_eq!(host.modules().state("b"), Some(ModuleState::Stopped));
        assert_eq!(host.modules().state("a"), Some(ModuleState::Stopped));
        assert!(!host.is_booted());
    }

    #[test]
    fn module_registry_refuses_unknown_and_duplicate_discovery_without_reset() {
        let mut registry = ModuleRegistry::new();
        assert!(registry.advance("ghost", ModuleState::Validated).is_err());
        registry.discover("orders").unwrap();
        registry.advance("orders", ModuleState::Validated).unwrap();
        registry.advance("orders", ModuleState::Registered).unwrap();
        registry
            .advance("orders", ModuleState::Initialized)
            .unwrap();
        registry.advance("orders", ModuleState::Ready).unwrap();
        assert!(registry.discover("orders").is_err());
        assert_eq!(registry.state("orders"), Some(ModuleState::Ready));
    }

    struct DynamicServiceProvider {
        fail_boot: bool,
    }

    impl Provider for DynamicServiceProvider {
        fn name(&self) -> &str {
            "dynamic-service"
        }
        fn phase(&self) -> Phase {
            Phase::Modules
        }
        fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
            registry.insert("dynamic-string", Arc::new(String::from("dynamic")))
        }
        fn boot<'a>(
            &'a self,
            _registry: &'a ServiceRegistry,
        ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
            Box::pin(async move {
                if self.fail_boot {
                    Err(BootError::ProviderFailed {
                        provider: self.name().into(),
                        source: "dynamic boot failed".into(),
                    })
                } else {
                    Ok(())
                }
            })
        }
    }

    #[tokio::test]
    async fn dynamic_registration_stages_services_before_atomic_publication() {
        let mut host = LifecycleBoot::new();
        host.boot().await.expect("empty host boots");
        assert!(host.registry().is_frozen());
        host.register_module(Box::new(DynamicServiceProvider { fail_boot: false }))
            .await
            .expect("dynamic provider registers against a staged registry");
        assert!(host.registry().is_frozen());
        assert_eq!(host.registry().get::<String>().unwrap().as_str(), "dynamic");
        assert_eq!(
            host.modules().state("dynamic-service"),
            Some(ModuleState::Ready)
        );
        assert!(matches!(
            host.register_module(Box::new(DynamicServiceProvider { fail_boot: false }))
                .await,
            Err(BootError::DuplicateProvider(_))
        ));
    }

    #[tokio::test]
    async fn failed_dynamic_registration_does_not_publish_partial_services() {
        let mut host = LifecycleBoot::new();
        host.boot().await.expect("empty host boots");
        let error = host
            .register_module(Box::new(DynamicServiceProvider { fail_boot: true }))
            .await
            .expect_err("failed dynamic provider is not published");
        assert!(matches!(error, BootError::ProviderFailed { .. }));
        assert!(!host.registry().contains::<String>());
        assert!(host.registry().is_frozen());
        assert_eq!(
            host.modules().state("dynamic-service"),
            Some(ModuleState::Failed)
        );
    }

    struct FoundationDynamicProvider;

    impl Provider for FoundationDynamicProvider {
        fn name(&self) -> &str {
            "late-foundation"
        }
        fn phase(&self) -> Phase {
            Phase::Foundation
        }
        fn init(&self, _registry: &mut ServiceRegistry) -> Result<(), BootError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn dynamic_registration_cannot_regress_behind_started_phases() {
        let mut host = LifecycleBoot::new();
        host.add_provider(Box::new(P0));
        host.add_provider(Box::new(P1));
        host.boot().await.expect("initial host boots");
        let error = host
            .register_module(Box::new(FoundationDynamicProvider))
            .await
            .expect_err("late foundation provider must be rejected");
        assert!(matches!(error, BootError::DynamicPhaseRegression { .. }));
        assert_eq!(host.modules().state("late-foundation"), None);
        host.shutdown().await.expect("original providers shut down");
    }

    #[tokio::test]
    async fn reprobe_reports_unready_optional_as_degraded_and_blocks_on_required() {
        struct Probe {
            name: &'static str,
            ok: bool,
            optional: bool,
        }
        impl Provider for Probe {
            fn name(&self) -> &str {
                self.name
            }
            fn phase(&self) -> Phase {
                Phase::Foundation
            }
            fn init(&self, _r: &mut ServiceRegistry) -> Result<(), BootError> {
                Ok(())
            }
            fn is_optional(&self) -> bool {
                self.optional
            }
            fn ready<'a>(
                &'a self,
                _r: &'a ServiceRegistry,
            ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
                let ok = self.ok;
                Box::pin(async move {
                    if ok {
                        Ok(())
                    } else {
                        Err(BootError::ProviderFailed {
                            provider: "probe".into(),
                            source: "not ready".into(),
                        })
                    }
                })
            }
        }
        let mut boot = LifecycleBoot::new();
        boot.add_provider(Box::new(Probe {
            name: "good",
            ok: true,
            optional: false,
        }));
        boot.add_provider(Box::new(Probe {
            name: "opt",
            ok: false,
            optional: true,
        }));
        boot.boot().await.expect("optional failure does not fail boot");

        let snap = boot.reprobe_readiness().await;
        assert!(snap.ready, "only an optional provider is unready -> still ready");
        assert_eq!(snap.degraded, vec!["opt".to_string()]);
        assert!(snap.unready.is_empty());
        assert!(snap.providers.iter().any(|p| p.name == "good" && p.ready));
    }
}
