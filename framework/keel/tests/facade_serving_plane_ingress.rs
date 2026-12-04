//! RF11 `Missing integration edge`: a facade-only application mounts the
//! canonical serving plane as its HTTP ingress.
//!
//! The README used to say the published facade "still builds no router", so a
//! facade-only app had no ingress to exercise. That was only half true: the
//! facade has always accepted any `axum::Router` through `with_router`, and
//! `runtime::serving::http::into_router` has always produced one. What was
//! missing is the edge — `framework/keel` did not depend on `runtime`, so an
//! application taking the one documented dependency could not reach the plane
//! without adding a second, unregistered one.
//!
//! This test is the whole claim: one `keel` dependency, a real
//! `ServingPlane`, a real TCP request answered by a plane handler, and the
//! host's own routes (`/healthz`) still reachable beside it — the app router
//! is the fallback, not a shadower.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use keel_framework::axum::Router;
use keel_framework::runtime::generation::{Generation, ResolvedBehaviour};
use keel_framework::runtime::routing::RadixRouter;
use keel_framework::runtime::serving::http::{into_router, Anonymous};
use keel_framework::runtime::serving::{
    ServingFuture, ServingPlane, ServingRequest, ServingResponse,
};
use keel_framework::{serde_json, PlatformConfig};

fn fresh_root() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("kelson-rf11-facade-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("create application root");
    root
}

/// Reserve a port and release it: the facade must own the bind.
// ponytail: a freed port can be taken between probe and bind; the window is
// microseconds and a collision fails the test loudly rather than silently.
fn free_addr() -> std::net::SocketAddr {
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe binds");
    let addr = probe.local_addr().expect("probe address");
    drop(probe);
    addr
}

async fn get(addr: std::net::SocketAddr, path: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr)
        .await
        .expect("connect to the facade listener");
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read response");
    String::from_utf8_lossy(&raw).to_string()
}

async fn wait_until_serving(addr: std::net::SocketAddr) -> String {
    for _ in 0..200 {
        if let Ok(response) = tokio::time::timeout(
            std::time::Duration::from_millis(50),
            get(addr, "/api/v1/things"),
        )
        .await
        {
            if response.starts_with("HTTP/1.1 200") {
                return response;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the facade listener never answered on {addr}");
}

/// The one dependency is enough: the facade boots, mounts a `ServingPlane`
/// router through `with_router`, and a real request is answered by the plane
/// while the host's own health route keeps answering.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_facade_only_application_serves_through_the_canonical_plane() {
    let root = fresh_root();
    let addr = free_addr();

    let mut router = RadixRouter::new();
    router
        .try_insert("GET", "/api/v1/things", "things.index")
        .expect("route registers");
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "rf11-facade").with_behaviour(ResolvedBehaviour::new(router)),
    ));

    let handler_ran = Arc::new(AtomicBool::new(false));
    {
        let handler_ran = Arc::clone(&handler_ran);
        plane.register(
            "things.index",
            move |_req: ServingRequest, lease, _ctx| -> ServingFuture {
                let handler_ran = Arc::clone(&handler_ran);
                Box::pin(async move {
                    handler_ran.store(true, Ordering::SeqCst);
                    Ok(ServingResponse::json(serde_json::json!({
                        "served": "things.index",
                        "generation": lease.sequence(),
                    })))
                })
            },
        );
    }

    let ingress: Router = into_router(plane, Arc::new(Anonymous));

    let mut config = PlatformConfig::default();
    config.app.listen = addr.to_string();

    let prepared = keel_framework::Kelson::app("clinic")
        .discover_modules(&root)
        .with_config(config)
        .with_router(ingress)
        .prepare()
        .await
        .expect("the facade prepares with a serving-plane router");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        prepared
            .serve_until_shutdown(async move {
                let _ = stop_rx.await;
            })
            .await
    });

    let response = wait_until_serving(addr).await;
    assert!(
        handler_ran.load(Ordering::SeqCst),
        "the plane handler ran for a facade-mounted request"
    );
    assert!(
        response.contains("\"generation\":1") && response.contains("things.index"),
        "the response is the plane's handler output: {response}"
    );

    let health = get(addr, "/healthz").await;
    assert!(
        health.starts_with("HTTP/1.1 200"),
        "the host health route is not shadowed by the app router: {health}"
    );

    let _ = stop_tx.send(());
    server
        .await
        .expect("the server task joins")
        .expect("serving ends cleanly");

    std::fs::remove_dir_all(&root).ok();
}
