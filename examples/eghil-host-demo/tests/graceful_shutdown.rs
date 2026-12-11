//! Graceful shutdown: a stop **drains** the in-flight requests to zero and
//! drops no connection mid-response.
//!
//! The backlog item was "a graceful-shutdown test in `kelson-demo` (stop
//! drains in-flight to zero, no dropped connections)" — a production-safety
//! property that had no evidence: the drain was wired (`axum::serve(...).
//! with_graceful_shutdown(...)`) but never exercised.
//!
//! The test drives a **raw socket** rather than a client library, because
//! the property under test is exactly what happens on the wire: a complete
//! response versus a connection dropped half-way through.
//!
//! The stop is triggered with a oneshot rather than a real signal (a test
//! cannot portably signal itself), so `serve_with_shutdown` is the seam both
//! the production boot and this test use — one implementation of the drain.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// A minimal HTTP/1.1 GET over a raw socket: the assertion is about the wire.
async fn get(addr: std::net::SocketAddr, path: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(addr).await?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    Ok(String::from_utf8_lossy(&raw).to_string())
}

/// The stop drains the in-flight work: the slow request that was already
/// running when the stop arrived still gets its **full** response, the server
/// future resolves, and the listener is closed (a request after the stop is
/// refused, not queued).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_drains_in_flight_requests_and_drops_nothing() {
    let app = axum::Router::new().route(
        "/slow",
        axum::routing::get(|| async {
            tokio::time::sleep(Duration::from_millis(700)).await;
            "drained"
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the listener binds");
    let addr = listener.local_addr().expect("the address");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        eghil_demo::serve_with_shutdown(app, listener, async {
            let _ = stop_rx.await;
        })
        .await
    });

    // Fire the slow request, then let it get IN FLIGHT before the stop.
    let request = tokio::spawn(async move { get(addr, "/slow").await });
    tokio::time::sleep(Duration::from_millis(150)).await;

    // The stop arrives while the request is still running.
    let stopped_at = std::time::Instant::now();
    stop_tx.send(()).expect("the stop fires");

    let response = request
        .await
        .expect("the request task joins")
        .expect("the request completes");
    assert!(
        response.starts_with("HTTP/1.1 200 OK"),
        "the in-flight request still gets a complete response, not a dropped connection: {response:?}"
    );
    assert!(
        response.ends_with("drained"),
        "the body is complete: {response:?}"
    );
    // The server WAITED for the in-flight request: the response lands well
    // after the stop, not before it. Without the drain the connection would
    // have been cut at the stop instead.
    assert!(
        stopped_at.elapsed() >= Duration::from_millis(400),
        "the drain waited for the in-flight request ({}ms after the stop)",
        stopped_at.elapsed().as_millis()
    );

    // The serve future resolves once the drain is done.
    let served = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("the server stops within the deadline")
        .expect("the server task joins");
    assert!(served.is_ok(), "the serve ends cleanly: {served:?}");

    // The listener is closed: a request after the stop is REFUSED, not
    // accepted and left hanging.
    let after = get(addr, "/slow").await;
    assert!(
        after.is_err(),
        "the listener is closed after the drain — a late request is refused, not queued: {after:?}"
    );
}

/// A stop with **nothing in flight** returns immediately — the drain does not
/// wait for a timeout it does not need.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_with_nothing_in_flight_returns_at_once() {
    let app = axum::Router::new().route("/fast", axum::routing::get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the listener binds");
    let addr = listener.local_addr().expect("the address");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        eghil_demo::serve_with_shutdown(app, listener, async {
            let _ = stop_rx.await;
        })
        .await
    });

    // The server answers a normal request first.
    let response = get(addr, "/fast").await.expect("the request completes");
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response:?}");

    stop_tx.send(()).expect("the stop fires");
    let started = std::time::Instant::now();
    let served = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("the server stops within the deadline")
        .expect("the server task joins");
    assert!(served.is_ok());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "an idle stop does not wait out a drain timeout"
    );
}

/// MNC-036: the drain has a CEILING. A handler that never returns must not be
/// able to wedge the stop — the process reaches its exit (and its telemetry
/// flush) after the ceiling, with the stalled connection force-closed.
///
/// Without the ceiling this test hangs: `with_graceful_shutdown` awaits every
/// in-flight connection forever, the orchestrator's SIGTERM turns into a
/// SIGKILL, and the shutdown run writes no telemetry at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mnc_036_the_drain_ceiling_releases_a_stalled_handler() {
    let app = axum::Router::new().route(
        "/stuck",
        axum::routing::get(|| async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            "never arrives"
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the listener binds");
    let addr = listener.local_addr().expect("the address");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let ceiling = Duration::from_millis(400);
    let server = tokio::spawn(async move {
        eghil_demo::serve_with_drain_ceiling(
            app,
            listener,
            async move {
                let _ = stop_rx.await;
            },
            ceiling,
        )
        .await
    });

    // Get the request genuinely IN FLIGHT, without waiting for its response.
    let mut stalled = TcpStream::connect(addr).await.expect("the connect");
    stalled
        .write_all(b"GET /stuck HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .expect("the request is sent");
    tokio::time::sleep(Duration::from_millis(120)).await;

    let stopped_at = std::time::Instant::now();
    stop_tx.send(()).expect("the stop fires");

    let served = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("the server stops at the ceiling instead of wedging on the stall")
        .expect("the server task joins");
    let elapsed = stopped_at.elapsed();
    assert!(
        served.is_ok(),
        "a ceiling-reached stop is a clean stop, not an error: {served:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(300),
        "the ceiling was honoured (in-flight work got its window), not skipped: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(4),
        "the 60s stall did not hold the process: {elapsed:?}"
    );

    // The stalled connection was force-closed: the peer sees the socket end
    // without ever receiving the handler's response. The bound matters: a
    // socket left open for the handler's 60s would make `read_to_end` return
    // the full response later instead of failing here.
    let mut raw = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stalled.read_to_end(&mut raw))
        .await
        .expect("the socket is cut at the ceiling, not left open until the handler returns");
    if let Err(e) = read {
        assert!(
            e.kind() == std::io::ErrorKind::ConnectionReset
                || e.kind() == std::io::ErrorKind::UnexpectedEof,
            "the stalled socket closes: {e:?}"
        );
    }
    let body = String::from_utf8_lossy(&raw).to_string();
    assert!(
        !body.contains("never arrives"),
        "the stalled handler is cut off, not served past the ceiling: {body:?}"
    );
}

/// MNC-036's positive half: a drain that FITS inside the ceiling is not
/// truncated by it. The ceiling releases only what the drain could not finish.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mnc_036_a_drain_inside_the_ceiling_is_not_truncated() {
    let app = axum::Router::new().route(
        "/slowish",
        axum::routing::get(|| async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            "drained whole"
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the listener binds");
    let addr = listener.local_addr().expect("the address");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        eghil_demo::serve_with_drain_ceiling(
            app,
            listener,
            async move {
                let _ = stop_rx.await;
            },
            Duration::from_secs(5),
        )
        .await
    });

    let request = tokio::spawn(async move { get(addr, "/slowish").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    stop_tx.send(()).expect("the stop fires");

    let response = request
        .await
        .expect("the request task joins")
        .expect("the request completes");
    assert!(
        response.ends_with("drained whole"),
        "the in-flight response completes inside the ceiling: {response:?}"
    );
    let served = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("the server stops")
        .expect("the server task joins");
    assert!(served.is_ok(), "the drain resolves cleanly: {served:?}");
}

/// MNC-036: telemetry flushes on EVERY exit path. A host that flushes only on
/// the path it planned loses the evidence of the failing runs — the refused
/// boot, the `?` that never reached the serve call.
///
/// The guard is what does it, and the proof is that the flush lands while the
/// runtime is STILL SHARED by an `Arc`: the runtime's own `Drop` cannot be the
/// mechanism, because dropping the last reference is exactly what did not
/// happen here.
#[test]
fn mnc_036_the_drain_guard_flushes_while_the_runtime_is_still_shared() {
    let base = std::env::temp_dir().join(format!("kelson-drain-guard-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&base).expect("temp root");
    let log_file = base.join("app.jsonl");

    let mut cfg = eghil_observability::TelemetryConfig::default();
    cfg.wal.dir = base.join("wal");
    cfg.paths.incident_dir = base.join("control");
    cfg.paths.cost_file = base.join("cost.json");
    cfg.paths.health_dir = base.join("exporters");
    cfg.tick_ms = 50;
    // The console exporter owns stdout; this assertion reads the file.
    cfg.exporters.remove("console");
    cfg.exporters.insert(
        "file".into(),
        eghil_observability::ExporterConfig {
            kind: "file".into(),
            target: Some(log_file.to_string_lossy().into_owned()),
            format: None,
            critical: true,
            partition_by_tenant: false,
            retry: None,
            breaker: None,
        },
    );

    let runtime = eghil_observability::ObservabilityRuntime::new(
        cfg,
        eghil_observability::ServiceIdentity::new("kelson-demo", "test"),
        &[],
    )
    .expect("the runtime constructs");
    runtime.start().expect("the runtime starts");
    runtime.info(
        "boot refused: database required but unreachable",
        eghil_observability::fields!("mnc" => "036"),
    );

    {
        let _guard = runtime.drain_guard();
        runtime.info(
            "the exit path is the refused boot, not the serve call",
            eghil_observability::fields!(),
        );
        // Scope ends: the guard flushes. `runtime` above still holds an Arc,
        // so nothing here drops the last reference.
    }

    let flushed = std::fs::read_to_string(&log_file).unwrap_or_default();
    assert!(
        flushed.contains("the exit path is the refused boot"),
        "the guard's drop wrote the buffer to disk while the runtime stayed shared: {flushed:?}"
    );

    // Idempotent by contract: the explicit flushes on the planned paths
    // coexist with the guard instead of double-draining or panicking.
    runtime.shutdown(Duration::from_secs(2));
    drop(runtime);
    let _ = std::fs::remove_dir_all(&base);
}
