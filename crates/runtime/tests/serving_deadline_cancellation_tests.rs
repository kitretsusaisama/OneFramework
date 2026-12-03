#![cfg(feature = "http")]
//! Kernel execution-context proof over a real socket: enforced deadlines,
//! cooperative cancellation, and operation-boundary capability/tenant checks.
//!
//! The serving plane builds one explicit `ServingContext` per request (identity,
//! verified tenant, pinned generation, capabilities, monotonic deadline, child
//! cancellation token, budget) and enforces the deadline and cancellation at the
//! boundary, so even a non-cooperative hung handler is cut off fail-closed. These
//! tests drive that through a real TCP server and through `ServingPlane::handle`:
//! - a handler that outlives its deadline is cut off -> 504 ERR_DEADLINE_EXCEEDED;
//! - cancelling the plane shutdown token cuts off an in-flight request -> 503
//!   ERR_CANCELLED, and the lease drains;
//! - the explicit context fails closed for anonymous / missing capability at the
//!   operation boundary (Authentication vs Authorization);
//! - a deadline error still stamps the generation the request pinned, across a hot
//!   cutover (K-001 holds on the failure path too).

use kernel::error::ErrorCategory;
use kernel::identity::{PrincipalId, TenantId};
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::routing::RadixRouter;
use runtime::serving::http::{spawn, HeaderMap, PrincipalResolver};
use runtime::serving::{
    PrincipalIssuer, ResponseBody, ServingContext, ServingHandler, ServingPlane, ServingRequest,
    ServingResponse, VerifiedPrincipal,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

struct TokenResolver;

impl PrincipalResolver for TokenResolver {
    fn resolve(
        &self,
        issuer: &PrincipalIssuer,
        headers: &HeaderMap,
    ) -> Option<VerifiedPrincipal> {
        let token = headers
            .get("authorization")?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?;
        let caps: Vec<String> = if token == "admin-token" {
            vec!["admin".to_string()]
        } else {
            Vec::new()
        };
        Some(issuer.issue(TenantId::new(), PrincipalId::new(), caps))
    }
}

fn behaviour(value: &str) -> ResolvedBehaviour {
    let mut router = RadixRouter::new();
    router.get("/api/data", "api.data");
    router.get("/api/slow", "api.slow");
    router.get("/api/hang", "api.hang");
    router.get("/api/secure", "api.secure");
    // No route policy: api.secure enforces through the explicit context instead.
    ResolvedBehaviour::new(router).with_config("data.value", value)
}

fn register(plane: &ServingPlane) {
    plane.register("api.data", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let value = lease
                .behaviour()
                .and_then(|b| b.config("data.value"))
                .unwrap_or("unknown");
            Ok(ServingResponse::json(json!({
                "value": value,
                "pinned_generation": lease.sequence(),
            })))
        })
    });
    plane.register("api.slow", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let pinned = lease.sequence();
            tokio::time::sleep(Duration::from_secs(1)).await;
            Ok(ServingResponse::json(
                json!({"pinned_generation": pinned, "slept": true}),
            ))
        })
    });
    plane.register("api.hang", |_req: ServingRequest, _lease, _ctx| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok(ServingResponse::json(json!({"done": true})))
        })
    });
    plane.register(
        "api.secure",
        |_req: ServingRequest, _lease, ctx: Arc<ServingContext>| {
            Box::pin(async move {
                ctx.require_capability("admin")?;
                let tenant = ctx.tenant()?;
                Ok(ServingResponse::json(json!({
                    "admin": true,
                    "tenant": tenant.as_uuid().to_string(),
                })))
            })
        },
    );
}

fn request(path: &str, principal: Option<VerifiedPrincipal>) -> ServingRequest {
    ServingRequest {
        method: "GET".into(),
        path: path.into(),
        params: BTreeMap::new(),
        query: BTreeMap::new(),
        body: Value::Null,
        principal,
        accepts_html: false,
    }
}

fn json_value(resp: &ServingResponse) -> &Value {
    match &resp.body {
        ResponseBody::Json(v) => v,
        other => panic!("expected a JSON body, got {other:?}"),
    }
}

async fn get(
    client: &reqwest::Client,
    base: &str,
    path: &str,
    token: Option<&str>,
) -> (u16, String, String, Value) {
    let mut req = client.get(format!("{base}{path}"));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.expect("request must succeed");
    let status = resp.status().as_u16();
    let gen = resp
        .headers()
        .get("x-kelson-generation")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let rid = resp
        .headers()
        .get("x-kelson-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = resp.json::<Value>().await.unwrap_or(Value::Null);
    (status, gen, rid, body)
}

async fn boot(
    plane: Arc<ServingPlane>,
) -> (
    String,
    tokio::task::JoinHandle<Result<(), kernel::error::AppError>>,
) {
    let (addr, server) = spawn(
        plane,
        Arc::new(TokenResolver),
        "127.0.0.1:0".parse().unwrap(),
    )
    .await
    .expect("server must bind");
    (format!("http://{addr}"), server)
}

#[tokio::test]
async fn deadline_cuts_off_a_hung_handler_over_the_wire() {
    let plane = Arc::new(
        ServingPlane::new(Generation::new(1, "v1").with_behaviour(behaviour("alpha")))
            .with_request_timeout(Duration::from_millis(150)),
    );
    register(&plane);
    let (base, server) = boot(Arc::clone(&plane)).await;
    let client = reqwest::Client::new();

    // A fast request still serves, and carries both observability headers.
    let (status, gen, rid, data) = get(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "1");
    assert!(!rid.is_empty(), "a request id must be stamped");
    assert_eq!(data["value"], "alpha");

    // The hung handler outlives the 150ms deadline and is cut off fail-closed.
    let (status, gen, rid, body) = get(&client, &base, "/api/slow", None).await;
    assert_eq!(status, 504, "a server deadline renders 504");
    assert_eq!(gen, "1", "the cutoff still stamps the pinned generation");
    assert!(!rid.is_empty(), "the error carries a correlation id");
    assert_eq!(body["error"]["code"], "ERR_DEADLINE_EXCEEDED");
    assert_eq!(body["ok"], false);

    // The lease was released when the handler future was dropped at cutoff.
    assert_eq!(
        plane.registry().in_flight(),
        0,
        "a cut-off request must drain"
    );
    server.abort();
}

#[tokio::test]
async fn shutdown_cancellation_cuts_off_an_in_flight_request_over_the_wire() {
    // Default 30s deadline: only cancellation, not the deadline, can end this.
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "v1").with_behaviour(behaviour("alpha")),
    ));
    register(&plane);
    let (base, server) = boot(Arc::clone(&plane)).await;
    let client = reqwest::Client::new();

    let hang_client = client.clone();
    let hang_base = base.clone();
    let hang = tokio::spawn(async move { get(&hang_client, &hang_base, "/api/hang", None).await });

    // Wait until the request holds its lease, then cancel the plane shutdown token.
    let mut pinned = false;
    for _ in 0..200 {
        if plane.registry().in_flight() == 1 {
            pinned = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(pinned, "the hung request must hold a gen1 lease");
    plane.shutdown_token().cancel();

    let (status, gen, _rid, body) = hang.await.unwrap();
    assert_eq!(status, 503, "cancellation renders 503");
    assert_eq!(gen, "1");
    assert_eq!(body["error"]["code"], "ERR_CANCELLED");
    assert_eq!(
        plane.registry().in_flight(),
        0,
        "a cancelled request must drain"
    );
    server.abort();
}

#[tokio::test]
async fn execution_context_enforces_capability_and_tenant_at_the_operation_boundary() {
    let plane = ServingPlane::new(Generation::new(1, "v1").with_behaviour(behaviour("alpha")));
    register(&plane);

    // Anonymous: the context has no principal -> authentication, fail closed.
    let anon = plane
        .handle(request("/api/secure", None))
        .await
        .unwrap_err();
    assert!(
        matches!(anon.category, ErrorCategory::Authentication),
        "{anon}"
    );

    // Authenticated but lacking the capability -> authorization.
    let user = plane
        .principal_issuer()
        .issue(TenantId::new(), PrincipalId::new(), std::iter::empty::<String>());
    let denied = plane
        .handle(request("/api/secure", Some(user)))
        .await
        .unwrap_err();
    assert!(
        matches!(denied.category, ErrorCategory::Authorization),
        "{denied}"
    );

    // Held capability + verified tenant -> served on the pinned generation.
    let admin = plane.principal_issuer().issue(
        TenantId::new(),
        PrincipalId::new(),
        ["admin".to_string()],
    );
    let ok = plane
        .handle(request("/api/secure", Some(admin)))
        .await
        .expect("admin served");
    assert_eq!(ok.status, 200);
    assert_eq!(ok.generation, 1);
    assert_eq!(json_value(&ok)["admin"], true);
    assert!(
        ok.correlation_id.is_some(),
        "the response carries the context correlation id"
    );
}

#[tokio::test]
async fn deadline_error_carries_the_pinned_generation_across_a_hot_cutover() {
    let plane = Arc::new(
        ServingPlane::new(Generation::new(1, "v1").with_behaviour(behaviour("alpha")))
            .with_request_timeout(Duration::from_millis(150)),
    );
    register(&plane);
    let (base, server) = boot(Arc::clone(&plane)).await;
    let client = reqwest::Client::new();

    // Generation 1: the deadline error stamps gen1.
    let (status, gen, _, body) = get(&client, &base, "/api/slow", None).await;
    assert_eq!(status, 504);
    assert_eq!(gen, "1");
    assert_eq!(body["error"]["code"], "ERR_DEADLINE_EXCEEDED");

    // Hot-publish generation 2; a new cut-off request stamps gen2 (K-001 on the
    // failure path), and a fast request reads the new behaviour.
    plane
        .publish(Generation::new(2, "v2").with_behaviour(behaviour("beta")))
        .expect("publish");
    let (status, gen, _, _) = get(&client, &base, "/api/slow", None).await;
    assert_eq!(status, 504);
    assert_eq!(
        gen, "2",
        "the deadline error stamps the newly pinned generation"
    );
    let (status, gen, _, data) = get(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "2");
    assert_eq!(data["value"], "beta");
    server.abort();
}

#[tokio::test]
async fn handler_implementation_is_pinned_to_the_generation_for_in_flight_requests() {
    let mut router = RadixRouter::new();
    router.get("/api/handler", "api.handler");
    let initial =
        Generation::new(1, "handler-v1").with_behaviour(ResolvedBehaviour::new(router.clone()));
    let plane = Arc::new(ServingPlane::new(initial));

    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let started_handler = Arc::clone(&started);
    let release_handler = Arc::clone(&release);
    plane.register(
        "api.handler",
        move |_request: ServingRequest, _lease, _ctx| {
            let started = Arc::clone(&started_handler);
            let release = Arc::clone(&release_handler);
            Box::pin(async move {
                started.notify_one();
                release.notified().await;
                Ok(ServingResponse::json(json!({"implementation": "v1"})))
            })
        },
    );

    let old_plane = Arc::clone(&plane);
    let old_request =
        tokio::spawn(async move { old_plane.handle(request("/api/handler", None)).await });
    started.notified().await;

    let new_handler: ServingHandler = Arc::new(|_request, _lease, _ctx| {
        Box::pin(async move { Ok(ServingResponse::json(json!({"implementation": "v2"}))) })
    });
    let next = Generation::new(2, "handler-v2").with_behaviour(ResolvedBehaviour::new(router));
    plane
        .publish_with_handlers(
            next,
            HashMap::from([("api.handler".to_string(), new_handler)]),
        )
        .expect("complete handler bundle must publish");

    let fresh = plane
        .handle(request("/api/handler", None))
        .await
        .expect("new request served");
    assert_eq!(json_value(&fresh)["implementation"], "v2");
    assert_eq!(fresh.generation, 2);

    release.notify_one();
    let old = old_request.await.unwrap().expect("old request completes");
    assert_eq!(json_value(&old)["implementation"], "v1");
    assert_eq!(old.generation, 1);
}

#[tokio::test]
async fn admission_freeze_preserves_existing_leases_and_rejects_later_requests() {
    let mut router = RadixRouter::new();
    router.get("/api/freeze", "api.freeze");
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "freeze-test").with_behaviour(ResolvedBehaviour::new(router)),
    ));
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let started_handler = Arc::clone(&started);
    let release_handler = Arc::clone(&release);
    plane.register(
        "api.freeze",
        move |_request: ServingRequest, _lease, _ctx| {
            let started = Arc::clone(&started_handler);
            let release = Arc::clone(&release_handler);
            Box::pin(async move {
                started.notify_one();
                release.notified().await;
                Ok(ServingResponse::json(
                    json!({"completed_on_old_generation": true}),
                ))
            })
        },
    );

    let existing_plane = Arc::clone(&plane);
    let existing =
        tokio::spawn(async move { existing_plane.handle(request("/api/freeze", None)).await });
    started.notified().await;

    // Claiming the sole activation authority takes the same lock as ingress
    // lease registration and seals admission. The test deliberately does not
    // retain a raw mutable gate on the serving plane.
    let _activation_authority = plane
        .claim_activation_authority()
        .expect("claiming the serving authority freezes ingress");
    assert_eq!(plane.registry().in_flight(), 1);
    assert!(plane.handle(request("/api/freeze", None)).await.is_err());

    release.notify_one();
    let response = existing
        .await
        .unwrap()
        .expect("already-admitted request completes");
    assert_eq!(response.generation, 1);
    assert_eq!(plane.registry().in_flight(), 0);
}

#[tokio::test]
async fn publication_rejects_a_route_without_a_matching_handler_before_pointer_swap() {
    let initial = Generation::new(1, "v1").with_behaviour(behaviour("alpha"));
    let plane = ServingPlane::new(initial);
    register(&plane);
    let mut router = RadixRouter::new();
    router.get("/api/new", "api.new");
    let candidate = Generation::new(2, "v2").with_behaviour(ResolvedBehaviour::new(router));

    let error = plane
        .publish(candidate)
        .expect_err("missing executable handler must reject publication");
    assert!(error
        .message
        .contains("ERR_GENERATION_HANDLER_CLOSURE_INCOMPLETE"));
    assert_eq!(plane.current_generation(), 1);
    assert_eq!(plane.registry().publication_count(), 0);
}
