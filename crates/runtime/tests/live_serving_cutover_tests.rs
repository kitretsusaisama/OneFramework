#![cfg(feature = "http")]
//! Live HTTP cutover proof (KDEF Wave 3 / B4, invariant K-001).
//!
//! Boots a real TCP server through the serving plane, then hot-publishes a new
//! generation while a request is in flight. Proves over the wire that:
//! - a new request sees the new behaviour,
//! - an in-flight request completes on the generation it pinned,
//! - publication happens exactly once and the old generation drains,
//! - authorization fails closed at the operation boundary,
//! - a stale generation cannot roll the plane backwards.

use kernel::identity::{PrincipalId, TenantId};
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::routing::RadixRouter;
use runtime::serving::http::{spawn, Anonymous, HeaderMap, PrincipalResolver};
use runtime::serving::{ServingPlane, ServingRequest, ServingResponse, VerifiedPrincipal};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

struct TokenResolver;

impl PrincipalResolver for TokenResolver {
    fn resolve(&self, headers: &HeaderMap) -> Option<VerifiedPrincipal> {
        let value = headers.get("authorization")?.to_str().ok()?;
        let token = value.strip_prefix("Bearer ")?;
        let tenant = TenantId::new();
        let principal = PrincipalId::new();
        let mut caps = BTreeSet::new();
        if token == "admin-token" {
            caps.insert("admin".to_string());
        }
        Some(VerifiedPrincipal {
            tenant_id: tenant,
            principal_id: principal,
            capabilities: caps,
        })
    }
}

fn behaviour_v1() -> ResolvedBehaviour {
    let mut router = RadixRouter::new();
    router.get("/", "page.home");
    router.get("/api/data", "api.data");
    router.get("/api/slow", "api.slow");
    router.get("/api/admin", "api.admin");
    ResolvedBehaviour::new(router)
        .with_config("app.name", "Kelson Gen1")
        .with_config("data.value", "alpha")
        .with_policy("api.admin", "admin")
}

fn behaviour_v2() -> ResolvedBehaviour {
    let mut router = RadixRouter::new();
    router.get("/", "page.home");
    router.get("/api/data", "api.data");
    router.get("/api/slow", "api.slow");
    router.get("/api/admin", "api.admin");
    router.get("/api/v2/new", "api.data");
    ResolvedBehaviour::new(router)
        .with_config("app.name", "Kelson Gen2")
        .with_config("data.value", "beta")
        .with_flag("new_ui", true)
        .with_policy("api.admin", "admin")
}

fn register_controllers(plane: &ServingPlane) {
    plane.register("page.home", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let name = lease
                .behaviour()
                .and_then(|b| b.config("app.name"))
                .unwrap_or("unknown");
            Ok(ServingResponse::html(format!(
                "<html><head><title>{name}</title></head><body><h1 id=\"app\">{name}</h1></body></html>"
            )))
        })
    });
    plane.register("api.data", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let value = lease
                .behaviour()
                .and_then(|b| b.config("data.value"))
                .unwrap_or("unknown");
            Ok(ServingResponse::json(serde_json::json!({
                "value": value,
                "pinned_generation": lease.sequence(),
            })))
        })
    });
    plane.register("api.slow", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let pinned = lease.sequence();
            tokio::time::sleep(Duration::from_millis(400)).await;
            // Read behaviour AFTER the sleep: must still be the pinned generation.
            let value = lease
                .behaviour()
                .and_then(|b| b.config("data.value"))
                .unwrap_or("unknown");
            Ok(ServingResponse::json(serde_json::json!({
                "value": value,
                "pinned_generation": pinned,
            })))
        })
    });
    plane.register("api.admin", |req: ServingRequest, _lease, _ctx| {
        Box::pin(async move {
            let p = req.principal()?;
            Ok(ServingResponse::json(serde_json::json!({
                "admin": true,
                "tenant": p.tenant_id.as_uuid().to_string(),
            })))
        })
    });
}

async fn get_json(
    client: &reqwest::Client,
    base: &str,
    path: &str,
    token: Option<&str>,
) -> (u16, String, serde_json::Value) {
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
    let body = resp
        .json::<serde_json::Value>()
        .await
        .unwrap_or(serde_json::Value::Null);
    (status, gen, body)
}

#[tokio::test]
async fn live_http_hot_cutover_pins_one_generation_per_request() {
    let gen1 = Generation::new(1, "v1").with_behaviour(behaviour_v1());
    let plane = Arc::new(ServingPlane::new(gen1));
    register_controllers(&plane);

    let (addr, server) = spawn(
        Arc::clone(&plane),
        Arc::new(TokenResolver),
        "127.0.0.1:0".parse().unwrap(),
    )
    .await
    .expect("server must bind");
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // 1. Generation 1 serves HTML and JSON.
    let home = client
        .get(format!("{base}/"))
        .header("accept", "text/html")
        .send()
        .await
        .unwrap();
    assert_eq!(home.status().as_u16(), 200);
    assert_eq!(home.headers().get("x-kelson-generation").unwrap(), "1");
    let html = home.text().await.unwrap();
    assert!(
        html.contains("Kelson Gen1"),
        "home must render gen1 config: {html}"
    );

    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "1");
    assert_eq!(data["value"], "alpha");

    // 2. Authorization fails closed at the operation boundary.
    let (status, _, _) = get_json(&client, &base, "/api/admin", None).await;
    assert_eq!(status, 401, "anonymous must be rejected");
    let (status, _, _) = get_json(&client, &base, "/api/admin", Some("user-token")).await;
    assert_eq!(status, 403, "missing capability must be denied");
    let (status, _, body) = get_json(&client, &base, "/api/admin", Some("admin-token")).await;
    assert_eq!(status, 200);
    assert_eq!(body["admin"], true);

    // 3. Start a slow request that pins generation 1.
    let slow_client = client.clone();
    let slow_base = base.clone();
    let slow =
        tokio::spawn(async move { get_json(&slow_client, &slow_base, "/api/slow", None).await });
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(plane.registry().in_flight(), 1);

    // 4. Hot-publish generation 2 while the slow request is in flight.
    let gen2 = Generation::new(2, "v2").with_behaviour(behaviour_v2());
    let published = plane.publish(gen2).expect("publish must succeed");
    assert_eq!(published, 2);
    assert_eq!(
        plane.registry().publication_count(),
        1,
        "exactly-once publication"
    );
    assert_eq!(plane.current_generation(), 2);

    // 5. A NEW request sees the new behaviour and the new route.
    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "2", "new request must pin generation 2");
    assert_eq!(data["value"], "beta", "new request must read gen2 config");
    let (status, gen, _) = get_json(&client, &base, "/api/v2/new", None).await;
    assert_eq!(status, 200, "gen2 route must exist");
    assert_eq!(gen, "2");

    // 6. The in-flight request completes on generation 1, unchanged.
    let (status, gen, slow_body) = slow.await.unwrap();
    assert_eq!(status, 200);
    assert_eq!(
        gen, "1",
        "in-flight request must complete on its pinned generation"
    );
    assert_eq!(
        slow_body["value"], "alpha",
        "in-flight read must see gen1 config after swap"
    );
    assert_eq!(slow_body["pinned_generation"], 1);

    // 7. Old generation drains and is pruned.
    plane.registry().prune_drained();
    assert!(
        plane.registry().draining().is_empty(),
        "retired generation must drain"
    );

    // 8. A stale candidate cannot roll the plane backwards.
    let stale = Generation::new(1, "stale").with_behaviour(behaviour_v1());
    assert!(
        plane.publish(stale).is_err(),
        "stale sequence must be rejected"
    );
    assert_eq!(plane.current_generation(), 2);

    server.abort();
}

#[tokio::test]
async fn anonymous_resolver_denies_protected_operations() {
    let gen = Generation::new(1, "v1").with_behaviour(behaviour_v1());
    let plane = Arc::new(ServingPlane::new(gen));
    register_controllers(&plane);
    let (addr, server) = spawn(
        Arc::clone(&plane),
        Arc::new(Anonymous),
        "127.0.0.1:0".parse().unwrap(),
    )
    .await
    .unwrap();
    let client = reqwest::Client::new();
    let (status, _, _) = get_json(
        &client,
        &format!("http://{addr}"),
        "/api/admin",
        Some("admin-token"),
    )
    .await;
    assert_eq!(
        status, 401,
        "anonymous resolver must not honour credentials"
    );
    server.abort();
}
