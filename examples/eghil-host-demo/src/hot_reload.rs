//! Phase 3 hot reload (target-arch §4.1–§4.3): the pieces of the API edge
//! that swap WITHOUT a restart, wired as `eghil_config::ConfigReloader`
//! subscribers of the `ConfigRuntime` `run()` boots.
//!
//! * [`build_graph_bundle`] assembles the GRAPH segment (module routes +
//!   the `public/` static fallback) — exactly what `run()` used to inline.
//!   It now rides behind [`SwappableGraphRoutes`] (the router's fallback):
//!   a reload rebuilds the bundle and swaps the `Arc`, so in-flight
//!   requests finish on the bundle they started with and new requests get
//!   the new one (§4.2: "in-flight requests complete on old manifest; new
//!   requests use new manifest").
//! * [`RouteReloader`] re-checks the route-cache artifact with the SAME
//!   fail-closed gate boot uses, writes fresh plans into
//!   `state.route_plans`, and swaps the bundle. A stale/corrupt artifact
//!   keeps the current bundle and warns (a running edge must keep serving;
//!   the fix is `kelson route:cache`, whose rewrite re-arms the artifact
//!   mtime probe — the artifact is its own trigger, no config edit needed).
//! * [`FlagsReloader`] re-resolves the ambient flag set (§4.3) behind
//!   `state.flags`. Boot-STRUCTURAL flags (sessions / realtime / jwt /
//!   dashboard — wired into the server at boot) stay boot-frozen on
//!   purpose: they are wiring, not policy.
//!
//! Trigger wiring (`run()`): a poller task calls `ConfigRuntime::poll()`
//! (file mtime) and the artifact probe every 500 ms; both triggers funnel
//! through the same refresh path, so each change swaps exactly once.
//!
//! ## V-10: the candidate protocol
//!
//! A hot swap is not just a new `Router`. The presentation stack is three
//! cells — the command registry (what `@command` may bind to), the view-model
//! verification (what `view_model` may name), and the graph bundle (which
//! routes serve). Boot installs the first two from the graph once; before V-10
//! a reload swapped only the third, so a deleted operation kept rendering a
//! live-looking form and a ghost `view_model` passed until the next restart.
//!
//! [`RouteReloader::refresh`] therefore follows a stage-then-commit protocol:
//! read and validate the whole candidate (artifact, graph, view models), and
//! only then mutate the live cells. A refusal returns before the first write,
//! so the previous bundle, plans, command set and generation keep serving —
//! fail-closed with nothing half-published. The generation advances in
//! [`RouteReloader::on_reload`] only when that commit succeeded.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;

use axum::Router;
use eghil_config::{ConfigReloader, ConfigSnapshot};

use crate::graph_routes;
use crate::routes::AppState;
use crate::runtime_status::RuntimeStatus;
use crate::static_assets;

/// The GRAPH segment: module routes + the `public/` fallback, assembled in
/// the production order (graph routes first, static files as ITS fallback).
pub fn build_graph_bundle(state: &AppState, graph: &eghil_registry::PlatformGraph) -> Router {
    static_assets::with_static_files(graph_routes::graph_router(state.clone(), graph), state)
}

/// Swappable cell: writer = the reload path, readers = the serving path.
/// `Arc<RwLock<Arc<Router>>>` — the outer lock serializes writes, the
/// inner `Arc` is what requests clone for the duration of their call.
pub type BundleCell = Arc<RwLock<Arc<Router>>>;

/// Wrap a freshly built bundle into a cell (boot path).
pub fn new_bundle(bundle: Router) -> BundleCell {
    Arc::new(RwLock::new(Arc::new(bundle)))
}

/// Router fallback dispatching into the CURRENT bundle. Each call clones
/// the `Arc` BEFORE awaiting, so a swap mid-request cannot pull the rug:
/// the in-flight request finishes on the bundle it loaded (§4.2).
#[derive(Clone)]
pub struct SwappableGraphRoutes {
    pub cell: BundleCell,
}

impl tower::Service<axum::extract::Request> for SwappableGraphRoutes {
    type Response = axum::response::Response;
    type Error = std::convert::Infallible;
    type Future = std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>,
    >;

    fn poll_ready(
        &mut self,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: axum::extract::Request) -> Self::Future {
        // Snapshot the CURRENT bundle (axum `Router::clone` is cheap — it
        // is what `serve` itself does per connection) and dispatch against
        // it: a swap after this point cannot affect the in-flight call.
        //
        // MNC-035: a poisoned lock must not take the data plane down. The
        // cell's value is replaced by one `Arc` pointer write, so a panic
        // mid-refresh leaves either the old complete bundle or the new one —
        // never a half-built router — and the guard recovered from the
        // poison reads that complete value.
        let bundle = self
            .cell
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .clone();
        Box::pin(async move { tower::ServiceExt::oneshot(bundle, req).await })
    }
}

/// Where a reload gets its candidate graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphSource {
    /// Recompile from the workspace root on every refresh. This is what
    /// production uses: a manifest edit that `kelson route:cache` pinned must
    /// reach the command registry and the bundle without a restart (V-10).
    Root,
    /// Keep the boot graph for the life of the process.
    ///
    /// The integration harness compiles its graph from `include_str!` and its
    /// temp root carries no `applications/` tree, so recompiling there would
    /// swap in an empty graph. An explicit variant rather than a silent
    /// fallback keeps the production path honest: `run()` passes `Root`, the
    /// harness passes `Fixed`, and a reader can see which one a call site is.
    Fixed,
}

/// Route-cache subscriber (§4.2). See the module docs for the swap and
/// fail-closed semantics.
#[derive(Clone)]
pub struct RouteReloader {
    cell: BundleCell,
    state: AppState,
    /// The graph the serving bundle was built from. Written only as part of a
    /// successful commit; a refused candidate never replaces it.
    graph: Arc<RwLock<Arc<eghil_registry::PlatformGraph>>>,
    source: GraphSource,
    root: PathBuf,
    /// The status surface to advance on success. `None` in harnesses that
    /// exercise only the bundle swap; production wires it so a refused reload
    /// cannot move the generation (C3 exit).
    status: Option<Arc<RuntimeStatus>>,
    /// Artifact mtime stamp, advanced on EVERY refresh (success OR
    /// refusal): a stale artifact must not hot-loop, and the operator's
    /// `route:cache` rewrite moves mtime, which re-arms the probe.
    artifact_stamp: Arc<Mutex<Option<SystemTime>>>,
}

impl RouteReloader {
    pub fn new(
        cell: BundleCell,
        state: AppState,
        graph: Arc<eghil_registry::PlatformGraph>,
        root: PathBuf,
        source: GraphSource,
    ) -> Self {
        let reloader = Self {
            cell,
            state,
            graph: Arc::new(RwLock::new(graph)),
            source,
            root,
            status: None,
            artifact_stamp: Arc::new(Mutex::new(None)),
        };
        reloader.mark_artifact(); // boot baseline: this artifact is current
        reloader
    }

    /// Advance [`RuntimeStatus`] only when [`Self::refresh`] committed.
    #[must_use]
    pub fn with_status(mut self, status: Arc<RuntimeStatus>) -> Self {
        self.status = Some(status);
        self
    }

    /// The graph the current bundle was built from (tests and diagnostics).
    pub fn graph(&self) -> Arc<eghil_registry::PlatformGraph> {
        self.graph.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Baseline the artifact mtime probe.
    pub fn mark_artifact(&self) {
        *self
            .artifact_stamp
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = artifact_mtime(&self.root);
    }

    /// True when `storage/framework/routes.json` changed since the last
    /// probe (the `kelson route:cache` trigger — independent of config).
    pub fn artifact_changed(&self) -> bool {
        let mtime = artifact_mtime(&self.root);
        let mut stamp = self
            .artifact_stamp
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let changed = mtime != *stamp;
        *stamp = mtime;
        changed
    }

    /// Stage a candidate and commit it only if every gate passes.
    ///
    /// Ordering is the contract:
    /// 1. **Read** the pinned artifact; a stale/corrupt artifact refuses here.
    /// 2. **Compile** the candidate graph (`GraphSource::Root`) — a manifest
    ///    that no longer compiles refuses here.
    /// 3. **Verify** the candidate's `view_model` declarations against the
    ///    installed view registry. Nothing has been mutated yet, so a ghost
    ///    declaration leaves the old stack exactly as it was.
    /// 4. **Commit**: install the candidate's command set, publish its plans
    ///    (the bundle build snapshots them per route), and swap the `Arc`.
    ///
    /// `Ok(())` means all four landed. `Err` means none of the live cells
    /// moved — the caller may log and keep serving.
    pub fn refresh(&self) -> Result<(), String> {
        self.mark_artifact();

        // 1. The artifact is the pinned route plan. `Ok(None)` (cleared) is
        //    the `route:clear` path: plans resolve live from the graph.
        let plans = graph_routes::route_cache_check(&self.root)?;

        // 2. Candidate graph. The harness keeps its boot graph; production
        //    recompiles so a manifest edit reaches the command registry.
        let previous = self.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
        let candidate = match self.source {
            GraphSource::Fixed => previous,
            GraphSource::Root => {
                let compiled = Arc::new(graph_routes::compile_graph(&self.root)?);
                // A transiently unreadable tree must not swap a serving
                // deployment onto an empty router. `compile_graph` already
                // refuses malformed manifests; this covers "the directory is
                // there but every manifest vanished".
                if compiled.modules.is_empty() && !previous.modules.is_empty() {
                    return Err(
                        "no module manifests discovered under the workspace root; refusing to swap the live graph for an empty one"
                            .to_string(),
                    );
                }
                compiled
            }
        };

        // 3. V-10: verify BEFORE install. A ghost `view_model` is a candidate
        //    refusal, not a live mutation followed by a rollback.
        let engine = self
            .state
            .views
            .as_ref()
            .ok_or_else(|| "no view registry installed; refusing the route swap".to_string())?;
        crate::verify_declared_view_models(engine, &candidate)
            .map_err(|e| e.public_message.clone())?;

        // 4. Commit. `install_command_registry` is the first live write, and
        //    the remaining steps cannot fail: `build_graph_bundle` reads the
        //    plans cell per route, so the plans must land before the build.
        crate::install_command_registry(engine, &candidate);
        *self
            .state
            .route_plans
            .write()
            .unwrap_or_else(|e| e.into_inner()) = plans.map(Arc::new);
        let bundle = Arc::new(build_graph_bundle(&self.state, &candidate));
        *self.cell.write().unwrap_or_else(|e| e.into_inner()) = bundle;
        *self.graph.write().unwrap_or_else(|e| e.into_inner()) = candidate;

        tracing::info!(
            root = %self.root.display(),
            recompiled = matches!(self.source, GraphSource::Root),
            "route bundle hot-swapped (commands and view models re-verified)"
        );
        Ok(())
    }
}

impl ConfigReloader for RouteReloader {
    fn on_reload(&self, snapshot: &ConfigSnapshot) {
        tracing::debug!(
            version = snapshot.version,
            hash = %snapshot.hash,
            "config revision accepted: refreshing route bundle"
        );
        match self.refresh() {
            Ok(()) => {
                // C3 exit: the generation advances only on a commit. A
                // stale artifact or a rejected view-model declaration leaves
                // the number describing the bundle that is still serving.
                if let Some(status) = &self.status {
                    status.note_config_activation(&snapshot.hash);
                }
            }
            Err(error) => tracing::warn!(
                %error,
                "route reload refused: keeping the current bundle, commands and generation (run kelson route:cache)"
            ),
        }
    }
}

fn artifact_mtime(root: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(eghil_registry::route_cache_path(root))
        .and_then(|m| m.modified())
        .ok()
}

/// Ambient flag-set subscriber (§4.3): re-resolves the boot input against
/// the store (FileFlagStore reads fresh per call, so stage edits land too)
/// and swaps `state.flags`. Handlers observe the new set at their next
/// read; a reader that already cloned the old `Vec` keeps it (§4.2
/// semantics apply to this swap too).
#[derive(Clone)]
pub struct FlagsReloader {
    service: Arc<eghil_feature_flags::FlagService>,
    environment: String,
    capabilities: BTreeSet<String>,
    actor: eghil_foundation::PrincipalId,
    state: AppState,
}

impl FlagsReloader {
    pub fn new(
        service: Arc<eghil_feature_flags::FlagService>,
        environment: String,
        actor: eghil_foundation::PrincipalId,
        state: AppState,
    ) -> Self {
        Self {
            service,
            environment,
            capabilities: BTreeSet::new(),
            actor,
            state,
        }
    }

    /// Re-resolve and swap; returns the fresh set (logging + tests).
    pub fn refresh(&self) -> Vec<String> {
        let input = eghil_feature_flags::FlagInput {
            environment: &self.environment,
            tenant: None,
            region: None,
            capabilities: &self.capabilities,
            actor: self.actor,
            internal_actor: true,
        };
        match self.service.snapshot(&input) {
            Ok(snapshot) => {
                let enabled: Vec<String> = snapshot.flags.iter().cloned().collect();
                *self.state.flags.write().unwrap_or_else(|e| e.into_inner()) = enabled.clone();
                enabled
            }
            Err(error) => {
                tracing::warn!(%error, "flag refresh refused: keeping the current set");
                self.state
                    .flags
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
            }
        }
    }
}

impl ConfigReloader for FlagsReloader {
    fn on_reload(&self, snapshot: &ConfigSnapshot) {
        let enabled = self.refresh();
        tracing::info!(
            version = snapshot.version,
            flags = ?enabled,
            "feature flags re-resolved"
        );
    }
}

// ----------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    fn fixture() -> (AppState, Arc<eghil_registry::PlatformGraph>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("kelson-demo-hot-{}", uuid::Uuid::now_v7()));
        let (state, graph, _store) = crate::build_app_state(&dir, true, true);
        (state, Arc::new(graph), dir)
    }

    fn boot_actor() -> eghil_foundation::PrincipalId {
        eghil_foundation::PrincipalId::from_uuid(
            uuid::Uuid::parse_str(crate::host::BOOT_ACTOR_UUID).expect("static uuid"),
        )
    }

    fn flag_service(root: &std::path::Path) -> Arc<eghil_feature_flags::FlagService> {
        Arc::new(eghil_feature_flags::FlagService::new(
            Arc::new(eghil_feature_flags::platform_registry()),
            Arc::new(eghil_feature_flags::FileFlagStore::new(
                root.join("flags.json"),
            )),
        ))
    }

    /// One request/response envelope against an explicit bundle snapshot
    /// (the `Router` clone mirrors exactly what an in-flight request
    /// holds — same shape `SwappableGraphRoutes::call` takes).
    ///
    /// Every caller drives a route from the appointments manifest. That is
    /// not a feature gate: `build_app_state` always compiles that manifest
    /// into the graph (only `component-model` exists as a feature on this
    /// package), so these routes exist in every harness boot.
    async fn envelope_of(bundle: Router, method: Method, path: &str) -> (StatusCode, String) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .expect("request builds");
        let res = bundle.oneshot(req).await.expect("infallible dispatch");
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024)
            .await
            .expect("body reads");
        let code = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|v| v["error"]["code"].as_str().map(str::to_string))
            .unwrap_or_default();
        (status, code)
    }

    async fn envelope_via(cell: &BundleCell, method: Method, path: &str) -> (StatusCode, String) {
        let bundle = cell.read().unwrap().as_ref().clone();
        envelope_of(bundle, method, path).await
    }

    /// What the dispatch-level auth produces for anon callers (the graph's
    /// non-public routes enforce in dispatch, independent of the chain).
    fn auth_envelope() -> (StatusCode, String) {
        (StatusCode::UNAUTHORIZED, "AUTH_UNAUTHENTICATED".to_string())
    }

    /// Artifact helper: plans resolved from the harness graph, optionally
    /// mutated, pinned the way `kelson route:cache` pins them.
    fn write_artifact(
        root: &std::path::Path,
        graph: &eghil_registry::PlatformGraph,
        mutate: impl FnOnce(&mut Vec<eghil_registry::RoutePlan>),
    ) {
        let mut plans =
            eghil_registry::resolve_route_plans(graph, &eghil_http::MiddlewareCatalog::builtin())
                .expect("plans resolve");
        mutate(&mut plans);
        eghil_registry::RouteCacheArtifact {
            module_abi: eghil_registry::MODULE_ABI,
            manifest_hash: eghil_registry::manifests_hash(root).expect("hash computes"),
            plans,
        }
        .write(&eghil_registry::route_cache_path(root))
        .expect("artifact writes");
    }

    /// §9/§10: route cache hot swap — a fresh artifact lands via
    /// `kelson route:cache`, the subscriber swaps the bundle with NO
    /// restart, the new request reads the new chain, and the previous
    /// bundle (what an in-flight request holds) is untouched. The swap is
    /// proven by the state it leaves behind, not by a wall-clock budget
    /// (G-15: timing assertions flake on a loaded runner).
    // The fixture route (`/api/v1/appointments/availability`) and its
    // anon-tolerant handler come from the demo appointments module. This is
    // NOT feature-gated: `keel-host-demo` declares no `demo` feature (only
    // `component-model`), and this test carries no `#[cfg]`. The route is
    // available to every harness boot because `build_app_state` compiles the
    // real appointments manifest into the graph, and the availability route
    // is `public = true` with an anonymous-tolerant handler plan — so an
    // anonymous GET reaches it and gets 200. The baseline below asserts that.
    #[tokio::test]
    async fn route_bundle_hot_swaps_in_flight_keeps_old_bundle() {
        let (state, graph, dir) = fixture();
        let cell = new_bundle(build_graph_bundle(&state, &graph));

        // Baseline: /api/v1/appointments/availability is declared
        // `public = true` ("strips the implicit auth/verified stages") with
        // a registered anon-tolerant handler — anon passes the edge.
        {
            let bundle = cell.read().unwrap().as_ref().clone();
            let req = Request::builder()
                .method(Method::GET)
                .uri("/api/v1/appointments/availability")
                .body(Body::empty())
                .expect("probe request builds");
            let res = bundle.oneshot(req).await.expect("probe dispatch");
            let status = res.status();
            let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024)
                .await
                .expect("probe body");
            eprintln!(
                "PROBE status={status} body={}",
                String::from_utf8_lossy(&bytes).replace('\n', " ")
            );
            let plans = state.route_plans.read().unwrap();
            match plans.as_ref() {
                None => eprintln!("PROBE route_plans=None"),
                Some(p) => match p
                    .iter()
                    .find(|x| x.path == "/api/v1/appointments/availability")
                {
                    None => eprintln!("PROBE no plan for availability (plans={})", p.len()),
                    Some(x) => eprintln!(
                        "PROBE plan chain={:?} module={} method={} op={}",
                        x.chain, x.module, x.method, x.operation
                    ),
                },
            }
            eprintln!(
                "PROBE module_state={:?}",
                state
                    .modules
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .state("module.appointments")
                    .map(|m| format!("{m:?}"))
            );
        }
        let before = envelope_via(&cell, Method::GET, "/api/v1/appointments/availability").await;
        assert_ne!(
            before,
            auth_envelope(),
            "sanity: the public route is reachable anonymously"
        );
        // Exactly what an in-flight request holds across the swap.
        let inflight = cell.read().unwrap().as_ref().clone();

        // A fresh artifact whose plan for this route GAINS the auth
        // middleware — a stack change only the artifact can express (the
        // manifest still declares the route public; the raw cached chain
        // is what the middleware stage runs).
        write_artifact(&dir, &graph, |plans| {
            let target = plans
                .iter_mut()
                .find(|p| p.path == "/api/v1/appointments/availability")
                .expect("availability plan present");
            target.chain = vec![eghil_registry::BuiltinMw::Auth];
        });

        let reloader = RouteReloader::new(
            cell.clone(),
            state.clone(),
            graph.clone(),
            dir.clone(),
            GraphSource::Fixed,
        );
        reloader
            .refresh()
            .expect("a valid artifact and graph commit");
        // The state cell now carries the ARTIFACT's plans (the only input
        // registration reads — graph_routes' `cached_plan` path), so the
        // rebuilt bundle is provably built from them.
        {
            let loaded = state.route_plans.read().unwrap();
            let loaded = loaded.as_ref().expect("plans swapped onto state");
            let target = loaded
                .iter()
                .find(|p| p.path == "/api/v1/appointments/availability")
                .expect("artifact plan present");
            assert!(
                matches!(target.chain.as_slice(), [eghil_registry::BuiltinMw::Auth]),
                "the artifact's chain is what registration saw"
            );
        }

        // New requests: the swapped bundle applies the artifact's stack —
        // the auth middleware now gates the formerly-public route.
        let after = envelope_via(&cell, Method::GET, "/api/v1/appointments/availability").await;
        assert_eq!(after, auth_envelope(), "new requests observe the new plan");
        assert_ne!(after, before, "response changed with the plan");

        // In-flight: still the old bundle, still the old behavior.
        let inflight_envelope =
            envelope_of(inflight, Method::GET, "/api/v1/appointments/availability").await;
        assert_eq!(
            inflight_envelope, before,
            "in-flight bundle keeps serving the stack it loaded"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// A stale artifact is refused exactly like boot refuses it — but a
    /// running edge keeps its current bundle instead of going down.
    #[tokio::test]
    async fn stale_artifact_keeps_current_bundle_and_warns() {
        let (state, graph, dir) = fixture();
        let cell = new_bundle(build_graph_bundle(&state, &graph));
        let inflight = cell.read().unwrap().as_ref().clone();

        write_artifact(&dir, &graph, |plans| {
            plans.iter_mut().for_each(|p| p.chain.clear());
        });
        // Drift: a manifest change invalidates the pinned hash.
        let app_dir = dir.join("applications").join("probe");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(
            app_dir.join("module.toml"),
            "[module]\nname = \"probe\"\nversion = \"0.1.0\"\napi = 1\n",
        )
        .unwrap();

        let reloader = RouteReloader::new(
            cell.clone(),
            state.clone(),
            graph.clone(),
            dir.clone(),
            GraphSource::Fixed,
        );
        let cell_before = Arc::as_ptr(&*cell.read().unwrap());
        assert!(
            reloader.refresh().is_err(),
            "a stale artifact is a refused candidate"
        );
        assert_eq!(
            Arc::as_ptr(&*cell.read().unwrap()),
            cell_before,
            "stale artifact never swaps the bundle (fail-closed)"
        );
        // The in-flight bundle still answers.
        let status = {
            let req = Request::builder()
                .method(Method::GET)
                .uri("/api/v1/appointments")
                .body(Body::empty())
                .expect("request builds");
            inflight.oneshot(req).await.expect("dispatch").status()
        };
        assert_eq!(status, StatusCode::UNAUTHORIZED, "old bundle still serves");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// The §10 DoD chain: `config:reload` (file edit + poll/reload) swaps
    /// BOTH the route bundle and the ambient flag set, no restart,
    /// subscribers notified once. Deterministic: the poll returns only
    /// after both subscribers ran, and success is asserted on the swapped
    /// state (G-15: no wall-clock budget).
    #[tokio::test]
    async fn config_reload_swaps_route_bundle_and_flags() {
        let (state, graph, dir) = fixture();
        let cfg_path = dir.join("config.toml");
        std::fs::write(&cfg_path, "[app]\nname = \"hot-reload\" \nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 100000\n")
            .unwrap();
        let source = eghil_config::FileConfigSource::new(&cfg_path);
        let config =
            eghil_config::PlatformConfig::load(Some(&cfg_path)).expect("probe config loads");
        let runtime = eghil_config::ConfigRuntime::boot(source, config).expect("boot hashes");

        let cell = new_bundle(build_graph_bundle(&state, &graph));
        runtime.subscribe(RouteReloader::new(
            cell.clone(),
            state.clone(),
            graph.clone(),
            dir.clone(),
            GraphSource::Fixed,
        ));
        runtime.subscribe(FlagsReloader::new(
            flag_service(&dir),
            "test".to_string(),
            boot_actor(),
            state.clone(),
        ));

        // Baseline: app.metrics resolves DISABLED (opt-in platform flag).
        let baseline_flags = state.flags.read().unwrap().clone();
        assert!(
            !baseline_flags.iter().any(|f| f == "app.metrics"),
            "baseline: app.metrics off ({baseline_flags:?})"
        );
        let bundle_before = Arc::as_ptr(&*cell.read().unwrap());
        let inflight = cell.read().unwrap().as_ref().clone();

        // Change: stage app.metrics to full AND touch the config file
        // (the §4.1 file-mtime trigger; limits key is env-overlay-proof).
        flag_service(&dir)
            .set_stage("app.metrics", eghil_feature_flags::RolloutStage::Percent100)
            .expect("stage writes");
        std::fs::write(
            &cfg_path,
            "[app]\nname = \"hot-reload\" \nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 42\n",
        )
        .unwrap();

        // `poll` notifies subscribers synchronously, so the returned
        // revision is the signal that both swaps have landed.
        let swapped = runtime.poll().expect("poll observes the mtime change");
        let swapped = swapped.expect("config changed -> swap");
        assert_eq!(swapped.version, 2, "config revision bumped");

        // Flag set swapped (§4.3).
        assert!(
            state
                .flags
                .read()
                .unwrap()
                .iter()
                .any(|f| f == "app.metrics"),
            "flags re-resolved after reload"
        );
        // Route bundle swapped (§4.2) — new Arc behind the cell...
        assert_ne!(
            Arc::as_ptr(&*cell.read().unwrap()),
            bundle_before,
            "route bundle swapped"
        );
        // ...while the in-flight snapshot still serves the old bundle.
        let status = {
            let req = Request::builder()
                .method(Method::GET)
                .uri("/api/v1/appointments")
                .body(Body::empty())
                .expect("request builds");
            inflight.oneshot(req).await.expect("dispatch").status()
        };
        assert_eq!(status, StatusCode::UNAUTHORIZED, "in-flight unaffected");
        // Quiet on the next poll: unchanged config + unchanged artifact.
        assert!(
            runtime.poll().expect("poll quiet").is_none(),
            "no churn when nothing changed"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// DEV-01 against the real status surface (`RuntimeStatus`, not the
    /// console's test double): one config edit, one poll, exactly one
    /// generation, same process instance, moved content digest. No build is
    /// involved anywhere here — that is what makes the class data-only (K4).
    #[tokio::test]
    async fn dev_01_a_config_edit_advances_one_generation_without_a_restart() {
        let (state, _graph, dir) = fixture();
        let cfg_path = dir.join("config.toml");
        std::fs::write(
            &cfg_path,
            "[app]\nname = \"dev-loop\"\nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 1000\n",
        )
        .unwrap();
        let source = eghil_config::FileConfigSource::new(&cfg_path);
        let config =
            eghil_config::PlatformConfig::load(Some(&cfg_path)).expect("probe config loads");
        let runtime = eghil_config::ConfigRuntime::boot(source, config).expect("boot hashes");
        runtime.subscribe(crate::runtime_status::StatusReloader::new(
            state.runtime.clone(),
        ));

        let boot = state
            .runtime
            .body("kelson-demo", "test", std::collections::HashMap::new());
        assert_eq!(
            boot["generation"].as_u64(),
            Some(1),
            "boot publishes generation 1"
        );
        let pid = boot["process_instance_id"]
            .as_str()
            .expect("process instance id")
            .to_string();
        let digest_boot = boot["active_content_digest"]
            .as_str()
            .expect("boot digest")
            .to_string();

        std::fs::write(
            &cfg_path,
            "[app]\nname = \"dev-loop\"\nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 2000\n",
        )
        .unwrap();
        let swapped = runtime
            .poll()
            .expect("poll reads the edit")
            .expect("a changed config is a swap");
        assert_eq!(swapped.version, 2, "one revision, one activation");

        let after = state
            .runtime
            .body("kelson-demo", "test", std::collections::HashMap::new());
        assert_eq!(
            after["generation"].as_u64(),
            Some(2),
            "exactly one generation advanced"
        );
        assert_eq!(
            after["process_instance_id"].as_str(),
            Some(pid.as_str()),
            "same process — this is not a restart"
        );
        assert_ne!(
            after["active_content_digest"].as_str(),
            Some(digest_boot.as_str()),
            "the published content digest moves with the config"
        );

        // A poll with nothing behind it is not an activation: moving the
        // generation on an unchanged digest would make the number meaningless.
        assert!(runtime.poll().expect("quiet poll").is_none());
        let quiet = state
            .runtime
            .body("kelson-demo", "test", std::collections::HashMap::new());
        assert_eq!(
            quiet["generation"].as_u64(),
            Some(2),
            "quiet poll moves nothing"
        );
        assert_eq!(
            quiet["active_content_digest"].as_str(),
            after["active_content_digest"].as_str(),
            "digest holds while nothing changed"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// `kelson route:cache` lands WITHOUT a config edit: the artifact mtime
    /// probe is an independent trigger.
    #[tokio::test]
    async fn artifact_rewrite_swaps_without_a_config_edit() {
        let (state, graph, dir) = fixture();
        let cell = new_bundle(build_graph_bundle(&state, &graph));
        let reloader = RouteReloader::new(
            cell.clone(),
            state.clone(),
            graph.clone(),
            dir.clone(),
            GraphSource::Fixed,
        );
        assert!(!reloader.artifact_changed(), "baseline is quiet");

        write_artifact(&dir, &graph, |_| {});
        assert!(
            reloader.artifact_changed(),
            "route:cache rewrite is its own trigger"
        );
        reloader.refresh().expect("the rewritten artifact commits");
        assert!(!reloader.artifact_changed(), "stamp current after refresh");
        // Bundle swapped onto the artifact path (plans now pinned).
        assert!(state.route_plans.read().unwrap().is_some(), "plans loaded");
        reloader
            .refresh()
            .expect("idempotent: same artifact, still fine");
        assert!(state.route_plans.read().unwrap().is_some());

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Write a one-module candidate root under `applications/<name>`.
    fn write_manifest(dir: &std::path::Path, name: &str, body: &str) {
        let app = dir.join("applications").join(name);
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("module.toml"), body).unwrap();
    }

    /// V-10: a candidate whose `view_model` has no registered binding is a
    /// refusal, not a live mutation followed by a rollback. The old bundle,
    /// the old command set and the generation all stay where they were.
    #[tokio::test]
    async fn a_ghost_view_model_refuses_the_swap_and_holds_the_generation() {
        let (state, graph, dir) = fixture();
        let cfg_path = dir.join("config.toml");
        std::fs::write(
            &cfg_path,
            "[app]\nname = \"v10\"\nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 1000\n",
        )
        .unwrap();
        let source = eghil_config::FileConfigSource::new(&cfg_path);
        let config =
            eghil_config::PlatformConfig::load(Some(&cfg_path)).expect("probe config loads");
        let runtime = eghil_config::ConfigRuntime::boot(source, config).expect("boot hashes");

        let cell = new_bundle(build_graph_bundle(&state, &graph));
        let bundle_before = Arc::as_ptr(&*cell.read().unwrap());
        let generation_before = state.runtime.generation();

        // The route declares a view model on a view that nothing binds. The
        // graph compiles (the gate only requires a `view`), so the refusal
        // has to come from the V-10 verification step.
        write_manifest(
            &dir,
            "ghost",
            r#"
[module]
name = "ghost"
version = "0.1.0"
api = 1

[capabilities]
show = { profile = "READ", inputs = [] }

[[routes]]
method = "GET"
path = "/ghost"
operation = "show"
view = "ghost.page"
view_model = "GhostPageVm"
"#,
        );

        runtime.subscribe(
            RouteReloader::new(
                cell.clone(),
                state.clone(),
                graph.clone(),
                dir.clone(),
                GraphSource::Root,
            )
            .with_status(state.runtime.clone()),
        );
        std::fs::write(
            &cfg_path,
            "[app]\nname = \"v10\"\nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 42\n",
        )
        .unwrap();
        let swapped = runtime
            .poll()
            .expect("poll reads the edit")
            .expect("a changed config is a swap");
        assert_eq!(swapped.version, 2, "the config revision itself landed");

        assert_eq!(
            state.runtime.generation(),
            generation_before,
            "a refused candidate must not advance the generation"
        );
        assert_eq!(
            Arc::as_ptr(&*cell.read().unwrap()),
            bundle_before,
            "the old bundle keeps serving"
        );
        assert!(
            state
                .views
                .as_ref()
                .expect("harness installs views")
                .command_registry()
                .is_none(),
            "a refused candidate installs no command registry"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// V-10: a valid candidate recompiles from the root, re-installs the
    /// command registry from the NEW graph, swaps the bundle, and advances the
    /// generation exactly once — in that order, from one accepted revision.
    #[tokio::test]
    async fn a_committed_candidate_reinstalls_commands_and_advances_generation() {
        let (state, graph, dir) = fixture();
        let cfg_path = dir.join("config.toml");
        std::fs::write(
            &cfg_path,
            "[app]\nname = \"v10\"\nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 1000\n",
        )
        .unwrap();
        let source = eghil_config::FileConfigSource::new(&cfg_path);
        let config =
            eghil_config::PlatformConfig::load(Some(&cfg_path)).expect("probe config loads");
        let runtime = eghil_config::ConfigRuntime::boot(source, config).expect("boot hashes");

        let cell = new_bundle(build_graph_bundle(&state, &graph));
        let bundle_before = Arc::as_ptr(&*cell.read().unwrap());
        write_manifest(
            &dir,
            "probe",
            r#"
[module]
name = "probe"
version = "0.2.0"
api = 1

[capabilities]
probe = { profile = "COMMAND", inputs = [] }

[[routes]]
method = "POST"
path = "/probe"
operation = "probe"
"#,
        );

        runtime.subscribe(
            RouteReloader::new(
                cell.clone(),
                state.clone(),
                graph.clone(),
                dir.clone(),
                GraphSource::Root,
            )
            .with_status(state.runtime.clone()),
        );
        std::fs::write(
            &cfg_path,
            "[app]\nname = \"v10\"\nenv = \"dev\"\n\n[limits]\ndefault_monthly_operations = 42\n",
        )
        .unwrap();
        let swapped = runtime
            .poll()
            .expect("poll reads the edit")
            .expect("a changed config is a swap");
        assert_eq!(swapped.version, 2, "one revision, one activation");

        let registry = state
            .views
            .as_ref()
            .expect("harness installs views")
            .command_registry()
            .expect("a committed candidate installs the command registry");
        assert!(
            registry.route("probe").is_some(),
            "the NEW graph's command is what a template may bind ({:?})",
            registry.ops()
        );
        assert_ne!(
            Arc::as_ptr(&*cell.read().unwrap()),
            bundle_before,
            "the bundle swapped onto the candidate graph"
        );
        assert_eq!(
            state.runtime.generation(),
            2,
            "exactly one accepted activation"
        );

        // A quiet poll is not a second activation: config unchanged, artifact
        // unchanged.
        assert!(runtime.poll().expect("quiet poll").is_none());
        assert_eq!(state.runtime.generation(), 2, "quiet poll moves nothing");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// MNC-035: a panic while a writer holds the bundle lock must not take the
    /// data plane down. The cell is a single `Arc` pointer write, so the value
    /// behind a poisoned lock is still one complete router — the in-flight
    /// request path recovers the guard and serves it.
    #[tokio::test]
    async fn a_poisoned_bundle_lock_still_serves_the_last_complete_bundle() {
        let (state, graph, dir) = fixture();
        let cell = new_bundle(build_graph_bundle(&state, &graph));

        let writer = cell.clone();
        std::thread::spawn(move || {
            let _guard = writer.write().expect("first write is unpoisoned");
            panic!("poison the bundle cell on purpose");
        })
        .join()
        .expect_err("the poisoning thread must panic");
        assert!(cell.read().is_err(), "the lock is actually poisoned");

        let req = Request::builder()
            .method(Method::GET)
            .uri("/api/v1/appointments")
            .body(Body::empty())
            .expect("request builds");
        let response = SwappableGraphRoutes { cell }
            .oneshot(req)
            .await
            .expect("an infallible service");
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "the complete bundle behind the poison still serves"
        );

        std::fs::remove_dir_all(&dir).ok();
    }
}
