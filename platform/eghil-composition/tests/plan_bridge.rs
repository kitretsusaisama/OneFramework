//! Integration test for P8.1.2: Composition -> ApplicationPlan -> ApplicationHost -> /_host/plan.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use eghil_adapter_kit::conformance::load_workspace_manifests;
use eghil_application_host::ApplicationHost;
use eghil_composition::{
    resolve, starter_manifest, to_application_plan, CapabilityCatalog, CompositionLock,
};
use eghil_registry::APPLICATION_PLAN_SCHEMA;
use tower::ServiceExt;

#[tokio::test]
async fn starter_acm_resolves_to_application_plan_served_at_host_plan() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let manifests = load_workspace_manifests(root).unwrap();
    let acm = starter_manifest("app.starter", "Starter App");
    let resolved = resolve(
        &acm,
        &CapabilityCatalog::standard(),
        &manifests,
        &CompositionLock::default(),
    )
    .expect("starter ACM must resolve");

    let plan = to_application_plan(&resolved);
    let mut builder = ApplicationHost::builder();
    builder.with_plan(plan);
    let host = builder.boot().await.expect("host must boot");

    let response = host
        .router()
        .oneshot(
            Request::builder()
                .uri("/_host/plan")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["plan"]["schema"], APPLICATION_PLAN_SCHEMA);
    assert!(!body["hash"].as_str().unwrap().is_empty());
}
