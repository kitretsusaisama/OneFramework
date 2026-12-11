//! W18 (ADR 0031 §4): the out-of-tree proof of the boot path.
//!
//! Every path below is reached through the facade — the manifest names `eghil`
//! and nothing else — so a change that breaks a consumer's view of the host
//! breaks this test first. `cargo xtask host-fixture` also scans this file:
//! an internal workspace crate or a pre-W16 alias spelling fails the gate.

use eghil_framework::axum::body::Body;
use eghil_framework::axum::http::{Request, StatusCode};
use eghil_framework::tokio;
use eghil_framework::tower::ServiceExt;

fn empty_plan() -> eghil_framework::ApplicationPlan {
    let graph = eghil_framework::PlatformGraph::compile(Vec::new()).expect("the empty graph compiles");
    eghil_framework::ApplicationPlan::from_graph(&graph, &eghil_framework::MiddlewareCatalog::builtin())
        .expect("the plan derives from the graph")
}

async fn fetch(router: eghil_framework::axum::Router, path: &str) -> (StatusCode, String) {
    let response = router
        .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = eghil_framework::axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[eghil_framework::tokio::test]
async fn the_facade_boots_a_host_and_serves_the_reserved_paths() {
    let plan = empty_plan();
    let hash = plan.hash();
    let host = eghil_framework::ApplicationHost::builder()
        .with_plan(plan)
        .boot()
        .await
        .expect("the host boots through the facade");
    assert_eq!(host.plan_hash().as_deref(), Some(hash.as_str()));

    let router = host.into_router(eghil_framework::axum::Router::new());

    assert_eq!(
        fetch(router.clone(), "/healthz").await,
        (StatusCode::OK, "ok".to_string())
    );

    let (status, body) = fetch(router.clone(), "/readyz").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = fetch(router.clone(), "/_host/plan").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let document: eghil_framework::serde_json::Value =
        eghil_framework::serde_json::from_str(&body).expect("the plan document parses");
    assert_eq!(document["hash"], eghil_framework::serde_json::json!(hash));

    let (status, _) = fetch(router, "/no/such/route").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[eghil_framework::tokio::test]
async fn an_unattached_plan_answers_the_coded_refusal() {
    let host = eghil_framework::ApplicationHost::builder()
        .boot()
        .await
        .expect("the host boots");
    let (status, body) = fetch(host.router(), "/_host/plan").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains(eghil_framework::PLAN_ABSENT_CODE), "{body}");
}
