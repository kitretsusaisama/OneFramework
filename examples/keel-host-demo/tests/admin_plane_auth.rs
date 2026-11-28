//! MNC-043: the ops planes are authenticated, capability-gated surfaces.
//!
//! Before this row was fixed, `/meta/*`, `/metrics` and `/_dashboard*` answered
//! anonymously: service inventory, enabled flags, the route graph, uptime and
//! the degraded/queue census were a free reconnaissance feed for anyone who
//! could reach the port. The planes now require a session (or bearer PAT)
//! whose access snapshot carries `platform.ops.read`, a capability login does
//! NOT grant — an operator grants it, and revoking it closes the planes.
//!
//! The exceptions are DELIBERATE and pinned here too:
//!
//! * `/healthz` / `/readyz` stay public — liveness must not depend on a
//!   session, or the orchestrator kills a pod whose auth store hiccuped;
//! * `/__runtime/status` stays public by default (`ops.status_public`): it is
//!   the narrow identity/generation seam the external runtime-change proof
//!   reads without a session;
//! * `ops.metrics_public` / `ops.meta_public` default OFF and are the only way
//!   to open a plane; the hatch test pins that it opens the plane and nothing
//!   else.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

/// The ops planes that require `platform.ops.read` (metrics has its own
/// matrix below because its flag + escape hatch add two more dimensions).
const META_PLANES: &[&str] = &[
    "/meta/boot",
    "/meta/flags",
    "/meta/routes",
    "/meta/slo",
    "/_dashboard",
    "/_dashboard/ops",
];

/// `OPS_METRICS_PUBLIC` is process-global: the metrics cases take this lock so
/// one test's hatch is never another test's surprise.
static METRICS_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct App {
    router: axum::Router,
    state: keel_demo::routes::AppState,
}

fn app() -> App {
    let dir = std::env::temp_dir().join(format!("kelson-ops-auth-{}", uuid::Uuid::now_v7()));
    let (state, graph, _store) = keel_demo::build_app_state(&dir, true, true);
    let router = keel_demo::routes::router(state.clone())
        .merge(keel_demo::graph_routes::graph_router(
            state.clone(),
            &graph,
        ))
        .merge(keel_demo::auth_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App { router, state }
}

struct Reply {
    status: StatusCode,
    body: Value,
    set_cookies: Vec<String>,
}

impl Reply {
    fn data(&self) -> Value {
        self.body["data"].clone()
    }
    fn error_code(&self) -> String {
        self.body["error"]["code"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }
    fn error_message(&self) -> String {
        self.body["error"]["message"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }
    fn session_cookie(&self) -> Option<String> {
        self.set_cookies
            .iter()
            .find(|c| c.starts_with("keel_session="))
            .map(|c| c.split(';').next().unwrap().to_string())
    }
}

async fn send(app: &App, req: Request<Body>) -> Reply {
    let res = app
        .router
        .clone()
        .oneshot(req)
        .await
        .expect("request serves");
    let status = res.status();
    let set_cookies: Vec<String> = res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(str::to_string)
        .collect();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        body,
        set_cookies,
    }
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    builder.body(Body::empty()).unwrap()
}

/// Register (202, no session) then sign in: the reply is the SIGN-IN, whose
/// `AuthData` names the principal/tenant the snapshot is keyed by.
async fn register_and_login(app: &App, email: &str) -> Reply {
    let accepted = send(
        app,
        Request::builder()
            .method(Method::POST)
            .uri("/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "email": email,
                    "password": "Correct-horse-99",
                    "tenant": "dev"
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);

    let signed_in = send(
        app,
        Request::builder()
            .method(Method::POST)
            .uri("/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "identifier": email,
                    "password": "Correct-horse-99",
                    "tenant": "dev"
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(signed_in.status, StatusCode::OK, "{}", signed_in.body);
    signed_in
}

fn principal_and_tenant(
    reply: &Reply,
) -> (keel_foundation::PrincipalId, keel_foundation::TenantId) {
    let data = reply.data();
    let principal = keel_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(data["principal_id"].as_str().expect("principal id"))
            .expect("principal uuid"),
    );
    let tenant = keel_foundation::TenantId::from_uuid(
        uuid::Uuid::parse_str(data["tenant_id"].as_str().expect("tenant id")).expect("tenant uuid"),
    );
    (principal, tenant)
}

/// The grant-backed installer: the membership bit is read from the store, so
/// this cannot fabricate authority the identity plane does not hold.
fn grant(
    app: &App,
    principal: keel_foundation::PrincipalId,
    tenant: keel_foundation::TenantId,
    capabilities: &[&str],
) {
    keel_demo::auth_routes::install_snapshot_fields(
        &app.state.policy,
        &capabilities
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>(),
        app.state.memberships.as_ref(),
        principal,
        tenant,
    )
    .expect("the snapshot installs");
}

#[tokio::test]
async fn mnc_043_every_meta_plane_answers_401_without_an_identity() {
    let app = app();
    for uri in META_PLANES {
        let reply = send(&app, get(uri, None)).await;
        assert_eq!(
            reply.status,
            StatusCode::UNAUTHORIZED,
            "{uri} must not answer anonymously: {}",
            reply.body
        );
        assert_eq!(reply.error_code(), "AUTH_UNAUTHENTICATED", "{uri}");
    }
}

#[tokio::test]
async fn mnc_043_a_session_without_the_ops_capability_is_403_and_the_reason_names_it() {
    let app = app();
    let email = format!("ops-denied-{}@clinic.test", uuid::Uuid::now_v7());
    let signed_in = register_and_login(&app, &email).await;
    let cookie = signed_in.session_cookie().expect("session cookie");

    for uri in META_PLANES {
        let reply = send(&app, get(uri, Some(&cookie))).await;
        assert_eq!(
            reply.status,
            StatusCode::FORBIDDEN,
            "{uri}: a session alone must not reach the plane: {}",
            reply.body
        );
        assert_eq!(reply.error_code(), "AUTH_DENIED", "{uri}");
        assert!(
            reply.error_message().contains("platform.ops.read"),
            "{uri}: the refusal must name the capability: {}",
            reply.error_message()
        );
    }
}

#[tokio::test]
async fn mnc_043_the_capability_opens_the_meta_planes_for_the_same_session() {
    let app = app();
    let email = format!("ops-granted-{}@clinic.test", uuid::Uuid::now_v7());
    let signed_in = register_and_login(&app, &email).await;
    let cookie = signed_in.session_cookie().expect("session cookie");
    let (principal, tenant) = principal_and_tenant(&signed_in);

    grant(&app, principal, tenant, &["platform.ops.read"]);

    for uri in ["/meta/boot", "/meta/flags", "/meta/routes", "/meta/slo"] {
        let reply = send(&app, get(uri, Some(&cookie))).await;
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "{uri}: the granted capability must open the plane: {}",
            reply.body
        );
        assert_eq!(reply.body["ok"], true, "{uri}");
    }
    // The two pages render HTML once the capability is present (the JS body
    // is not asserted here; the auth gate is).
    for uri in ["/_dashboard", "/_dashboard/ops"] {
        let reply = send(&app, get(uri, Some(&cookie))).await;
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "{uri}: the granted capability must open the page: {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn mnc_043_a_capability_in_another_tenant_does_not_open_this_sessions_plane() {
    let app = app();
    let email = format!("ops-cross-tenant-{}@clinic.test", uuid::Uuid::now_v7());
    let signed_in = register_and_login(&app, &email).await;
    let cookie = signed_in.session_cookie().expect("session cookie");
    let (principal, tenant) = principal_and_tenant(&signed_in);

    // Grant the capability under a DIFFERENT tenant: the snapshot map is keyed
    // (principal, tenant), so the session's own plane stays closed.
    let other_tenant = keel_foundation::TenantId::new();
    app.state
        .memberships
        .grant(keel_identity::Membership {
            id: keel_foundation::MembershipId::new(),
            principal_id: principal,
            tenant_id: other_tenant,
            status: keel_identity::MembershipStatus::Active,
            joined_at: time::OffsetDateTime::now_utc(),
        })
        .expect("membership grants");
    grant(&app, principal, other_tenant, &["platform.ops.read"]);

    let denied = send(&app, get("/meta/boot", Some(&cookie))).await;
    assert_eq!(
        denied.status,
        StatusCode::FORBIDDEN,
        "a grant in another tenant must not travel: {}",
        denied.body
    );

    // The grant under the session's own tenant is what opens it.
    grant(&app, principal, tenant, &["platform.ops.read"]);
    let opened = send(&app, get("/meta/boot", Some(&cookie))).await;
    assert_eq!(opened.status, StatusCode::OK, "{}", opened.body);
}

#[tokio::test]
async fn mnc_043_the_metrics_gate_matrix() {
    let _env = METRICS_ENV_LOCK.lock().await;
    // The default posture: no hatch set.
    std::env::remove_var("OPS_METRICS_PUBLIC");

    let app = app();
    let email = format!("ops-metrics-{}@clinic.test", uuid::Uuid::now_v7());
    let signed_in = register_and_login(&app, &email).await;
    let cookie = signed_in.session_cookie().expect("session cookie");
    let (principal, tenant) = principal_and_tenant(&signed_in);

    // 1. Anonymous: closed. This is also the pin that the hatch defaults OFF —
    //    an open hatch would answer 404 (flag) or 200, never 401.
    let anonymous = send(&app, get("/metrics", None)).await;
    assert_eq!(
        anonymous.status,
        StatusCode::UNAUTHORIZED,
        "metrics must not be scrapable anonymously by default: {}",
        anonymous.body
    );

    // 2. Session without the capability: denied at the gate, before the flag.
    let no_cap = send(&app, get("/metrics", Some(&cookie))).await;
    assert_eq!(no_cap.status, StatusCode::FORBIDDEN, "{}", no_cap.body);
    assert!(no_cap.error_message().contains("platform.ops.read"));

    // 3. Capability granted, exposition flag still off: the AUTH gate passed
    //    and the next gate answers — the 404 is the flag, not the identity.
    grant(&app, principal, tenant, &["platform.ops.read"]);
    let flag_off = send(&app, get("/metrics", Some(&cookie))).await;
    assert_eq!(
        flag_off.status,
        StatusCode::NOT_FOUND,
        "with auth satisfied the missing app.metrics flag is what remains: {}",
        flag_off.body
    );

    // 4. Capability + flag: the exposition answers for this session.
    app.state
        .flags
        .write()
        .unwrap()
        .push("app.metrics".to_string());
    let ok = send(&app, get("/metrics", Some(&cookie))).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);

    // 5. The hatch is a BOOT input (D24): a harness built while
    //    OPS_METRICS_PUBLIC=1 opens the exposition WITHOUT a session — and
    //    only that plane.
    std::env::set_var("OPS_METRICS_PUBLIC", "1");
    let hatched_app = self::app();
    std::env::remove_var("OPS_METRICS_PUBLIC");
    hatched_app
        .state
        .flags
        .write()
        .unwrap()
        .push("app.metrics".to_string());
    let hatched = send(&hatched_app, get("/metrics", None)).await;
    assert_eq!(
        hatched.status,
        StatusCode::OK,
        "the explicit boot-time hatch opens the exposition: {}",
        hatched.body
    );
    let meta_still_closed = send(&hatched_app, get("/meta/boot", None)).await;
    assert_eq!(
        meta_still_closed.status,
        StatusCode::UNAUTHORIZED,
        "OPS_METRICS_PUBLIC must not open the meta planes: {}",
        meta_still_closed.body
    );

    // 6. Posture is boot-fixed: the app built before the env mutation keeps
    //    its closed gate even though the process environment said "1" in
    //    between. A per-request env read would have opened it mid-flight.
    let posture_pinned = send(&app, get("/metrics", None)).await;
    assert_eq!(
        posture_pinned.status,
        StatusCode::UNAUTHORIZED,
        "a live app must not change authorization when the environment changes: {}",
        posture_pinned.body
    );
}

#[tokio::test]
async fn mnc_043_health_probes_stay_public() {
    let app = app();
    for uri in ["/healthz", "/readyz"] {
        let reply = send(&app, get(uri, None)).await;
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "{uri}: liveness must not depend on a session: {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn mnc_043_the_runtime_status_seam_is_the_narrow_public_exception() {
    let app = app();
    let reply = send(&app, get("/__runtime/status", None)).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "the runtime-change proof seam stays public by default: {}",
        reply.body
    );
    // Narrow: identity/generation pins only — never the ops surface. The
    // top-level body (not an envelope) is what the proof captures.
    let body = &reply.body;
    for required in [
        "generation",
        "snapshot_hash",
        "active_content_digest",
        "process_instance_id",
        "ready",
    ] {
        assert!(
            body.get(required).is_some(),
            "the seam carries {required}: {body}"
        );
    }
    for forbidden in ["services", "routes", "flags", "config", "metrics"] {
        assert!(
            body.get(forbidden).is_none(),
            "the public seam must not carry {forbidden}: {body}"
        );
    }
}
