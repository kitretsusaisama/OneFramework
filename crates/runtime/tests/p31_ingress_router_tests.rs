//! P3.1 Integration & Verification Suite:
//! - RequestNormalizer path traversal rejection and RFC 3986 normalization.
//! - Immutable RouteSnapshot pinned to generation leases.
//! - In-flight request pinning during hot generation cutovers.
//! - RequestPipeline onion middleware ordering and fail-closed tenant boundaries.

use kernel::identity::{PrincipalId, TenantId};
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::request::{RequestContext, RequestNormalizer, RequestPipeline};
use runtime::routing::RadixRouter;
use runtime::serving::{
    ResponseBody, ServingPlane, ServingRequest, ServingResponse, VerifiedPrincipal,
};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn test_p31_request_normalizer_path_traversal_refusal() {
    // 1. Root escape attempts must be rejected
    assert!(RequestNormalizer::normalize_path("/..").is_err());
    assert!(RequestNormalizer::normalize_path("/../").is_err());
    assert!(RequestNormalizer::normalize_path("/api/../../secret").is_err());
    assert!(RequestNormalizer::normalize_path("/orders/../..").is_err());
    assert!(RequestNormalizer::normalize_path("/static/../../../../windows/system.ini").is_err());

    // 2. Percent-encoded traversals and backslash evasions must be rejected
    assert!(RequestNormalizer::normalize_path("/%2e%2e/").is_err());
    assert!(RequestNormalizer::normalize_path("/api/%2e%2e/admin").is_err());
    assert!(RequestNormalizer::normalize_path("/api/%252e%252e/double").is_err());
    assert!(RequestNormalizer::normalize_path("/api/%5c/windows").is_err());

    // 3. Null bytes must be rejected
    assert!(RequestNormalizer::normalize_path("/api\0/orders").is_err());

    // 4. Consecutive slashes must be collapsed cleanly
    let norm1 = RequestNormalizer::normalize_path("///api///v1////orders").unwrap();
    assert_eq!(norm1, "/api/v1/orders");

    // 5. Dot segments are rejected, not rewritten. Rewriting can make a
    // proxy and origin disagree about the resource being authorized.
    assert!(RequestNormalizer::normalize_path("/api/v1/../v2/orders").is_err());
    assert!(RequestNormalizer::normalize_path("/api/./v1/./orders/").is_err());
    assert!(RequestNormalizer::normalize_path("/api/%2e/v1").is_err());
    assert!(RequestNormalizer::normalize_path("/api/a%2fb").is_err());
    assert!(RequestNormalizer::normalize_path("/api/%252e%252e").is_err());

    // 6. Root path normalization
    assert_eq!(RequestNormalizer::normalize_path("").unwrap(), "/");
    assert_eq!(RequestNormalizer::normalize_path("/").unwrap(), "/");
    assert_eq!(RequestNormalizer::normalize_path("///").unwrap(), "/");
}

#[test]
fn test_p31_request_normalizer_method_and_headers() {
    // Valid HTTP methods
    assert_eq!(RequestNormalizer::normalize_method("get").unwrap(), "GET");
    assert_eq!(RequestNormalizer::normalize_method("POST").unwrap(), "POST");
    assert_eq!(
        RequestNormalizer::normalize_method("patch").unwrap(),
        "PATCH"
    );
    assert!(RequestNormalizer::normalize_method("  patch ").is_err());
    assert_eq!(
        RequestNormalizer::normalize_method("delete").unwrap(),
        "DELETE"
    );

    // Invalid method detection
    assert!(RequestNormalizer::normalize_method("INVALID_METHOD_LONG_NAME").is_err());
    assert!(RequestNormalizer::normalize_method("BAD\nMETHOD").is_err());
    assert!(RequestNormalizer::normalize_method("").is_err());

    // Query bounds validation
    assert!(RequestNormalizer::validate_query("page=1&limit=50", 100).is_ok());
    assert!(RequestNormalizer::validate_query("huge_query", 5).is_err());
    assert!(RequestNormalizer::validate_query("query\0null", 100).is_err());

    // Header bounds validation
    assert!(RequestNormalizer::validate_headers(10, 1024, 100, 32 * 1024).is_ok());
    assert!(RequestNormalizer::validate_headers(101, 1024, 100, 32 * 1024).is_err());
    assert!(RequestNormalizer::validate_headers(10, 33 * 1024, 100, 32 * 1024).is_err());
}

#[test]
fn test_p31_router_immutable_snapshot_pinned_to_generation() {
    let mut router = RadixRouter::new();
    router.get("/api/v1/orders", "orders.index_v1");
    router.post("/api/v1/orders", "orders.create_v1");

    // Take immutable snapshot pinned to Generation 1
    let snapshot_gen1 = router.snapshot(1);
    assert_eq!(snapshot_gen1.generation(), 1);

    // Initial snapshot matches
    let m1 = snapshot_gen1.lookup("GET", "/api/v1/orders").unwrap();
    assert_eq!(m1.handler_id, "orders.index_v1");

    // Mutate the active router by modifying and adding routes
    router
        .try_replace("GET", "/api/v1/orders", "orders.index_v2")
        .unwrap();
    router.delete("/api/v1/orders/:id", "orders.delete_v2");

    // Take snapshot for Generation 2
    let snapshot_gen2 = router.snapshot(2);
    assert_eq!(snapshot_gen2.generation(), 2);

    // Invariant: Snapshot 1 remains completely unaffected by later mutations
    let m1_recheck = snapshot_gen1.lookup("GET", "/api/v1/orders").unwrap();
    assert_eq!(
        m1_recheck.handler_id, "orders.index_v1",
        "Snapshot 1 must retain immutable initial handler"
    );
    assert!(
        snapshot_gen1
            .lookup("DELETE", "/api/v1/orders/123")
            .is_none(),
        "Snapshot 1 must not see new routes added after its snapshot instant"
    );

    // Snapshot 2 sees the updated routing topology
    let m2 = snapshot_gen2.lookup("GET", "/api/v1/orders").unwrap();
    assert_eq!(m2.handler_id, "orders.index_v2");
    let m2_del = snapshot_gen2
        .lookup("DELETE", "/api/v1/orders/123")
        .unwrap();
    assert_eq!(m2_del.handler_id, "orders.delete_v2");
    assert_eq!(m2_del.params[0].value, "123");
}

#[tokio::test]
async fn test_p31_inflight_request_pinned_to_generation_during_cutover() {
    // 1. Establish initial Generation 1 with route pointing to slow handler
    let mut router_v1 = RadixRouter::new();
    router_v1.get("/api/data", "data_handler");

    let gen1 = Generation::new(1, "gen-v1").with_behaviour(ResolvedBehaviour::new(router_v1));
    let plane = Arc::new(ServingPlane::new(gen1));

    let slow_started = Arc::new(AtomicBool::new(false));
    let slow_finished = Arc::new(AtomicBool::new(false));

    let started_clone = Arc::clone(&slow_started);
    let finished_clone = Arc::clone(&slow_finished);

    // Register handler that simulates slow database processing
    plane.register("data_handler", move |_req, lease, _ctx| {
        let started = Arc::clone(&started_clone);
        let finished = Arc::clone(&finished_clone);
        Box::pin(async move {
            started.store(true, Ordering::SeqCst);
            // Simulate work during which cutover happens
            tokio::time::sleep(Duration::from_millis(100)).await;
            finished.store(true, Ordering::SeqCst);
            Ok(ServingResponse::json(json!({
                "status": "ok",
                "generation": lease.sequence(),
            })))
        })
    });

    // The generation-2 route names `data_handler_v2`, and `publish` refuses a
    // generation whose handler closure is incomplete. That refusal is the
    // invariant the plane is supposed to enforce, so the cutover test has to
    // register the target it publishes rather than trip over the guard.
    plane.register("data_handler_v2", move |_req, lease, _ctx| {
        Box::pin(async move {
            Ok(ServingResponse::json(json!({
                "status": "ok",
                "generation": lease.sequence(),
            })))
        })
    });

    let plane_clone = Arc::clone(&plane);
    let principal = VerifiedPrincipal::new(TenantId::new(), PrincipalId::new());

    // Dispatch long-running request on Generation 1
    let inflight_handle = tokio::spawn(async move {
        let req = ServingRequest {
            method: "GET".to_string(),
            path: "/api/data".to_string(),
            params: std::collections::BTreeMap::new(),
            query: std::collections::BTreeMap::new(),
            body: serde_json::Value::Null,
            principal: Some(principal),
            accepts_html: false,
        };
        plane_clone.handle(req).await
    });

    // Wait until the handler has actively started execution under Gen 1
    while !slow_started.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // 2. Publish Generation 2 while the first request is actively in-flight
    let mut router_v2 = RadixRouter::new();
    router_v2.get("/api/data", "data_handler_v2");
    let gen2 = Generation::new(2, "gen-v2").with_behaviour(ResolvedBehaviour::new(router_v2));

    plane.publish(gen2).expect("promotion must succeed");
    assert_eq!(plane.current_generation(), 2);

    // 3. Await in-flight request completion
    let res = inflight_handle
        .await
        .unwrap()
        .expect("in-flight request must succeed");

    // Invariant: The in-flight request completed under Generation 1, not Generation 2
    if let ResponseBody::Json(val) = res.body {
        assert_eq!(
            val["generation"], 1,
            "In-flight request must complete under its pinned initial generation"
        );
    } else {
        panic!("Expected Json response");
    }
    assert!(slow_finished.load(Ordering::SeqCst));
}

#[tokio::test]
async fn test_p31_request_pipeline_middleware_chaining_and_tenant_boundary() {
    let mut pipeline = RequestPipeline::new();
    let order_log = Arc::new(std::sync::Mutex::new(Vec::new()));

    // Middleware 1: Record pre- and post- execution
    let log1 = Arc::clone(&order_log);
    pipeline.use_middleware(move |ctx, payload, next| {
        let log = Arc::clone(&log1);
        Box::pin(async move {
            log.lock().unwrap().push("mw1_pre");
            let res = next(ctx, payload).await;
            log.lock().unwrap().push("mw1_post");
            res
        })
    });

    // Middleware 2: Enforce payload size limit (max 100 bytes)
    pipeline.with_payload_size_limit(100);

    // Middleware 3: Enforce tenant boundary
    pipeline.with_tenant_boundary();

    // 1. Execute valid request with tenant
    let tenant = TenantId::new();
    let principal = PrincipalId::new();
    let ctx = RequestContext::new(tenant, principal);
    let valid_payload = json!({"action": "ping"});

    let result = pipeline
        .execute(ctx, valid_payload, |_c, p| {
            Box::pin(async move { Ok(json!({"response": "pong", "echo": p})) })
        })
        .await;

    assert!(result.is_ok());
    let log_entries = order_log.lock().unwrap().clone();
    assert_eq!(log_entries, vec!["mw1_pre", "mw1_post"]);

    // 2. Execute with payload exceeding size limit (must short-circuit)
    let ctx_valid = RequestContext::new(tenant, principal);
    let large_payload = json!({"data": "x".repeat(200)});
    let size_result = pipeline
        .execute(ctx_valid, large_payload, |_c, _p| {
            Box::pin(async move {
                panic!("Downstream handler must not be reached when payload limit exceeded")
            })
        })
        .await;

    assert!(size_result.is_err());
    let err = size_result.unwrap_err();
    assert!(err.to_string().contains("exceeds maximum limit"));

    // 3. Execute with nil/unauthenticated tenant (must fail closed)
    let nil_tenant = TenantId::from_uuid(uuid::Uuid::nil());
    let ctx_nil = RequestContext::new(nil_tenant, principal);
    let auth_result = pipeline
        .execute(ctx_nil, json!({}), |_c, _p| {
            Box::pin(async move {
                panic!("Downstream handler must not be reached without valid tenant")
            })
        })
        .await;

    assert!(auth_result.is_err());
    assert!(auth_result
        .unwrap_err()
        .to_string()
        .contains("missing valid authenticated tenant"));
}
