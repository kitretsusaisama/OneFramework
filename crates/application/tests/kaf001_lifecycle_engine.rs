//! KAF-001 lifecycle engine conformance.
//!
//! Every test asserts observable behaviour through the real engine entry
//! points (`start`, `shutdown`, `enter_work`, `own_resource`). None asserts
//! construction, and none substitutes a mock for the engine itself: the
//! providers below are test fixtures that record what the engine did to them.
//!
//! Time is paused (`start_paused`) so deadline and drain assertions are
//! deterministic rather than racing the host.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use application::lifecycle::{
    disposer, DisposeFailure, LifecycleEngine, LifecycleError, LifecyclePolicy, Stage, StageOutcome,
};
use eghil_lifecycle::{BootError, Phase, Provider, ServiceRegistry};
use kernel::lifecycle::{AppState, LifecycleState};

type Log = Arc<Mutex<Vec<String>>>;

/// Service published by the foundation provider. A dependent resolves it during
/// `init`, which is what turns "boot order is correct" into an observable fact
/// rather than a claim about a trace: if the order were wrong the dependent's
/// `init` would fail with `MissingService`.
#[derive(Default)]
struct BootLog {
    entries: Mutex<Vec<String>>,
}

struct Probe {
    name: &'static str,
    phase: Phase,
    deps: Vec<&'static str>,
    optional: bool,
    fail: Option<Stage>,
    delay: Duration,
    log: Log,
    publishes_log: bool,
    needs_log: bool,
}

impl Probe {
    fn new(name: &'static str, phase: Phase, log: Log) -> Self {
        Self {
            name,
            phase,
            deps: Vec::new(),
            optional: false,
            fail: None,
            delay: Duration::ZERO,
            log,
            publishes_log: false,
            needs_log: false,
        }
    }

    fn deps(mut self, deps: &[&'static str]) -> Self {
        self.deps = deps.to_vec();
        self
    }

    fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    fn fails_at(mut self, stage: Stage) -> Self {
        self.fail = Some(stage);
        self
    }

    fn delays(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    fn publishes_log(mut self) -> Self {
        self.publishes_log = true;
        self
    }

    fn needs_log(mut self) -> Self {
        self.needs_log = true;
        self
    }

    fn record(&self, entry: String) {
        self.log.lock().unwrap().push(entry);
    }

    fn refusal(&self, stage: Stage) -> BootError {
        BootError::ProviderFailed {
            provider: self.name.to_string(),
            source: format!("{} refused at {}", self.name, stage.as_str()),
        }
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

    fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
        if self.publishes_log {
            registry.insert(self.name, Arc::new(BootLog::default()))?;
        }
        if self.needs_log {
            let published = registry.get::<BootLog>()?;
            published
                .entries
                .lock()
                .unwrap()
                .push(format!("{}:init", self.name));
        }
        self.record(format!("init:{}", self.name));
        if self.fail == Some(Stage::Register) {
            return Err(self.refusal(Stage::Register));
        }
        Ok(())
    }

    fn boot<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> application::lifecycle::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move {
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            self.record(format!("boot:{}", self.name));
            if self.fail == Some(Stage::Start) {
                return Err(self.refusal(Stage::Start));
            }
            Ok(())
        })
    }

    fn ready<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> application::lifecycle::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move {
            self.record(format!("ready:{}", self.name));
            if self.fail == Some(Stage::Ready) {
                return Err(self.refusal(Stage::Ready));
            }
            Ok(())
        })
    }

    fn shutdown<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> application::lifecycle::BoxFuture<'a, Result<(), BootError>> {
        Box::pin(async move {
            if self.delay > Duration::from_secs(1) {
                tokio::time::sleep(self.delay).await;
            }
            self.record(format!("stop:{}", self.name));
            if self.fail == Some(Stage::Stop) {
                return Err(self.refusal(Stage::Stop));
            }
            Ok(())
        })
    }
}

/// The canonical four-phase chain used by most tests.
fn chain(log: &Log) -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(Probe::new("foundation", Phase::Foundation, log.clone()).publishes_log()),
        Arc::new(
            Probe::new("database", Phase::Kernel, log.clone())
                .deps(&["foundation"])
                .needs_log(),
        ),
        Arc::new(
            Probe::new("cache", Phase::Platform, log.clone())
                .deps(&["database"])
                .needs_log(),
        ),
        Arc::new(
            Probe::new("modules", Phase::Modules, log.clone())
                .deps(&["cache"])
                .needs_log(),
        ),
    ]
}

async fn engine_with(providers: Vec<Arc<dyn Provider>>) -> LifecycleEngine {
    let mut engine = LifecycleEngine::with_default_policy().expect("default policy is valid");
    for provider in providers {
        engine
            .add_provider(provider)
            .expect("registration accepted");
    }
    engine
}

fn entries(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

// ---- P1: composition and staged start ------------------------------------

#[tokio::test(start_paused = true)]
async fn start_publishes_ready_freezes_registry_and_activates_every_provider() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;

    engine.start().await.expect("chain boots");

    assert_eq!(engine.state(), AppState::Ready);
    assert!(
        engine.services().is_frozen(),
        "registry must freeze at Ready"
    );
    assert!(!engine.is_degraded());
    for name in ["foundation", "database", "cache", "modules"] {
        assert_eq!(
            engine.component_state(name),
            Some(LifecycleState::Active),
            "{name} must be Active"
        );
    }
    assert!(engine.leak_report().is_clean());
}

#[tokio::test(start_paused = true)]
async fn dependency_order_is_proven_by_service_visibility_not_just_by_trace() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine
        .start()
        .await
        .expect("dependents resolve what dependencies published");

    // Each dependent's `init` called registry.get::<BootLog>() and succeeded.
    // Reversing the order would have produced MissingService instead.
    let published = engine
        .services()
        .get::<BootLog>()
        .expect("published service");
    let recorded = published.entries.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec!["database:init", "cache:init", "modules:init"]
    );
}

#[tokio::test(start_paused = true)]
async fn boot_order_is_deterministic_across_repeated_runs() {
    let mut sequences = Vec::new();
    for _ in 0..5 {
        let log = Log::default();
        let mut engine = engine_with(chain(&log)).await;
        engine.start().await.expect("boots");
        sequences.push(engine.trace().sequence());
    }
    for sequence in &sequences[1..] {
        assert_eq!(
            sequence, &sequences[0],
            "boot order must not vary between runs"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn same_phase_providers_tie_break_by_name() {
    let log = Log::default();
    // Deliberately registered out of alphabetical order.
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("zulu", Phase::Platform, log.clone())),
        Arc::new(Probe::new("alpha", Phase::Platform, log.clone())),
        Arc::new(Probe::new("mike", Phase::Platform, log.clone())),
    ])
    .await;
    engine.start().await.expect("boots");

    assert_eq!(
        engine.trace().completed_in_order(Stage::Register),
        vec!["alpha", "mike", "zulu"]
    );
}

#[tokio::test(start_paused = true)]
async fn duplicate_provider_name_is_refused_at_registration() {
    let log = Log::default();
    let mut engine = LifecycleEngine::with_default_policy().unwrap();
    engine
        .add_provider(Arc::new(Probe::new("dup", Phase::Foundation, log.clone())))
        .unwrap();
    let error = engine
        .add_provider(Arc::new(Probe::new("dup", Phase::Kernel, log.clone())))
        .expect_err("duplicate name must be refused");
    assert!(matches!(error, LifecycleError::Duplicate { .. }));
}

#[tokio::test(start_paused = true)]
async fn unknown_dependency_fails_composition_and_starts_nothing() {
    let log = Log::default();
    let mut engine = engine_with(vec![Arc::new(
        Probe::new("orphan", Phase::Kernel, log.clone()).deps(&["does-not-exist"]),
    )])
    .await;

    let error = engine
        .start()
        .await
        .expect_err("unknown dependency must fail");
    assert!(matches!(error, LifecycleError::MissingDependency { .. }));
    assert_eq!(engine.state(), AppState::Failed);
    assert!(
        entries(&log).is_empty(),
        "no provider may run before composition succeeds"
    );
}

#[tokio::test(start_paused = true)]
async fn dependency_cycle_is_refused_and_names_the_cycle() {
    let log = Log::default();
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("a", Phase::Kernel, log.clone()).deps(&["b"])),
        Arc::new(Probe::new("b", Phase::Kernel, log.clone()).deps(&["a"])),
    ])
    .await;

    let error = engine.start().await.expect_err("cycle must fail");
    match error {
        LifecycleError::DependencyCycle { names } => {
            assert!(
                names.iter().any(|n| n == "a"),
                "cycle must name a: {names:?}"
            );
            assert!(
                names.iter().any(|n| n == "b"),
                "cycle must name b: {names:?}"
            );
        }
        other => panic!("expected DependencyCycle, got {other:?}"),
    }
    assert_eq!(engine.state(), AppState::Failed);
    assert!(entries(&log).is_empty());
}

#[tokio::test(start_paused = true)]
async fn di_graph_cycle_is_caught_by_the_production_start_path() {
    let log = Log::default();
    let mut engine = engine_with(vec![Arc::new(Probe::new(
        "solo",
        Phase::Foundation,
        log.clone(),
    ))])
    .await;

    struct A;
    struct B;
    engine.container().declare_dependency::<A, B>();
    engine.container().declare_dependency::<B, A>();

    let error = engine
        .start()
        .await
        .expect_err("declared DI cycle must fail start");
    assert!(matches!(error, LifecycleError::DependencyCycle { .. }));
    assert_eq!(engine.state(), AppState::Failed);
    assert!(
        entries(&log).is_empty(),
        "DI validation runs before any provider executes"
    );
}

// ---- P3: provider failure, rollback, optional degradation ----------------

#[tokio::test(start_paused = true)]
async fn mandatory_boot_failure_rolls_back_started_providers_in_reverse() {
    let log = Log::default();
    let mut providers = chain(&log);
    providers.push(Arc::new(
        Probe::new("broken", Phase::Modules, log.clone())
            .deps(&["modules"])
            .fails_at(Stage::Start),
    ));
    let mut engine = engine_with(providers).await;

    let error = engine
        .start()
        .await
        .expect_err("mandatory failure must fail start");
    assert!(matches!(error, LifecycleError::ProviderFailed { .. }));
    assert_eq!(engine.state(), AppState::Failed);
    assert_ne!(engine.state(), AppState::Ready);

    let recorded = entries(&log);
    let stops: Vec<&String> = recorded.iter().filter(|e| e.starts_with("stop:")).collect();
    assert_eq!(
        stops,
        vec![
            "stop:modules",
            "stop:cache",
            "stop:database",
            "stop:foundation"
        ],
        "rollback must unwind in reverse boot order"
    );
    assert!(
        recorded.contains(&"boot:broken".to_string()),
        "the failing provider must have attempted boot before failing: {recorded:?}"
    );
    assert_eq!(
        engine.component_state("broken"),
        Some(LifecycleState::Failed)
    );
}

#[tokio::test(start_paused = true)]
async fn init_failure_leaves_nothing_started_and_nothing_to_roll_back() {
    let log = Log::default();
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("first", Phase::Foundation, log.clone())),
        Arc::new(
            Probe::new("second", Phase::Kernel, log.clone())
                .deps(&["first"])
                .fails_at(Stage::Register),
        ),
    ])
    .await;

    let error = engine
        .start()
        .await
        .expect_err("init failure must fail start");
    assert!(matches!(error, LifecycleError::ProviderFailed { .. }));
    assert_eq!(engine.state(), AppState::Failed);
    let recorded = entries(&log);
    assert!(recorded.contains(&"init:first".to_string()));
    assert!(
        !recorded.iter().any(|e| e.starts_with("boot:")),
        "registration pass completes before any boot: {recorded:?}"
    );
    assert!(
        !recorded.iter().any(|e| e.starts_with("stop:")),
        "nothing was started, so nothing is shut down: {recorded:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn readiness_probe_failure_prevents_readiness() {
    let log = Log::default();
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("base", Phase::Foundation, log.clone())),
        Arc::new(
            Probe::new("probe", Phase::Kernel, log.clone())
                .deps(&["base"])
                .fails_at(Stage::Ready),
        ),
    ])
    .await;

    let error = engine
        .start()
        .await
        .expect_err("failed readiness must fail start");
    assert!(matches!(error, LifecycleError::ProviderFailed { .. }));
    assert_eq!(error.stage(), Some(Stage::Ready));
    assert_eq!(engine.state(), AppState::Failed);
    assert!(
        entries(&log).contains(&"stop:base".to_string()),
        "base must be rolled back"
    );
}

#[tokio::test(start_paused = true)]
async fn optional_provider_failure_degrades_the_application_but_it_still_serves() {
    let log = Log::default();
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("base", Phase::Foundation, log.clone())),
        Arc::new(
            Probe::new("nice-to-have", Phase::Platform, log.clone())
                .deps(&["base"])
                .optional()
                .fails_at(Stage::Start),
        ),
    ])
    .await;

    engine
        .start()
        .await
        .expect("optional failure must not fail the application");
    assert_eq!(engine.state(), AppState::Ready);
    assert!(engine.is_degraded());
    assert_eq!(engine.failed_optional(), ["nice-to-have"]);
    assert_eq!(
        engine.component_state("nice-to-have"),
        Some(LifecycleState::Failed)
    );
    assert_eq!(engine.component_state("base"), Some(LifecycleState::Active));
}

#[tokio::test(start_paused = true)]
async fn a_mandatory_provider_is_not_silently_skipped() {
    let log = Log::default();
    let mut engine = engine_with(vec![Arc::new(
        Probe::new("required", Phase::Foundation, log.clone()).fails_at(Stage::Start),
    )])
    .await;
    assert!(
        engine.start().await.is_err(),
        "default providers are mandatory"
    );
    assert_eq!(engine.state(), AppState::Failed);
}

// ---- P6: cancellation, deadlines, drain, disposal ------------------------

#[tokio::test(start_paused = true)]
async fn cancellation_during_boot_yields_cancelled_and_never_ready() {
    let log = Log::default();
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("base", Phase::Foundation, log.clone())),
        Arc::new(
            Probe::new("slow", Phase::Kernel, log.clone())
                .deps(&["base"])
                .delays(Duration::from_secs(30)),
        ),
    ])
    .await;

    let token = engine.cancellation_token();
    let handle = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        token.cancel();
    });

    let error = engine
        .start()
        .await
        .expect_err("cancellation must abort start");
    handle.await.unwrap();
    assert!(matches!(error, LifecycleError::Cancelled { .. }));
    assert_eq!(engine.state(), AppState::Cancelled);
    assert_ne!(engine.state(), AppState::Ready);
    assert!(
        entries(&log).contains(&"stop:base".to_string()),
        "rollback must still shut down the provider that did start"
    );
}

#[tokio::test(start_paused = true)]
async fn start_deadline_reports_the_providers_that_never_ran() {
    let log = Log::default();
    let policy = LifecyclePolicy {
        start_deadline: Duration::from_millis(100),
        ..LifecyclePolicy::default()
    };
    let mut engine = LifecycleEngine::new(policy).unwrap();
    engine
        .add_provider(Arc::new(
            Probe::new("slow", Phase::Foundation, log.clone()).delays(Duration::from_secs(60)),
        ))
        .unwrap();
    engine
        .add_provider(Arc::new(
            Probe::new("never", Phase::Kernel, log.clone()).deps(&["slow"]),
        ))
        .unwrap();

    let error = engine.start().await.expect_err("deadline must fire");
    match error {
        LifecycleError::DeadlineExceeded { pending, stage, .. } => {
            assert_eq!(stage, Stage::Start);
            assert!(pending.contains(&"slow".to_string()));
        }
        other => panic!("expected DeadlineExceeded, got {other:?}"),
    }
    assert_eq!(engine.state(), AppState::Failed);
}

#[tokio::test(start_paused = true)]
async fn work_is_admitted_only_while_ready_and_refused_once_drain_begins() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;

    assert!(
        engine.enter_work().is_err(),
        "Created application admits no work"
    );
    engine.start().await.unwrap();
    let permit = engine.enter_work().expect("Ready application admits work");
    assert_eq!(engine.in_flight(), 1);
    drop(permit);
    assert_eq!(engine.in_flight(), 0);

    engine.shutdown().await.expect("clean shutdown");
    assert!(
        engine.enter_work().is_err(),
        "Stopped application admits no work"
    );
}

#[tokio::test(start_paused = true)]
async fn drain_waits_for_in_flight_work_to_finish() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();

    let permit = engine.enter_work().unwrap();
    let release = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        drop(permit);
    });

    engine.shutdown().await.expect("drain completes");
    release.await.unwrap();
    assert_eq!(engine.in_flight(), 0);
    assert_eq!(engine.state(), AppState::Stopped);
    let drain = engine
        .trace()
        .events()
        .into_iter()
        .filter(|e| e.stage == Stage::Drain && e.provider == "<application>")
        .last()
        .expect("drain was traced");
    assert_eq!(drain.outcome, StageOutcome::Completed);
}

#[tokio::test(start_paused = true)]
async fn drain_deadline_forces_stop_while_work_is_still_in_flight() {
    let log = Log::default();
    let policy = LifecyclePolicy {
        drain_deadline: Duration::from_millis(50),
        ..LifecyclePolicy::default()
    };
    let mut engine = LifecycleEngine::new(policy).unwrap();
    for provider in chain(&log) {
        engine.add_provider(provider).unwrap();
    }
    engine.start().await.unwrap();

    // Held for the whole test: the deadline, not the work, must end the drain.
    let _stuck = engine.enter_work().unwrap();
    engine.shutdown().await.expect("shutdown still completes");

    assert_eq!(engine.state(), AppState::Stopped);
    let drain = engine
        .trace()
        .events()
        .into_iter()
        .find(|e| e.stage == Stage::Drain && e.outcome == StageOutcome::TimedOut)
        .expect("drain timeout must be recorded, not hidden");
    assert_eq!(drain.provider, "<application>");
    assert_eq!(
        engine.in_flight(),
        1,
        "the stuck permit is still counted, not erased"
    );
}

#[tokio::test(start_paused = true)]
async fn shutdown_stops_providers_in_reverse_dependency_order() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();
    log.lock().unwrap().clear();

    engine.shutdown().await.expect("clean shutdown");
    assert_eq!(
        entries(&log),
        vec![
            "stop:modules",
            "stop:cache",
            "stop:database",
            "stop:foundation"
        ]
    );
    assert_eq!(engine.state(), AppState::Stopped);
    for name in ["foundation", "database", "cache", "modules"] {
        assert_eq!(engine.component_state(name), Some(LifecycleState::Stopped));
    }
}

#[tokio::test(start_paused = true)]
async fn resources_are_disposed_in_reverse_dependency_order() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();

    let disposal = Log::default();
    let pool = engine
        .own_resource(
            "database",
            "pool",
            "primary",
            vec![],
            disposer({
                let disposal = disposal.clone();
                move || {
                    let disposal = disposal.clone();
                    async move {
                        disposal.lock().unwrap().push("pool".to_string());
                        Ok(())
                    }
                }
            }),
        )
        .unwrap();
    engine
        .own_resource(
            "cache",
            "connection",
            "redis",
            vec![pool],
            disposer({
                let disposal = disposal.clone();
                move || {
                    let disposal = disposal.clone();
                    async move {
                        disposal.lock().unwrap().push("redis".to_string());
                        Ok(())
                    }
                }
            }),
        )
        .unwrap();

    engine.shutdown().await.expect("clean shutdown");
    assert_eq!(
        entries(&disposal),
        vec!["redis", "pool"],
        "a dependent resource must be disposed before its dependency"
    );
    assert!(engine.leak_report().is_clean());
}

#[tokio::test(start_paused = true)]
async fn a_failing_disposer_is_aggregated_and_reported_as_an_outstanding_leak() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();

    engine
        .own_resource(
            "database",
            "pool",
            "bad",
            vec![],
            disposer(|| async { Err("close failed: descriptor still open".to_string()) }),
        )
        .unwrap();
    engine
        .own_resource(
            "cache",
            "connection",
            "good",
            vec![],
            disposer(|| async { Ok(()) }),
        )
        .unwrap();

    let error = engine
        .shutdown()
        .await
        .expect_err("disposal failure must surface");
    match &error {
        LifecycleError::Disposal { failures } => {
            assert!(
                failures
                    .iter()
                    .any(|f: &DisposeFailure| f.target.contains("bad")),
                "the failing resource must be named: {failures:?}"
            );
            assert!(
                failures
                    .iter()
                    .any(|f| f.reason.contains("descriptor still open")),
                "the cause must survive: {failures:?}"
            );
        }
        other => panic!("expected Disposal, got {other:?}"),
    }
    assert_eq!(
        engine.state(),
        AppState::Stopped,
        "teardown still reaches Stopped"
    );
    assert!(
        !engine.leak_report().is_clean(),
        "an undisposed resource is a leak"
    );
    assert!(engine.leak_report().describe().contains("bad"));
}

#[tokio::test(start_paused = true)]
async fn one_failing_provider_shutdown_does_not_strand_the_others() {
    let log = Log::default();
    let mut engine = engine_with(vec![
        Arc::new(Probe::new("base", Phase::Foundation, log.clone())),
        Arc::new(
            Probe::new("middle", Phase::Kernel, log.clone())
                .deps(&["base"])
                .fails_at(Stage::Stop),
        ),
        Arc::new(Probe::new("top", Phase::Modules, log.clone()).deps(&["middle"])),
    ])
    .await;
    engine.start().await.unwrap();
    log.lock().unwrap().clear();

    let error = engine
        .shutdown()
        .await
        .expect_err("shutdown failure must surface");
    assert!(matches!(error, LifecycleError::Disposal { .. }));
    let recorded = entries(&log);
    assert!(recorded.contains(&"stop:top".to_string()));
    assert!(recorded.contains(&"stop:middle".to_string()));
    assert!(
        recorded.contains(&"stop:base".to_string()),
        "a failing provider must not prevent the rest of teardown: {recorded:?}"
    );
    assert_eq!(engine.state(), AppState::Stopped);
}

#[tokio::test(start_paused = true)]
async fn a_hanging_disposer_hits_its_deadline_instead_of_blocking_shutdown() {
    let log = Log::default();
    let policy = LifecyclePolicy {
        dispose_deadline: Duration::from_millis(40),
        ..LifecyclePolicy::default()
    };
    let mut engine = LifecycleEngine::new(policy).unwrap();
    for provider in chain(&log) {
        engine.add_provider(provider).unwrap();
    }
    engine.start().await.unwrap();
    engine
        .own_resource(
            "database",
            "pool",
            "hung",
            vec![],
            disposer(|| async {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                Ok(())
            }),
        )
        .unwrap();

    let error = engine
        .shutdown()
        .await
        .expect_err("hung disposer must be reported");
    match error {
        LifecycleError::Disposal { failures } => {
            assert!(failures.iter().any(|f| f.reason.contains("deadline")));
        }
        other => panic!("expected Disposal, got {other:?}"),
    }
    assert_eq!(engine.state(), AppState::Stopped);
}

#[tokio::test(start_paused = true)]
async fn double_shutdown_is_refused_rather_than_re_running_teardown() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();
    engine.shutdown().await.unwrap();
    log.lock().unwrap().clear();

    let error = engine
        .shutdown()
        .await
        .expect_err("second shutdown must be refused");
    assert!(matches!(error, LifecycleError::InvalidTransition { .. }));
    assert!(entries(&log).is_empty(), "teardown must not run twice");
}

#[tokio::test(start_paused = true)]
async fn a_second_start_is_refused() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();
    let error = engine.start().await.expect_err("start is not re-entrant");
    assert!(matches!(error, LifecycleError::InvalidTransition { .. }));
}

#[tokio::test(start_paused = true)]
async fn providers_cannot_be_added_after_composition() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();
    let error = engine
        .add_provider(Arc::new(Probe::new("late", Phase::Modules, log.clone())))
        .expect_err("post-Ready registration must be refused");
    assert!(matches!(error, LifecycleError::Registration { .. }));
}

#[tokio::test(start_paused = true)]
async fn early_release_runs_the_disposer_and_frees_the_resource() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();

    let disposed = Log::default();
    let id = engine
        .own_resource(
            "database",
            "pool",
            "temporary",
            vec![],
            disposer({
                let disposed = disposed.clone();
                move || {
                    let disposed = disposed.clone();
                    async move {
                        disposed.lock().unwrap().push("temporary".to_string());
                        Ok(())
                    }
                }
            }),
        )
        .unwrap();

    engine.release_resource(id).await.expect("early release");
    assert_eq!(entries(&disposed), vec!["temporary"]);
    assert!(engine.leak_report().is_clean());
    engine.shutdown().await.unwrap();
    assert_eq!(
        entries(&disposed).len(),
        1,
        "disposer must run exactly once"
    );
}

#[tokio::test(start_paused = true)]
async fn a_resource_cannot_depend_on_one_that_is_not_held() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();

    let error = engine
        .own_resource(
            "cache",
            "connection",
            "orphan",
            vec![kernel::lifecycle::ResourceId(999)],
            disposer(|| async { Ok(()) }),
        )
        .expect_err("unknown dependency must be refused");
    assert!(matches!(error, LifecycleError::Ownership { .. }));
}

// ---- P3/P6: operational provider control ---------------------------------

#[tokio::test(start_paused = true)]
async fn degrade_recover_and_disable_follow_the_kernel_transition_table() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();

    engine.degrade("cache").expect("Active -> Degraded");
    assert_eq!(
        engine.component_state("cache"),
        Some(LifecycleState::Degraded)
    );
    assert!(engine.is_degraded());

    engine.recover("cache").expect("Degraded -> Active");
    assert_eq!(
        engine.component_state("cache"),
        Some(LifecycleState::Active)
    );

    engine.disable("cache").expect("Active -> Disabled");
    assert_eq!(
        engine.component_state("cache"),
        Some(LifecycleState::Disabled)
    );
    assert!(
        engine.recover("cache").is_err(),
        "Disabled is terminal; recovery must be refused"
    );
}

#[tokio::test(start_paused = true)]
async fn operational_control_is_refused_before_readiness() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    let error = engine.degrade("cache").expect_err("not serving yet");
    assert!(matches!(error, LifecycleError::Unauthorized { .. }));
}

#[tokio::test(start_paused = true)]
async fn unknown_provider_control_is_refused() {
    let log = Log::default();
    let mut engine = engine_with(chain(&log)).await;
    engine.start().await.unwrap();
    assert!(engine.degrade("not-registered").is_err());
}

// ---- P7: error taxonomy and causal chain ---------------------------------

#[tokio::test(start_paused = true)]
async fn each_failure_class_keeps_a_distinct_code_and_category() {
    use kernel::error::{AppError, ErrorCategory};

    let cases: Vec<(LifecycleError, &str, ErrorCategory)> = vec![
        (
            LifecycleError::InvalidTransition {
                from: AppState::Ready,
                to: AppState::Created,
            },
            "ERR_LIFECYCLE_TRANSITION",
            ErrorCategory::Conflict,
        ),
        (
            LifecycleError::MissingDependency {
                provider: "a".into(),
                dependency: "b".into(),
            },
            "ERR_LIFECYCLE_DEPENDENCY",
            ErrorCategory::Validation,
        ),
        (
            LifecycleError::DependencyCycle {
                names: vec!["a".into(), "b".into()],
            },
            "ERR_LIFECYCLE_CYCLE",
            ErrorCategory::Validation,
        ),
        (
            LifecycleError::cancelled(Stage::Start),
            "ERR_LIFECYCLE_CANCELLED",
            ErrorCategory::Conflict,
        ),
        (
            LifecycleError::ownership("leak"),
            "ERR_LIFECYCLE_OWNERSHIP",
            ErrorCategory::Conflict,
        ),
        (
            LifecycleError::Unauthorized {
                reason: "no".into(),
            },
            "ERR_LIFECYCLE_UNAUTHORIZED",
            ErrorCategory::Authorization,
        ),
    ];

    let mut codes = Vec::new();
    for (error, code, category) in cases {
        let converted: AppError = error.into();
        assert_eq!(converted.code, code);
        assert_eq!(converted.category, category);
        codes.push(converted.code);
    }
    let unique: std::collections::HashSet<_> = codes.iter().collect();
    assert_eq!(
        unique.len(),
        codes.len(),
        "codes must not collapse into one bucket"
    );
}

#[tokio::test(start_paused = true)]
async fn provider_failure_preserves_the_causal_chain() {
    let log = Log::default();
    let mut engine = engine_with(vec![Arc::new(
        Probe::new("explodes", Phase::Foundation, log.clone()).fails_at(Stage::Start),
    )])
    .await;

    let error = engine.start().await.expect_err("must fail");
    let chain = application::lifecycle::errors::diagnostic_chain(&error);
    assert!(chain.len() >= 2, "the source must survive, got {chain:?}");
    assert!(
        chain
            .iter()
            .any(|link| link.contains("explodes refused at start")),
        "the provider's own cause text must be reachable: {chain:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn boot_error_variants_keep_their_identity_through_the_mapping() {
    use application::lifecycle::contract::lifecycle_error_from_boot;

    let cycle = lifecycle_error_from_boot(
        "p",
        Stage::Validate,
        BootError::DependencyCycle(vec!["a".into(), "b".into()]),
    );
    assert!(matches!(cycle, LifecycleError::DependencyCycle { .. }));

    let frozen = lifecycle_error_from_boot("p", Stage::Register, BootError::Frozen);
    assert!(matches!(frozen, LifecycleError::Registration { .. }));

    let missing =
        lifecycle_error_from_boot("p", Stage::Register, BootError::MissingService("x".into()));
    assert!(matches!(missing, LifecycleError::MissingDependency { .. }));

    let duplicate = lifecycle_error_from_boot(
        "p",
        Stage::Register,
        BootError::DuplicateProvider("x".into()),
    );
    assert!(matches!(duplicate, LifecycleError::Duplicate { .. }));

    let already_booted = lifecycle_error_from_boot("p", Stage::Start, BootError::AlreadyBooted);
    assert!(matches!(
        already_booted,
        LifecycleError::BootAlreadyAttempted
    ));

    let stopped = lifecycle_error_from_boot("p", Stage::Stop, BootError::Stopped);
    assert!(matches!(stopped, LifecycleError::HostStopped));

    let shutdown = lifecycle_error_from_boot(
        "p",
        Stage::Stop,
        BootError::ShutdownFailures(vec!["provider-a: shutdown failed".into()]),
    );
    assert!(
        matches!(shutdown, LifecycleError::Disposal { failures } if failures.len() == 1 && failures[0].target == "provider-a")
    );

    let phase_regression = lifecycle_error_from_boot(
        "p",
        Stage::Register,
        BootError::DynamicPhaseRegression {
            provider: "late-foundation".into(),
            phase: Phase::Foundation,
            latest_started_phase: Phase::Platform,
        },
    );
    assert!(matches!(
        phase_regression,
        LifecycleError::DynamicPhaseRegression { .. }
    ));
}

// ---- policy --------------------------------------------------------------

#[test]
fn policy_refuses_a_zero_deadline_instead_of_treating_it_as_unbounded() {
    let policy = LifecyclePolicy {
        drain_deadline: Duration::ZERO,
        ..LifecyclePolicy::default()
    };
    let error = LifecycleEngine::new(policy).expect_err("zero deadline must be refused");
    match error {
        LifecycleError::Configuration { field, .. } => assert_eq!(field, "drain_deadline"),
        other => panic!("expected Configuration, got {other:?}"),
    }
}

#[test]
fn policy_refuses_an_unbounded_recursion_depth() {
    let policy = LifecyclePolicy {
        max_dependency_depth: 0,
        ..LifecyclePolicy::default()
    };
    assert!(LifecycleEngine::new(policy).is_err());
    let policy = LifecyclePolicy {
        max_dependency_depth: usize::MAX,
        ..LifecyclePolicy::default()
    };
    assert!(LifecycleEngine::new(policy).is_err());
}

#[tokio::test(start_paused = true)]
async fn an_empty_composition_starts_and_stops_cleanly() {
    let mut engine = LifecycleEngine::with_default_policy().unwrap();
    engine
        .start()
        .await
        .expect("an application with no providers is valid");
    assert_eq!(engine.state(), AppState::Ready);
    assert!(engine.services().is_frozen());
    engine.shutdown().await.expect("clean shutdown");
    assert_eq!(engine.state(), AppState::Stopped);
    assert!(engine.leak_report().is_clean());
}
