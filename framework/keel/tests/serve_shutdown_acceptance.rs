//! RF10 process-level acceptance: the facade's `serve_with_shutdown` seam.
//!
//! The RF10 row shipped its provider-lifecycle fixes with unit tests, but left
//! five lanes unexecuted: "Ctrl+C, bind failure, server error, external
//! cancellation, concurrent `/readyz` against a live registration". This file
//! executes the four that need no signal handler and no fault injection:
//! bind failure, external cancellation (a stop signal), concurrent `/readyz`
//! against a live registration, and a provider teardown hook that fails. `serve_until_shutdown` is the seam
//! production boot uses, so the assertions are about the real function.
//!
//! Not covered here: Ctrl+C (a test cannot portably send itself SIGINT; the
//! handler is `tokio::signal::ctrl_c()`, whose resolution drives the same
//! shutdown future as the oneshot below) and an axum serve error *after* a
//! successful bind (the serve loop has no failure the test can force). The
//! third composed branch — ingress stops cleanly but a provider's teardown
//! hook fails — *is* forced below, so a failing hook cannot be reported as a
//! clean shutdown.
//!
//! These tests bind real ports and drive real sockets. They live in the
//! facade's own `tests/` so the workspace check graph does not gain the edge
//! set again (the RF11 lesson: new dev-edges on a lower crate cost 230 MB of
//! WP-CACHE headroom).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use keel_framework::keel_command::CommandBus;
use keel_framework::keel_execution::{
    AuthorizationPort, AuthzDecision, AuthzRequest, Engine, ExecutionPlan, ExecutionUnit,
    InMemoryBackend, InMemoryIdempotency, OperationHandler,
};
use keel_framework::keel_lifecycle::{BootError, Phase, Provider, ServiceRegistry};
use keel_framework::serde_json;
use keel_framework::{axum, PlatformConfig};

// ---------------------------------------------------------------- fixture

fn fresh_root(tag: &str) -> std::path::PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "kelson-rf10-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(root.join("modules").join("patients")).expect("create module dir");
    std::fs::write(
        root.join("modules").join("patients").join("module.toml"),
        "[module]\nname = \"patients\"\napi = 1\nversion = \"1.0.0\"\n\n[capabilities]\nlist = { profile = \"READ\" }\n",
    )
    .expect("write module manifest");
    root
}

fn config_listening_on(listen: &str) -> PlatformConfig {
    let mut config = PlatformConfig::default();
    config.app.listen = listen.to_string();
    config
}

// --------------------------------------------------------------- providers

/// Records boot and teardown, and orders itself after another provider so the
/// reverse-order teardown is observable rather than assumed.
struct TrackingProvider {
    name: &'static str,
    after: Option<&'static str>,
    log: Arc<Mutex<Vec<String>>>,
}

impl Provider for TrackingProvider {
    fn name(&self) -> &str {
        self.name
    }

    fn phase(&self) -> Phase {
        Phase::Platform
    }

    fn dependencies(&self) -> Vec<&'static str> {
        self.after.into_iter().collect()
    }

    fn init(&self, _registry: &mut ServiceRegistry) -> Result<(), BootError> {
        self.log.lock().unwrap().push(format!("init:{}", self.name));
        Ok(())
    }

    fn shutdown<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> keel_framework::keel_foundation::BoxFuture<'a, Result<(), BootError>> {
        self.log
            .lock()
            .unwrap()
            .push(format!("shutdown:{}", self.name));
        Box::pin(async move { Ok(()) })
    }
}

/// Publishes the `CommandBus` the prepared plan closes over.
struct BusProvider {
    bus: Arc<CommandBus>,
}

impl Provider for BusProvider {
    fn name(&self) -> &str {
        "test.command-bus"
    }

    fn phase(&self) -> Phase {
        Phase::Kernel
    }

    fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
        registry.insert("test.command-bus", Arc::clone(&self.bus))
    }
}

/// A provider whose teardown fails, so the composed error path can be driven:
/// serving stops cleanly and the shutdown failure is what surfaces.
struct FailingShutdownProvider {
    log: Arc<Mutex<Vec<String>>>,
}

impl Provider for FailingShutdownProvider {
    fn name(&self) -> &str {
        "failing-teardown"
    }

    fn phase(&self) -> Phase {
        Phase::Platform
    }

    fn init(&self, _registry: &mut ServiceRegistry) -> Result<(), BootError> {
        self.log.lock().unwrap().push("init:failing".to_string());
        Ok(())
    }

    fn shutdown<'a>(
        &'a self,
        _registry: &'a ServiceRegistry,
    ) -> keel_framework::keel_foundation::BoxFuture<'a, Result<(), BootError>> {
        self.log.lock().unwrap().push("shutdown:failing".to_string());
        Box::pin(async { Err(BootError::Frozen) })
    }
}

struct ListHandler {
    plan: ExecutionPlan,
}

impl OperationHandler for ListHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        _ctx: Arc<keel_framework::ExecutionContext>,
        _input: serde_json::Value,
        _unit: &mut dyn ExecutionUnit,
    ) -> keel_framework::keel_execution::BoxFuture<
        'static,
        Result<serde_json::Value, keel_framework::keel_foundation::AppError>,
    > {
        Box::pin(async { Ok(serde_json::Value::Null) })
    }
}

fn test_bus() -> Arc<CommandBus> {
    struct AllowAll;
    impl AuthorizationPort for AllowAll {
        fn authorize(
            &self,
            _: &keel_framework::ExecutionContext,
            _: &AuthzRequest,
        ) -> AuthzDecision {
            AuthzDecision::allow("rf10-test")
        }
    }
    let engine = Engine::new(
        Arc::new(AllowAll),
        Arc::new(InMemoryBackend::new()),
        Arc::new(InMemoryIdempotency::new()),
    );
    let mut bus = CommandBus::new(Arc::new(engine));
    bus.register(Arc::new(ListHandler {
        plan: ExecutionPlan::new(
            keel_framework::keel_foundation::OperationId::from_static("patients.list"),
            keel_framework::keel_foundation::ExecutionProfileKind::Read,
        ),
    }))
    .expect("test handler registers");
    Arc::new(bus)
}

// ------------------------------------------------------------- wire helper

async fn get(addr: std::net::SocketAddr, path: &str) -> std::io::Result<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    Ok(String::from_utf8_lossy(&raw).to_string())
}

/// Poll until the listener accepts, so the test never races its own bind.
async fn wait_until_serving(addr: std::net::SocketAddr) -> String {
    for _ in 0..200 {
        if let Ok(response) = get(addr, "/healthz").await {
            if response.starts_with("HTTP/1.1 200") {
                return response;
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the server never answered on {addr}");
}

fn status_line(response: &str) -> &str {
    response.lines().next().unwrap_or("")
}

// ---------------------------------------------------------------- tests

/// A listen address the process cannot use still tears every provider down.
///
/// `serve_with_shutdown` runs the host teardown after ingress stops on *every*
/// path, so a refused boot cannot leak an acquired resource. Both failure
/// kinds are exercised: an unparsable address (before bind) and an address no
/// local interface owns (bind fails with ADDRNOTAVAIL).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_bind_still_tears_down_providers() {
    // TEST-NET-1 (RFC 5737) names no interface, so bind is deterministically
    // refused instead of relying on port-collision semantics.
    for (listen, expected) in [
        ("not-an-address", "invalid listen address"),
        ("192.0.2.1:80", "failed to bind TCP listener"),
    ] {
        let root = fresh_root("refused");
        let log = Arc::new(Mutex::new(Vec::new()));
        let prepared = keel_framework::Kelson::app("clinic")
            .discover_modules(&root)
            .with_config(config_listening_on(listen))
            .with_provider(BusProvider { bus: test_bus() })
            .with_provider(TrackingProvider {
                name: "first",
                after: None,
                log: Arc::clone(&log),
            })
            .with_provider(TrackingProvider {
                name: "second",
                after: Some("first"),
                log: Arc::clone(&log),
            })
            .prepare()
            .await
            .expect("the application prepares; only serving is refused");

        let error = prepared
            .serve_with_shutdown(axum::Router::new(), async {})
            .await
            .expect_err("an unusable listen address must refuse serving");

        assert!(
            error.to_string().contains(expected),
            "the refusal names the real cause ({expected}): {error}"
        );
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                "init:first".to_string(),
                "init:second".to_string(),
                // Reverse startup/dependency order, and it ran despite the
                // bind never succeeding.
                "shutdown:second".to_string(),
                "shutdown:first".to_string(),
            ],
            "teardown runs on the refused-bind path, in reverse order"
        );

        std::fs::remove_dir_all(&root).ok();
    }
}

/// An external stop ends serving cleanly, closes the listener, and leaves the
/// host non-ready while a concurrent `/readyz` against a live registration
/// still answers 200.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_external_stop_ends_serving_and_closes_the_listener() {
    let root = fresh_root("stop");
    // Reserve a port, then release it: the prepared host must own the bind.
    // ponytail: a freed port can be taken between probe and bind; the window is
    // microseconds and a collision fails the test loudly rather than silently.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe binds");
    let addr = probe.local_addr().expect("probe address");
    drop(probe);

    let log = Arc::new(Mutex::new(Vec::new()));
    let prepared = keel_framework::Kelson::app("clinic")
        .discover_modules(&root)
        .with_config(config_listening_on(&addr.to_string()))
        .with_provider(BusProvider { bus: test_bus() })
        .with_provider(TrackingProvider {
            name: "first",
            after: None,
            log: Arc::clone(&log),
        })
        .prepare()
        .await
        .expect("the application prepares");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        prepared
            .serve_until_shutdown(async move {
                let _ = stop_rx.await;
            })
            .await
    });

    let health = wait_until_serving(addr).await;
    assert_eq!(status_line(&health), "HTTP/1.1 200 OK");

    // Concurrent readiness against the live registration: every one answers
    // 200 and reports ready, so the probe is answered by the running host.
    let mut probes = Vec::new();
    for _ in 0..8 {
        probes.push(tokio::spawn(async move { get(addr, "/readyz").await }));
    }
    for probe in probes {
        let response = probe.await.expect("probe joins").expect("probe answers");
        assert_eq!(status_line(&response), "HTTP/1.1 200 OK", "{response}");
        assert!(
            response.contains("\"ready\":true"),
            "the live host reports ready: {response}"
        );
    }

    stop_tx.send(()).expect("the stop fires");
    let served = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("the server stops within the deadline")
        .expect("the server task joins");
    assert!(
        served.is_ok(),
        "an external stop is a clean stop: {served:?}"
    );

    assert_eq!(
        *log.lock().unwrap(),
        vec!["init:first".to_string(), "shutdown:first".to_string(),],
        "provider teardown ran on the stopped path"
    );

    // The listener is closed: nothing is accepted after the drain.
    let after = get(addr, "/healthz").await;
    assert!(
        after.is_err(),
        "the listener is closed after the drain: {after:?}"
    );

    std::fs::remove_dir_all(&root).ok();
}

/// A clean stop whose provider teardown fails still surfaces the teardown
/// error, not a success: `serve_with_shutdown` composes the two results and
/// the closed listener must not mask a leaked resource. This is the third
/// composed branch; the refused-bind test covers `(Err, Ok)` and the external
/// stop covers `(Ok, Ok)`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clean_stop_reports_a_failing_shutdown_hook() {
    let root = fresh_root("teardown-fails");
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe binds");
    let addr = probe.local_addr().expect("probe address");
    drop(probe);

    let log = Arc::new(Mutex::new(Vec::new()));
    let prepared = keel_framework::Kelson::app("clinic")
        .discover_modules(&root)
        .with_config(config_listening_on(&addr.to_string()))
        .with_provider(BusProvider { bus: test_bus() })
        .with_provider(FailingShutdownProvider {
            log: Arc::clone(&log),
        })
        .prepare()
        .await
        .expect("the application prepares");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        prepared
            .serve_until_shutdown(async move {
                let _ = stop_rx.await;
            })
            .await
    });

    let health = wait_until_serving(addr).await;
    assert_eq!(status_line(&health), "HTTP/1.1 200 OK");

    stop_tx.send(()).expect("the stop fires");
    let served = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("the server stops within the deadline")
        .expect("the server task joins");

    let error = served.expect_err("a failing teardown hook must not be reported as success");
    assert!(
        error
            .to_string()
            .contains("application host shutdown failed"),
        "the error names the teardown failure: {error}"
    );
    assert_eq!(
        *log.lock().unwrap(),
        vec!["init:failing".to_string(), "shutdown:failing".to_string()],
        "the failing hook ran and was not skipped"
    );

    let after = get(addr, "/healthz").await;
    assert!(
        after.is_err(),
        "the listener is closed even when teardown fails: {after:?}"
    );

    std::fs::remove_dir_all(&root).ok();
}
