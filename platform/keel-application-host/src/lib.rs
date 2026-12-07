//! The public boot path of an application.
//!
//! `keel_lifecycle::LifecycleBoot` is the boot engine — phase/name order,
//! typed dependency topo-sort, init, async boot and the freeze. This crate is
//! the composition surface over it that an application outside this workspace
//! consumes through the `keel` facade:
//!
//! - [`ApplicationHost::builder`] collects adapters ([`keel_lifecycle::Provider`]s)
//!   and an optional [`ApplicationPlan`], then boots them once.
//! - The builder also owns the process's [`application::Container`] — the DI
//!   kernel. It is registered before boot, so a `Provider::init` can resolve
//!   from it, and frozen after boot, so no provider can grow the graph later.
//!   [`Host::container`] hands back the same object the providers saw.
//! - [`Host`] derefs to the lifecycle host, so the registry, module states and
//!   `register_module` are the same objects boot populated — not copies.
//! - The plan is a *product* of the host with an explicit state: attached
//!   before boot via [`ApplicationBuilder::with_plan`], or after boot via
//!   [`Host::attach_plan`]. A host whose plan is not attached answers `503`
//!   with a coded body — never a fabricated empty document.
//! - [`Host::router`] serves the reserved operational paths and
//!   [`Host::into_router`] mounts the application's router as the fallback, so
//!   neither side can shadow the other.
//!
//! # Reserved paths (host contract v1)
//!
//! | Path | Answer |
//! |---|---|
//! | `GET /healthz` | `200 ok` while the host process is serving |
//! | `GET /readyz` | `200` when every tracked module is serving, else `503` |
//! | `GET /_host/plan` | the ADR 0027 plan document and hash, or `503 HOST_PLAN_ABSENT` |
//! | `GET /_host/modules` | the runtime module-state snapshot |
//!
//! # Example
//!
//! ```no_run
//! use keel_application_host::ApplicationHost;
//! use keel_registry::{ApplicationPlan, MiddlewareCatalog, PlatformGraph};
//!
//! # #[tokio::main]
//! # async fn main() {
//! let graph = PlatformGraph::compile(Vec::new()).expect("the application graph compiles");
//! let plan = ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin())
//!     .expect("the plan derives from the graph");
//!
//! let host = ApplicationHost::builder()
//!     .with_plan(plan)
//!     .boot()
//!     .await
//!     .expect("the host boots");
//!
//! // `host.registry()` is the booted service registry; the application's own
//! // routes mount as the fallback of the host's reserved paths.
//! let _app = host.into_router(axum::Router::new());
//! # }
//! ```

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use keel_foundation::Clock;
use keel_lifecycle::{BootError, LifecycleBoot as LifecycleHost, ModuleState, Provider};
use keel_registry::ApplicationPlan;
use serde_json::json;

/// The coded body of `GET /_host/plan` while no plan is attached.
pub const PLAN_ABSENT_CODE: &str = "HOST_PLAN_ABSENT";

/// A boot refusal. The lifecycle error is kept whole: the host adds a public
/// entry point, not a second taxonomy.
#[derive(Debug)]
pub enum HostError {
    Boot(BootError),
    Shutdown(BootError),
    BuilderConsumed,
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Boot(error) => write!(f, "host boot failed: {error}"),
            Self::Shutdown(error) => write!(f, "host shutdown failed: {error}"),
            Self::BuilderConsumed => write!(f, "host builder has already attempted boot"),
        }
    }
}

impl std::error::Error for HostError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Boot(error) | Self::Shutdown(error) => Some(error),
            Self::BuilderConsumed => None,
        }
    }
}

impl From<BootError> for HostError {
    fn from(error: BootError) -> Self {
        Self::Boot(error)
    }
}

/// The one public boot path.
pub struct ApplicationHost;

impl ApplicationHost {
    pub fn builder() -> ApplicationBuilder {
        ApplicationBuilder {
            plan: None,
            clock: None,
            adapters: Vec::new(),
            container: Arc::new(application::Container::new()),
            boot_attempted: false,
        }
    }
}

/// Collects adapters and the optional plan, then boots once.
pub struct ApplicationBuilder {
    plan: Option<ApplicationPlan>,
    clock: Option<Arc<dyn Clock>>,
    adapters: Vec<Box<dyn Provider>>,
    /// The DI kernel for this process. Created with the builder so a caller can
    /// seed singletons before boot, and frozen once boot completes.
    container: Arc<application::Container>,
    boot_attempted: bool,
}

impl ApplicationBuilder {
    /// The container this builder will boot. Registrations made here are
    /// visible to every provider's `init`, and survive into the booted `Host`.
    pub fn container(&self) -> &Arc<application::Container> {
        &self.container
    }
    /// Attach the ADR 0027 plan before boot. An application whose graph gate
    /// runs after provider boot attaches it with [`Host::attach_plan`] instead.
    pub fn with_plan(&mut self, plan: ApplicationPlan) -> &mut Self {
        self.plan = Some(plan);
        self
    }

    /// Inject the clock every provider reads instead of wall time.
    pub fn with_clock(&mut self, clock: Arc<dyn Clock>) -> &mut Self {
        self.clock = Some(clock);
        self
    }

    /// Add one adapter (a lifecycle provider).
    pub fn add_adapter(&mut self, adapter: Box<dyn Provider>) -> &mut Self {
        self.adapters.push(adapter);
        self
    }

    /// Add every adapter in `adapters`, in iteration order.
    pub fn with_adapters(
        &mut self,
        adapters: impl IntoIterator<Item = Box<dyn Provider>>,
    ) -> &mut Self {
        self.adapters.extend(adapters);
        self
    }

    /// Boot the lifecycle host and return it with the plan carrier attached.
    ///
    /// The boot algorithm is `keel_lifecycle::LifecycleBoot::boot`: sort by
    /// phase and name, order by the declared dependency graph (a cycle or a
    /// missing dependency refuses), init every provider, boot every provider,
    /// then freeze the registry.
    pub async fn boot(&mut self) -> Result<Host, HostError> {
        if self.boot_attempted {
            return Err(HostError::BuilderConsumed);
        }
        // Once an attempt begins, the builder is consumed even if a provider
        // fails. Reusing partially moved providers/plan state is unsafe.
        self.boot_attempted = true;
        let mut lifecycle = match self.clock.take() {
            Some(clock) => LifecycleHost::new().with_clock(clock),
            None => LifecycleHost::new(),
        };
        // The DI kernel is registered before any provider: an `init` may need
        // to resolve (or contribute to) the service graph, and the graph must
        // be closed before the application starts serving.
        lifecycle.insert_bootstrap_service("application.container", Arc::clone(&self.container))?;
        if let Some(plan) = self.plan.as_ref() {
            lifecycle.insert_bootstrap_service("application.plan", Arc::new(plan.clone()))?;
        }
        for adapter in std::mem::take(&mut self.adapters) {
            lifecycle.add_provider(adapter);
        }
        lifecycle.boot().await?;
        // Boot is the last moment registrations are legal. Freezing publishes
        // that fact instead of leaving "no late registration" a convention.
        self.container.freeze();
        let readiness = lifecycle.readiness_probe();
        let shared = Arc::new(HostShared {
            plan: RwLock::new(self.plan.take().map(PlanRecord::new)),
            modules: lifecycle.modules_shared(),
            booted: Arc::new(AtomicBool::new(true)),
            readiness,
        });
        Ok(Host {
            lifecycle,
            shared,
            container: Arc::clone(&self.container),
        })
    }
}

struct PlanRecord {
    plan: ApplicationPlan,
    hash: String,
}

impl PlanRecord {
    fn new(plan: ApplicationPlan) -> Self {
        let hash = plan.hash();
        Self { plan, hash }
    }
}

/// State behind the reserved host routes. The plan cell is shared with the
/// `Host`, so `attach_plan` after boot is visible to already-built routers.
struct HostShared {
    plan: RwLock<Option<PlanRecord>>,
    modules: Arc<RwLock<keel_lifecycle::ModuleRegistry>>,
    /// Shared process-host lifecycle flag observed by already-built routers.
    booted: Arc<AtomicBool>,
    /// Probe inputs snapshotted at boot so `/readyz` re-runs `ready()` live.
    readiness: keel_lifecycle::ReadinessProbeHandle,
}

#[derive(Clone)]
struct RouterState(Arc<HostShared>);

/// A booted host: the lifecycle host plus the plan carrier and the reserved
/// operational routes.
pub struct Host {
    lifecycle: LifecycleHost,
    shared: Arc<HostShared>,
    container: Arc<application::Container>,
}

impl Host {
    /// The DI kernel this host booted. Frozen by the time the host exists, so
    /// resolution is the only permitted operation.
    pub fn container(&self) -> &Arc<application::Container> {
        &self.container
    }
    /// Attach (or replace) the plan after boot. Replacement is deliberate:
    /// a hot reload that recompiles the graph swaps the document the
    /// operational edge serves, and the hash moves with it.
    pub fn attach_plan(&self, plan: ApplicationPlan) {
        *self.shared.plan.write().unwrap() = Some(PlanRecord::new(plan));
    }

    /// The attached plan, if any.
    pub fn plan(&self) -> Option<ApplicationPlan> {
        self.shared
            .plan
            .read()
            .unwrap()
            .as_ref()
            .map(|record| record.plan.clone())
    }

    /// The domain-separated hash of the attached plan, if any.
    pub fn plan_hash(&self) -> Option<String> {
        self.shared
            .plan
            .read()
            .unwrap()
            .as_ref()
            .map(|record| record.hash.clone())
    }

    /// The reserved operational routes. Mount an application router with
    /// [`Host::into_router`] so it cannot shadow them.
    pub fn router(&self) -> Router {
        host_router(Arc::clone(&self.shared))
    }

    /// The reserved routes, with `app` mounted as the fallback: the host
    /// answers `/healthz`, `/readyz`, `/_host/plan` and `/_host/modules`;
    /// every other path reaches the application. This borrowing variant keeps
    /// the lifecycle owner alive so the caller can perform async shutdown.
    pub fn router_with(&self, app: Router) -> Router {
        self.router().fallback_service(app)
    }

    /// Transfer the router and lifecycle owner together. The caller must retain
    /// the returned host and call `shutdown()` after ingress has drained.
    pub fn into_router_with_host(self, app: Router) -> (Router, Self) {
        let router = self.router_with(app);
        (router, self)
    }

    /// Compatibility ownership-transfer variant. This drops the lifecycle
    /// owner after creating the router and therefore cannot guarantee async
    /// provider teardown. Production hosts should use `router_with` or
    /// `into_router_with_host` and explicitly call `shutdown()`.
    pub fn into_router(self, app: Router) -> Router {
        self.router_with(app)
    }

    /// Stop providers in reverse startup order after ingress has drained.
    pub async fn shutdown(&mut self) -> Result<(), HostError> {
        let result = self.lifecycle.shutdown().await;
        // Publish non-readiness even when one or more provider teardown hooks
        // fail: ingress has drained and the host must not advertise ready.
        self.shared.booted.store(false, Ordering::Release);
        result.map_err(HostError::Shutdown)
    }
}

impl Deref for Host {
    type Target = LifecycleHost;

    fn deref(&self) -> &Self::Target {
        &self.lifecycle
    }
}

impl DerefMut for Host {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.lifecycle
    }
}

fn host_router(shared: Arc<HostShared>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/_host/plan", get(plan_document))
        .route("/_host/modules", get(module_states))
        .with_state(RouterState(shared))
}

async fn healthz() -> &'static str {
    "ok"
}

async fn readyz(State(state): State<RouterState>) -> Response {
    let booted = state.0.booted.load(Ordering::Acquire);
    let snapshot = state.0.readiness.reprobe().await;
    let mut unready = snapshot.unready.clone();
    if !booted {
        unready.push("$host".to_string());
    }
    let ready = unready.is_empty();
    let status = if ready { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    let providers: serde_json::Map<String, serde_json::Value> = snapshot
        .providers
        .iter()
        .map(|p| (p.name.clone(), json!({ "ready": p.ready, "reason": p.reason })))
        .collect();
    (status, Json(json!({ "ready": ready, "booted": booted, "degraded": snapshot.degraded, "unready": unready, "providers": providers }))).into_response()
}

async fn plan_document(State(state): State<RouterState>) -> Response {
    let plan = state.0.plan.read().unwrap();
    match plan.as_ref() {
        Some(record) => (
            StatusCode::OK,
            Json(json!({ "hash": record.hash, "plan": record.plan })),
        )
            .into_response(),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "code": PLAN_ABSENT_CODE,
                "error": "no Application Plan is attached to this host yet",
            })),
        )
            .into_response(),
    }
}

async fn module_states(State(state): State<RouterState>) -> Response {
    let snapshot = state.0.modules.read().unwrap().snapshot();
    let modules: serde_json::Map<String, serde_json::Value> = snapshot
        .into_iter()
        .map(|(name, module_state)| (name, json!(state_label(module_state))))
        .collect();
    let booted = state.0.booted.load(Ordering::Acquire);
    (
        StatusCode::OK,
        Json(json!({ "booted": booted, "modules": modules })),
    )
        .into_response()
}

fn state_label(state: ModuleState) -> &'static str {
    match state {
        ModuleState::Discovered => "discovered",
        ModuleState::Validated => "validated",
        ModuleState::Registered => "registered",
        ModuleState::Initialized => "initialized",
        ModuleState::Ready => "ready",
        ModuleState::Degraded => "degraded",
        ModuleState::Disabled => "disabled",
        ModuleState::Stopped => "stopped",
        ModuleState::Failed => "failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use keel_lifecycle::{Phase, ServiceRegistry};
    use keel_registry::{MiddlewareCatalog, PlatformGraph};
    use tower::ServiceExt;

    fn empty_plan() -> ApplicationPlan {
        let graph = PlatformGraph::compile(Vec::new()).expect("the empty graph compiles");
        ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin())
            .expect("the empty plan derives")
    }

    async fn fetch(router: Router, path: &str) -> (StatusCode, String) {
        let response = router
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    struct FailingAdapter;

    impl Provider for FailingAdapter {
        fn name(&self) -> &str {
            "failing-adapter"
        }

        fn phase(&self) -> Phase {
            Phase::Foundation
        }

        fn init(&self, _registry: &mut ServiceRegistry) -> Result<(), BootError> {
            Err(BootError::ProviderFailed {
                provider: "failing-adapter".to_string(),
                source: "init refused".to_string(),
            })
        }
    }

    #[tokio::test]
    async fn a_booted_host_answers_every_reserved_path() {
        let host = ApplicationHost::builder()
            .with_plan(empty_plan())
            .boot()
            .await
            .expect("the host boots");
        let hash = host.plan_hash().expect("the plan is attached");
        assert_eq!(
            hash,
            empty_plan().hash(),
            "the served hash is the plan hash"
        );

        assert_eq!(
            fetch(host.router(), "/healthz").await,
            (StatusCode::OK, "ok".to_string())
        );

        let (status, body) = fetch(host.router(), "/readyz").await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = fetch(host.router(), "/_host/plan").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let document: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(document["hash"], json!(hash));
        assert_eq!(document["plan"]["schema"], json!("keel.application-plan/1"));

        let (status, body) = fetch(host.router(), "/_host/modules").await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, _) = fetch(host.router(), "/no/such/route").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_unattached_plan_answers_503_with_a_code() {
        let host = ApplicationHost::builder()
            .boot()
            .await
            .expect("the host boots");
        let (status, body) = fetch(host.router(), "/_host/plan").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains(PLAN_ABSENT_CODE), "{body}");
    }

    #[tokio::test]
    async fn attached_application_plan_is_available_during_provider_initialization() {
        struct PlanProbe;
        impl Provider for PlanProbe {
            fn name(&self) -> &str {
                "plan-probe"
            }
            fn phase(&self) -> Phase {
                Phase::Foundation
            }
            fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
                let plan = registry.get::<ApplicationPlan>()?;
                if plan.schema != keel_registry::APPLICATION_PLAN_SCHEMA {
                    return Err(BootError::ProviderFailed {
                        provider: self.name().into(),
                        source: "unexpected plan schema".into(),
                    });
                }
                registry.insert("plan-probe-ready", Arc::new(true))
            }
        }

        let mut builder = ApplicationHost::builder();
        builder.with_plan(empty_plan());
        builder.add_adapter(Box::new(PlanProbe));
        let host = builder
            .boot()
            .await
            .expect("plan is available during provider init");
        assert!(*host
            .registry()
            .get::<bool>()
            .expect("probe service registered"));
    }

    #[tokio::test]
    async fn attaching_after_boot_is_visible_to_an_already_built_router() {
        let host = ApplicationHost::builder()
            .boot()
            .await
            .expect("the host boots");
        let router = host.router();
        host.attach_plan(empty_plan());
        let (status, body) = fetch(router, "/_host/plan").await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    #[tokio::test]
    async fn the_application_router_is_the_fallback_and_cannot_shadow_the_host() {
        let host = ApplicationHost::builder()
            .with_plan(empty_plan())
            .boot()
            .await
            .expect("the host boots");
        let app = Router::new()
            .route("/app", get(|| async { "app" }))
            .route("/healthz", get(|| async { "app-healthz" }));
        let router = host.into_router(app);

        assert_eq!(
            fetch(router.clone(), "/app").await,
            (StatusCode::OK, "app".to_string())
        );
        assert_eq!(
            fetch(router, "/healthz").await,
            (StatusCode::OK, "ok".to_string()),
            "the reserved path answers from the host, not the application"
        );
    }

    #[tokio::test]
    async fn router_transfer_can_preserve_the_lifecycle_owner() {
        let host = ApplicationHost::builder()
            .with_plan(empty_plan())
            .boot()
            .await
            .expect("host boots");
        let (router, mut host) = host.into_router_with_host(Router::new());
        let (status, _) = fetch(router, "/readyz").await;
        assert_eq!(status, StatusCode::OK);
        host.shutdown().await.expect("retained host can shut down");
    }

    #[tokio::test]
    async fn readiness_and_module_endpoint_reflect_host_shutdown() {
        let mut host = ApplicationHost::builder()
            .with_plan(empty_plan())
            .boot()
            .await
            .expect("host boots");
        let router = host.router();
        let (status, body) = fetch(router.clone(), "/readyz").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        host.shutdown().await.expect("host shuts down");
        let (status, body) = fetch(router.clone(), "/readyz").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert!(body.contains("\"booted\":false"), "{body}");
        let (status, body) = fetch(router, "/_host/modules").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"booted\":false"), "{body}");
    }

    #[tokio::test]
    async fn readyz_recomputes_readiness_after_boot() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        struct Probe(Arc<AtomicBool>);
        impl Provider for Probe {
            fn name(&self) -> &str { "flip" }
            fn phase(&self) -> Phase { Phase::Foundation }
            fn init(&self, _r: &mut ServiceRegistry) -> Result<(), BootError> { Ok(()) }
            fn ready<'a>(&'a self, _r: &'a ServiceRegistry)
                -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
                let ok = self.0.load(Ordering::Acquire);
                Box::pin(async move {
                    if ok { Ok(()) } else { Err(BootError::ProviderFailed { provider: "flip".into(), source: "down".into() }) }
                })
            }
        }
        let ok = Arc::new(AtomicBool::new(true));
        let mut builder = ApplicationHost::builder();
        builder.add_adapter(Box::new(Probe(ok.clone())));
        let host = builder.boot().await.expect("boots ready");
        let router = host.router();
        let (s1, _) = fetch(router.clone(), "/readyz").await;
        assert_eq!(s1, StatusCode::OK);
        ok.store(false, Ordering::Release);
        let (s2, _) = fetch(router, "/readyz").await;
        assert_eq!(s2, StatusCode::SERVICE_UNAVAILABLE, "readiness must be recomputed after boot");
    }

    #[tokio::test]
    async fn a_provider_refusal_is_a_boot_refusal() {
        let mut builder = ApplicationHost::builder();
        builder.add_adapter(Box::new(FailingAdapter));
        let error = match builder.boot().await {
            Ok(_) => panic!("the boot is refused"),
            Err(error) => error,
        };
        assert!(
            matches!(error, HostError::Boot(BootError::ProviderFailed { .. })),
            "{error}"
        );
    }
    #[tokio::test]
    async fn a_provider_can_contribute_to_the_container_and_the_host_publishes_it() {
        struct Service;

        struct ContributingProvider;
        impl Provider for ContributingProvider {
            fn name(&self) -> &str {
                "contributing"
            }
            fn phase(&self) -> Phase {
                Phase::Foundation
            }
            fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
                // Providers reach the same container the host returns — not a copy.
                let container = registry.get::<application::Container>()?;
                container.try_singleton(Service).map_err(|error| {
                    BootError::ProviderFailed {
                        provider: self.name().into(),
                        source: error.to_string(),
                    }
                })
            }
        }

        let mut builder = ApplicationHost::builder();
        builder.add_adapter(Box::new(ContributingProvider));
        let host = builder.boot().await.expect("the host boots");

        host.container()
            .resolve::<Service>()
            .expect("the provider's singleton resolves after boot");
        assert!(
            host.container().is_frozen(),
            "boot closes the service graph before serving"
        );
    }

    #[tokio::test]
    async fn a_scoped_service_is_one_per_scope_and_fresh_across_scopes() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct PerRequest(usize);

        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let mut builder = ApplicationHost::builder();
        builder.container().scoped(move |_scope| {
            Ok(PerRequest(counter.fetch_add(1, Ordering::SeqCst)))
        });
        let host = builder.boot().await.expect("the host boots");

        let first = host.container().create_scope();
        let inside = first.resolve::<PerRequest>().expect("scoped resolves");
        let again = first.resolve::<PerRequest>().expect("scoped resolves again");
        assert!(
            Arc::ptr_eq(&inside, &again),
            "one instance per scope, not per resolution"
        );

        let second = host.container().create_scope();
        let other = second.resolve::<PerRequest>().expect("scoped resolves");
        assert!(
            !Arc::ptr_eq(&inside, &other),
            "a new scope must not reuse the previous scope's instance"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_host_builder_cannot_be_booted_twice() {
        let mut builder = ApplicationHost::builder();
        let _host = builder.boot().await.expect("first boot succeeds");
        let error = match builder.boot().await {
            Ok(_) => panic!("builder must not boot twice"),
            Err(error) => error,
        };
        assert!(matches!(error, HostError::BuilderConsumed));
    }

    #[tokio::test]
    async fn a_host_shutdown_runs_provider_teardown() {
        use std::sync::{Arc, Mutex};

        struct TeardownProvider(Arc<Mutex<Vec<&'static str>>>);
        impl Provider for TeardownProvider {
            fn name(&self) -> &str {
                "teardown-provider"
            }
            fn phase(&self) -> keel_lifecycle::Phase {
                keel_lifecycle::Phase::Platform
            }
            fn init(
                &self,
                _registry: &mut keel_lifecycle::ServiceRegistry,
            ) -> Result<(), BootError> {
                Ok(())
            }
            fn shutdown<'a>(
                &'a self,
                _registry: &'a keel_lifecycle::ServiceRegistry,
            ) -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
                Box::pin(async move {
                    self.0.lock().unwrap().push("shutdown");
                    Ok(())
                })
            }
        }

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut builder = ApplicationHost::builder();
        builder.add_adapter(Box::new(TeardownProvider(Arc::clone(&events))));
        let mut host = builder.boot().await.expect("host boots");
        host.shutdown().await.expect("provider shutdown succeeds");
        host.shutdown().await.expect("shutdown is idempotent");
        assert_eq!(*events.lock().unwrap(), vec!["shutdown"]);
    }
}
