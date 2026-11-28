//! W13 (ADR 0027, PLAN-003 direction): the booted runtime answers to the
//! Application Plan. The plan is only worth pinning if the tables it carries
//! are the tables the application actually serves, so this test derives the
//! plan from the same graph the host booted with and checks both halves:
//!
//! - routes: every planned (method, path) reaches the HTTP router. An OPTIONS
//!   probe on a registered path answers 204 (auto options) or 405 (path
//!   registered, verb not offered); only a route that never registered falls
//!   through to the router's bare 404. A nonsense path proves the probe still
//!   detects that miss.
//! - services: the plan's service table equals the graph's dispatch table
//!   (same qualified operation set), and every planned operation resolves to
//!   a live handler on the dispatch bus — dispatch lands on a handler, never
//!   on a runtime not-found.
//! - internal agreement: each planned route's module and profile match the
//!   service entry for the same operation, so the two tables cannot drift.

use std::collections::BTreeSet;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use tower::ServiceExt;

/// `{param}` segments take a dummy value so the pattern matches; the probe
/// never executes the operation handler itself.
fn concrete_path(path: &str) -> String {
    path.split('/')
        .map(|seg| {
            if seg.starts_with('{') && seg.ends_with('}') {
                "probe"
            } else {
                seg
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

async fn probe(router: axum::Router, method: &str, path: &str) -> (StatusCode, bool) {
    // OPTIONS proves registration without running a handler; a route that
    // itself declares OPTIONS is probed with GET instead (200/4xx/405 all
    // still mean "the path registered").
    let verb = if method.eq_ignore_ascii_case("OPTIONS") {
        Method::GET
    } else {
        Method::OPTIONS
    };
    let request = Request::builder()
        .method(verb)
        .uri(path)
        .body(Body::empty())
        .expect("probe builds");
    let response = router.oneshot(request).await.expect("probe serves");
    let bare_miss = response.status() == StatusCode::NOT_FOUND
        && response.headers().get(header::CONTENT_TYPE).is_none();
    (response.status(), bare_miss)
}

#[tokio::test]
async fn the_booted_runtime_answers_to_the_application_plan() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-plan-eq-{}", uuid::Uuid::now_v7()));
    let (state, graph, _store) = keel_demo::build_app_state(&dir, true, true);
    let plan = keel_registry::ApplicationPlan::from_graph(&graph, &state.middleware_catalog)
        .expect("the booted graph yields an application plan");
    let router = keel_demo::graph_routes::graph_router(state.clone(), &graph);

    // Routes: everything the plan carries reaches the real router.
    assert!(!plan.routes.is_empty(), "the demo plan must carry routes");
    for route in &plan.routes {
        let path = concrete_path(&route.path);
        let (_status, bare_miss) = probe(router.clone(), &route.method, &path).await;
        assert!(
            !bare_miss,
            "planned route {} {} ({}) never registered on the HTTP router",
            route.method, route.path, route.qualified
        );
    }
    // The probe discriminates: an unplanned path falls to the bare 404.
    let (_, control_miss) = probe(
        router.clone(),
        "GET",
        "/__kelson-plan-equivalence-not-a-route__",
    )
    .await;
    assert!(
        control_miss,
        "the router miss signal itself is broken — the route half would prove nothing"
    );

    // Services: the plan's table is the graph's dispatch table, exactly.
    let planned: BTreeSet<&str> = plan
        .services
        .iter()
        .map(|service| service.qualified.as_str())
        .collect();
    let actual: BTreeSet<&str> = graph.operations.keys().map(String::as_str).collect();
    assert_eq!(
        planned, actual,
        "the plan's service table differs from the graph dispatch table"
    );
    for service in &plan.services {
        let id = keel_foundation::OperationId::parse(service.qualified.clone())
            .expect("planned operation id parses");
        assert!(
            state.bus.handler(&id).is_some(),
            "planned service {} has no live handler — dispatch would miss at runtime",
            service.qualified
        );
    }

    // Internal agreement: a route's module and profile match the service row
    // for the same qualified operation.
    let services_by_qualified: std::collections::HashMap<&str, &keel_registry::PlanService> =
        plan.services
            .iter()
            .map(|s| (s.qualified.as_str(), s))
            .collect();
    for route in &plan.routes {
        let service = services_by_qualified
            .get(route.qualified.as_str())
            .unwrap_or_else(|| {
                panic!(
                    "planned route {} {} names {}, which the service table lacks",
                    route.method, route.path, route.qualified
                )
            });
        assert_eq!(
            (service.module.as_str(), service.profile),
            (route.module.as_str(), route.profile),
            "planned route {} {} disagrees with the service table on module or profile",
            route.method,
            route.path
        );
    }

    std::fs::remove_dir_all(&dir).ok();
}
