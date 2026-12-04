//! RF10-007 — optional-provider degradation, pinned.
//!
//! Before this increment `Provider::is_optional()` was a declaration nothing
//! read: `LifecycleBoot::boot()` failed the whole boot closed on any provider
//! failure, while `application::LifecycleEngine` skipped optional providers.
//! Two hosts, one flag, opposite semantics. These tests pin the boot now
//! matching the engine, and pin the parts a reader would otherwise have to
//! trust: the failed provider never serves, dependents still start, a mandatory
//! failure still rolls back, and `boot()` returning `Ok` does not mean healthy.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use keel_lifecycle::{BootError, LifecycleBoot, ModuleRegistry, ModuleState, Phase, Provider, ServiceRegistry};

/// Records shutdown calls so rollback can be observed.
#[derive(Default)]
struct Log {
    calls: std::sync::Mutex<Vec<String>>,
}

impl Log {
    fn push(&self, entry: impl Into<String>) {
        self.calls.lock().unwrap().push(entry.into());
    }
    fn entries(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

struct Probe {
    name: &'static str,
    phase: Phase,
    deps: Vec<&'static str>,
    optional: bool,
    fail_at: Option<Stage>,
    log: Arc<Log>,
    shutdowns: Arc<AtomicUsize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Init,
    Boot,
    Ready,
}

impl Probe {
    fn new(name: &'static str, log: Arc<Log>, shutdowns: Arc<AtomicUsize>) -> Self {
        Self {
            name,
            phase: Phase::Kernel,
            deps: vec![],
            optional: false,
            fail_at: None,
            log,
            shutdowns,
        }
    }
    fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
    fn failing(mut self, stage: Stage) -> Self {
        self.fail_at = Some(stage);
        self
    }
    fn depending_on(mut self, dep: &'static str) -> Self {
        self.deps.push(dep);
        self
    }
}

impl Provider for Probe {
    fn name(&self) -> &str {
        self.name
    }
    fn phase(&self) -> Phase {
        self.phase
    }
    fn dependencies(&self) -> Vec<&'static str> {
        self.deps.clone()
    }
    fn is_optional(&self) -> bool {
        self.optional
    }
    fn init(&self, _r: &mut ServiceRegistry) -> Result<(), BootError> {
        self.log.push(format!("init:{}", self.name));
        match self.fail_at {
            Some(Stage::Init) => Err(BootError::MissingService("injected init failure".into())),
            _ => Ok(()),
        }
    }
    fn boot<'a>(
        &'a self,
        _r: &'a ServiceRegistry,
    ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move {
            match self.fail_at {
                Some(Stage::Boot) => Err(BootError::MissingService("injected boot failure".into())),
                _ => Ok(()),
            }
        })
    }
    fn ready<'a>(
        &'a self,
        _r: &'a ServiceRegistry,
    ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move {
            match self.fail_at {
                Some(Stage::Ready) => Err(BootError::MissingService("injected ready failure".into())),
                _ => Ok(()),
            }
        })
    }
    fn shutdown<'a>(
        &'a self,
        _r: &'a ServiceRegistry,
    ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move {
            self.shutdowns.fetch_add(1, Ordering::SeqCst);
            self.log.push(format!("shutdown:{}", self.name));
            Ok(())
        })
    }
}

fn states(modules: &Arc<std::sync::RwLock<ModuleRegistry>>) -> std::collections::HashMap<String, ModuleState> {
    modules.read().unwrap().snapshot()
}

/// The engine has always skipped optional providers. The legacy host must now
/// agree, or the same application boots differently depending on which host
/// runs it.
#[tokio::test]
async fn an_optional_provider_that_fails_boot_is_marked_failed_and_boot_succeeds() {
    let log = Arc::new(Log::default());
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut host = LifecycleBoot::new();
    host.add_provider(Box::new(
        Probe::new("required", Arc::clone(&log), Arc::clone(&shutdowns)),
    ));
    host.add_provider(Box::new(
        Probe::new("optional-dep", Arc::clone(&log), Arc::clone(&shutdowns))
            .optional()
            .failing(Stage::Boot),
    ));

    host.boot()
        .await
        .expect("an optional failure must not fail the boot");

    let modules = host.modules_shared();
    let states = states(&modules);
    assert_eq!(states["required"], ModuleState::Ready);
    assert_eq!(states["optional-dep"], ModuleState::Failed);
    // boot() succeeded, but the host is degraded — and says so.
    assert_eq!(host.failed_optional(), ["optional-dep"]);
    // The failure was not rolled back: only the failed provider is Failed, the
    // healthy one still serves.
    assert_eq!(states["required"].is_serving(), true);
    assert_eq!(states["optional-dep"].is_serving(), false);
    assert_eq!(shutdowns.load(Ordering::SeqCst), 0, "no rollback ran");
}

/// `Failed` is not serving, so the host's `/readyz` gate (which reads
/// `ModuleState::is_serving`) refuses the host — reduced capability must not be
/// reported as healthy.
#[tokio::test]
async fn an_optional_failure_is_not_serving_and_reports_unready() {
    let log = Arc::new(Log::default());
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut host = LifecycleBoot::new();
    host.add_provider(Box::new(
        Probe::new("web", Arc::clone(&log), Arc::clone(&shutdowns))
            .optional()
            .failing(Stage::Ready),
    ));

    host.boot().await.expect("optional failure is tolerated");

    let modules = host.modules_shared();
    let registry = modules.read().unwrap();
    assert_eq!(registry.snapshot()["web"], ModuleState::Failed);
    assert!(!registry.is_serving("web"));
    // The very predicate `/readyz` and the dispatch gate both use:
    assert!(
        registry
            .snapshot()
            .values()
            .any(|state| !state.is_serving()),
        "the unready set must be non-empty"
    );
}

/// No dependency propagation: the ratified trade-off. A dependent of an optional
/// provider that failed is still started. Refusing dependents would make
/// "optional" mean "mandatory for anything that needs it".
#[tokio::test]
async fn a_dependent_of_a_failed_optional_provider_still_starts() {
    let log = Arc::new(Log::default());
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut host = LifecycleBoot::new();
    host.add_provider(Box::new(
        Probe::new("cache", Arc::clone(&log), Arc::clone(&shutdowns))
            .optional()
            .failing(Stage::Boot),
    ));
    host.add_provider(Box::new(
        Probe::new("api", Arc::clone(&log), Arc::clone(&shutdowns)).depending_on("cache"),
    ));

    host.boot().await.expect("dependent start is not gated");

    let modules = host.modules_shared();
    let states = states(&modules);
    assert_eq!(states["cache"], ModuleState::Failed);
    assert_eq!(
        states["api"],
        ModuleState::Ready,
        "dependent starts despite its optional dependency failing"
    );
    // Order is still dependency order: cache's init runs before api's.
    let entries = log.entries();
    let cache_init = entries.iter().position(|e| e == "init:cache").unwrap();
    let api_init = entries.iter().position(|e| e == "init:api").unwrap();
    assert!(cache_init < api_init, "dependency order preserved: {entries:?}");
}

/// A mandatory failure still fails closed and rolls back — the optional path
/// must not weaken the required path.
#[tokio::test]
async fn a_mandatory_failure_still_fails_closed_and_rolls_back() {
    let log = Arc::new(Log::default());
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut host = LifecycleBoot::new();
    host.add_provider(Box::new(
        Probe::new("first", Arc::clone(&log), Arc::clone(&shutdowns)),
    ));
    host.add_provider(Box::new(
        Probe::new("second", Arc::clone(&log), Arc::clone(&shutdowns)).failing(Stage::Boot),
    ));

    let error = host.boot().await.expect_err("mandatory failure must fail the boot");
    match error {
        BootError::ProviderFailed { provider, .. } => assert_eq!(provider, "second"),
        other => panic!("expected ProviderFailed, got {other}"),
    }
    assert!(
        shutdowns.load(Ordering::SeqCst) > 0,
        "rollback must run provider shutdown"
    );
    assert!(host.failed_optional().is_empty());
    // The first attempt consumes the host, as documented.
    assert!(matches!(host.boot().await, Err(BootError::AlreadyBooted)));
}

/// Optionality does not cover `init`. Registration mutates the shared service
/// registry synchronously and a partial registration cannot be undone, so an
/// optional provider that fails `init` still fails the boot closed. This is
/// intentional and pinned: the flag buys tolerance for *runtime* startup, not
/// for a half-written registry.
#[tokio::test]
async fn an_optional_provider_that_fails_init_still_fails_closed() {
    let log = Arc::new(Log::default());
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut host = LifecycleBoot::new();
    host.add_provider(Box::new(
        Probe::new("optional-init", log, shutdowns)
            .optional()
            .failing(Stage::Init),
    ));

    let error = host
        .boot()
        .await
        .expect_err("init failure is never optional");
    match error {
        BootError::ProviderFailed { provider, .. } => assert_eq!(provider, "optional-init"),
        other => panic!("expected ProviderFailed, got {other}"),
    }
}

/// Optionality is per-provider, not a boot-wide switch.
#[tokio::test]
async fn a_clean_boot_reports_no_degradation() {
    let log = Arc::new(Log::default());
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut host = LifecycleBoot::new();
    host.add_provider(Box::new(
        Probe::new("a", Arc::clone(&log), Arc::clone(&shutdowns)).optional(),
    ));
    host.add_provider(Box::new(Probe::new("b", log, shutdowns)));

    host.boot().await.expect("clean boot");
    assert!(host.failed_optional().is_empty());
    let modules = host.modules_shared();
    let registry = modules.read().unwrap();
    assert!(registry.snapshot().values().all(|s| *s == ModuleState::Ready));
}
