//! MNC-004 / MNC-005: the credential throttle's client key.
//!
//! MNC-004: `X-Forwarded-For` was trusted unconditionally for the login
//! bucket, so a rotating header reset the brute-force budget on every
//! attempt. The key now walks the chain right-to-left through the
//! deployment's `TrustedProxies` only (the F-3 Phase 1 posture the admission
//! rate limiter already enforces): behind the proxy, injected hops sit left
//! of the proxy-appended client hop and never change the bucket; with no
//! trusted proxies declared the header is ignored entirely.
//!
//! MNC-005: `/auth/register` had NO throttle — one unauthenticated Argon2
//! hash per request (a free CPU-DoS amplifier). It now pays the same
//! per-email bucket as login.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

struct App {
    router: axum::Router,
}

/// Harness with an optional trusted-proxy set injected BEFORE the router is
/// built (the same `state.trusted_proxies` the live boot parses from
/// `[http].trusted_proxies`).
fn app_with_trusted_proxies(proxies: Option<&[&str]>) -> App {
    let dir = std::env::temp_dir().join(format!("kelson-auth-throttle-{}", uuid::Uuid::now_v7()));
    let (mut state, graph, _store) = eghil_demo::build_app_state(&dir, true, true);
    if let Some(proxies) = proxies {
        let specs: Vec<String> = proxies.iter().map(|s| s.to_string()).collect();
        state.trusted_proxies =
            eghil_http::TrustedProxies::parse(&specs).expect("trusted proxies parse");
    }
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App { router }
}

fn app() -> App {
    app_with_trusted_proxies(None)
}

fn login_req(identifier: &str, forwarded_for: Option<&str>) -> Request<Body> {
    login_req_from(identifier, forwarded_for, None)
}

/// A login request that carries a real socket peer.
///
/// The credential throttle derives its client key from
/// `ConnectInfo<SocketAddr>` (`auth_routes.rs`: `peer.map(|v| v.0 .0.ip())`).
/// A `oneshot` call that does not insert that extension presents `peer: None`,
/// and `client_key_with_peer` then answers the constant `"unknown-peer"` BEFORE
/// it ever looks at `X-Forwarded-For`. Every client is the same client.
///
/// That matters twice over. A test that varies only the `X-Forwarded-For` chain
/// proves nothing about proxy-hop parsing, and a test that varies only the
/// client address proves nothing about per-client isolation — both compare two
/// requests that the throttle cannot tell apart. Supplying the peer is what
/// makes either claim observable.
fn login_req_from(
    identifier: &str,
    forwarded_for: Option<&str>,
    peer: Option<&str>,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/auth/login")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(xff) = forwarded_for {
        builder = builder.header("x-forwarded-for", xff);
    }
    let mut req = builder
        .body(Body::from(
            serde_json::json!({ "identifier": identifier, "password": "wrong-password-1!" })
                .to_string(),
        ))
        .unwrap();
    if let Some(peer) = peer {
        let addr: std::net::SocketAddr = peer.parse().expect("test peer parses");
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo(addr));
    }
    req
}

fn register_req(email: &str, forwarded_for: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(xff) = forwarded_for {
        builder = builder.header("x-forwarded-for", xff);
    }
    builder
        .body(Body::from(
            serde_json::json!({
                "email": email,
                "password": "Correct-Horse-9!",
                "tenant": "dev",
            })
            .to_string(),
        ))
        .unwrap()
}

async fn status_and_code(app: &App, req: Request<Body>) -> (StatusCode, String) {
    let res = app.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let code = body["error"]["code"].as_str().unwrap_or("").to_string();
    (status, code)
}

// ------------------------------------------------------------ MNC-004

#[tokio::test]
async fn rotating_x_forwarded_for_does_not_reset_the_login_bucket() {
    let app = app();
    // No trusted proxies are declared, so the header is ignored entirely:
    // every attempt lands in the `global|<identifier>` bucket no matter how
    // the XFF header rotates. Five attempts pass through (unauthenticated);
    // the sixth is refused by the throttle.
    let identifier = format!("{}-xff@example.test", uuid::Uuid::now_v7());
    for i in 0..5 {
        let (status, code) = status_and_code(
            &app,
            login_req(&identifier, Some(&format!("203.0.113.{i}"))),
        )
        .await;
        assert_eq!(
            code, "AUTH_UNAUTHENTICATED",
            "attempt {i} should reach the credential check ({status})"
        );
    }
    let (status, code) = status_and_code(&app, login_req(&identifier, Some("203.0.113.99"))).await;
    assert_eq!(
        code, "CAP_LIMIT_EXCEEDED",
        "a rotating XFF header must not reset the brute-force budget ({status})"
    );
}

#[tokio::test]
async fn an_attacker_behind_the_proxy_cannot_rotate_its_bucket_by_injecting_hops() {
    // The deployment terminates TLS at an ingress on 10.0.0.0/8.
    let app = app_with_trusted_proxies(Some(&["10.0.0.0/8"]));
    let identifier = format!("{}-inject@example.test", uuid::Uuid::now_v7());
    // The socket peer is the ingress. Without it the throttle answers the
    // constant "unknown-peer" and never reads this header at all, so the test
    // would pass whether or not the chain walk existed.
    let ingress = "10.0.0.5:443";
    // The ingress appends the real client (203.0.113.9) as the rightmost hop;
    // the attacker's injected hops sit to its LEFT and must not matter.
    for i in 0..5 {
        let xff = format!("attacker-{i}, 203.0.113.9, 10.0.0.5");
        let (status, code) =
            status_and_code(&app, login_req_from(&identifier, Some(&xff), Some(ingress))).await;
        assert_eq!(
            code, "AUTH_UNAUTHENTICATED",
            "attempt {i} should reach the credential check ({status})"
        );
    }
    let (status, code) = status_and_code(
        &app,
        login_req_from(
            &identifier,
            Some("attacker-99, 203.0.113.9, 10.0.0.5"),
            Some(ingress),
        ),
    )
    .await;
    assert_eq!(
        code, "CAP_LIMIT_EXCEEDED",
        "injected hops left of the real client must not reset the bucket ({status})"
    );
}

#[tokio::test]
async fn a_different_client_behind_the_proxy_keeps_its_own_budget() {
    let app = app_with_trusted_proxies(Some(&["10.0.0.0/8"]));
    let identifier = format!("{}-two-clients@example.test", uuid::Uuid::now_v7());
    // Both clients arrive through the SAME trusted ingress (10.0.0.5 is inside
    // 10.0.0.0/8); what differs is the client hop the ingress appended. The
    // socket peer is the ingress, so the throttle has to walk the
    // `X-Forwarded-For` chain to tell 203.0.113.9 from 203.0.113.10.
    let ingress = "10.0.0.5:443";
    // Client A exhausts its bucket (rightmost non-proxy hop = 203.0.113.9).
    for _ in 0..5 {
        let xff = "203.0.113.9, 10.0.0.5";
        let _ = status_and_code(&app, login_req_from(&identifier, Some(xff), Some(ingress))).await;
    }
    let (status, code) = status_and_code(
        &app,
        login_req_from(&identifier, Some("203.0.113.9, 10.0.0.5"), Some(ingress)),
    )
    .await;
    assert_eq!(
        code, "CAP_LIMIT_EXCEEDED",
        "client A is throttled ({status})"
    );
    // Client B (a different hop, same ingress) still has its own budget. This
    // is the claim the test's name makes, and it is only observable now that
    // the request carries a socket peer: without one the throttle sees the
    // constant "unknown-peer" for both clients and cannot distinguish them.
    let (status, code) = status_and_code(
        &app,
        login_req_from(&identifier, Some("203.0.113.10, 10.0.0.5"), Some(ingress)),
    )
    .await;
    assert_eq!(
        code, "AUTH_UNAUTHENTICATED",
        "client B must not inherit client A's throttle ({status})"
    );
}

// ------------------------------------------------------------ MNC-005

#[tokio::test]
async fn registration_is_throttled_per_email() {
    let app = app();
    let email = format!("{}-reg@example.test", uuid::Uuid::now_v7());
    for i in 0..5 {
        let (status, code) = status_and_code(&app, register_req(&email, None)).await;
        // MNC-005: every attempt reaches the credential work and is
        // accepted with the ONE uniform answer — the first creates the
        // account, the rest take the taken-address branch, and neither
        // shows in the response.
        assert!(
            status == StatusCode::ACCEPTED && code.is_empty(),
            "attempt {i} should reach the credential work and answer 202 ({status}, {code})"
        );
    }
    let (status, code) = status_and_code(&app, register_req(&email, None)).await;
    assert_eq!(
        code, "CAP_LIMIT_EXCEEDED",
        "the sixth registration attempt must be throttled before any Argon2 work ({status})"
    );
}

#[tokio::test]
async fn a_throttled_registration_never_reaches_account_creation() {
    let app = app();
    let email = format!("{}-nocreate@example.test", uuid::Uuid::now_v7());
    // Exhaust the bucket with failing logins on the same identifier key
    // space, then prove a registration on that email is refused outright.
    for _ in 0..5 {
        let _ = status_and_code(&app, login_req(&email, None)).await;
    }
    let (status, code) = status_and_code(&app, register_req(&email, None)).await;
    assert_eq!(
        code, "CAP_LIMIT_EXCEEDED",
        "login and registration share the credential budget ({status})"
    );
}
