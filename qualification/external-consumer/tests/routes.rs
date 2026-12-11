//! RFC-DX-001 §61 — routes: a route returns the expected body through the
//! composed router, and the host's reserved paths stay intact.
//!
//! The router under test is the one `prepare()` hands back
//! (`PreparedEghilApplication::router()`), i.e. the host's operational edge with
//! the application's routes mounted as its **fallback**. That ordering is part
//! of the contract: the host owns `/healthz`, `/readyz`, `/_host/plan` and
//! `/_host/modules`, and an application cannot shadow them.

use eghil_framework::axum::body::{to_bytes, Body};
use eghil_framework::axum::http::{header, Request, StatusCode};
use eghil_framework::axum::Router;
use eghil_framework::serde_json::{json, Value};
use eghil_framework::tokio;
use eghil_framework::tower::ServiceExt;

/// Serve one request in-process and return status, content type and body.
async fn call(router: Router, path: &str) -> (StatusCode, Option<String>, String) {
    let request = Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request builds");
    let response = router.oneshot(request).await.expect("router serves");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body collects");
    (
        status,
        content_type,
        String::from_utf8(body.to_vec()).expect("body is utf-8"),
    )
}

/// The JSON route answers with the documented document.
#[tokio::test]
async fn the_index_route_returns_the_application_document() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    let (status, content_type, body) = call(prepared.router(), "/").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        content_type
            .as_deref()
            .is_some_and(|value| value.starts_with("application/json")),
        "a Json handler must set a JSON content type, got {content_type:?}"
    );

    let document: Value = eghil_framework::serde_json::from_str(&body).expect("body is JSON");
    assert_eq!(document["application"], json!("external-consumer"));
    assert_eq!(document["status"], json!("ok"));
}

/// A plain-text route returns its exact body — no framework envelope is added
/// to an application's own response.
#[tokio::test]
async fn a_text_route_returns_its_exact_body() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    let (status, _, body) = call(prepared.router(), "/hello").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "hello from the external consumer");
}

/// A path parameter is routed out of the request and back into the body.
#[tokio::test]
async fn a_path_parameter_route_extracts_the_segment() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    let (status, _, body) = call(prepared.router(), "/api/v1/echo/qualification").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "echo: qualification");
}

/// An unrouted path is a 404, not an empty 200 or a fallthrough panic.
#[tokio::test]
async fn an_unknown_path_is_not_found() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    assert_eq!(
        call(prepared.router(), "/no/such/route").await.0,
        StatusCode::NOT_FOUND
    );
}

/// The host's reserved paths are served ahead of the application fallback, and
/// the plan document carries the same hash `host().plan_hash()` reports.
///
/// This is the check that would catch an application silently claiming a
/// framework endpoint: if the app's fallback ever took precedence, `/_host/plan`
/// would 404 and this test fails.
#[tokio::test]
async fn the_host_reserved_paths_win_over_the_application_fallback() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    let plan_hash = prepared
        .host()
        .plan_hash()
        .expect("prepare() attaches an application plan");

    let router = prepared.router();

    let (status, _, body) = call(router.clone(), "/healthz").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "ok");

    let (status, _, body) = call(router.clone(), "/readyz").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ready: Value = eghil_framework::serde_json::from_str(&body).expect("readyz is JSON");
    assert_eq!(ready["ready"], json!(true), "{body}");

    let (status, _, body) = call(router, "/_host/plan").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let plan: Value = eghil_framework::serde_json::from_str(&body).expect("plan is JSON");
    assert_eq!(plan["hash"], json!(plan_hash));
}

/// `into_router()` is the other published hand-off. It is documented as the
/// variant that **cannot** run async provider teardown — this test only pins
/// that it composes the same router, not that it tears down correctly.
#[tokio::test]
async fn into_router_hands_off_the_same_composition() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    let router = prepared.into_router();

    assert_eq!(call(router.clone(), "/healthz").await.0, StatusCode::OK);

    let (status, content_type, body) = call(router, "/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "hello from the external consumer");
    assert!(
        content_type
            .as_deref()
            .is_some_and(|value| value.starts_with("text/plain")),
        "a &str handler must be served as text/plain, got {content_type:?}"
    );
}
