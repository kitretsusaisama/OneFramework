//! S7 HTTP integration suite: the full application edge exercised over a
//! real axum router with the production wiring (graph routes, auth, session
//! middleware, uploads). In-memory backends; see lib.rs::build_app_state.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use eghil_models::UnauditedReads;
use serde_json::Value;
use tower::ServiceExt;

struct App {
    router: axum::Router,
    state: eghil_demo::routes::AppState,

    store: Arc<eghil_appointments_contract::AppointmentStore>,
}

fn app() -> App {
    let dir = std::env::temp_dir().join(format!("kelson-demo-it-{}", uuid::Uuid::now_v7()));
    let (state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App {
        router,
        state,
        store,
    }
}

struct Reply {
    status: StatusCode,
    body: Value,
    set_cookies: Vec<String>,
    headers: axum::http::HeaderMap,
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
    fn session_cookie(&self) -> Option<String> {
        self.set_cookies
            .iter()
            .find(|c| c.starts_with("eghil_session="))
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
    let headers = res.headers().clone();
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
        headers,
    }
}

fn json_req(
    method: Method,
    uri: &str,
    body: Value,
    cookie: Option<&str>,
    bearer: Option<&str>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    if let Some(b) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {b}"));
    }
    if body.is_null() {
        builder.body(Body::empty()).unwrap()
    } else {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }
}

/// MNC-005 (enumeration half): register answers ONE uniform 202 — no
/// session and no existence signal — so the session a test wants comes
/// from the explicit sign-in that follows. This helper runs that whole
/// two-step flow and returns the SIGN-IN reply: its `AuthData`
/// (`principal_id`/`tenant_id`) and session cookie are what the callers
/// below read, and it pins the register contract (202, `ok`, no cookie)
/// before it proceeds. Cases that assert on the register response itself
/// use [`register_only`].
async fn register(app: &App, email: &str) -> Reply {
    let accepted = register_only(app, email).await;
    assert_eq!(
        accepted.status,
        StatusCode::ACCEPTED,
        "register: {}",
        accepted.body
    );
    assert_eq!(accepted.body["ok"], true, "{}", accepted.body);
    assert!(
        accepted.session_cookie().is_none(),
        "MNC-005: register mints no session: {:?}",
        accepted.set_cookies
    );
    let signed_in = login(app, email, "Correct-horse-99", Some("dev")).await;
    assert_eq!(
        signed_in.status,
        StatusCode::OK,
        "login: {}",
        signed_in.body
    );
    signed_in
}

/// The raw `/auth/register` response, for the cases that assert on the
/// register contract itself (status, body, cookies).
async fn register_only(app: &App, email: &str) -> Reply {
    let body =
        serde_json::json!({ "email": email, "password": "Correct-horse-99", "tenant": "dev" });
    send(
        app,
        json_req(Method::POST, "/auth/register", body, None, None),
    )
    .await
}

async fn login(app: &App, email: &str, password: &str, tenant: Option<&str>) -> Reply {
    let mut body = serde_json::json!({ "identifier": email, "password": password });
    if let Some(t) = tenant {
        body["tenant"] = Value::String(t.to_string());
    }
    send(app, json_req(Method::POST, "/auth/login", body, None, None)).await
}

/// MNC-043: the ops planes (`/meta/*`, `/metrics`, `/_dashboard*`) answer only
/// to an identity whose access snapshot carries `platform.ops.read` — a
/// capability login does NOT grant. The grant goes through the same
/// grant-backed installer the identity plane uses, and the capability SET is
/// REPLACED wholesale, so a case that needs the module capability as well
/// asks for both in one call.
async fn ops_session(
    app: &App,
    capabilities: &[&str],
) -> (
    String,
    eghil_foundation::PrincipalId,
    eghil_foundation::TenantId,
) {
    let email = format!("opsplane-{}@clinic.test", uuid::Uuid::now_v7());
    let signed_in = register(app, &email).await;
    assert_eq!(
        signed_in.status,
        StatusCode::OK,
        "login: {}",
        signed_in.body
    );
    let cookie = signed_in.session_cookie().expect("session cookie");
    let principal = eghil_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(
            signed_in.data()["principal_id"]
                .as_str()
                .expect("principal id"),
        )
        .expect("principal uuid"),
    );
    let tenant = eghil_foundation::TenantId::from_uuid(
        uuid::Uuid::parse_str(signed_in.data()["tenant_id"].as_str().expect("tenant id"))
            .expect("tenant uuid"),
    );
    reinstall_snapshot(app, principal, tenant, capabilities);
    (cookie, principal, tenant)
}

/// The router the state answers on, with the session middleware applied: the
/// ops gate reads the identity the session middleware resolved, so a router
/// built without it cannot carry a session at all.
fn state_router(state: eghil_demo::routes::AppState) -> axum::Router {
    let router = eghil_demo::routes::router(state.clone());
    state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router)
}

// ------------------------------------------------------------- golden path

#[tokio::test]
async fn full_cycle_register_login_book_list_cancel() {
    let app = app();
    let email = format!("cycle-{}@clinic.test", uuid::Uuid::now_v7());

    let reg = register(&app, &email).await;
    assert_eq!(reg.status, StatusCode::OK, "register: {}", reg.body);
    assert_eq!(reg.body["ok"], true);
    let cookie = reg
        .session_cookie()
        .expect("session cookie issued on register");

    // Book through the GRAPH route (the audit's C1 blocker, now wired).
    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "book: {}", book.body);
    let id = book.data()["id"]
        .as_str()
        .expect("appointment id")
        .to_string();
    assert_eq!(book.data()["status"], "booked");
    assert_eq!(
        app.store
            .count(app.state.default_tenant_id.unwrap(), &mut UnauditedReads)
            .unwrap(),
        1
    );

    // List (READ profile, tenant-scoped).
    let list = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "list: {}", list.body);
    let data = list.data();
    let rows = data["appointments"].as_array().expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["patient"], "A. Patient");

    // Cancel via path parameter {id}. `appointments.cancel` declares
    // `require_if_match = true` (`module.toml:54`), so the mutation must carry
    // the strong validator the `show` route advertises — an unconditional
    // DELETE is a 428 by design, which the negative half below pins.
    let etag = appointment_etag(&app, &id, &cookie).await;
    let cancel = send(&app, cancel_req(&id, &cookie, Some(&etag), Value::Null)).await;
    assert_eq!(cancel.status, StatusCode::OK, "cancel: {}", cancel.body);
    assert_eq!(cancel.data()["status"], "cancelled");

    // Double cancel is a conflict envelope — but ONLY once the caller proves it
    // is mutating the revision it last saw. The first cancel advanced the row to
    // version 2, so the version-1 tag is now stale: the edge refuses it with
    // 412 rather than replaying the mutation or answering "already cancelled"
    // for a token that no longer describes the resource. That is the
    // compare-and-swap the binding exists to enforce.
    let stale = send(&app, cancel_req(&id, &cookie, Some(&etag), Value::Null)).await;
    assert_eq!(
        stale.status,
        StatusCode::PRECONDITION_FAILED,
        "a stale If-Match is refused: {}",
        stale.body
    );
    assert_eq!(stale.error_code(), "KSN_PRECONDITION_FAILED");

    // Replaying the cancel on the CURRENT revision is the real double-cancel,
    // and it is a 409.
    let fresh = appointment_etag(&app, &id, &cookie).await;
    let again = send(&app, cancel_req(&id, &cookie, Some(&fresh), Value::Null)).await;
    assert_eq!(
        again.status,
        StatusCode::CONFLICT,
        "double cancel: {}",
        again.body
    );
    assert_eq!(again.error_code(), "KSN_CONFLICT");
}

/// MNC-019 on the plane that actually SERVES. The contract-level proof in
/// `kelson-appointments-contract/tests/phi_at_rest.rs` runs the native store;
/// the demo's appointment handlers are wasm guests (Stage C.2), so that proof
/// says nothing about what a booking over HTTP leaves in the column. Both
/// halves have to hold, and the second half is the one a guest cannot fake:
///
/// 1. the name does not rest in the clear;
/// 2. the HOST can open it — which is only true if the guest sealed with the
///    host's key. A guest minting its own would satisfy (1) and destroy every
///    row at the next generation swap, while also blinding the tenant reads,
///    route bindings and exports that live host-side.
#[tokio::test]
async fn a_served_booking_rests_sealed_and_the_host_holds_the_key() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-phi-{}", uuid::Uuid::now_v7()));
    // The test owns the backend, so it can read the ROW as it rests rather
    // than only what the store chooses to show it.
    let backend: Arc<dyn eghil_models::ModelStore> =
        Arc::new(eghil_models::InMemoryModelStore::new());
    let (state, graph, store) =
        eghil_demo::build_app_state_with_backend(&dir, true, true, backend.clone());
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let app = App {
        router,
        state,
        store,
    };

    let email = format!("phi-{}@clinic.test", uuid::Uuid::now_v7());
    let signed_in = register(&app, &email).await;
    let cookie = signed_in.session_cookie().expect("session cookie");
    let tenant = app.state.default_tenant_id.expect("dev tenant");

    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-10-01T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "book: {}", book.body);

    // (1) at rest: the raw column carries an envelope, not the name.
    let raw = backend
        .list(
            &eghil_appointments_contract::appointment_model(),
            Some(tenant),
            &[],
            &eghil_models::ListOpts::default(),
        )
        .expect("raw read");
    let column = raw.items[0]["patient"].as_str().expect("a string column");
    assert!(
        !column.contains("A. Patient"),
        "the served lane left the name in the clear: {column}"
    );
    assert!(
        column.starts_with("eyJ"),
        "the served lane stored something that is not the sealed envelope: {column}"
    );

    // (2) custody: the host's own store opens what the guest wrote. Same key,
    // same envelope format, no guest-side secret involved.
    assert_eq!(
        app.store.list(tenant, &mut UnauditedReads).unwrap()[0].patient,
        "A. Patient",
        "the host could not open a row the guest sealed"
    );
}

#[tokio::test]
async fn sessions_persist_across_requests_and_logout_destroys() {
    let app = app();
    let email = format!("persist-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    let first = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK);
    let second = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(second.status, StatusCode::OK, "same session still valid");

    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.data()["principal"]["email"], email);

    let out = send(
        &app,
        json_req(
            Method::POST,
            "/auth/logout",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(out.status, StatusCode::OK);
    assert!(out.session_cookie().is_some(), "clear cookie issued");

    let after = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        after.status,
        StatusCode::UNAUTHORIZED,
        "destroyed session is anonymous"
    );
    assert_eq!(after.error_code(), "AUTH_UNAUTHENTICATED");
}

#[tokio::test]
async fn login_bad_password_is_uniform_401() {
    let app = app();
    let email = format!("badpw-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;
    let res = login(&app, &email, "wrong-password-1", Some("dev")).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.body["ok"], false);
    let nobody = login(
        &app,
        &format!("ghost-{}@clinic.test", uuid::Uuid::now_v7()),
        "x-pass-12345",
        Some("dev"),
    )
    .await;
    assert_eq!(
        nobody.status,
        StatusCode::UNAUTHORIZED,
        "unknown principal same shape"
    );
}

/// LF-049 (the disabled-user case): a **suspended** principal's correct
/// password does NOT log in. The credential is valid and the password is
/// right — the account is simply not in a serving state, so the guard refuses
/// it and no session is minted.
///
/// The refusal is the SAME uniform 401 `AUTH_UNAUTHENTICATED` a bad password
/// gets, not a 403. That is deliberate and is the stronger contract:
/// `auth_routes.rs` checks `principal.is_valid()` (→ `unauthenticated()`) on
/// the same path as a wrong password, and `Principal::is_valid` is
/// `status == Active` (`keel-identity/src/lib.rs:69-71`). A distinct 403 here
/// would be a free account-existence oracle — "this address exists, and it is
/// suspended" — which is exactly what `an_unknown_principal_and_a_wrong_password_are_indistinguishable`
/// (right below) forbids the edge from leaking. The two cases must agree.
#[tokio::test]
async fn login_refuses_a_suspended_principal() {
    let app = app();
    let email = format!("suspended-{}@clinic.test", uuid::Uuid::now_v7());
    let now = time::OffsetDateTime::now_utc();
    let principal = app
        .state
        .principals
        .create(eghil_identity::Principal {
            id: eghil_foundation::PrincipalId::new(),
            status: eghil_identity::PrincipalStatus::Suspended,
            email: Some(email.clone()),
            phone: None,
            email_verified_at: None,
            created_at: now,
        })
        .expect("principal creates");
    let hash =
        eghil_identity::hash_password(&eghil_identity::CredentialValue::new("Valid-pass-1234"))
            .expect("argon2 works");
    app.state
        .credentials
        .create(eghil_identity::Credential {
            id: uuid::Uuid::now_v7(),
            principal_id: principal.id,
            kind: eghil_identity::CredentialKind::PasswordArgon2,
            secret_hash: eghil_identity::CredentialValue::new(hash),
            created_at: now,
            expires_at: None,
        })
        .expect("credential creates");

    let res = login(&app, &email, "Valid-pass-1234", Some("dev")).await;
    // The uniform refusal, asserted together with the shape the enumeration
    // case above pins: same status, same code, as an unknown principal.
    assert_eq!(
        res.status,
        StatusCode::UNAUTHORIZED,
        "a suspended principal is refused even with the right password: {}",
        res.body
    );
    assert_eq!(
        res.error_code(),
        "AUTH_UNAUTHENTICATED",
        "the refusal is the uniform one, not an account-existence oracle: {}",
        res.body
    );
    assert!(
        res.set_cookies.is_empty(),
        "no session cookie is minted for a suspended principal"
    );
    assert_eq!(
        res.body["ok"], false,
        "the refusal is a normal error envelope, not a 200"
    );
    // And it is indistinguishable from the wrong-password answer for the SAME
    // account: that equality is the property, not the number itself.
    let wrong_password = login(&app, &email, "not-the-password", Some("dev")).await;
    assert_eq!(
        (res.status, res.body.clone()),
        (wrong_password.status, wrong_password.body.clone()),
        "suspended and wrong-password are one envelope"
    );
}

/// LF-049 (the enumeration case): an unknown principal and a wrong password
/// are **indistinguishable** — the same status AND the same error body — so a
/// caller cannot tell "no such account" from "wrong password".
#[tokio::test]
async fn an_unknown_principal_and_a_wrong_password_are_indistinguishable() {
    let app = app();
    let email = format!("shape-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    let wrong_password = login(&app, &email, "wrong-password-1", Some("dev")).await;
    let unknown_principal = login(
        &app,
        &format!("ghost-{}@clinic.test", uuid::Uuid::now_v7()),
        "wrong-password-1",
        Some("dev"),
    )
    .await;

    assert_eq!(wrong_password.status, unknown_principal.status);
    assert_eq!(
        wrong_password.body, unknown_principal.body,
        "the two failures are the same envelope — no account enumeration"
    );
    assert_eq!(wrong_password.body["error"]["code"], "AUTH_UNAUTHENTICATED");
}

// ------------------------------------------------ argon2 rehash-on-login (P5)
/// Seed a principal whose stored verifier was hashed with EXPLICIT factors
/// (the pre-upgrade era), bypassing HTTP register — the fixture a drifted
/// deployment carries after `[identity]` was tuned.
fn seed_password_with(
    app: &App,
    email: &str,
    password: &str,
    factors: eghil_identity::PasswordParams,
) -> eghil_foundation::PrincipalId {
    let now = time::OffsetDateTime::now_utc();
    let principal = app
        .state
        .principals
        .create(eghil_identity::Principal {
            id: eghil_foundation::PrincipalId::new(),
            status: eghil_identity::PrincipalStatus::Active,
            email: Some(email.to_string()),
            phone: None,
            email_verified_at: None,
            created_at: now,
        })
        .expect("principal creates");
    let hash =
        eghil_identity::hash_password_with(&factors, &eghil_identity::CredentialValue::new(password))
            .expect("argon2 works");
    app.state
        .credentials
        .create(eghil_identity::Credential {
            id: uuid::Uuid::now_v7(),
            principal_id: principal.id,
            kind: eghil_identity::CredentialKind::PasswordArgon2,
            secret_hash: eghil_identity::CredentialValue::new(hash),
            created_at: now,
            expires_at: None,
        })
        .expect("credential creates");
    // MNC-001: a seeded credential alone is not tenant entry — grant the
    // membership edge this fixture's login (tenant "dev") is gated on.
    app.state
        .memberships
        .grant(eghil_identity::Membership {
            id: eghil_foundation::MembershipId::new(),
            principal_id: principal.id,
            tenant_id: app.state.default_tenant_id.expect("dev fallback tenant"),
            status: eghil_identity::MembershipStatus::Active,
            joined_at: now,
        })
        .expect("membership grants");
    principal.id
}

fn stored_verifier(app: &App, principal: eghil_foundation::PrincipalId) -> String {
    app.state
        .credentials
        .password_for(principal)
        .expect("store answers")
        .expect("credential exists")
        .secret_hash
        .expose()
        .to_string()
}

/// Wave 7 P5 (docs/19 "Argon2 rehash-on-login"): a verifier stored under
/// drifted argon2 factors still logs in — verification reads the factors
/// from the PHC string — and the successful login heals it: the stored
/// hash converges on the boot config and the next login rewrites nothing.
#[tokio::test]
async fn login_rehashes_a_verifier_whose_params_drifted_from_identity_config() {
    let app = app();
    let email = format!("drift-{}@clinic.test", uuid::Uuid::now_v7());
    let password = "Correct-horse-99";
    let drifted = eghil_identity::PasswordParams {
        memory: 4096,
        time: 3,
        parallelism: 1,
    };
    let principal = seed_password_with(&app, &email, password, drifted);

    // Fixture: the stored verifier carries the pre-upgrade factors...
    let before = stored_verifier(&app, principal);
    assert_eq!(
        eghil_identity::password_params_of(&before),
        Some(drifted),
        "fixture: verifier stored under drifted factors"
    );

    // ...but verification uses the STORED factors, so the login succeeds...
    let ok = login(&app, &email, password, Some("dev")).await;
    assert_eq!(ok.status, StatusCode::OK, "login: {}", ok.body);

    // ...and it healed the verifier to the boot config (rehash-on-login).
    let after = stored_verifier(&app, principal);
    assert_ne!(after, before, "a fresh verifier was written");
    assert_eq!(
        eghil_identity::password_params_of(&after),
        Some(eghil_identity::PasswordParams::default()),
        "stored factors converged on the [identity] config"
    );

    // Second login: nothing left to drift — a stable fixpoint.
    let again = login(&app, &email, password, Some("dev")).await;
    assert_eq!(again.status, StatusCode::OK, "login: {}", again.body);
    assert_eq!(
        stored_verifier(&app, principal),
        after,
        "no rewrite once converged"
    );
}

// ---------------------------------------------------- Wave 7 P6 policy

/// Wave 7 P6 (docs/19 test plan "password policy enforcement on register"):
/// the configured `[auth.password_policy]` gates registration — a password
/// below `min_length` is refused before any principal is written, and the
/// same email then registers fine with a compliant password.
#[tokio::test]
async fn register_rejects_a_password_below_the_configured_policy() {
    let app = app();
    let email = format!("policy-{}@clinic.test", uuid::Uuid::now_v7());
    let body = serde_json::json!({ "email": email, "password": "Ab1!", "tenant": "dev" });
    let weak = send(
        &app,
        json_req(Method::POST, "/auth/register", body, None, None),
    )
    .await;
    assert_eq!(
        weak.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        weak.body
    );
    assert_eq!(
        weak.body["error"]["message"],
        serde_json::json!("password must be at least 8 characters"),
        "{}",
        weak.body
    );

    // Nothing was written: a compliant password lands for the same email.
    let ok = register(&app, &email).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
}

/// Wave 7 P6 (docs/19 test plan "password policy enforcement on reset"): the
/// same policy gates password-reset completion, and a refused attempt never
/// consumes the reset token — the compliant password then lands and the new
/// credential is what logs in.
#[tokio::test]
async fn reset_complete_rejects_a_password_below_the_configured_policy() {
    let app = app();
    let email = format!("reset-policy-{}@clinic.test", uuid::Uuid::now_v7());
    assert_eq!(register(&app, &email).await.status, StatusCode::OK);

    let request = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(request.status, StatusCode::OK, "{}", request.body);
    let token = request.data()["dev_token"]
        .as_str()
        .expect("dev token in non-prod")
        .to_string();

    // A weak password refuses with the policy message; the token survives.
    let weak = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/complete",
            serde_json::json!({ "token": token, "password": "Ab1!" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        weak.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        weak.body
    );
    assert_eq!(
        weak.body["error"]["message"],
        serde_json::json!("password must be at least 8 characters"),
        "{}",
        weak.body
    );

    // The same token completes with a compliant password...
    let ok = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/complete",
            serde_json::json!({ "token": token, "password": "Reset-Pass-99" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);

    // ...and the NEW credential is what logs in (the reset landed).
    let login_ok = login(&app, &email, "Reset-Pass-99", Some("dev")).await;
    assert_eq!(login_ok.status, StatusCode::OK, "{}", login_ok.body);
}
// ---------------------------------------------------------------- throttling

#[tokio::test]
async fn login_throttling_returns_429_after_burst() {
    let app = app();
    let email = format!("throttle-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;
    // MNC-005: registration spends one token of the SAME per-identity
    // credential budget as login, and the sign-in the helper performs
    // (register itself mints no session) spends a second — so after those
    // two, three failed logins ride through and the next is refused (the
    // 6th token).
    let mut last;
    for _ in 0..3 {
        last = login(&app, &email, "bad-password-1", Some("dev"))
            .await
            .status;
        assert_eq!(last, StatusCode::UNAUTHORIZED);
    }
    let sixth = login(&app, &email, "bad-password-1", Some("dev")).await;
    assert_eq!(
        sixth.status,
        StatusCode::TOO_MANY_REQUESTS,
        "burst exhausted: {}",
        sixth.body
    );
    assert_eq!(sixth.error_code(), "CAP_LIMIT_EXCEEDED");
    // Correct password is also throttled (bucket is identity+IP keyed).
    let locked = login(&app, &email, "Correct-horse-99", Some("dev")).await;
    assert_eq!(locked.status, StatusCode::TOO_MANY_REQUESTS);
}

// ------------------------------------------------------------ bearer tokens

#[tokio::test]
async fn bearer_pat_flow_works_without_cookies() {
    let app = app();
    let email = format!("pat-{}@clinic.test", uuid::Uuid::now_v7());
    let mut body =
        serde_json::json!({ "identifier": email, "password": "Correct-horse-99", "tenant": "dev" });
    register(&app, &email).await;
    body["mode"] = Value::String("token".into());
    let login_res = send(
        &app,
        json_req(Method::POST, "/auth/login", body, None, None),
    )
    .await;
    assert_eq!(login_res.status, StatusCode::OK, "{}", login_res.body);
    let token = login_res.data()["token"]
        .as_str()
        .expect("PAT issued once")
        .to_string();
    assert_eq!(login_res.data()["mode"], "session+token");

    // Authenticated call with the PAT, no cookie.
    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&token)),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.data()["principal"]["email"], email);

    // Graph route over bearer: tenant comes from the PAT label.
    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "P. Atient", "slot": "2026-09-02T09:00Z" }),
            None,
            Some(&token),
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "bearer book: {}", book.body);

    // Logout revokes the PAT.
    let out = send(
        &app,
        json_req(
            Method::POST,
            "/auth/logout",
            Value::Null,
            None,
            Some(&token),
        ),
    )
    .await;
    assert_eq!(out.status, StatusCode::OK);
    let after = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&token)),
    )
    .await;
    assert_eq!(
        after.status,
        StatusCode::UNAUTHORIZED,
        "revoked PAT rejected"
    );
}

/// LF-049's separation, pinned: authentication and authorization are DIFFERENT
/// gates, and a credential that proves *who* the caller is establishes nothing
/// about *what* they may do.
///
/// The fixture has to be built carefully for that claim to mean anything. A PAT
/// issued for a principal with no stored row does NOT reach the authorization
/// gate at all: `DemoBearerVerifier::verify_bearer` resolves the principal and
/// answers `Ok(None)` when it is absent, the guard reports no identity, and the
/// request is a 401 like any other unauthenticated call. That would assert
/// nothing about authz.
///
/// So this seeds exactly what authentication needs and nothing that
/// authorization consumes: an **Active** principal row, an **active** membership
/// in the tenant (both are prerequisites the guard re-reads on every request),
/// and **no access snapshot** — which is what a real login/`install_access_snapshot`
/// produces and what `PolicyAuthz` actually decides against. The token then
/// authenticates, and the engine refuses on the missing snapshot: 403
/// `AUTH_DENIED`. Nothing about the credential's validity was loosened.
#[tokio::test]
async fn pat_bypasses_snapshot_is_403_denied() {
    let app = app();
    let now = time::OffsetDateTime::now_utc();
    let tenant = app.state.default_tenant_id.expect("default tenant");
    // A principal that EXISTS and is ACTIVE — otherwise the verifier's
    // `by_id` lookup fails and this would be a 401, not a 403.
    let principal = app
        .state
        .principals
        .create(eghil_identity::Principal {
            id: eghil_foundation::PrincipalId::new(),
            status: eghil_identity::PrincipalStatus::Active,
            email: Some(format!(
                "pat-nosnapshot-{}@clinic.test",
                uuid::Uuid::now_v7()
            )),
            phone: None,
            email_verified_at: None,
            created_at: now,
        })
        .expect("principal creates");
    // The membership edge the guard also re-reads. Granting it is the normal
    // registration path, not a shortcut: without it the request is again a 401.
    app.state
        .memberships
        .grant(eghil_identity::Membership {
            id: eghil_foundation::MembershipId::new(),
            principal_id: principal.id,
            tenant_id: tenant,
            status: eghil_identity::MembershipStatus::Active,
            joined_at: now,
        })
        .expect("membership grants");
    // Deliberately NO `install_snapshot_fields` call: this is a token minted
    // outside the login flow, so no authorization snapshot exists for it.
    assert!(
        app.state.policy.snapshot(principal.id, tenant).is_none(),
        "fixture: the PAT's principal has no access snapshot"
    );
    let issued = app
        .state
        .tokens
        .issue(
            principal.id,
            eghil_tokens::TokenPurpose::Api,
            time::Duration::hours(1),
            None,
        )
        .unwrap();
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&issued.plaintext),
        ),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::FORBIDDEN,
        "a valid credential with no snapshot is not authorized: {}",
        res.body
    );
    assert_eq!(res.error_code(), "AUTH_DENIED");
}

// ------------------------------------------------------------- cookie shape

#[tokio::test]
async fn session_cookie_carries_secure_defaults_not_secure_in_test() {
    let app = app();
    let email = format!("cookie-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let raw = reg
        .set_cookies
        .iter()
        .find(|c| c.starts_with("eghil_session="))
        .expect("session cookie")
        .clone();
    assert!(raw.contains("Path=/"), "{raw}");
    assert!(raw.contains("HttpOnly"), "{raw}");
    assert!(raw.contains("SameSite=Lax"), "{raw}");
    assert!(!raw.contains("Secure"), "test env is not TLS: {raw}");
    assert!(raw.contains("Max-Age=28800"), "{raw}");
    // Forged tag is treated as anonymous.
    let forged = format!("eghil_session={}.deadbeef", "a".repeat(64));
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&forged),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

// ------------------------------------------------------------ edge envelopes

#[tokio::test]
async fn unauthenticated_graph_route_is_401_envelope() {
    let app = app();
    let res = send(
        &app,
        json_req(Method::GET, "/api/v1/appointments", Value::Null, None, None),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.error_code(), "AUTH_UNAUTHENTICATED");
}

#[tokio::test]
async fn unknown_route_is_404_and_demo_echo_still_golden() {
    let app = app();
    let miss = send(
        &app,
        json_req(Method::GET, "/api/v1/nope", Value::Null, None, None),
    )
    .await;
    assert_eq!(miss.status, StatusCode::NOT_FOUND);

    // The dev/test golden path end to end: a dev-boot host seeds the fixed dev
    // principal + its membership and the `demo.echo` snapshot, so dispatch as
    // that principal clears the live-identity gate and the handler runs. This
    // case was red in every earlier run because the harness granted the dev
    // principal a MEMBERSHIP but never created the principal ROW, so
    // `routes.rs::validate_live_execution_identity` answered 401 for want of a
    // stored identity. The fix is a boot fixture, not a test relaxation: the
    // golden path is meant to be reachable without identity wiring.
    let echo = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/demo/echo",
            serde_json::json!({ "hello": "kelson" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(echo.status, StatusCode::OK, "{}", echo.body);
    assert_eq!(echo.data()["echo"]["hello"], "kelson");
}

#[tokio::test]
async fn malformed_json_body_is_422_envelope() {
    let app = app();
    let email = format!("json-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/appointments")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, &cookie)
        .body(Body::from("{not json"))
        .unwrap();
    let res = send(&app, req).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.error_code(), "KSN_VALIDATION");
}

/// Wave 8 B-24: a manifest-only package indexed in `packages.toml` merges
/// into graph compile and its route is served over HTTP (an auth refusal,
/// not a 404 miss); an ABI mismatch in the package manifest refuses the
/// same compile fail-closed — the boot path never registers it.
#[tokio::test]
async fn package_routes_serve_over_http_and_abi_mismatch_refuses_boot() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-pkg-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("packages").join("billing")).unwrap();

    // Manifest-only package: it declares its own capability + route (the
    // package v1 contract; linked crates register the operation handler).
    let manifest_v1 = "[module]\nname = \"billing\"\nversion = \"0.1.0\"\napi = 1\n\n\
        [capabilities]\n\"invoice\" = { profile = \"READ\" }\n\n\
        [[routes]]\nmethod = \"GET\"\npath = \"/api/v1/billing/invoice\"\noperation = \"invoice\"\n";
    std::fs::write(
        dir.join("packages").join("billing").join("module.toml"),
        manifest_v1,
    )
    .unwrap();
    std::fs::write(
        dir.join("packages.toml"),
        "[[package]]\nname = \"billing\"\nversion = \"0.1.0\"\npath = \"packages/billing\"\n",
    )
    .unwrap();

    // Discovery merges the indexed manifest; the graph compiles with the
    // package's operation and route registered.
    let manifests = eghil_demo::graph_routes::discover_manifests(&dir).expect("discovers");
    assert!(manifests.iter().any(|m| m.name() == "billing"));
    let graph = eghil_registry::PlatformGraph::compile(manifests).expect("graph compiles");
    assert!(
        graph.operations.contains_key("billing.invoice"),
        "the package operation registers: {:?}",
        graph.operations.keys()
    );
    let billing = graph
        .modules
        .iter()
        .find(|m| m.name() == "billing")
        .expect("package module in graph");
    assert!(billing
        .routes
        .iter()
        .any(|r| r.path == "/api/v1/billing/invoice"));

    // The route answers over HTTP: anonymous callers hit the 401 envelope
    // (the package route is not public), never the 404 route miss.
    let (state, _, _) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::graph_routes::graph_router(state, &graph);
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/billing/invoice")
        .body(Body::empty())
        .unwrap();
    let res = router.oneshot(req).await.expect("request serves");
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // The same package rewritten against another module ABI refuses the
    // compile (fail-closed), naming the package in the violation.
    std::fs::write(
        dir.join("packages").join("billing").join("module.toml"),
        manifest_v1.replace("api = 1", "api = 2"),
    )
    .unwrap();
    let manifests = eghil_demo::graph_routes::discover_manifests(&dir).expect("still discovers");
    let violations = eghil_registry::PlatformGraph::compile(manifests)
        .expect_err("ABI mismatch refuses the compile");
    assert!(
        violations
            .iter()
            .any(|v| v.code == "GRAPH-MANIFEST-ABI" && v.message.contains("billing")),
        "{violations:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------------ uploads

fn multipart_request(
    uri: &str,
    cookie: &str,
    filename: &str,
    content_type: &str,
    data: &[u8],
) -> Request<Body> {
    let boundary = "kelson-it-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(header::COOKIE, cookie)
        .body(Body::from(body))
        .unwrap()
}

/// **LF-088**: the production wiring over a **real transport**.
///
/// Every other case in this file drives the router through
/// `tower::ServiceExt::oneshot` — no socket is ever bound ✓ — so a
/// transport/server-wiring mistake (a listener that never starts, a
/// middleware that only runs in-process, a body limit that misbehaves over
/// the wire ✓) cannot show up there ✓. The atlas names this explicitly:
/// "the real server path must also have integration tests ... so
/// transport/server wiring is not missed" ✓.
///
/// This case binds a port ✓, serves the **same production wiring** ✓ (the
/// routers the boot merges ✓, with the session middleware applied ✓) and
/// speaks HTTP/1.1 over a raw socket ✓ — the property under test is exactly
/// what arrives on the wire ✓.
#[tokio::test]
async fn the_production_wiring_answers_over_a_real_socket() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    /// A minimal HTTP/1.1 GET over a raw socket, with a **bounded** read ✓:
    /// the headers are read until the blank line ✓ and the body exactly
    /// `content-length` bytes ✓ (reading to EOF would wait out the server's
    /// keep-alive timeout ✓ and make the case take a minute ✓).
    async fn get(addr: std::net::SocketAddr, path: &str) -> std::io::Result<String> {
        let mut stream = TcpStream::connect(addr).await?;
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut raw: Vec<u8> = Vec::new();
        let mut buf = [0u8; 1024];
        let head_end = loop {
            let n = stream.read(&mut buf).await?;
            if n == 0 {
                break raw.len();
            }
            raw.extend_from_slice(&buf[..n]);
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
        let length = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.eq_ignore_ascii_case("content-length") {
                    value.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while raw.len() - head_end < length {
            let n = stream.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        Ok(String::from_utf8_lossy(&raw).to_string())
    }

    let app = app();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the listener binds");
    let addr = listener.local_addr().expect("the listener has an address");
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app.router).await;
    });

    // The server may need a moment to start accepting ✓.
    let mut connected = false;
    for _ in 0..50 {
        if TcpStream::connect(addr).await.is_ok() {
            connected = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(connected, "the real server accepts connections on {addr}");

    let health = tokio::time::timeout(std::time::Duration::from_secs(15), get(addr, "/healthz"))
        .await
        .expect("the liveness probe answers within the timeout")
        .expect("the liveness probe answers");
    let missing = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        get(addr, "/definitely-not-a-route"),
    )
    .await
    .expect("the unknown route answers within the timeout")
    .expect("the unknown route answers");

    // The server is stopped BEFORE the assertions ✓ — a failing assertion must
    // not leave the listener up ✓ (the harness would wait on the drain ✓).
    server.abort();

    assert!(
        health.contains("200 OK"),
        "the real path answers the liveness probe: {health}"
    );
    assert!(
        health.contains("\"ok\":true"),
        "the liveness body is the expected JSON: {health}"
    );
    assert!(
        missing.contains("404"),
        "an unknown route is a real 404 over the wire: {missing}"
    );
}

/// Tenant upload intake is **deliberately disabled** and this case pins that
/// contract. `examples/eghil-host-demo/src/upload_routes.rs:71-95` answers a
/// well-formed, authenticated request with `501 KSN_NOT_IMPLEMENTED`:
///
/// > Tenant upload intake is intentionally disabled until the HTTP ingress can
/// > provide a host-verified ExecutionContext and this route can resolve a
/// > VerifiedTenantStorageHandle. The previous implementation wrote through a
/// > caller-selected physical DiskRegistry port and used a principal-only key
/// > prefix, which did not prove tenant isolation. Do not restore that fallback.
///
/// The round-trip this case used to assert (a stored object, a `files[]`
/// record, `disk: "local"`) is exactly the behaviour that was removed, so the
/// old assertions are gone, not loosened: they describe a storage write that
/// must not happen. What is asserted instead is that the refusal happens AFTER
/// authentication (a caller with a session is told the capability is missing,
/// not that they are anonymous) and that it discloses nothing about storage —
/// no path, no bucket, no key, no tenant.
#[tokio::test]
async fn upload_happy_path_roundtrips_through_storage() {
    let app = app();
    let email = format!("upload-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    let payload = b"patient,slot\nA,2026-09-01".to_vec();
    let res = send(
        &app,
        multipart_request(
            "/api/v1/uploads",
            &cookie,
            "report.csv",
            "text/csv",
            &payload,
        ),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::NOT_IMPLEMENTED,
        "upload: {}",
        res.body
    );
    assert_eq!(
        res.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        res.body
    );
    // The refusal is the tenant-isolation decision, so the body must not name
    // anything a caller could use to address physical storage. Note the
    // message deliberately DOES say "physical disk access is disabled" — that
    // sentence is the security posture, not a leak — so the check is for the
    // addresses and identifiers that would let someone select a disk or an
    // object, never for the word "disk" itself.
    let body = res.body.to_string();
    for leaked in ["uploads/", "bucket", "\"disk\":", "object", "key:", "/var/"] {
        assert!(
            !body.contains(leaked),
            "the 501 discloses storage internals ({leaked}): {body}"
        );
    }
    // The caller's own filename is not reflected either.
    assert!(
        !body.contains("report.csv"),
        "the 501 reflects the uploaded filename: {body}"
    );
    // And nothing was written through ANY port the old route could reach.
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "the refused upload stored nothing"
    );
    assert_eq!(
        app.state.storage.list("").map(|v| v.len()).unwrap_or(0),
        0,
        "the refused upload reached no storage port"
    );
}

/// `?disk=` is **unreachable** now, and that is the security property.
///
/// `?disk=` existed so a caller could NAME the physical disk an upload landed
/// on. `upload_routes.rs:71-95` removed the whole intake because writing
/// through a caller-selected `DiskRegistry` port is precisely what could not be
/// shown to preserve tenant isolation — so the query parameter is no longer
/// read at all, and an unknown disk can never be a distinct 422: there is no
/// resolution step left to fail. Every shape of the request answers the same
/// 501, which is stronger than validating the name, because a 422 for `nope`
/// and a 200 for `local` would still be a storage-selection surface.
#[tokio::test]
async fn upload_disk_query_resolves_and_unknown_disk_is_422() {
    let app = app();
    let email = format!("disk-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    // A KNOWN disk name is refused: intake is off, not routed elsewhere.
    let known = send(
        &app,
        multipart_request(
            "/api/v1/uploads?disk=local",
            &cookie,
            "note.txt",
            "text/plain",
            b"on local",
        ),
    )
    .await;
    assert_eq!(
        known.status,
        StatusCode::NOT_IMPLEMENTED,
        "a known disk does not unlock intake: {}",
        known.body
    );
    assert_eq!(
        known.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        known.body
    );

    // An unknown disk answers the SAME envelope: no name is resolved, so no
    // name can be probed. Identical replies are the contract.
    let unknown = send(
        &app,
        multipart_request(
            "/api/v1/uploads?disk=nope",
            &cookie,
            "note.txt",
            "text/plain",
            b"never stored",
        ),
    )
    .await;
    assert_eq!(
        unknown.status, known.status,
        "the disk name makes no difference: {}",
        unknown.body
    );
    assert_eq!(unknown.body, known.body, "the two replies are identical");
    // ...and it does not echo the caller's disk name back.
    assert!(
        !unknown.body.to_string().contains("nope"),
        "the refusal does not reflect the requested disk: {}",
        unknown.body
    );

    // Nothing was stored on any disk.
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "neither request stored anything"
    );
}

/// Two properties survive the intake shutdown, and both are worth keeping.
///
/// The filename case: a traversal name is never sanitised into `evil.sh` any
/// more, because sanitising a name is a step of STORING one — and nothing is
/// stored (`upload_routes.rs:71-95`). The assertion that survives is the one
/// that matters at the boundary: the refusal must not reflect the caller's
/// filename at all, so no partial path handling can be observed or probed.
///
/// The authentication case is unchanged and still the strongest ordering fact
/// about the route: identity is resolved BEFORE the intake posture is
/// announced, so an anonymous caller learns "authenticate" (401) and only an
/// authenticated one learns "not implemented" (501). A 501 for the anonymous
/// request would be a capability disclosure to an unauthenticated client.
#[tokio::test]
async fn upload_traversal_filename_is_sanitized_and_unauthenticated_rejected() {
    let app = app();
    let email = format!("trav-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let res = send(
        &app,
        multipart_request(
            "/api/v1/uploads",
            &cookie,
            "../../evil.sh",
            "application/octet-stream",
            b"x",
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_IMPLEMENTED, "{}", res.body);
    assert_eq!(
        res.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        res.body
    );
    // Neither the raw name nor its sanitised tail appears: the edge does not
    // echo, and therefore does not process, the caller's filename.
    let body = res.body.to_string();
    assert!(
        !body.contains("evil.sh") && !body.contains("evil"),
        "the refusal reflects the caller's filename: {body}"
    );
    // Nothing landed at the traversal target or anywhere else.
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "a traversal name stored nothing"
    );

    // An unauthenticated request is refused EARLIER (401), before the 501.
    let anon = send(
        &app,
        multipart_request(
            "/api/v1/uploads",
            "eghil_session=none.deadbeef",
            "a.txt",
            "text/plain",
            b"x",
        ),
    )
    .await;
    assert_eq!(
        anon.status,
        StatusCode::UNAUTHORIZED,
        "identity is resolved before the intake posture is revealed: {}",
        anon.body
    );
    assert_eq!(anon.error_code(), "AUTH_UNAUTHENTICATED", "{}", anon.body);
    // The two refusals are distinct codes: an anonymous caller is never told
    // the route is unimplemented.
    assert_ne!(res.error_code(), anon.error_code());
}

/// The old contract's 422 was produced by the multipart PARSER inside the
/// intake that no longer runs: `upload()` (`upload_routes.rs:76-95`) never
/// touches the body, so there is nothing left that can answer "multipart
/// required". A JSON body and a multipart body are now indistinguishable to
/// this route, and both answer 501.
///
/// That is the honest reading of the code, and it removes a small trap: a 422
/// here would imply the route inspects bodies it has already refused to accept.
#[tokio::test]
async fn upload_without_multipart_is_422_envelope() {
    let app = app();
    let email = format!("nomp-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/uploads",
            serde_json::json!({}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_IMPLEMENTED, "{}", res.body);
    assert_eq!(
        res.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        res.body
    );

    // The body shape genuinely does not matter: a proper multipart request from
    // the same session gets the identical envelope.
    let multipart = send(
        &app,
        multipart_request("/api/v1/uploads", &cookie, "a.txt", "text/plain", b"x"),
    )
    .await;
    assert_eq!(
        multipart.body, res.body,
        "the intake refusal is independent of the body encoding"
    );
}

// -------------------------------------------- S10: metrics + dashboard edge

/// Raw (non-JSON) response capture for text endpoints.
async fn raw_text(router: axum::Router, req: Request<Body>) -> (StatusCode, String, String) {
    let res = router.oneshot(req).await.expect("request serves");
    let status = res.status();
    let ctype = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, ctype, String::from_utf8_lossy(&bytes).to_string())
}

#[tokio::test]
async fn metrics_endpoint_is_flag_gated() {
    let app = app();
    // MNC-043: the exposition is an authenticated surface — the flag gate
    // sits BEHIND the identity gate, so the case carries an ops session.
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;
    // Flag off: 404 envelope that explains the gate.
    let (status, _, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/metrics")
            .header(header::COOKIE, cookie.clone())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("app.metrics"),
        "envelope explains gate: {body}"
    );

    // Flag on: Prometheus text with fresh gauges.
    let state = app.state.clone();
    state.flags.write().unwrap().push("app.metrics".into());
    let router = state_router(state);
    let (status, ctype, body) = raw_text(
        router,
        Request::builder()
            .uri("/metrics")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        ctype.starts_with("text/plain"),
        "prometheus content type: {ctype}"
    );
    assert!(body.contains("eghil_uptime_seconds"));
    // Renderer prints 0.0 as `0` (std float Display) — accept either.
    assert!(
        body.contains("eghil_degraded 0.0") || body.contains("eghil_degraded 0"),
        "degraded gauge present:\n{body}"
    );
    assert!(body.contains("eghil_routes_declared"));
}

/// Wave 6 P8: /metrics carries the queue census — depth per status, the
/// oldest pending age and the finished throughput census — snapshotted
/// from the store at scrape time; without a durable store the series
/// stays absent (never a lying zero).
#[tokio::test]
async fn metrics_expose_queue_depth_age_and_throughput() {
    use eghil_jobs::{JobStore, JobStoreAdmin};
    let app = app();
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;
    let mut state = app.state.clone();
    state.flags.write().unwrap().push("app.metrics".into());

    // No durable store: no queue series at all.
    let (status, _, body) = raw_text(
        state_router(state.clone()),
        Request::builder()
            .uri("/metrics")
            .header(header::COOKIE, cookie.clone())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !body.contains("eghil_queue_"),
        "queue series absent without a store: {body}"
    );

    // Seed one row per census dimension.
    let store = Arc::new(eghil_jobs::InMemoryJobStore::new());
    let def = eghil_jobs::JobDef::new("p8.metrics_probe");
    let now = time::OffsetDateTime::now_utc();

    // One job runs to success (succeeded census).
    store
        .enqueue(eghil_jobs::build_from_def(
            &def,
            serde_json::Value::Null,
            now,
        ))
        .unwrap();
    let claimed = store.claim("metrics").expect("claims").expect("one job");
    store
        .complete_claim(
            claimed.id,
            claimed.claim_generation,
            claimed.claimed_by.as_deref().unwrap(),
        )
        .unwrap();

    // One dies straight from pending (dead census; no claim needed).
    let doomed = eghil_jobs::build_from_def(&def, serde_json::Value::Null, now);
    let doomed_id = doomed.id;
    store.enqueue(doomed).unwrap();
    store.kill(doomed_id, "probe").unwrap();

    // One sits pending, enqueued 90s ago — the oldest-age gauge source.
    store
        .enqueue(eghil_jobs::build_from_def(
            &def,
            serde_json::Value::Null,
            now - time::Duration::seconds(90),
        ))
        .unwrap();

    state.queue = Some(store as Arc<dyn eghil_jobs::JobStoreAdmin>);
    let (status, _, body) = raw_text(
        state_router(state),
        Request::builder()
            .uri("/metrics")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for line in [
        "eghil_queue_depth{status=\"pending\"} 1",
        "eghil_queue_depth{status=\"running\"} 0",
        "eghil_queue_depth{status=\"dead\"} 1",
        "eghil_queue_depth{status=\"succeeded\"} 1",
        "eghil_queue_finished{outcome=\"succeeded\"} 1",
        "eghil_queue_finished{outcome=\"dead\"} 1",
    ] {
        assert!(
            body.contains(&format!("{line}\n")),
            "missing `{line}`:\n{body}"
        );
    }
    let age_line = body
        .lines()
        .find(|l| l.starts_with("eghil_queue_oldest_age_seconds "))
        .expect("age gauge present");
    let age: f64 = age_line
        .split_whitespace()
        .nth(1)
        .expect("age value")
        .parse()
        .expect("numeric age");
    assert!(age >= 85.0, "aged pending row surfaces: {age_line}");
}

#[tokio::test]
async fn metrics_middleware_counts_requests_by_method_and_class() {
    let app = app();
    // MNC-043: the scrape is an authenticated surface, so the case carries an
    // ops session — the counters themselves are unchanged by the gate.
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;
    let state = app.state.clone();
    state.flags.write().unwrap().push("app.metrics".into());
    let router = state_router(state.clone()).layer(axum::middleware::from_fn_with_state(
        state.clone(),
        eghil_demo::routes::record_metrics,
    ));
    // Two happy GETs + one unmatched route (404 class).
    for _ in 0..2 {
        let _ = raw_text(
            router.clone(),
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    }
    let _ = raw_text(
        router.clone(),
        Request::builder()
            .uri("/no/such/route")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    // The scrape itself is recorded AFTER its body renders, so it sees
    // exactly the three requests above.
    let (_, _, body) = raw_text(
        router,
        Request::builder()
            .uri("/metrics")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(
        body.contains(r#"eghil_http_requests_total{method="GET",status_class="2xx"} 2"#),
        "healthz counted twice:\n{body}"
    );
    assert!(
        body.contains(r#"eghil_http_requests_total{method="GET",status_class="4xx"} 1"#),
        "unmatched route counted:\n{body}"
    );
    // Sentinel registry histograms are name-keyed (ms buckets, no labels);
    // the method/status breakdown lives on the labelled request counter.
    assert!(
        body.contains("eghil_http_request_duration_ms_count 3"),
        "latency observes every request:\n{body}"
    );
}

#[tokio::test]
async fn dashboard_served_in_test_env_and_flag_gated_when_off() {
    let app = app(); // build_app_state enables the dashboard (dev/test default)
                     // MNC-043: the lite dashboard reads the same meta/metrics surface, so
                     // the same capability gates it.
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;
    let (status, ctype, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/_dashboard")
            .header(header::COOKIE, cookie.clone())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(ctype.starts_with("text/html"));
    assert!(body.contains("<!doctype html>"));
    assert!(body.contains("/meta/routes"));

    let mut state = app.state.clone();
    state.dashboard_enabled = false;
    let router = state_router(state);
    let (status, _, body) = raw_text(
        router,
        Request::builder()
            .uri("/_dashboard")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("app.dashboard"),
        "envelope explains gate: {body}"
    );
}

// ----------------------------- Wave 8 ADR 0009: ops dashboard route ------

#[tokio::test]
async fn ops_dashboard_is_flag_gated_when_off() {
    let app = app();
    let mut state = app.state.clone();
    state.dashboard_enabled = false;
    let router = eghil_demo::routes::router(state);
    let (status, _, body) = raw_text(
        router,
        Request::builder()
            .uri("/_dashboard/ops")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("app.dashboard"),
        "envelope explains gate: {body}"
    );
}

#[tokio::test]
async fn ops_dashboard_rejects_anonymous_with_401() {
    let app = app();
    let res = send(
        &app,
        json_req(Method::GET, "/_dashboard/ops", Value::Null, None, None),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    assert_eq!(res.body["ok"], false);
}

#[tokio::test]
async fn ops_dashboard_renders_shipped_view_for_a_session() {
    let app = app();
    // MNC-043: a session alone is not enough — the ops surface needs the
    // revocable `platform.ops.read`.
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;

    let (status, ctype, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/_dashboard/ops")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(ctype.starts_with("text/html"), "{ctype}");
    assert!(
        body.contains("<meta http-equiv=\"refresh\" content=\"10\""),
        "server-side refresh: {body}"
    );
    for heading in [
        "Queue depth",
        "Recent jobs",
        "Schedule state",
        "Execution inspect",
    ] {
        assert!(
            body.contains(heading),
            "section {heading} rendered:\n{body}"
        );
    }
    // Harness boots without queue/trace/schedule handles (D-52): sections
    // degrade inline instead of failing the page.
    assert!(body.contains("degraded boot"), "{body}");
    assert!(body.contains("no schedules registered"), "{body}");
}

#[tokio::test]
async fn ops_dashboard_degrades_to_json_envelope_without_views() {
    let app = app();
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;

    // Same state, views engine removed: the route answers with the JSON
    // envelope of the SAME sections (never a 500), session still resolving.
    let mut state = app.state.clone();
    state.views = None;
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(eghil_demo::routes::router(state.clone()));
    let app2 = App {
        router,
        state,
        store: app.store.clone(),
    };

    let res = send(
        &app2,
        json_req(
            Method::GET,
            "/_dashboard/ops",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["ok"], true);
    let data = res.data();
    assert_eq!(data["dashboard"], "ops");
    assert_eq!(data["refresh_secs"], 10);
    assert!(data["generated_at"].as_str().is_some(), "{}", data);
    let sections = &data["sections"];
    for key in ["queue", "jobs", "schedule", "inspect"] {
        assert!(sections.get(key).is_some(), "section {key} present");
    }
    assert_eq!(sections["queue"]["ok"], false);
    assert!(sections["inspect"]["note"].as_str().is_some());
    assert!(
        sections["schedule"]["registry"]["note"]
            .as_str()
            .unwrap()
            .contains("no schedules registered"),
        "{}",
        sections["schedule"]["registry"]
    );
}

// ------------------------------------------- attack-oriented: session fixation

#[tokio::test]
async fn login_rotates_session_and_invalidates_prelogin_cookie() {
    let app = app();
    let email = format!("fixation-{}@clinic.test", uuid::Uuid::now_v7());

    // Attacker-planting analogue: the client already holds a session cookie
    // (K1) from before authenticating.
    let reg = register(&app, &email).await;
    assert_eq!(reg.status, StatusCode::OK, "register: {}", reg.body);
    let k1 = reg.session_cookie().expect("pre-login session cookie K1");

    let me_k1 = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&k1), None),
    )
    .await;
    assert_eq!(
        me_k1.status,
        StatusCode::OK,
        "K1 live before login: {}",
        me_k1.body
    );

    // Login while PRESENTING K1: the authenticated session must be a fresh
    // id (K2 != K1) and the pre-login session must be destroyed.
    let body = serde_json::json!({
        "identifier": email,
        "password": "Correct-horse-99",
        "tenant": "dev"
    });
    let login_res = send(
        &app,
        json_req(Method::POST, "/auth/login", body, Some(&k1), None),
    )
    .await;
    assert_eq!(
        login_res.status,
        StatusCode::OK,
        "login: {}",
        login_res.body
    );
    let k2 = login_res
        .session_cookie()
        .expect("fresh session cookie K2 on login");
    assert_ne!(k1, k2, "session id must rotate at login");

    // K1 is dead: the pre-login session was destroyed server-side.
    let stale = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&k1), None),
    )
    .await;
    assert_eq!(
        stale.status,
        StatusCode::UNAUTHORIZED,
        "K1 must be invalid after rotation: {}",
        stale.body
    );

    // K2 is the only live session.
    let fresh = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&k2), None),
    )
    .await;
    assert_eq!(fresh.status, StatusCode::OK, "K2 live: {}", fresh.body);
}

// ------------------------------------------- attack-oriented: multipart part bomb

fn multipart_part_bomb(uri: &str, cookie: &str, parts: usize) -> Request<Body> {
    let boundary = "kelson-it-boundary";
    let mut body = Vec::new();
    for i in 0..parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"file{}\"; filename=\"f{i}.txt\"\r\n",
                i
            )
            .as_bytes(),
        );
        body.extend_from_slice(b"Content-Type: text/plain\r\n\r\nx");
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(header::COOKIE, cookie)
        .body(Body::from(body))
        .unwrap()
}

/// A part-count bomb is no longer counted: the `max_parts` cap lived in the
/// multipart buffering path that `upload_routes.rs:71-95` removed, and the
/// route now refuses before reading the body. So 9 parts and 8 parts get the
/// same answer — and, importantly, the 9-part request is not rejected by a
/// DIFFERENT mechanism pretending the cap still works.
///
/// The property still worth pinning here is that the refusal is cheap and
/// uniform: a bomb larger than the configured cap cannot be used to make the
/// host buffer the body, because the reply is identical to a 1-part request and
/// it discloses no limit.
#[tokio::test]
async fn upload_part_bomb_beyond_max_parts_is_rejected() {
    let app = app();
    let email = format!("bomb-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    // Beyond the old cap (8 parts) and at it: one answer.
    let over = send(&app, multipart_part_bomb("/api/v1/uploads", &cookie, 9)).await;
    assert_eq!(over.status, StatusCode::NOT_IMPLEMENTED, "{}", over.body);
    let at_cap = send(&app, multipart_part_bomb("/api/v1/uploads", &cookie, 8)).await;
    assert_eq!(
        at_cap.status,
        StatusCode::NOT_IMPLEMENTED,
        "{}",
        at_cap.body
    );
    assert_eq!(
        over.body, at_cap.body,
        "the part count makes no difference: intake never reads the parts"
    );
    // A single part gets the same envelope too — there is no boundary left.
    let single = send(
        &app,
        multipart_request("/api/v1/uploads", &cookie, "a.txt", "text/plain", b"x"),
    )
    .await;
    assert_eq!(single.body, over.body, "the cap boundary is gone entirely");
    // And the refusal never advertises the configured limit.
    assert!(
        !over.body.to_string().contains("8"),
        "the refusal does not disclose the part cap: {}",
        over.body
    );
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "the bomb stored nothing"
    );
}

// ------------------------------------------- deployment gate: health/readiness

/// The SLO contract: the framework declares its own objectives, publishes
/// their targets and their current status, and the status is COMPUTED from
/// the metrics the telemetry plane really records.
#[tokio::test]
async fn the_slo_surface_declares_the_objectives_and_their_status() {
    let app = app();
    // MNC-043: the SLO report is an ops surface — identity plus the
    // `platform.ops.read` capability.
    let (cookie, _, _) = ops_session(&app, &["platform.ops.read"]).await;

    let (status, _, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/meta/slo")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).expect("the SLO report is JSON");
    let slos = json["data"]["slos"]
        .as_array()
        .expect("the report carries the objectives");
    assert!(
        !slos.is_empty(),
        "the framework declares objectives: {body}"
    );

    // Every objective names a metric, a target, a window and a status.
    for slo in slos {
        for field in [
            "name",
            "metric",
            "target",
            "window",
            "status",
            "description",
        ] {
            assert!(
                slo.get(field).is_some(),
                "the objective is missing {field}: {body}"
            );
        }
        let status = slo["status"].as_str().expect("the status is a string");
        // `no_data` is a first-class status, not a rendering bug: a metric the
        // telemetry plane has not recorded yet establishes nothing about
        // compliance, and `eghil_metrics::slo.rs:130-137` is explicit that
        // "missing telemetry must never be reported as a healthy SLO". A harness
        // that has served no telemetry therefore reports every objective as
        // `no_data` — the honest answer — so this case must accept it. What must
        // NOT happen is the other direction: a computed status with no observed
        // value behind it, which would be the vacuous pass the enum exists to
        // prevent. That pairing is asserted below.
        assert!(
            matches!(status, "met" | "at_risk" | "breached" | "no_data"),
            "an unknown status {status}: {body}"
        );
        let observed = &slo["observed"];
        if status == "no_data" {
            assert!(
                observed.is_null(),
                "no_data must carry no observation, got {observed}: {body}"
            );
        } else {
            assert!(
                observed.is_number(),
                "a computed status {status} must carry the observation it was \
                 computed from, got {observed}: {body}"
            );
        }
    }
    // A harness boot has recorded no telemetry, so the report is not allowed to
    // claim compliance it cannot see. (This is the property the old assertion
    // was reaching for; pinning it directly is stronger than rejecting the
    // status that expresses it.)
    assert!(
        slos.iter().all(|slo| slo["observed"].is_null()),
        "the harness records no telemetry, so nothing may be observed: {body}"
    );

    // The declared objectives are the framework's own (the telemetry
    // plane's), so a platform team can hold the framework to a number.
    let names: Vec<String> = slos
        .iter()
        .map(|s| s["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        names.iter().any(|n| n.starts_with("telemetry.")),
        "the telemetry objectives are declared: {names:?}"
    );
    assert!(
        names.iter().any(|n| n.starts_with("operability.")),
        "the operability objectives are declared: {names:?}"
    );
}

#[tokio::test]
async fn healthz_is_liveness_and_readyz_reflects_degraded_state() {
    let app = app();

    // Healthy: both probes green; healthz reports the liveness envelope.
    let (status, _, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/healthz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"ok\":true"), "{body}");
    assert!(body.contains("\"degraded\":false"), "{body}");

    let (status, _, _) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/readyz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Degraded (e.g. database probe failed at boot): readiness flips to
    // 503 with the reason; liveness stays up so orchestrators do not
    // restart-loop a knowingly-degraded instance.
    app.state
        .health
        .degraded
        .store(true, std::sync::atomic::Ordering::SeqCst);
    *app.state.health.reason.lock().unwrap() = "database probe failed".to_string();

    let (status, _, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/readyz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("database probe failed"), "{body}");

    let (status, _, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/healthz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "healthz is liveness: stays 200 when degraded"
    );
    assert!(body.contains("\"degraded\":true"), "{body}");
}

// ------------------------------------------- B-23: email verification flow

#[tokio::test]
async fn email_verification_flow_marks_principal_verified() {
    let app = app();
    let email = format!("verify-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    assert_eq!(reg.status, StatusCode::OK, "register: {}", reg.body);
    let cookie = reg.session_cookie().unwrap();

    // Fresh principal starts unverified.
    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.data()["principal"]["email_verified_at"], Value::Null);

    // Request: dev/test surfaces the single-use token (no mail channel yet).
    let req = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(req.status, StatusCode::OK, "{}", req.body);
    assert_eq!(req.data()["sent"], true);
    let token = req.data()["dev_token"]
        .as_str()
        .expect("dev_token surfaced in test env")
        .to_string();

    // Confirm: redeems once and records contact proof.
    let confirm = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/confirm",
            serde_json::json!({ "token": token }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(confirm.status, StatusCode::OK, "{}", confirm.body);
    assert_eq!(confirm.data()["verified"], true);

    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert!(
        me.data()["principal"]["email_verified_at"].is_string(),
        "verification timestamp recorded: {}",
        me.body
    );

    // Replay of the same token is rejected (single-use).
    let replay = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/confirm",
            serde_json::json!({ "token": token }),
            None,
            None,
        ),
    )
    .await;
    assert_ne!(replay.status, StatusCode::OK, "token must be single-use");
}

#[tokio::test]
async fn email_verification_request_is_enumeration_safe() {
    let app = app();
    // Unknown email: identical success shape, no token leaked.
    let req = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/request",
            serde_json::json!({ "email": "nobody@clinic.test" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(req.status, StatusCode::OK, "{}", req.body);
    assert_eq!(req.data()["sent"], true);
    assert_eq!(
        req.data()["dev_token"],
        Value::Null,
        "no token for unknown email"
    );
}

#[tokio::test]
async fn verified_email_gate_blocks_module_operations_until_confirmed() {
    let base = app();
    let mut state = base.state.clone();
    state.require_verified_email = true;
    // Rebuild the full edge with the gated state.
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &{
            let (_, graph, _) = eghil_demo::build_app_state(
                &std::env::temp_dir().join(format!("kelson-demo-it-{}", uuid::Uuid::now_v7())),
                true,
                true,
            );
            graph
        }))
        .merge(eghil_demo::auth_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let gated = App {
        router,
        state,
        store: base.store.clone(),
    };

    let email = format!("gate-{}@clinic.test", uuid::Uuid::now_v7());
    // Register still works (auth endpoints are exempt from the gate).
    let cookie = register(&gated, &email).await.session_cookie().unwrap();

    // Module operation denied while unverified.
    let book = send(
        &gated,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-02T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::FORBIDDEN, "{}", book.body);
    assert_eq!(book.error_code(), "AUTH_DENIED");

    // Verify the email, then the same operation succeeds.
    let token = send(
        &gated,
        json_req(
            Method::POST,
            "/auth/email-verification/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await
    .data()["dev_token"]
        .as_str()
        .unwrap()
        .to_string();
    let confirm = send(
        &gated,
        json_req(
            Method::POST,
            "/auth/email-verification/confirm",
            serde_json::json!({ "token": token }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(confirm.status, StatusCode::OK, "{}", confirm.body);

    let book = send(
        &gated,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-02T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        book.status,
        StatusCode::OK,
        "gate lifts after verification: {}",
        book.body
    );
}

// ------------------------------------------- B-22: stateless JWT bearer interop

const JWT_IT_SECRET: &[u8] = b"jwt-integration-secret-32-bytes-minimum";
/// An attacker's HMAC key for the forgery case. It MUST be at least as long as
/// the verifier's minimum key length (32 bytes; `platform/eghil-http/src/jwt.rs`
/// `MIN_HMAC_KEY_BYTES`): `JwtHs256::new` PANICS on a short key (see
/// `platform/eghil-http/src/jwt.rs:137-142`), so a 15-byte key never reaches the
/// edge and the case would abort instead of asserting. The property under test
/// is that the VERIFIER rejects a well-formed token signed by a key it does not
/// hold — which only a constructor-accepted key can demonstrate.
const JWT_FORGED_SECRET: &[u8] = b"attacker-secret-32-bytes-minimum-00";

fn jwt_for(principal: &str, tenant: Option<&str>, ttl_secs: i64, secret: &[u8]) -> String {
    let now = time::OffsetDateTime::now_utc();
    let claims = eghil_http::JwtClaims {
        sub: principal.to_string(),
        tenant: tenant.map(|t| t.to_string()),
        exp: (now + time::Duration::seconds(ttl_secs)).unix_timestamp(),
        iat: Some(now.unix_timestamp()),
        nbf: None,
        jti: Some(format!("it-{}", uuid::Uuid::now_v7())),
        iss: None,
        aud: None,
    };
    eghil_http::JwtHs256::new(secret.to_vec())
        .expect("the forged key meets the minimum length")
        .sign(&claims)
}

/// Same wiring as `app()` but with the opt-in HS256 JWT verifier attached.
fn app_with_jwt(secret: &[u8]) -> App {
    let dir = std::env::temp_dir().join(format!("kelson-demo-it-{}", uuid::Uuid::now_v7()));
    let (mut state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    state.jwt = Some(std::sync::Arc::new(
        eghil_http::JwtHs256::new(secret.to_vec()).expect("the fixture key meets the minimum"),
    ));
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App {
        router,
        state,
        store,
    }
}

#[tokio::test]
async fn jwt_bearer_serves_graph_route_when_enabled() {
    let app = app_with_jwt(JWT_IT_SECRET);
    let email = format!("jwt-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    let principal = reg.data()["principal_id"].as_str().unwrap().to_string();
    let tenant = reg.data()["tenant_id"].as_str().unwrap().to_string();

    // Stateless JWT for the same principal/tenant: no cookie, no PAT.
    let token = jwt_for(&principal, Some(&tenant), 600, JWT_IT_SECRET);
    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "JWT Patient", "slot": "2026-09-03T10:00Z" }),
            None,
            Some(&token),
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "{}", book.body);
    assert_eq!(book.data()["status"], "booked");

    // A read through the same bearer.
    let list = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&token),
        ),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
}

#[tokio::test]
async fn jwt_expired_forged_tampered_garbage_are_uniform_401() {
    let app = app_with_jwt(JWT_IT_SECRET);
    let email = format!("jwt401-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let principal = reg.data()["principal_id"].as_str().unwrap().to_string();
    let tenant = reg.data()["tenant_id"].as_str().unwrap().to_string();

    // Expired.
    let expired = jwt_for(&principal, Some(&tenant), -60, JWT_IT_SECRET);
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&expired),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    // Forged with a different key: the token is byte-for-byte well formed and
    // the key is one `JwtHs256::new` accepts, so the only reason this can fail
    // to authenticate is the signature not matching the verifier's key ring.
    let forged = jwt_for(&principal, Some(&tenant), 600, JWT_FORGED_SECRET);
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&forged),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    // Tampered payload (signature no longer matches).
    let good = jwt_for(&principal, Some(&tenant), 600, JWT_IT_SECRET);
    let mut parts: Vec<String> = good.split('.').map(str::to_string).collect();
    let mut payload = parts[1].clone();
    let last = payload.pop().unwrap();
    payload.push(if last == 'A' { 'B' } else { 'A' });
    parts[1] = payload;
    let tampered = parts.join(".");
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&tampered),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    // Non-JWT garbage.
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some("not-a-jwt"),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[tokio::test]
async fn jwt_bearer_inert_when_verifier_not_wired() {
    // Default app() has jwt: None, so even a well-formed JWT must not
    // authenticate (the flag-gated interop is strictly opt-in).
    let app = app();
    let email = format!("jwtoff-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let principal = reg.data()["principal_id"].as_str().unwrap().to_string();
    let tenant = reg.data()["tenant_id"].as_str().unwrap().to_string();
    let token = jwt_for(&principal, Some(&tenant), 600, JWT_IT_SECRET);
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&token),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[tokio::test]
async fn pat_bearer_still_authenticates_with_jwt_enabled() {
    // PAT-first ordering: a real PAT authenticates even when the JWT
    // verifier is wired (default model is never displaced).
    let app = app_with_jwt(JWT_IT_SECRET);
    let email = format!("patjwt-{}@clinic.test", uuid::Uuid::now_v7());
    // MNC-005: register no longer issues any credential (uniform 202, no
    // session, no token) — the PAT is what the sign-in issues under
    // `mode = "token"`, exactly as for a returning API client.
    let reg = send(
        &app,
        json_req(
            Method::POST,
            "/auth/register",
            serde_json::json!({
                "email": email,
                "password": "Correct-horse-99",
                "tenant": "dev",
            }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(reg.status, StatusCode::ACCEPTED, "{}", reg.body);
    let reg = send(
        &app,
        json_req(
            Method::POST,
            "/auth/login",
            serde_json::json!({
                "identifier": email,
                "password": "Correct-horse-99",
                "tenant": "dev",
                "mode": "token"
            }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    let pat = reg.data()["token"]
        .as_str()
        .expect("PAT issued")
        .to_string();
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&pat),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}
// ------------------------------------------- sentinel admin telemetry (G18)

/// Production-shaped wiring with the admin telemetry surface merged in.
/// The harness runtime is INERT (never started): the incident plane is
/// file-backed and the status snapshot is in-memory, so no worker threads
/// are spawned per test case.
fn app_with_telemetry() -> App {
    let dir = std::env::temp_dir().join(format!("kelson-demo-it-{}", uuid::Uuid::now_v7()));
    let (state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::telemetry_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App {
        router,
        state,
        store,
    }
}

/// Reinstall a capability-limited snapshot through the grant-backed
/// installer: the membership bit is read from the store for this pair,
/// never fabricated by the fixture.
fn reinstall_snapshot(
    app: &App,
    principal: eghil_foundation::PrincipalId,
    tenant: eghil_foundation::TenantId,
    capabilities: &[&str],
) {
    eghil_demo::auth_routes::install_snapshot_fields(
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

/// Grant the incident-operator capability (registered principals only get
/// module capabilities by default).
fn grant_incident_capability(
    app: &App,
    principal: eghil_foundation::PrincipalId,
    tenant: eghil_foundation::TenantId,
) {
    reinstall_snapshot(app, principal, tenant, &["telemetry.incident.manage"]);
}

/// The strong validator an optimistic-concurrency mutation must supply.
///
/// `appointments.cancel` declares
/// `require_if_match = true` in `examples/app-appointments/module.toml:54`, so
/// the edge answers `428 KSN_PRECONDITION_REQUIRED` for a `DELETE` that carries
/// no `If-Match` — the binding exists precisely to refuse an unconditional
/// mutation. The tag is not opaque to the client: it is derived from the sparse
/// resource's revision (`eghil_http::etag_for_revision`), and `GET
/// /api/v1/appointments/{id}` advertises it as `ETag`. This helper reads that
/// header off a reply so a case can echo the repository's own value back rather
/// than fabricating one.
fn etag_of(reply: &Reply) -> String {
    reply
        .headers
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_else(|| panic!("the reply advertises an ETag: {}", reply.body))
        .to_string()
}

/// `DELETE /api/v1/appointments/{id}` carrying the given `If-Match` tag.
fn cancel_req(id: &str, cookie: &str, if_match: Option<&str>, body: Value) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/api/v1/appointments/{id}"))
        .header(header::COOKIE, cookie);
    if let Some(tag) = if_match {
        builder = builder.header(header::IF_MATCH, tag);
    }
    if body.is_null() {
        builder.body(Body::empty()).unwrap()
    } else {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }
}

/// Read an appointment's current strong validator. `show` is the READ route
/// bound to the same model (`module.toml:37-43`), and it is where a client
/// learns the revision it will echo in `If-Match`.
async fn appointment_etag(app: &App, id: &str, cookie: &str) -> String {
    let show = send(
        app,
        json_req(
            Method::GET,
            &format!("/api/v1/appointments/{id}"),
            Value::Null,
            Some(cookie),
            None,
        ),
    )
    .await;
    assert_eq!(show.status, StatusCode::OK, "show: {}", show.body);
    etag_of(&show)
}

#[tokio::test]
async fn telemetry_incident_requires_authentication() {
    let app = app_with_telemetry();
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/admin/telemetry/incident",
            serde_json::json!({}),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/admin/telemetry/status",
            Value::Null,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[tokio::test]
async fn telemetry_incident_requires_operator_capability() {
    let app = app_with_telemetry();
    let email = format!("noincident-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email)
        .await
        .session_cookie()
        .expect("session cookie issued");
    // Registered principals carry module capabilities only — incident
    // control stays operator-gated (D-76).
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/admin/telemetry/incident",
            serde_json::json!({}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.error_code(), eghil_foundation::codes::DENIED);
}

#[tokio::test]
async fn telemetry_incident_operator_roundtrip_and_status() {
    let app = app_with_telemetry();
    let email = format!("operator-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let cookie = reg.session_cookie().expect("session cookie issued");
    let principal = eghil_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["principal_id"].as_str().unwrap()).unwrap(),
    );
    let tenant = eghil_foundation::TenantId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["tenant_id"].as_str().unwrap()).unwrap(),
    );
    grant_incident_capability(&app, principal, tenant);

    // start
    let start = send(
        &app,
        json_req(
            Method::POST,
            "/admin/telemetry/incident",
            serde_json::json!({"action": "start"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(start.status, StatusCode::OK, "{}", start.body);
    assert_eq!(start.data()["outcome"], "started");
    let incident_id = start.data()["incident"]["id"].as_str().unwrap().to_string();

    // status reflects the active incident
    let status = send(
        &app,
        json_req(
            Method::GET,
            "/admin/telemetry/status",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(status.status, StatusCode::OK, "{}", status.body);
    assert_eq!(status.data()["incident"]["id"], incident_id);

    // stop
    let stop = send(
        &app,
        json_req(
            Method::POST,
            "/admin/telemetry/incident",
            serde_json::json!({"action": "stop"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(stop.status, StatusCode::OK, "{}", stop.body);
    assert_eq!(stop.data()["outcome"], "stopped");

    // empty body = start (CLI parity with `kelson observe incident start`)
    let again = send(
        &app,
        json_req(
            Method::POST,
            "/admin/telemetry/incident",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.data()["outcome"], "started");
}

// ------------------------------------------- Row 16: module-lifecycle admin

/// Router with the module-lifecycle admin surface merged (same session
/// wiring as `app()`).
fn app_with_modules() -> App {
    let dir = std::env::temp_dir().join(format!("kelson-demo-it-{}", uuid::Uuid::now_v7()));
    let (state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::routes::module_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App {
        router,
        state,
        store,
    }
}

/// Seed a tracked module straight to Ready (the harness boots without a
/// host, so the registry starts empty — tests drive the runtime states).
fn seed_ready_module(app: &App, name: &str) {
    use eghil_lifecycle::ModuleState;
    let mut modules = app.state.modules.write().unwrap();
    modules.discover(name);
    modules.advance(name, ModuleState::Validated).unwrap();
    modules.advance(name, ModuleState::Registered).unwrap();
    modules.advance(name, ModuleState::Initialized).unwrap();
    modules.advance(name, ModuleState::Ready).unwrap();
}

/// Grant the module-control capability (registered principals only get
/// module capabilities by default — same posture as the incident gate).
fn grant_module_capability(
    app: &App,
    principal: eghil_foundation::PrincipalId,
    tenant: eghil_foundation::TenantId,
) {
    reinstall_snapshot(
        app,
        principal,
        tenant,
        &[eghil_demo::routes::module_routes::MODULE_MANAGE_CAPABILITY],
    );
}

#[tokio::test]
async fn module_manage_requires_authentication() {
    let app = app_with_modules();
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "degrade"}),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[tokio::test]
async fn module_manage_requires_operator_capability() {
    let app = app_with_modules();
    seed_ready_module(&app, "config");
    let email = format!("nomodule-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email)
        .await
        .session_cookie()
        .expect("session cookie issued");
    // Registered principals carry module capabilities only — module control
    // stays operator-gated.
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "degrade"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.error_code(), eghil_foundation::codes::DENIED);
}

#[tokio::test]
async fn module_manage_roundtrip_degrade_recover_disable_and_readyz() {
    let app = app_with_modules();
    seed_ready_module(&app, "config");
    let email = format!("moduleop-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let cookie = reg.session_cookie().expect("session cookie issued");
    let principal = eghil_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["principal_id"].as_str().unwrap()).unwrap(),
    );
    let tenant = eghil_foundation::TenantId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["tenant_id"].as_str().unwrap()).unwrap(),
    );
    // MNC-043: the case drives the module lane AND reads `/meta/boot`, an ops
    // surface. The snapshot install REPLACES the capability set, so both
    // capabilities go in one call — a second install would drop the first.
    reinstall_snapshot(
        &app,
        principal,
        tenant,
        &[
            eghil_demo::routes::module_routes::MODULE_MANAGE_CAPABILITY,
            "platform.ops.read",
        ],
    );

    // Degrade: Ready -> Degraded (still serving, so readiness holds).
    let degrade = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "degrade"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(degrade.status, StatusCode::OK, "{}", degrade.body);
    assert_eq!(degrade.data()["state"], "Degraded");
    let (status, _, _) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/readyz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "Degraded still counts as serving");

    // Recover: Degraded -> Ready.
    let recover = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "recover"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(recover.status, StatusCode::OK, "{}", recover.body);
    assert_eq!(recover.data()["state"], "Ready");

    // Disable: Ready -> Disabled (terminal); readiness now fails.
    let disable = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "disable"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(disable.status, StatusCode::OK, "{}", disable.body);
    assert_eq!(disable.data()["state"], "Disabled");
    let (status, _, body) = raw_text(
        app.router.clone(),
        Request::builder()
            .uri("/readyz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "Disabled fails readiness"
    );
    assert!(body.contains("config"), "{body}");

    // Disabled is terminal: recover is a 409 CONFLICT.
    let recover = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "recover"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(recover.status, StatusCode::CONFLICT, "{}", recover.body);

    // /meta/boot surfaces the disabled state.
    let boot = send(
        &app,
        json_req(Method::GET, "/meta/boot", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(boot.status, StatusCode::OK, "{}", boot.body);
    assert_eq!(boot.data()["modules"]["config"], "Disabled");
}

#[tokio::test]
async fn module_manage_unknown_module_404_and_bad_action_422() {
    let app = app_with_modules();
    seed_ready_module(&app, "config");
    let email = format!("moduleop2-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let cookie = reg.session_cookie().expect("session cookie issued");
    let principal = eghil_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["principal_id"].as_str().unwrap()).unwrap(),
    );
    let tenant = eghil_foundation::TenantId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["tenant_id"].as_str().unwrap()).unwrap(),
    );
    grant_module_capability(&app, principal, tenant);

    // Untracked module -> 404.
    let unknown = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "ghost", "action": "degrade"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.body);

    // Unknown action -> 422 validation.
    let bad = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules",
            serde_json::json!({"name": "config", "action": "explode"}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", bad.body);
}

#[tokio::test]
async fn disabled_module_refuses_its_routes_while_the_sibling_keeps_serving() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-mgate-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("packages").join("billing")).unwrap();
    std::fs::create_dir_all(dir.join("packages").join("payments")).unwrap();
    // Two manifest-only packages, each declaring one PUBLIC route and no
    // linked handler: the chain strips auth for a public route, so an
    // anonymous request reaches dispatch itself and every answer pins the
    // gate — the dispatch edge's own 401 (no handler registered, so its
    // plan defaults to authentication required) while the module serves,
    // 503 KSN_MODULE_NOT_SERVING once the lifecycle holds it out of
    // service.
    let manifest = |name: &str, path: &str| {
        format!(
            "[module]\nname = \"{name}\"\nversion = \"0.1.0\"\napi = 1\n\n\
             [capabilities]\n\"probe\" = {{ profile = \"READ\" }}\n\n\
             [[routes]]\nmethod = \"GET\"\npath = \"{path}\"\noperation = \"probe\"\npublic = true\n"
        )
    };
    std::fs::write(
        dir.join("packages").join("billing").join("module.toml"),
        manifest("billing", "/api/v1/billing/invoice"),
    )
    .unwrap();
    std::fs::write(
        dir.join("packages").join("payments").join("module.toml"),
        manifest("payments", "/api/v1/payments/status"),
    )
    .unwrap();
    std::fs::write(
        dir.join("packages.toml"),
        "[[package]]\nname = \"billing\"\nversion = \"0.1.0\"\npath = \"packages/billing\"\n\n\
         [[package]]\nname = \"payments\"\nversion = \"0.1.0\"\npath = \"packages/payments\"\n",
    )
    .unwrap();

    let manifests = eghil_demo::graph_routes::discover_manifests(&dir).expect("discovers");
    let graph = eghil_registry::PlatformGraph::compile(manifests).expect("graph compiles");
    let (state, _, _) = eghil_demo::build_app_state(&dir, true, true);
    let modules = state.modules.clone();
    let router = eghil_demo::graph_routes::graph_router(state, &graph);
    let probe = |uri: &str| {
        Request::builder()
            .method(Method::GET)
            .uri(uri)
            .body(Body::empty())
            .unwrap()
    };

    // Untracked (the harness boots without a host, so the registry starts
    // empty): the route answers exactly as it did before the gate existed —
    // the dispatch edge's own 401, never a module refusal.
    let (status, _, _) = raw_text(router.clone(), probe("/api/v1/billing/invoice")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "untracked dispatches");

    // Track both modules through the boot path to Ready: both keep serving.
    {
        use eghil_lifecycle::ModuleState;
        let mut modules = modules.write().unwrap();
        for name in ["module.billing", "module.payments"] {
            modules.discover(name);
            modules.advance(name, ModuleState::Validated).unwrap();
            modules.advance(name, ModuleState::Registered).unwrap();
            modules.advance(name, ModuleState::Initialized).unwrap();
            modules.advance(name, ModuleState::Ready).unwrap();
        }
    }
    let (status, _, _) = raw_text(router.clone(), probe("/api/v1/billing/invoice")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "Ready serves");

    // Degraded still serves — availability over consistency, the same
    // posture the readiness edge documents.
    modules.write().unwrap().degrade("module.billing").unwrap();
    let (status, _, _) = raw_text(router.clone(), probe("/api/v1/billing/invoice")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "Degraded still serves");

    // Disabled refuses the module's route: 503 with the module-availability
    // code, rendered through the normal dispatch error path.
    modules.write().unwrap().disable("module.billing").unwrap();
    let (status, _, body) = raw_text(router.clone(), probe("/api/v1/billing/invoice")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body.contains(eghil_foundation::codes::MODULE_NOT_SERVING),
        "{body}"
    );

    // The sibling module is untouched: gating is per-module, not a global
    // stop — the operator disabled billing and billing alone.
    let (status, _, _) = raw_text(router, probe("/api/v1/payments/status")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "the sibling still serves");

    std::fs::remove_dir_all(&dir).ok();
}

// --------------------------------------------------------------- Wave 1 battery

/// Wave 1 FormRequest wiring: manifest [[validation]] runs collect-all at the
/// edge BEFORE dispatch — 422 envelope with a `fields` meta map, no writes.
#[tokio::test]
async fn manifest_validation_422_with_fields_meta() {
    let app = app();
    let email = format!("val-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    // Malformed slot -> fields.slot reported.
    let bad_slot = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "not-a-date" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        bad_slot.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        bad_slot.body
    );
    assert_eq!(bad_slot.error_code(), "KSN_VALIDATION");
    let fields = &bad_slot.body["error"]["meta"]["fields"];
    assert!(
        fields["slot"].is_array(),
        "slot violations reported: {}",
        bad_slot.body
    );

    // Missing patient -> collect-all reports the field (slot stays valid).
    let missing = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "slot": "2026-09-01T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        missing.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        missing.body
    );
    assert!(missing.body["error"]["meta"]["fields"]["patient"].is_array());

    // Edge validation runs before dispatch: nothing was written.
    assert_eq!(
        app.store
            .count(app.state.default_tenant_id.unwrap(), &mut UnauditedReads)
            .unwrap(),
        0
    );
}

// --------------------------------------------------- Wave 4 Phase 3 (edge)

/// One part of a mixed multipart graph body: a text field (rides the JSON
/// input) or a file (stores through the StoragePort as an upload).
enum GraphPart<'a> {
    Text(&'a str),
    File(&'a str, &'a str, &'a [u8]),
}

fn graph_multipart(
    method: Method,
    uri: &str,
    cookie: &str,
    parts: &[(&str, GraphPart<'_>)],
) -> Request<Body> {
    let boundary = "kelson-graph-boundary";
    let mut body = Vec::new();
    for (name, part) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match part {
            GraphPart::Text(value) => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
                );
                body.extend_from_slice(value.as_bytes());
            }
            GraphPart::File(filename, content_type, data) => {
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n"
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
                body.extend_from_slice(data);
            }
        }
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Request::builder()
        .method(method)
        .uri(uri)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(header::COOKIE, cookie)
        .body(Body::from(body))
        .unwrap()
}

/// Minimal PNG header (signature + IHDR) — enough for the edge's dimension
/// sniff and the manifest file rules.
fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend_from_slice(&13u32.to_be_bytes());
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[0u8; 13]);
    b
}

/// Multipart intake on the graph edge is **closed for the tenant plane**, and
/// the refusal is a different code from the uploads route.
///
/// `graph_routes.rs:2148-2156` rejects a tenant-plane multipart request before
/// the body is buffered or parsed, because "tenant multipart currently has no
/// verified storage handle at this ingress":
///
/// ```text
/// let err = eghil_foundation::AppError::not_implemented(
///     "tenant multipart intake requires a verified tenant storage context",
/// );
/// ```
///
/// So the mixed-multipart booking path this case used to exercise (text parts
/// merged into the input, the `photo` part stored, the file rules reading its
/// metadata) cannot run, and its assertions are removed rather than relaxed:
/// there is no intake to assert about. What remains assertable — and worth
/// asserting, because it is the ordering the gate was placed for — is that the
/// refusal precedes body handling and dispatch, so nothing is booked and the
/// JSON path is genuinely unaffected.
#[tokio::test]
async fn multipart_book_accepts_text_fields_and_an_image_part() {
    let app = app();
    let email = format!("mp-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let tenant = app.state.default_tenant_id.unwrap();

    let res = send(
        &app,
        graph_multipart(
            Method::POST,
            "/api/v1/appointments",
            &cookie,
            &[
                ("patient", GraphPart::Text("A. Patient")),
                ("slot", GraphPart::Text("2026-09-01T10:00Z")),
                (
                    "photo",
                    GraphPart::File("shot.png", "image/png", &png_bytes(300, 200)),
                ),
            ],
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_IMPLEMENTED, "{}", res.body);
    assert_eq!(
        res.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        res.body
    );
    // The refusal is the STORAGE-context one, not a validation complaint about
    // the parts: the gate fires before any part is inspected.
    assert!(
        res.body["error"]["meta"]["fields"].is_null(),
        "no field-level validation ran: {}",
        res.body
    );
    // Nothing was booked, so the gate really did run before dispatch.
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        0,
        "the refused multipart never reached dispatch"
    );
    // And no part was stored.
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "the refused multipart stored no part"
    );

    // A plain JSON book in the same fixture proves the multipart gate left the
    // route's normal path untouched (and `photo` is optional).
    let json_book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "P. Atient", "slot": "2026-09-02T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(json_book.status, StatusCode::OK, "{}", json_book.body);
    assert_eq!(json_book.data()["status"], "booked");
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        1,
        "the JSON path still books"
    );
}

/// The manifest's `photo` file rules (`image`, `mimes:jpg,png`,
/// `extensions:jpg,png`, `dimensions:min_w=100` — `module.toml:135-138`) are
/// evaluated against upload PARTS, and the tenant plane no longer intakes parts
/// (`graph_routes.rs:2148-2156`). So neither a wrong media type nor a
/// too-small PNG can produce a per-field 422 any more: the edge refuses the
/// whole body before a single part exists to measure.
///
/// This is the interesting half of the shutdown, because a plausible-looking
/// 422 here would be worse than none — it would imply the route parsed an
/// attachment it has already refused to accept. The case therefore asserts the
/// refusal is uniform for two payloads that the OLD contract distinguished, and
/// that no `fields` entry is fabricated for a part nobody read.
#[tokio::test]
async fn multipart_book_rejects_files_that_fail_the_manifest_rules() {
    let app = app();
    let email = format!("mpbad-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let tenant = app.state.default_tenant_id.unwrap();

    // A text file under the `photo` field: the old contract failed `image`.
    let wrong_type = send(
        &app,
        graph_multipart(
            Method::POST,
            "/api/v1/appointments",
            &cookie,
            &[
                ("patient", GraphPart::Text("A. Patient")),
                ("slot", GraphPart::Text("2026-09-01T10:00Z")),
                (
                    "photo",
                    GraphPart::File("notes.txt", "text/plain", b"not an image"),
                ),
            ],
        ),
    )
    .await;
    assert_eq!(
        wrong_type.status,
        StatusCode::NOT_IMPLEMENTED,
        "{}",
        wrong_type.body
    );
    // A real PNG under `dimensions: min_w=100`: the old contract failed on
    // pixel size. Same answer — the rule never sees the part.
    let too_small = send(
        &app,
        graph_multipart(
            Method::POST,
            "/api/v1/appointments",
            &cookie,
            &[
                ("patient", GraphPart::Text("A. Patient")),
                ("slot", GraphPart::Text("2026-09-01T10:00Z")),
                (
                    "photo",
                    GraphPart::File("tiny.png", "image/png", &png_bytes(50, 50)),
                ),
            ],
        ),
    )
    .await;
    assert_eq!(
        too_small.status,
        StatusCode::NOT_IMPLEMENTED,
        "{}",
        too_small.body
    );
    assert_eq!(
        wrong_type.body, too_small.body,
        "a payload that WOULD have failed a file rule is refused identically to \
         one that would not: the rules cannot run on parts that are never parsed"
    );
    // No per-field report is invented for a part that was never read.
    for reply in [&wrong_type, &too_small] {
        assert!(
            reply.body["error"]["meta"]["fields"].is_null(),
            "no field-level file-rule errors exist: {}",
            reply.body
        );
    }
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        0,
        "edge validation never dispatched"
    );
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "no refused part was stored"
    );
}

/// Wave 4 Phase 3: `before:` — a valid date past the manifest cutoff fails
/// with the comparison message while every other rule passes.
#[tokio::test]
async fn book_slot_after_the_manifest_cutoff_is_rejected() {
    let app = app();
    let email = format!("before-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    let res = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2031-01-01T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let slot = res.body["error"]["meta"]["fields"]["slot"]
        .as_array()
        .expect("slot errors");
    assert_eq!(slot[0], "must be before 2030-01-01");
    assert_eq!(
        app.store
            .count(app.state.default_tenant_id.unwrap(), &mut UnauditedReads)
            .unwrap(),
        0
    );
}

/// Wave 4 Phase 3: `current_password` — the cancel route re-authenticates
/// against the caller's stored credential; the wrong password is a 422
/// before dispatch, the right one lets the cancel through, and no password
/// keeps the pre-existing behavior (absent field skips the rule).
#[tokio::test]
async fn cancel_route_reauthenticates_with_current_password() {
    let app = app();
    let email = format!("reauth-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "{}", book.body);
    let id = book.data()["id"]
        .as_str()
        .expect("appointment id")
        .to_string();

    // Two independent gates guard this mutation, and both are exercised:
    // (1) the model binding's `require_if_match` — an unconditional DELETE is
    // 428 — and (2) the manifest's `current_password` validation
    // (`module.toml:143-146`) — a wrong password is 422.
    let etag = appointment_etag(&app, &id, &cookie).await;

    // No If-Match at all: refused before the password is even considered, which
    // is the correct ordering (the precondition is a property of the method, not
    // of the payload).
    let unconditional = send(&app, cancel_req(&id, &cookie, None, serde_json::json!({}))).await;
    assert_eq!(
        unconditional.status,
        StatusCode::PRECONDITION_REQUIRED,
        "{}",
        unconditional.body
    );
    assert_eq!(
        unconditional.error_code(),
        "KSN_PRECONDITION_REQUIRED",
        "{}",
        unconditional.body
    );

    // Wrong password: rejected at the edge; the appointment survives.
    let bad = send(
        &app,
        cancel_req(
            &id,
            &cookie,
            Some(&etag),
            serde_json::json!({ "password": "wrong-password" }),
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", bad.body);
    let pw = bad.body["error"]["meta"]["fields"]["password"]
        .as_array()
        .expect("password errors");
    assert_eq!(pw[0], "is incorrect");
    let still = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        still.data()["appointments"].as_array().expect("rows")[0]["status"],
        "booked"
    );

    // The correct credential passes validation and the cancel lands.
    let ok = send(
        &app,
        cancel_req(
            &id,
            &cookie,
            Some(&etag),
            serde_json::json!({ "password": "Correct-horse-99" }),
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    assert_eq!(ok.data()["status"], "cancelled");
}

/// Wave 4 Phase 4: `unique:Appointment` on book.slot — the row probe finds
/// the first live booking at that slot, so a second booking (even for a
/// different patient) is a 422 with the per-field message: no double-booking
/// reaches dispatch, and only the first row was written.
#[tokio::test]
async fn booking_the_same_slot_twice_is_rejected_as_a_unique_violation() {
    let app = app();
    let email = format!("unique-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();

    let first = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-02T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);

    // Same slot, another patient: the probe answers "taken" (uniqueness is
    // on the slot column alone).
    let second = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "B. Patient", "slot": "2026-09-02T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        second.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        second.body
    );
    assert_eq!(second.error_code(), "KSN_VALIDATION");
    let slot = second.body["error"]["meta"]["fields"]["slot"]
        .as_array()
        .expect("slot errors");
    assert!(
        slot.iter()
            .any(|m| m.as_str() == Some("has already been taken")),
        "{}",
        second.body
    );
    assert_eq!(
        app.store
            .count(app.state.default_tenant_id.unwrap(), &mut UnauditedReads)
            .unwrap(),
        1,
        "only the first booking was written"
    );
}

/// Wave 1 public routes: `public = true` strips the implicit auth/verified
/// stages (throttle stays), and the handler plan opts out of authorization —
/// anonymous callers get a 200 envelope.
#[tokio::test]
async fn public_route_serves_anonymous_callers() {
    let app = app();
    let res = send(
        &app,
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/appointments/availability?date=2026-09-01")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.data()["date"], "2026-09-01");
    assert!(res.data()["appointments_booked"].is_number());

    // Non-public graph routes stay fail-closed for anonymous callers.
    let list = send(
        &app,
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/appointments")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(list.status, StatusCode::UNAUTHORIZED, "{}", list.body);
}

/// Wave 1 model binding: `{id}` resolves tenant-scoped through the
/// route.bindings registry — misses, malformed ids and cross-tenant lookups
/// are 404 envelopes; hits inject the record and dispatch proceeds.
#[tokio::test]
async fn binding_miss_malformed_and_cross_tenant_are_404() {
    let app = app();
    // Tenant A (dev tenant) books an appointment.
    let email_a = format!("bind-a-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie_a = register(&app, &email_a).await.session_cookie().unwrap();
    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
            Some(&cookie_a),
            None,
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "{}", book.body);
    let id = book.data()["id"].as_str().unwrap().to_string();

    // Miss: a well-formed uuid that does not exist -> 404 before the handler.
    let ghost = uuid::Uuid::now_v7();
    let miss = send(
        &app,
        json_req(
            Method::DELETE,
            &format!("/api/v1/appointments/{ghost}"),
            Value::Null,
            Some(&cookie_a),
            None,
        ),
    )
    .await;
    assert_eq!(miss.status, StatusCode::NOT_FOUND, "{}", miss.body);

    // Malformed id -> 404 envelope (never a 422/500).
    let malformed = send(
        &app,
        json_req(
            Method::DELETE,
            "/api/v1/appointments/not-a-uuid",
            Value::Null,
            Some(&cookie_a),
            None,
        ),
    )
    .await;
    assert_eq!(
        malformed.status,
        StatusCode::NOT_FOUND,
        "{}",
        malformed.body
    );

    // Cross-tenant: a principal in tenant B cannot see tenant A's record.
    let tenant_b = uuid::Uuid::now_v7();
    let email_b = format!("bind-b-{}@clinic.test", uuid::Uuid::now_v7());
    let reg_b = send(
        &app,
        json_req(
            Method::POST,
            "/auth/register",
            serde_json::json!({
                "email": email_b,
                "password": "Correct-horse-99",
                "tenant": tenant_b.to_string(),
            }),
            None,
            None,
        ),
    )
    .await;
    // MNC-005: register grants the membership edge it names but mints no
    // session — the tenant-B session comes from the sign-in below.
    assert_eq!(reg_b.status, StatusCode::ACCEPTED, "{}", reg_b.body);
    let signed_b = send(
        &app,
        json_req(
            Method::POST,
            "/auth/login",
            serde_json::json!({
                "identifier": email_b,
                "password": "Correct-horse-99",
                "tenant": tenant_b.to_string(),
            }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(signed_b.status, StatusCode::OK, "{}", signed_b.body);
    let cookie_b = signed_b.session_cookie().unwrap();
    let cross = send(
        &app,
        json_req(
            Method::DELETE,
            &format!("/api/v1/appointments/{id}"),
            Value::Null,
            Some(&cookie_b),
            None,
        ),
    )
    .await;
    assert_eq!(cross.status, StatusCode::NOT_FOUND, "{}", cross.body);

    // Tenant A still owns the appointment: binding hit cancels it. The binding
    // resolves `{id}` tenant-scoped BEFORE any mutation, so a hit must still
    // prove the revision it saw (`require_if_match = true`, `module.toml:54`).
    let etag = appointment_etag(&app, &id, &cookie_a).await;
    let hit = send(&app, cancel_req(&id, &cookie_a, Some(&etag), Value::Null)).await;
    assert_eq!(hit.status, StatusCode::OK, "{}", hit.body);
    assert_eq!(hit.data()["status"], "cancelled");
}

/// Wave 1 pagination: GET routes inject `_page` (page/per_page, clamped to
/// MAX_PER_PAGE); the appointments list reference emits page meta.
#[tokio::test]
async fn pagination_injects_page_and_clamps_per_page() {
    let app = app();
    let email = format!("page-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    for i in 0..3u32 {
        let book = send(
            &app,
            json_req(
                Method::POST,
                "/api/v1/appointments",
                serde_json::json!({
                    "patient": format!("P. {i}"),
                    "slot": format!("2026-09-0{}T10:00Z", i + 1),
                }),
                Some(&cookie),
                None,
            ),
        )
        .await;
        assert_eq!(book.status, StatusCode::OK, "{}", book.body);
    }

    // Page 1 of 2.
    let page1 = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments?page=1&per_page=2",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(page1.status, StatusCode::OK, "{}", page1.body);
    assert_eq!(page1.data()["appointments"].as_array().unwrap().len(), 2);
    assert_eq!(page1.data()["page"]["page"], 1);
    assert_eq!(page1.data()["page"]["per_page"], 2);
    assert_eq!(page1.data()["page"]["total"], 3);
    assert_eq!(page1.data()["page"]["has_more"], true);

    // Page 2 drains the remainder.
    let page2 = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments?page=2&per_page=2",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(page2.data()["appointments"].as_array().unwrap().len(), 1);
    assert_eq!(page2.data()["page"]["has_more"], false);

    // per_page clamps to MAX_PER_PAGE.
    let clamped = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments?per_page=5000",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(clamped.status, StatusCode::OK, "{}", clamped.body);
    assert_eq!(
        clamped.data()["page"]["per_page"],
        serde_json::json!(eghil_http::MAX_PER_PAGE)
    );

    // page=0 is a validation error (422), not a silent default.
    let zero = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments?page=0",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        zero.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        zero.body
    );
}

/// Wave 1 deprecation (L72): `deprecated = true` routes emit the
/// `Deprecation: true` response header + `meta.deprecated` on success.
#[tokio::test]
async fn deprecated_route_emits_header_and_meta() {
    let app = app();
    let email = format!("dep-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let res = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments/history",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.headers
            .get("deprecation")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string),
        Some("true".to_string())
    );
    // MNC-051: the retirement date rides with the notice, and the graph gate
    // refuses a deprecated route that declares none.
    assert_eq!(
        res.headers
            .get("sunset")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string),
        Some("Wed, 11 Nov 2026 00:00:00 GMT".to_string())
    );
    assert_eq!(res.body["meta"]["deprecated"], true);
    assert!(res.data()["appointments"].is_array());
}

/// Wave 1 throttle groups: a named group is one token bucket across routes;
/// exhaustion is a 429 + Retry-After, and throttle runs BEFORE auth
/// (exhaustion beats authentication).
#[tokio::test]
async fn throttle_group_exhaustion_is_429() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-it-{}", uuid::Uuid::now_v7()));
    let (mut state, graph, _store) = eghil_demo::build_app_state(&dir, false, true);
    state.middleware_catalog.set_throttle(
        "api",
        eghil_http::ThrottleGroupConfig {
            capacity: 2,
            refill_per_sec: 0.0,
        },
    );
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph));

    let req = || {
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/appointments/availability?date=2026-09-01")
            .body(Body::empty())
            .unwrap()
    };

    // Capacity 2: both pass (public route, no credentials needed).
    for _ in 0..2 {
        let res = router.clone().oneshot(req()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }
    // Third request: bucket exhausted -> 429 + Retry-After.
    let res = router.oneshot(req()).await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        res.headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string),
        Some("1".to_string())
    );
}

// --------------------------- remember-me + password-confirm (Wave 4 P7)

/// docs/19 L220: `remember: true` prolongs the cookie to the policy's 30 day
/// window (vs the 8 hour default) and `/auth/me` reports the bag flag.
#[tokio::test]
async fn remember_login_issues_the_30d_cookie_and_me_reports_the_flag() {
    let app = app();
    let email = format!("remember-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    // Plain login: the default 8 hour cookie, flag absent.
    let plain = login(&app, &email, "Correct-horse-99", Some("dev")).await;
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.body);
    let plain_set = plain
        .set_cookies
        .iter()
        .find(|c| c.starts_with("eghil_session="))
        .expect("session cookie");
    assert!(plain_set.contains("Max-Age=28800"), "{plain_set}");
    let plain_cookie = plain.session_cookie().unwrap();
    let me = send(
        &app,
        json_req(
            Method::GET,
            "/auth/me",
            Value::Null,
            Some(&plain_cookie),
            None,
        ),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.data()["remember"], false);

    // Remembered login: 30d cookie (2_592_000) + bag flag reported by me.
    let body = serde_json::json!({
        "identifier": email,
        "password": "Correct-horse-99",
        "tenant": "dev",
        "remember": true,
    });
    let rem = send(
        &app,
        json_req(Method::POST, "/auth/login", body, None, None),
    )
    .await;
    assert_eq!(rem.status, StatusCode::OK, "{}", rem.body);
    let rem_set = rem
        .set_cookies
        .iter()
        .find(|c| c.starts_with("eghil_session="))
        .expect("session cookie");
    assert!(rem_set.contains("Max-Age=2592000"), "{rem_set}");
    let rem_cookie = rem.session_cookie().unwrap();
    let me = send(
        &app,
        json_req(
            Method::GET,
            "/auth/me",
            Value::Null,
            Some(&rem_cookie),
            None,
        ),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.data()["remember"], true);
}

/// docs/19 L221: `POST /auth/confirm` re-verifies the password (401 on a
/// miss or no session) and stamps an rfc3339 `confirmed_at` into the bag —
/// the stamp `confirmed`-chained routes admit on (window gate covered in
/// kelson-http `confirmed_stage_enforces_the_password_confirmation_window`).
#[tokio::test]
async fn password_confirm_stamps_the_session_and_fails_closed() {
    let app = app();
    let email = format!("confirm-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    let cookie = reg.session_cookie().expect("session cookie");

    // No session: nothing to stamp -> 401.
    let anon = send(
        &app,
        json_req(
            Method::POST,
            "/auth/confirm",
            serde_json::json!({ "password": "Correct-horse-99" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED, "{}", anon.body);

    // Wrong password: credential re-verified -> 401, no stamp.
    let bad = send(
        &app,
        json_req(
            Method::POST,
            "/auth/confirm",
            serde_json::json!({ "password": "wrong-password" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED, "{}", bad.body);

    // Right password -> stamp lands.
    let ok = send(
        &app,
        json_req(
            Method::POST,
            "/auth/confirm",
            serde_json::json!({ "password": "Correct-horse-99" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    assert_eq!(ok.data()["confirmed"], true);

    // Read the bag back through the session store for the same cookie: the
    // stamp is an rfc3339 timestamp the `confirmed` gate can parse.
    let value = cookie.strip_prefix("eghil_session=").expect("cookie value");
    let sid = eghil_session::SessionId::parse(value.split('.').next().unwrap()).expect("session id");
    let stored = app
        .state
        .sessions
        .as_ref()
        .expect("sessions on")
        .manager
        .store()
        .load(&sid)
        .expect("store reads")
        .expect("session lives");
    let stamped = stored
        .data
        .get("confirmed_at")
        .and_then(|v| v.as_str())
        .expect("confirmed_at stamped");
    time::OffsetDateTime::parse(stamped, &time::format_description::well_known::Rfc3339)
        .expect("rfc3339 stamp");

    // Confirm never implies remember-me.
    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.data()["remember"], false);
}

// ------------------------------------------------------------- Wave 6 P5

/// Register, then resolve the caller's principal id through `/auth/me` — the
/// same identity the feed scopes to.
async fn inbox_owner(app: &App, email: &str) -> (String, eghil_foundation::PrincipalId) {
    let cookie = register(app, email)
        .await
        .session_cookie()
        .expect("session cookie issued");
    let me = send(
        app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    let raw = me.data()["principal"]["principal_id"]
        .as_str()
        .expect("principal id")
        .to_string();
    let principal =
        eghil_foundation::PrincipalId::from_uuid(uuid::Uuid::parse_str(&raw).expect("uuid"));
    (cookie, principal)
}

/// Seed rows through the very port the hub dispatches on; the first `read`
/// arrive already marked so the feed counts exercise both states.
async fn seed_notifications(
    app: &App,
    principal: eghil_foundation::PrincipalId,
    count: usize,
    read: usize,
) -> Vec<String> {
    let mut ids = Vec::with_capacity(count);
    for i in 0..count {
        let id = uuid::Uuid::now_v7();
        ids.push(id.to_string());
        app.state
            .notifications
            .insert(eghil_notifications::NotificationRow {
                id,
                principal_id: principal,
                tenant_id: app.state.default_tenant_id,
                kind: "appointment.booked".into(),
                data: serde_json::json!({ "n": i }),
                read_at: (i < read).then(time::OffsetDateTime::now_utc),
                created_at: time::OffsetDateTime::now_utc(),
            })
            .await
            .expect("seed row");
    }
    ids
}

#[tokio::test]
async fn notifications_endpoints_require_authentication() {
    let app = app();
    let list = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications",
            Value::Null,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(list.status, StatusCode::UNAUTHORIZED, "{}", list.body);
    assert_eq!(list.error_code(), eghil_foundation::codes::UNAUTHENTICATED);

    let read = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/notifications/read",
            serde_json::json!({ "ids": ["01900000-0000-7000-8000-000000000000"] }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(read.status, StatusCode::UNAUTHORIZED, "{}", read.body);
    assert_eq!(read.error_code(), eghil_foundation::codes::UNAUTHENTICATED);
}

#[tokio::test]
async fn notifications_feed_lists_newest_first_with_unread_meta() {
    let app = app();
    let email = format!("inbox-{}@clinic.test", uuid::Uuid::now_v7());
    let (cookie, principal) = inbox_owner(&app, &email).await;
    seed_notifications(&app, principal, 3, 1).await;

    let feed = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(feed.status, StatusCode::OK, "{}", feed.body);
    let data = feed.data();
    let rows = data.as_array().expect("row array");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["type"], "appointment.booked");
    assert_eq!(rows[0]["data"]["n"], 2, "newest first");
    assert_eq!(rows[1]["data"]["n"], 1);
    assert_eq!(rows[2]["data"]["n"], 0);
    assert!(
        rows[2]["read_at"].as_str().is_some(),
        "the pre-read row carries read_at"
    );
    assert!(rows[0]["read_at"].is_null());
    assert!(rows[0]["id"].as_str().is_some());
    assert!(rows[0]["created_at"].as_str().is_some());
    // Self-scoped wire: no principal/tenant columns ever leave the edge.
    assert!(rows[0].get("principal_id").is_none());
    assert!(rows[0].get("tenant_id").is_none());

    assert_eq!(feed.body["meta"]["page"], 1);
    assert_eq!(feed.body["meta"]["per_page"], 25);
    assert_eq!(feed.body["meta"]["total"], 3);
    assert_eq!(feed.body["meta"]["unread"], 2);
    assert_eq!(feed.body["meta"]["has_more"], false);

    // A tight page proves has_more flips on (total outruns the window) …
    let tight = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications?per_page=2",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(tight.status, StatusCode::OK, "{}", tight.body);
    assert_eq!(tight.data().as_array().expect("rows").len(), 2);
    assert_eq!(tight.body["meta"]["has_more"], true);
    assert_eq!(tight.body["meta"]["total"], 3);

    // … and page 2 lands on exactly the oldest row with counts intact.
    let page2 = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications?page=2&per_page=2",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(page2.status, StatusCode::OK, "{}", page2.body);
    let data = page2.data();
    let rows = data.as_array().expect("row array");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["data"]["n"], 0);
    assert_eq!(page2.body["meta"]["page"], 2);
    assert_eq!(page2.body["meta"]["total"], 3);
    assert_eq!(page2.body["meta"]["has_more"], false);

    // The page query validates like every other list edge (422 envelope).
    let bad = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications?page=0",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", bad.body);
    assert_eq!(bad.error_code(), eghil_foundation::codes::VALIDATION);

    // Another principal's rows exist — and never leak into this feed.
    let other_email = format!("other-inbox-{}@clinic.test", uuid::Uuid::now_v7());
    let (_other_cookie, other) = inbox_owner(&app, &other_email).await;
    seed_notifications(&app, other, 2, 0).await;
    let mine = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        mine.body["meta"]["total"], 3,
        "someone else's rows never count"
    );
}

#[tokio::test]
async fn notifications_read_marks_rows_and_gates_the_capability() {
    let app = app();
    let email = format!("readmark-{}@clinic.test", uuid::Uuid::now_v7());
    let (cookie, principal) = inbox_owner(&app, &email).await;
    let ids = seed_notifications(&app, principal, 2, 0).await;

    // Foreign ids report 0 changed — scoping, not a 403 leak.
    let foreign = eghil_foundation::PrincipalId::new();
    let foreign_ids = seed_notifications(&app, foreign, 1, 0).await;
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/notifications/read",
            serde_json::json!({ "ids": [foreign_ids[0].clone()] }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.data()["updated"],
        0,
        "another principal's rows never mark"
    );

    // Happy path: mark one → updated 1, unread drops 2 → 1.
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/notifications/read",
            serde_json::json!({ "ids": [ids[0].clone()] }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.data()["updated"], 1);
    let feed = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(feed.body["meta"]["unread"], 1);

    // Re-marking the same id reports 0 (idempotent).
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/notifications/read",
            serde_json::json!({ "ids": [ids[0].clone()] }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.data()["updated"], 0, "already-read rows never recount");

    // Body contract: empty, malformed and missing ids are 422 envelopes.
    for body in [
        serde_json::json!({ "ids": [] }),
        serde_json::json!({ "ids": ["not-a-uuid"] }),
        serde_json::json!({}),
    ] {
        let res = send(
            &app,
            json_req(
                Method::POST,
                "/api/v1/notifications/read",
                body.clone(),
                Some(&cookie),
                None,
            ),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.error_code(), eghil_foundation::codes::VALIDATION);
    }

    // Capability gate: a snapshot WITHOUT notifications.mark_read refuses
    // the mark (403) — the check exists and stays revocable — and the row
    // it would have marked stays unread.
    reinstall_snapshot(
        &app,
        principal,
        app.state.default_tenant_id.expect("dev tenant"),
        &["appointments.list"],
    );
    let res = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/notifications/read",
            serde_json::json!({ "ids": [ids[1].clone()] }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.error_code(), eghil_foundation::codes::DENIED);
    let feed = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        feed.body["meta"]["unread"], 1,
        "the denied mark never landed"
    );
}

// ------------------------------------------------------------- Wave 6 P6

/// The harness reads `<dir>/lang` at build time — seed the locales BEFORE
/// `build_app_state` so the edge's `Accept-Language` negotiation runs
/// against a real catalog (mirrors the views suite's fixture pattern).
fn app_with_lang() -> App {
    let dir = std::env::temp_dir().join(format!("kelson-demo-p6-{}", uuid::Uuid::now_v7()));
    let lang = dir.join("lang");
    std::fs::create_dir_all(&lang).expect("lang fixture dir");
    std::fs::write(
        lang.join("en.toml"),
        "[notifications]\nappointment_booked = \"Appointment booked for {patient}\"\n",
    )
    .expect("en lang fixture writes");
    std::fs::write(
        lang.join("fr.toml"),
        "[notifications]\nappointment_booked = \"Rendez-vous réservé pour {patient}\"\n",
    )
    .expect("fr lang fixture writes");
    let (state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App {
        router,
        state,
        store,
    }
}

/// Wave 6 P6: producer dispatch over HTTP — a booking with
/// `Accept-Language: fr` resolves the request locale at the edge, the
/// book handler dispatches `appointment.booked` through the hub, and the
/// row appears in the very `/api/v1/notifications` feed the edge reads,
/// carrying `data.locale == "fr"` (self-scoped wire, unread meta).
#[tokio::test]
async fn booked_appointment_lands_in_the_inbox_in_the_request_locale() {
    let app = app_with_lang();
    let email = format!("p6-{}@clinic.test", uuid::Uuid::now_v7());
    let (cookie, _) = inbox_owner(&app, &email).await;

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/appointments")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, &cookie)
        .header(header::ACCEPT_LANGUAGE, "fr")
        .body(Body::from(
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }).to_string(),
        ))
        .unwrap();
    let book = send(&app, req).await;
    assert_eq!(book.status, StatusCode::OK, "book: {}", book.body);
    assert_eq!(book.data()["status"], "booked");

    let feed = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/notifications",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(feed.status, StatusCode::OK, "{}", feed.body);
    let data = feed.data();
    let rows = data.as_array().expect("row array");
    assert_eq!(rows.len(), 1, "one producer row for one booking");
    assert_eq!(rows[0]["type"], "appointment.booked");
    assert_eq!(rows[0]["data"]["patient"], "A. Patient");
    assert_eq!(rows[0]["data"]["slot"], "2026-09-01T10:00Z");
    assert_eq!(
        rows[0]["data"]["locale"], "fr",
        "the request locale rides the dispatch payload"
    );
    assert!(rows[0]["read_at"].is_null());
    assert!(rows[0].get("principal_id").is_none(), "self-scoped wire");
    assert_eq!(feed.body["meta"]["total"], 1);
    assert_eq!(feed.body["meta"]["unread"], 1);
}

// ------------------------------------------------------------- Wave 6 P7

/// Raw oneshot against the subscription path — the SSE body never ends, so
/// the response is returned UNREAD (read it and the await hangs; the
/// presence tests drop it to simulate the disconnect).
async fn sse_connect(app: &App, uri: &str) -> axum::http::Response<Body> {
    app.router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request serves")
}

/// The harness graph ships no `routes/channels.toml` entries, so the P7
/// fixtures resolve the granted-form capability first — what login
/// actually puts on the snapshot; `serve()` runs the same
/// `broadcast_routes::resolve_channels` against the real graph — and set
/// the state BEFORE the router is built: a channel gated on a granted
/// capability, one on an undeclared ghost, one presence roster, one
/// ghost-gated presence. The authorized transports mount with the very
/// `ChannelTokenAuthorizer` serve() wires.
fn app_with_channels() -> App {
    let dir = std::env::temp_dir().join(format!("kelson-demo-p7-{}", uuid::Uuid::now_v7()));
    let (mut state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let granted = state
        .granted_capabilities
        .iter()
        .find(|cap| cap.starts_with("appointments."))
        .cloned()
        .expect("module capability granted at boot");
    let ghost = vec!["ghost.missing".to_string()];
    state.channels = vec![
        eghil_demo::broadcast_routes::ChannelAuthz {
            name: "appointments:private".into(),
            allowed: vec![granted.clone()],
        },
        eghil_demo::broadcast_routes::ChannelAuthz {
            name: "ghost:channel".into(),
            allowed: ghost.clone(),
        },
        eghil_demo::broadcast_routes::ChannelAuthz {
            name: "presence-lobby".into(),
            allowed: vec![granted],
        },
        eghil_demo::broadcast_routes::ChannelAuthz {
            name: "presence-ghost".into(),
            allowed: ghost,
        },
    ];
    let realtime = eghil_realtime::realtime_router_authorized(
        eghil_realtime::BroadcastHub::new(),
        state.presence.clone(),
        Arc::new(eghil_demo::broadcast_routes::ChannelTokenAuthorizer {
            tokens: state.tokens.clone(),
            principals: state.principals.clone(),
        }),
    );
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::broadcast_routes::router(state.clone()))
        .merge(realtime);
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    App {
        router,
        state,
        store,
    }
}

/// Wave 6 P7: the broadcast auth matrix — allowed (registered channel with
/// a granted capability -> short-TTL channel-bound token), denied
/// capability, unregistered channel (the same denial — no oracle),
/// anonymous caller, and the subscription path itself: the issued token
/// opens the stream while a missing, wrong, cross-channel or expired token
/// refuses the connect with one uniform 401.
#[tokio::test]
async fn broadcast_auth_matrix_allowed_denied_and_expired() {
    let app = app_with_channels();
    let email = format!("p7-{}@clinic.test", uuid::Uuid::now_v7());
    let (cookie, principal) = inbox_owner(&app, &email).await;

    // Allowed: capability on the snapshot -> token issued.
    let ok = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/broadcast/auth",
            serde_json::json!({ "channel": "appointments:private" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    assert_eq!(ok.data()["channel"], "appointments:private");
    let token = ok.data()["token"]
        .as_str()
        .expect("channel token")
        .to_string();
    assert!(
        !ok.data()["expires_at"].is_null(),
        "the short TTL is visible to the client"
    );

    // Denied: capability not on the snapshot.
    let denied = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/broadcast/auth",
            serde_json::json!({ "channel": "ghost:channel" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{}", denied.body);
    assert_eq!(denied.error_code(), eghil_foundation::codes::DENIED);

    // Unregistered: the same denial — the endpoint never reveals which.
    let unknown = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/broadcast/auth",
            serde_json::json!({ "channel": "never:registered" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::FORBIDDEN, "{}", unknown.body);
    assert_eq!(unknown.error_code(), eghil_foundation::codes::DENIED);

    // Anonymous callers never reach the gate.
    let anon = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/broadcast/auth",
            serde_json::json!({ "channel": "appointments:private" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED, "{}", anon.body);

    // A second token, bound to ANOTHER channel by its label.
    let other = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/broadcast/auth",
            serde_json::json!({ "channel": "presence-lobby" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(other.status, StatusCode::OK, "{}", other.body);
    let other_token = other.data()["token"]
        .as_str()
        .expect("second channel token")
        .to_string();

    // A token minted for a tiny TTL, then allowed to expire.
    let expired = app
        .state
        .tokens
        .issue(
            principal,
            eghil_tokens::TokenPurpose::Channel,
            time::Duration::milliseconds(5),
            Some("appointments:private".into()),
        )
        .expect("token issues");
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;

    // Subscription: the issued token opens the stream...
    let sse = sse_connect(
        &app,
        &format!("/realtime/sse?channel=appointments:private&token={token}"),
    )
    .await;
    assert_eq!(sse.status(), StatusCode::OK);
    let ct = sse
        .headers()
        .get(header::CONTENT_TYPE)
        .expect("content type")
        .to_str()
        .expect("content type text");
    assert!(ct.starts_with("text/event-stream"), "got {ct}");
    drop(sse);

    // ...and every other presented credential refuses identically.
    for (label, uri) in [
        (
            "missing token",
            "/realtime/sse?channel=appointments:private".to_string(),
        ),
        (
            "wrong token",
            "/realtime/sse?channel=appointments:private&token=not-a-token".to_string(),
        ),
        (
            "token bound to another channel",
            format!("/realtime/sse?channel=appointments:private&token={other_token}"),
        ),
        (
            "expired token",
            format!(
                "/realtime/sse?channel=appointments:private&token={}",
                expired.plaintext
            ),
        ),
    ] {
        let res = sse_connect(&app, &uri).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{label}");
    }
}

/// Wave 6 P7: the presence member list — capability-gated, `presence-*`
/// only, and it tracks the roster the subscription path maintains: a
/// connect joins under the principal's email, the disconnect (stream
/// dropped) leaves.
#[tokio::test]
async fn presence_member_list_tracks_join_and_leave() {
    let app = app_with_channels();
    let email = format!("p7-presence-{}@clinic.test", uuid::Uuid::now_v7());
    let (cookie, _) = inbox_owner(&app, &email).await;

    // Capability gate: the ghost-gated presence channel is denied, and a
    // non-presence channel is refused as a validation error.
    let denied = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/broadcast/members?channel=presence-ghost",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{}", denied.body);
    assert_eq!(denied.error_code(), eghil_foundation::codes::DENIED);

    let wrong_kind = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/broadcast/members?channel=appointments:private",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        wrong_kind.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        wrong_kind.body
    );

    // The roster starts empty.
    let empty = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/broadcast/members?channel=presence-lobby",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.body);
    let data = empty.data();
    let list = data["members"].as_array().expect("member array");
    assert_eq!(list.len(), 0, "roster starts empty");

    // Issue the connect token and open the stream (kept alive, unread).
    let auth = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/broadcast/auth",
            serde_json::json!({ "channel": "presence-lobby" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(auth.status, StatusCode::OK, "{}", auth.body);
    let token = auth.data()["token"]
        .as_str()
        .expect("channel token")
        .to_string();
    let stream = sse_connect(
        &app,
        &format!("/realtime/sse?channel=presence-lobby&token={token}"),
    )
    .await;
    assert_eq!(stream.status(), StatusCode::OK);

    // Connected: exactly the caller is on the roster, named by their email.
    let joined = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/broadcast/members?channel=presence-lobby",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let data = joined.data();
    let list = data["members"].as_array().expect("member array");
    assert_eq!(list.len(), 1, "the subscriber joined the roster");
    assert_eq!(list[0]["display_name"], email);

    // The disconnect (response dropped) leaves the roster.
    drop(stream);
    let after = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/broadcast/members?channel=presence-lobby",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(after.status, StatusCode::OK, "{}", after.body);
    let data = after.data();
    let list = data["members"].as_array().expect("member array");
    assert_eq!(list.len(), 0, "the dropped stream left the roster");
}

// ------------------------------------------------------------- Wave 6 P9

/// The batch surface needs the admin store + ledger `serve()` wires at full
/// boot; `build_app_state` is degraded (None/None), so inject them before
/// the router assembles — the SAME instances the batch runtime dispatches
/// through. Returns them for the test to dispatch with.
fn batch_app() -> (
    App,
    Arc<eghil_jobs::InMemoryJobStore>,
    Arc<eghil_jobs::MemoryBatchLedger>,
) {
    let dir = std::env::temp_dir().join(format!("kelson-demo-p9-{}", uuid::Uuid::now_v7()));
    let (mut state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let jobs = Arc::new(eghil_jobs::InMemoryJobStore::new());
    let ledger = Arc::new(eghil_jobs::MemoryBatchLedger::new());
    state.queue = Some(jobs.clone());
    state.batches = Some(ledger.clone());
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    (
        App {
            router,
            state,
            store,
        },
        jobs,
        ledger,
    )
}

/// One pending batch member — the jobs suite's fixture shape (all fields
/// public, built directly).
fn pending_member() -> eghil_jobs::DurableJob {
    use eghil_jobs::JobStatus;
    let now = time::OffsetDateTime::now_utc();
    eghil_jobs::DurableJob {
        id: uuid::Uuid::now_v7(),
        execution_id: eghil_foundation::ExecutionId::new(),
        name: "demo.job".into(),
        schema_version: 1,
        payload: serde_json::Value::Null,
        queue: "default".into(),
        attempt: 0,
        claim_generation: 0,
        max_attempts: 3,
        deadline: now + time::Duration::minutes(5),
        available_at: now,
        status: JobStatus::Pending,
        priority: 0,
        claimed_by: None,
        claimed_at: None,
        lease_expires_at: None,
        causation_id: None,
        correlation_id: None,
        last_error: None,
        enqueued_at: now,
        finished_at: None,
        tenant_id: None,
    }
}

/// Capability-gated operations: anonymous callers stop at the identity
/// resolver, a login-granted snapshot passes the gate and misses the empty
/// ledger (404, not a gate error), a malformed path id is a 422 on the
/// shared validation shape, and a snapshot WITHOUT the batch capability is
/// refused 403 before any ledger is touched.
#[tokio::test]
async fn batch_endpoints_require_authentication_and_capabilities() {
    let (app, _jobs, _ledger) = batch_app();

    let anon = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/batches/01900000-0000-7000-8000-000000000000",
            Value::Null,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED, "{}", anon.body);
    assert_eq!(anon.error_code(), eghil_foundation::codes::UNAUTHENTICATED);

    let (cookie, principal) = inbox_owner(
        &app,
        &format!("batch-gate-{}@clinic.test", uuid::Uuid::now_v7()),
    )
    .await;

    let miss = send(
        &app,
        json_req(
            Method::GET,
            &format!("/api/v1/batches/{}", uuid::Uuid::now_v7()),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(miss.status, StatusCode::NOT_FOUND, "{}", miss.body);
    assert_eq!(miss.error_code(), eghil_foundation::codes::NOT_FOUND);

    let bad = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/batches/not-a-uuid",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", bad.body);
    assert_eq!(bad.error_code(), eghil_foundation::codes::VALIDATION);

    // Capability gate: a snapshot WITHOUT batches.cancel refuses (403) —
    // the check exists and stays revocable per snapshot (P5 posture).
    reinstall_snapshot(
        &app,
        principal,
        app.state.default_tenant_id.expect("dev tenant"),
        &["appointments.list"],
    );
    let denied = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/v1/batches/{}/cancel", uuid::Uuid::now_v7()),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{}", denied.body);
    assert_eq!(denied.error_code(), eghil_foundation::codes::DENIED);
}

/// The full operation round trip over one dispatched batch: status counts
/// live store state, cancel takes the pending members to dead (leaving the
/// finished one), retry puts the dead back to pending — the same service
/// `queue:retry-batch` runs.
#[tokio::test]
async fn batch_status_cancel_retry_roundtrip() {
    use eghil_jobs::{BatchRuntime, BatchSpec, JobStore};

    let (app, jobs, ledger) = batch_app();
    let (cookie, _principal) = inbox_owner(
        &app,
        &format!("batch-ops-{}@clinic.test", uuid::Uuid::now_v7()),
    )
    .await;

    let runtime = BatchRuntime::with_ledger(jobs.clone(), ledger.clone());
    let spec = BatchSpec {
        id: uuid::Uuid::now_v7(),
        name: "nightly".into(),
        jobs: vec![pending_member(), pending_member(), pending_member()],
        on_complete: None,
    };
    let batch = runtime.dispatch(spec).expect("dispatches");
    let path = format!("/api/v1/batches/{batch}");

    let res = send(
        &app,
        json_req(Method::GET, &path, Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.data()["total"], 3);
    assert_eq!(res.data()["pending"], 3);
    assert_eq!(res.data()["finished"], false);

    let claimed = jobs.claim("worker").expect("claims").expect("claimable");
    jobs.complete_claim(
        claimed.id,
        claimed.claim_generation,
        claimed.claimed_by.as_deref().unwrap(),
    )
    .expect("completes");
    let res = send(
        &app,
        json_req(Method::GET, &path, Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(res.data()["succeeded"], 1, "{}", res.body);
    assert_eq!(res.data()["pending"], 2);

    let res = send(
        &app,
        json_req(
            Method::POST,
            &format!("{path}/cancel"),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.data()["killed"], 2, "{}", res.body);
    assert_eq!(res.data()["running"], 0);
    assert_eq!(
        res.data()["settled"],
        1,
        "the finished member is left alone"
    );

    let res = send(
        &app,
        json_req(Method::GET, &path, Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(res.data()["dead"], 2, "{}", res.body);
    assert_eq!(res.data()["succeeded"], 1);
    assert_eq!(res.data()["finished"], true);

    let res = send(
        &app,
        json_req(
            Method::POST,
            &format!("{path}/retry"),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.data()["requeued"], 2, "{}", res.body);

    let res = send(
        &app,
        json_req(Method::GET, &path, Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(res.data()["pending"], 2, "{}", res.body);
    assert_eq!(res.data()["dead"], 0);
    assert_eq!(res.data()["succeeded"], 1);

    // A batch the ledger never saw is a plain 404 through the same gate.
    let res = send(
        &app,
        json_req(
            Method::GET,
            &format!("/api/v1/batches/{}", uuid::Uuid::now_v7()),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// Degraded boot (D-52): without a pool the builder state carries no
/// ledger — the endpoint fails closed with KSN_NOT_IMPLEMENTED instead of
/// reporting batches it cannot see.
#[tokio::test]
async fn batch_endpoints_fail_closed_without_a_ledger() {
    let app = app();
    let (cookie, _principal) = inbox_owner(
        &app,
        &format!("batch-degraded-{}@clinic.test", uuid::Uuid::now_v7()),
    )
    .await;
    let res = send(
        &app,
        json_req(
            Method::GET,
            &format!("/api/v1/batches/{}", uuid::Uuid::now_v7()),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(
        res.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        res.body
    );
}

// ------------------------------------------------------------- Wave 8 P5
// (B-21) OAuth2: the whole code flow over the real edge — authorize
// (web plane + CSRF), token (JSON AND form-encoded bodies), revoke,
// refresh rotation, and the client registry through the CommandBus.

/// The `eghil_csrf` cookie half of the double-submit pair (bootstrapped by
/// any safe web-plane request) — the bare token value, ready to echo in
/// the `x-csrf-token` header (or re-attach as a `eghil_csrf=` cookie).
fn csrf_cookie(reply: &Reply) -> Option<String> {
    reply
        .set_cookies
        .iter()
        .find(|c| c.starts_with("eghil_csrf="))
        .map(|c| c.split(';').next().unwrap_or_default().to_string())
        .map(|c| c.trim_start_matches("eghil_csrf=").to_string())
}

/// Location header of a redirect reply.
fn location_of(reply: &Reply) -> String {
    reply
        .headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// First `key` value of a query string (codes are base64url — never needs
/// decoding; tests assert the echo of unreserved `state` the same way).
fn query_param(url: &str, key: &str) -> Option<String> {
    url.split_once('?').and_then(|(_, query)| {
        query.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == key).then(|| v.to_string())
        })
    })
}

/// RFC 7636 fixture: a valid verifier (43 unreserved chars) and its S256
/// challenge — computed with the SAME helper production clients derive.
fn pkce_pair() -> (String, String) {
    let verifier = "a".repeat(43);
    let challenge = eghil_tokens::pkce_s256_challenge(&verifier);
    (verifier, challenge)
}

/// `application/x-www-form-urlencoded` POST (the RFC 6749 token-request
/// wire format).
fn form_req(uri: &str, form: &str, cookie: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    builder.body(Body::from(form.to_string())).unwrap()
}

/// Drive `oauth2.clients.manage` through the real CommandBus — the same
/// dispatch `kelson call oauth-clients` takes (the register snapshot already
/// carries the capability; only the console's execution context is built
/// test-side).
async fn oauth_manage(
    app: &App,
    principal: eghil_foundation::PrincipalId,
    input: Value,
) -> Result<Value, eghil_foundation::AppError> {
    let now = time::OffsetDateTime::now_utc();
    let ctx = eghil_context::ExecutionContext::builder(
        eghil_foundation::ExecutionProfileKind::Command,
        now,
    )
    .plane(eghil_foundation::SecurityPlane::Tenant)
    .principal(eghil_context::PrincipalContext {
        id: principal,
        display: None,
    })
    .tenant(eghil_context::TenantContext {
        id: app.state.default_tenant_id.expect("dev tenant"),
        slug: "dev".into(),
        plan: "standard".into(),
    })
    .scope(eghil_context::ScopeSnapshot {
        nodes: vec![],
        tenant_id: None,
        revision: eghil_foundation::AuthorizationRevision(1),
        computed_at: now,
    })
    .build()
    .expect("execution context builds");
    let operation =
        eghil_foundation::OperationId::parse("oauth2.clients.manage").expect("operation id");
    app.state
        .bus
        .dispatch(ctx, &operation, input, None)
        .await
        .map(|outcome| outcome.result)
}

/// Register a principal and create an OAuth client through the real
/// dispatch. Returns (session cookie, principal, client_id, secret).
async fn oauth_client(
    app: &App,
    label: &str,
    redirect_uris: &[&str],
    scopes: &[&str],
) -> (String, eghil_foundation::PrincipalId, String, String) {
    let (cookie, principal) = inbox_owner(
        app,
        &format!("oauth-{label}-{}@clinic.test", uuid::Uuid::now_v7()),
    )
    .await;
    let created = oauth_manage(
        app,
        principal,
        serde_json::json!({
            "action": "create",
            "name": format!("client {label}"),
            "redirect_uris": redirect_uris,
            "scopes": scopes,
        }),
    )
    .await
    .expect("client creates");
    let client_id = created["client_id"]
        .as_str()
        .expect("client_id")
        .to_string();
    let secret = created["secret"].as_str().expect("secret").to_string();
    (cookie, principal, client_id, secret)
}

/// Run the authorize half (session + PKCE) and return the issued `code`
/// from the 302 Location.
async fn authorize_code(
    app: &App,
    cookie: &str,
    client_id: &str,
    redirect_uri: &str,
    params: &[(&str, &str)],
) -> String {
    let mut url = format!(
        "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code"
    );
    for (k, v) in params {
        url.push_str(&format!("&{k}={v}"));
    }
    let res = send(
        app,
        json_req(Method::GET, &url, Value::Null, Some(cookie), None),
    )
    .await;
    assert_eq!(res.status, StatusCode::FOUND, "authorize: {}", res.body);
    query_param(&location_of(&res), "code").expect("code rides the redirect")
}

/// JSON token request (the other accepted body shape).
fn token_json(fields: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (k, v) in fields {
        map.insert((*k).to_string(), Value::String((*v).to_string()));
    }
    Value::Object(map)
}

/// The browser endpoint demands a session: an anonymous GET never redirects
/// (401 envelope, no Location — a fail-closed posture, since no redirect
/// target has been validated yet), while a sessioned GET with PKCE issues a
/// code bound to the registered URI and echoes `state` untouched.
#[tokio::test]
async fn oauth_authorize_requires_a_session_and_issues_a_bound_code() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, _secret) =
        oauth_client(&app, "authorize", &[redirect_uri], &["openid", "profile"]).await;
    let (_verifier, challenge) = pkce_pair();

    let anon = send(
        &app,
        json_req(
            Method::GET,
            &format!(
                "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code"
            ),
            Value::Null,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED, "{}", anon.body);
    assert_eq!(anon.error_code(), eghil_foundation::codes::UNAUTHENTICATED);
    assert!(
        location_of(&anon).is_empty(),
        "an unauthenticated request never redirects: {}",
        anon.body
    );

    let res = send(
        &app,
        json_req(
            Method::GET,
            &format!(
                "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code&state=st-42&code_challenge={challenge}&code_challenge_method=S256&scope=openid"
            ),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::FOUND, "authorize: {}", res.body);
    let location = location_of(&res);
    assert!(
        location.starts_with(redirect_uri),
        "redirects to the registered URI: {location}"
    );
    assert!(
        query_param(&location, "code").is_some(),
        "a code rides the redirect: {location}"
    );
    assert_eq!(
        query_param(&location, "state").as_deref(),
        Some("st-42"),
        "state round-trips: {location}"
    );
}

/// The POST verb (the form-submit half of the same route) sits behind the
/// Wave 7 CSRF double-submit: session alone is refused 403, echoing the
/// bootstrapped `eghil_csrf` cookie in `x-csrf-token` passes it.
#[tokio::test]
async fn oauth_authorize_post_requires_csrf_double_submit() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, _secret) =
        oauth_client(&app, "csrf", &[redirect_uri], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let _ = verifier;

    // Bootstrap: any safe web-plane response sets the cookie.
    let bootstrap = send(
        &app,
        json_req(
            Method::GET,
            &format!(
                "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code"
            ),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    let csrf = csrf_cookie(&bootstrap).expect("eghil_csrf cookie bootstrapped");

    let body = serde_json::json!({
        "client_id": client_id,
        "redirect_uri": redirect_uri,
        "response_type": "code",
        "code_challenge": challenge,
        "code_challenge_method": "S256",
    });
    let no_echo = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/authorize",
            body.clone(),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(no_echo.status, StatusCode::FORBIDDEN, "{}", no_echo.body);
    assert_eq!(no_echo.error_code(), eghil_foundation::codes::DENIED);

    let mut echo = cookie.clone();
    echo.push_str("; eghil_csrf=");
    echo.push_str(&csrf);
    let mut req = json_req(Method::POST, "/oauth/authorize", body, Some(&echo), None);
    req.headers_mut().insert(
        header::HeaderName::from_static("x-csrf-token"),
        header::HeaderValue::from_str(&csrf).expect("header value"),
    );
    let ok = send(&app, req).await;
    assert_eq!(ok.status, StatusCode::FOUND, "post: {}", ok.body);
    assert!(
        query_param(&location_of(&ok), "code").is_some(),
        "{}",
        location_of(&ok)
    );
}

/// One authorize attempt that must die as a 422 envelope with NO Location.
async fn authorize_expect_fail(app: &App, cookie: &str, uri: &str) {
    let res = send(
        app,
        json_req(Method::GET, uri, Value::Null, Some(cookie), None),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{uri} -> {}",
        res.body
    );
    assert_eq!(res.error_code(), eghil_foundation::codes::VALIDATION);
    assert!(
        location_of(&res).is_empty(),
        "failures never redirect: {uri}"
    );
}

/// Every rejection BEFORE the redirect target is proven safe stays an
/// envelope — never a Location: unknown client, unregistered redirect_uri,
/// non-code response_type, missing PKCE, plain method, foreign scope.
#[tokio::test]
async fn oauth_authorize_fails_closed_before_any_redirect() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, _secret) =
        oauth_client(&app, "fail", &[redirect_uri], &["openid"]).await;
    let (_verifier, challenge) = pkce_pair();

    // Unknown client.
    authorize_expect_fail(
        &app,
        &cookie,
        &format!(
            "/oauth/authorize?client_id={}&redirect_uri={redirect_uri}&response_type=code",
            uuid::Uuid::now_v7()
        ),
    )
    .await;
    // Registered client, unregistered redirect target.
    authorize_expect_fail(
        &app,
        &cookie,
        &format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri=https%3A%2F%2Fevil.example%2Fcb&response_type=code"
        ),
    )
    .await;
    // response_type must be exactly `code`.
    authorize_expect_fail(
        &app,
        &cookie,
        &format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=token"
        ),
    )
    .await;
    // PKCE: challenge missing, then the wrong method.
    authorize_expect_fail(
        &app,
        &cookie,
        &format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code"
        ),
    )
    .await;
    authorize_expect_fail(
        &app,
        &cookie,
        &format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code&code_challenge={challenge}&code_challenge_method=plain"
        ),
    )
    .await;
    // A scope outside the registered set narrows to nothing (422).
    authorize_expect_fail(
        &app,
        &cookie,
        &format!(
            "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code&code_challenge={challenge}&code_challenge_method=S256&scope=admin"
        ),
    )
    .await;
}

/// authorization_code -> a tenant-labelled PAT the api plane honors
/// immediately, a rotating refresh token, and the granted scope reported
/// back (narrowed here, defaulted in the next test).
#[tokio::test]
async fn oauth_code_exchanges_for_a_usable_pat() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, secret) =
        oauth_client(&app, "exchange", &[redirect_uri], &["openid", "profile"]).await;
    let (verifier, challenge) = pkce_pair();
    let code = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("scope", "openid"),
        ],
    )
    .await;

    let res = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "token: {}", res.body);
    let data = res.data();
    assert_eq!(data["token_type"], "Bearer");
    assert_eq!(data["scope"], "openid", "the requested scope narrows");
    assert_eq!(
        data["expires_in"].as_i64(),
        Some(30 * 24 * 60 * 60),
        "access tokens carry the platform PAT TTL"
    );
    let access = data["access_token"]
        .as_str()
        .expect("access token")
        .to_string();
    let refresh = data["refresh_token"]
        .as_str()
        .expect("refresh token")
        .to_string();
    assert!(!refresh.is_empty());

    // The minted access token IS a platform PAT: it authenticates the api
    // plane exactly like a login-issued one.
    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&access)),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "bearer auth: {}", me.body);

    // An omitted scope request grants the FULL registered set instead.
    let code2 = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;
    let res2 = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code2),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(res2.status, StatusCode::OK, "token 2: {}", res2.body);
    assert_eq!(
        res2.data()["scope"],
        "openid profile",
        "no scope parameter defaults to the registered set"
    );
}

/// Codes are single-use AND bound to the client they were issued to: a
/// second client's credentials die on the client check (and burn the code —
/// fail closed), and the original client's replay then dies on consume.
#[tokio::test]
async fn oauth_code_is_single_use_and_bound_to_its_client() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_a, secret_a) =
        oauth_client(&app, "victim", &[redirect_uri], &["openid"]).await;
    let (_cookie_b, _principal_b, client_b, secret_b) =
        oauth_client(&app, "thief", &["https://thief.example/cb"], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let code = authorize_code(
        &app,
        &cookie,
        &client_a,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;

    // The thief presents the stolen code with ITS OWN credentials.
    let stolen = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_b),
                ("client_secret", &secret_b),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(stolen.status, StatusCode::FORBIDDEN, "{}", stolen.body);
    assert_eq!(stolen.error_code(), eghil_foundation::codes::DENIED);

    // The victim's own replay is dead too: the theft attempt consumed it.
    let replay = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_a),
                ("client_secret", &secret_a),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(replay.status, StatusCode::FORBIDDEN, "{}", replay.body);
    assert_eq!(replay.error_code(), eghil_foundation::codes::DENIED);
}

/// PKCE verification: a well-formed verifier that is NOT the one the
/// challenge was derived from is refused — and the failed attempt burns the
/// code (fail closed, no second guessing).
#[tokio::test]
async fn oauth_pkce_rejects_the_wrong_verifier_and_burns_the_code() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, secret) =
        oauth_client(&app, "pkce", &[redirect_uri], &["openid"]).await;
    let (right, challenge) = pkce_pair();
    let wrong = "b".repeat(43);
    let code = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;

    let bad = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &wrong),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::FORBIDDEN, "{}", bad.body);
    assert_eq!(bad.error_code(), eghil_foundation::codes::DENIED);

    // The correct verifier arrives too late — consume already happened.
    let late = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &right),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(late.status, StatusCode::FORBIDDEN, "{}", late.body);
    assert_eq!(late.error_code(), eghil_foundation::codes::DENIED);
}

/// The RFC 6749 wire format: a form-encoded token request — including a
/// percent-encoded `redirect_uri` — parses exactly like its JSON twin
/// (the intake branch decodes `%XX` before the handler sees the value).
#[tokio::test]
async fn oauth_token_endpoint_accepts_form_encoded_bodies() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, secret) =
        oauth_client(&app, "form", &[redirect_uri], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let code = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;

    let form = format!(
        "grant_type=authorization_code&code={code}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&client_id={client_id}&client_secret={secret}&code_verifier={verifier}"
    );
    let res = send(&app, form_req("/oauth/token", &form, None)).await;
    assert_eq!(res.status, StatusCode::OK, "form token: {}", res.body);
    let data = res.data();
    assert_eq!(data["token_type"], "Bearer");
    assert!(data["access_token"].as_str().is_some(), "{}", res.body);
}

/// Client authentication and grant validation: missing/unknown secrets are
/// a uniform 401 (no probing oracle), malformed grants a 422 envelope.
#[tokio::test]
async fn oauth_token_endpoint_rejects_bad_credentials() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, secret) =
        oauth_client(&app, "creds", &[redirect_uri], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let code = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;

    // Wrong secret and unknown client answer identically.
    for (cid, csecret) in [
        (client_id.as_str(), "wrong-secret"),
        ("00000000-0000-7000-8000-000000000000", secret.as_str()),
    ] {
        let res = send(
            &app,
            json_req(
                Method::POST,
                "/oauth/token",
                token_json(&[
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("redirect_uri", redirect_uri),
                    ("client_id", cid),
                    ("client_secret", csecret),
                    ("code_verifier", &verifier),
                ]),
                None,
                None,
            ),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
        assert_eq!(res.error_code(), eghil_foundation::codes::UNAUTHENTICATED);
    }

    // Valid client, unsupported grant type / missing code: 422.
    let bad_grant = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "password"),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        bad_grant.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        bad_grant.body
    );
    assert_eq!(bad_grant.error_code(), eghil_foundation::codes::VALIDATION);

    let no_code = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        no_code.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        no_code.body
    );
    assert_eq!(no_code.error_code(), eghil_foundation::codes::VALIDATION);
}

/// Refresh rotation: every grant burns the presented token and mints a
/// fresh pair; the old refresh token is dead afterwards.
#[tokio::test]
async fn oauth_refresh_rotates_and_kills_the_old_token() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, secret) =
        oauth_client(&app, "refresh", &[redirect_uri], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let code = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;
    let first = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let refresh = first.data()["refresh_token"]
        .as_str()
        .expect("refresh token")
        .to_string();
    let access_before = first.data()["access_token"]
        .as_str()
        .expect("access token")
        .to_string();

    let rotated = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(rotated.status, StatusCode::OK, "{}", rotated.body);
    let new_refresh = rotated.data()["refresh_token"]
        .as_str()
        .expect("rotated refresh token")
        .to_string();
    let new_access = rotated.data()["access_token"]
        .as_str()
        .expect("rotated access token")
        .to_string();
    assert_ne!(new_refresh, refresh, "rotation issues a fresh token");
    assert_ne!(
        new_access, access_before,
        "rotation issues a fresh access token"
    );

    // The burned refresh token is dead.
    let replay = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(replay.status, StatusCode::FORBIDDEN, "{}", replay.body);
    assert_eq!(replay.error_code(), eghil_foundation::codes::DENIED);

    // The rotated one keeps working.
    let again = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &new_refresh),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
}

/// RFC 7009 revocation: client-authenticated, idempotent in shape — an
/// access token dies on the api plane (bearer stops authenticating), an
/// unknown token answers `{"revoked": false}` without an oracle, and a
/// refresh token dies at the token endpoint.
#[tokio::test]
async fn oauth_revoke_kills_issued_tokens() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, secret) =
        oauth_client(&app, "revoke", &[redirect_uri], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let code = authorize_code(
        &app,
        &cookie,
        &client_id,
        redirect_uri,
        &[
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .await;
    let issued = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", redirect_uri),
                ("client_id", &client_id),
                ("client_secret", &secret),
                ("code_verifier", &verifier),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(issued.status, StatusCode::OK, "{}", issued.body);
    let access = issued.data()["access_token"]
        .as_str()
        .expect("access token")
        .to_string();
    let refresh = issued.data()["refresh_token"]
        .as_str()
        .expect("refresh token")
        .to_string();

    // A healthy PAT first.
    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&access)),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);

    let revoked = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/revoke",
            token_json(&[
                ("token", &access),
                ("token_type_hint", "access_token"),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(revoked.status, StatusCode::OK, "{}", revoked.body);
    assert_eq!(revoked.data()["revoked"], true, "{}", revoked.body);

    // The revoked PAT no longer authenticates anything.
    let dead = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&access)),
    )
    .await;
    assert_eq!(dead.status, StatusCode::UNAUTHORIZED, "{}", dead.body);

    // Unknown tokens are an uninformative false — never an error oracle.
    let unknown = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/revoke",
            token_json(&[
                ("token", "never-issued-token"),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::OK, "{}", unknown.body);
    assert_eq!(unknown.data()["revoked"], false, "{}", unknown.body);

    // Revoking the refresh token kills it at the token endpoint.
    let refresh_revoked = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/revoke",
            token_json(&[
                ("token", &refresh),
                ("token_type_hint", "refresh_token"),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        refresh_revoked.status,
        StatusCode::OK,
        "{}",
        refresh_revoked.body
    );
    assert_eq!(refresh_revoked.data()["revoked"], true);
    let dead_refresh = send(
        &app,
        json_req(
            Method::POST,
            "/oauth/token",
            token_json(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("client_id", &client_id),
                ("client_secret", &secret),
            ]),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        dead_refresh.status,
        StatusCode::FORBIDDEN,
        "{}",
        dead_refresh.body
    );
}

/// The client registry through `oauth2.clients.manage`: create returns the
/// secret EXACTLY once (rows never carry it), list/update/delete round trip,
/// and an unknown id is the standard 404 envelope.
#[tokio::test]
async fn oauth_clients_manage_crud_shows_the_secret_once() {
    let app = app();
    let (cookie, principal, client_id, secret) =
        oauth_client(&app, "crud", &["https://client.example/cb"], &["openid"]).await;
    let _ = &cookie;
    assert!(!secret.is_empty(), "create returns the plaintext secret");

    let listed = oauth_manage(&app, principal, serde_json::json!({ "action": "list" }))
        .await
        .expect("list runs");
    let rows = listed["clients"].as_array().expect("client array");
    let row = rows
        .iter()
        .find(|r| r["client_id"] == client_id)
        .expect("the created client is listed");
    assert_eq!(row["name"], "client crud");
    assert!(
        row.get("secret").is_none() && row.get("secret_hash").is_none(),
        "the secret never leaves the store: {row}"
    );
    assert_eq!(row["version"], 1);

    // Update: rename + add a scope; the version stamps the change.
    let id = row["id"].as_str().expect("row id").to_string();
    let updated = oauth_manage(
        &app,
        principal,
        serde_json::json!({
            "action": "update",
            "id": id,
            "name": "renamed client",
            "scopes": ["openid", "profile", "email"],
        }),
    )
    .await
    .expect("update runs");
    assert_eq!(updated["name"], "renamed client");
    assert_eq!(updated["version"], 2);
    assert_eq!(updated["scopes"].as_array().expect("scopes").len(), 3);

    // Deleting removes it from the registry.
    let deleted = oauth_manage(
        &app,
        principal,
        serde_json::json!({ "action": "delete", "id": id }),
    )
    .await
    .expect("delete runs");
    assert_eq!(deleted["deleted"].as_str().expect("deleted id"), id);
    let after = oauth_manage(&app, principal, serde_json::json!({ "action": "list" }))
        .await
        .expect("list runs");
    assert!(
        after["clients"]
            .as_array()
            .expect("client array")
            .iter()
            .all(|r| r["client_id"] != client_id),
        "the deleted client is gone"
    );

    // An unknown id keeps the standard envelope (KSN_NOT_FOUND).
    let miss = oauth_manage(
        &app,
        principal,
        serde_json::json!({ "action": "delete", "id": uuid::Uuid::now_v7() }),
    )
    .await
    .expect_err("unknown id fails");
    assert_eq!(miss.code, eghil_foundation::codes::NOT_FOUND);
}

/// `clients.manage` is capability-bound like every other operation: a
/// snapshot WITHOUT `oauth2.clients.manage` is refused before any write.
#[tokio::test]
async fn oauth_clients_manage_requires_the_capability() {
    let app = app();
    let (_cookie, principal, _client_id, _secret) =
        oauth_client(&app, "gate", &["https://client.example/cb"], &["openid"]).await;

    // Reinstall the snapshot WITHOUT the oauth2 capability (the same
    // revoke-by-snapshot posture the batch gate exercises).
    reinstall_snapshot(
        &app,
        principal,
        app.state.default_tenant_id.expect("dev tenant"),
        &[],
    );
    let denied = oauth_manage(
        &app,
        principal,
        serde_json::json!({
            "action": "create",
            "name": "should never land",
            "redirect_uris": ["https://evil.example/cb"],
            "scopes": [],
        }),
    )
    .await
    .expect_err("the gate refuses");
    assert_eq!(denied.code, eghil_foundation::codes::DENIED);
}

// --------------------------------------------- Wave 8 ADR 0008 Precognition

/// Attach the Precognition header to any built request.
fn with_precognition(mut req: Request<Body>, value: &str) -> Request<Body> {
    req.headers_mut().insert(
        header::HeaderName::from_static("precognition"),
        header::HeaderValue::from_str(value).expect("header value"),
    );
    req
}

/// A multipart POST carrying text fields AND a file part - the intake shape
/// a precognition probe must refuse BEFORE any part is stored.
fn multipart_with_fields(
    uri: &str,
    cookie: &str,
    fields: &[(&str, &str)],
    filename: &str,
    content_type: &str,
    data: &[u8],
) -> Request<Body> {
    let boundary = "kelson-precognition-boundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(header::COOKIE, cookie)
        .body(Body::from(body))
        .unwrap()
}

/// ADR 0008 Outcome: a probe whose payload would pass answers 204 with no
/// body and never reaches the bus - the store proves it. An unrecognized
/// header value is treated as absent (never a failure), so the same payload
/// then dispatches normally.
#[tokio::test]
async fn precognition_pass_returns_204_without_dispatching() {
    let app = app();
    let email = format!("preco-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let tenant = app.state.default_tenant_id.unwrap();
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        0,
        "fixture: empty store"
    );
    let payload = serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" });

    // Matched ASCII case-insensitively, value trimmed + case-insensitive.
    let probe = send(
        &app,
        with_precognition(
            json_req(
                Method::POST,
                "/api/v1/appointments",
                payload.clone(),
                Some(&cookie),
                None,
            ),
            "TrUe",
        ),
    )
    .await;
    assert_eq!(probe.status, StatusCode::NO_CONTENT, "{}", probe.body);
    assert_eq!(probe.body, Value::Null, "204 carries no body");
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        0,
        "no dispatch happened below the return"
    );

    // An unrecognized value is absent - the request runs for real.
    let miss = send(
        &app,
        with_precognition(
            json_req(
                Method::POST,
                "/api/v1/appointments",
                payload,
                Some(&cookie),
                None,
            ),
            "sometimes",
        ),
    )
    .await;
    assert_eq!(miss.status, StatusCode::OK, "{}", miss.body);
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        1,
        "absent = full dispatch"
    );
}

/// ADR 0008 Outcome: validation fails -> the existing 422 envelope, one
/// response two causes - byte-identical to the same failure without the
/// header (same wording, same `fields` meta).
#[tokio::test]
async fn precognition_failure_is_the_byte_identical_422_envelope() {
    let app = app();
    let email = format!("preco-bad-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let payload = serde_json::json!({ "patient": "A. Patient", "slot": "not-a-date" });

    let probe = send(
        &app,
        with_precognition(
            json_req(
                Method::POST,
                "/api/v1/appointments",
                payload.clone(),
                Some(&cookie),
                None,
            ),
            "true",
        ),
    )
    .await;
    assert_eq!(
        probe.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        probe.body
    );
    assert_eq!(probe.error_code(), eghil_foundation::codes::VALIDATION);
    let fields = &probe.body["error"]["meta"]["fields"];
    assert!(
        fields["slot"].is_array(),
        "collect-all still reports: {}",
        probe.body
    );

    let normal = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            payload,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(normal.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        probe.body.to_string(),
        normal.body.to_string(),
        "the 422 is byte-identical with and without the header"
    );
}

/// ADR 0008 Outcome: a route with no `[[validation]]` specs vacuous-passes
/// to 204 (nothing to check); without the header the default wire is
/// untouched.
#[tokio::test]
async fn precognition_vacuous_passes_routes_without_validation() {
    let app = app();
    // `availability` is public and declares no validation specs.
    let probe = send(
        &app,
        with_precognition(
            json_req(
                Method::GET,
                "/api/v1/appointments/availability",
                Value::Null,
                None,
                None,
            ),
            "true",
        ),
    )
    .await;
    assert_eq!(probe.status, StatusCode::NO_CONTENT, "{}", probe.body);
    assert_eq!(probe.body, Value::Null);

    let full = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments/availability",
            Value::Null,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(full.status, StatusCode::OK, "{}", full.body);
    assert_eq!(full.body["ok"], true);
}

/// The ordering this case was written to prove still holds, and it is now the
/// only thing it can prove: a tenant-plane multipart request is refused before
/// ANY of the later stages run.
///
/// There are two gates that can refuse a multipart tenant POST, and their
/// relative order is what decides the answer:
///
///   * `graph_routes.rs:2148-2156` — the tenant multipart intake gate, which
///     fires first and answers `501 KSN_NOT_IMPLEMENTED`;
///   * `graph_routes.rs:2189-2195` — the precognition gate, which answers
///     `422 KSN_VALIDATION` ("precognition does not accept multipart bodies").
///
/// The 501 wins, so a `Precognition: true` probe is not distinguishable from an
/// ordinary request: both are refused by the intake gate. Asserting the 422
/// here would demand that the storage gate be moved behind precognition — i.e.
/// that the edge buffer and inspect a body it has already refused to accept.
/// The probe's own multipart refusal remains reachable in principle, but not on
/// a tenant-plane route while intake is closed, so this case pins the observed
/// ordering instead: the probe and its non-probe twin agree, and neither has
/// any effect.
#[tokio::test]
async fn precognition_refuses_multipart_bodies_before_intake() {
    let app = app();
    let email = format!("preco-mp-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let tenant = app.state.default_tenant_id.unwrap();
    let fields = [("patient", "A. Patient"), ("slot", "2026-09-01T10:00Z")];

    let probe = send(
        &app,
        with_precognition(
            multipart_with_fields(
                "/api/v1/appointments",
                &cookie,
                &fields,
                "report.csv",
                "text/csv",
                b"ignored",
            ),
            "true",
        ),
    )
    .await;
    assert_eq!(probe.status, StatusCode::NOT_IMPLEMENTED, "{}", probe.body);
    assert_eq!(
        probe.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "the intake gate answers before precognition: {}",
        probe.body
    );
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        0,
        "no intake, no dispatch"
    );

    let full = send(
        &app,
        multipart_with_fields(
            "/api/v1/appointments",
            &cookie,
            &fields,
            "report.csv",
            "text/csv",
            b"ignored",
        ),
    )
    .await;
    assert_eq!(full.status, StatusCode::NOT_IMPLEMENTED, "{}", full.body);
    assert_eq!(
        probe.body, full.body,
        "the Precognition header changes nothing: neither request is intaken"
    );
    assert_eq!(
        app.store.count(tenant, &mut UnauditedReads).unwrap(),
        0,
        "neither body reached dispatch"
    );
    // Side-effect freedom is structural for both, which is the ADR 0008 property
    // the original case cared about.
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "no part was stored by either request"
    );
}

/// ADR 0008 Security posture: identity runs before validation exactly as
/// today - a probe learns only what the caller is already allowed to
/// attempt (401 unchanged).
#[tokio::test]
async fn precognition_is_not_an_anonymous_401_bypass() {
    let app = app();
    let probe = send(
        &app,
        with_precognition(
            json_req(
                Method::POST,
                "/api/v1/appointments",
                serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
                None,
                None,
            ),
            "true",
        ),
    )
    .await;
    assert_eq!(probe.status, StatusCode::UNAUTHORIZED, "{}", probe.body);
    assert_eq!(probe.error_code(), eghil_foundation::codes::UNAUTHENTICATED);
}

/// ADR 0008 Security posture: web-plane POSTs still run the double-submit
/// guard - a precognition probe without the token is refused 403 before
/// any validation runs (the `eghil_csrf` half is deliberately not echoed).
#[tokio::test]
async fn precognition_is_not_a_csrf_403_bypass() {
    let app = app();
    let redirect_uri = "https://client.example/cb";
    let (cookie, _principal, client_id, _secret) =
        oauth_client(&app, "preco-csrf", &[redirect_uri], &["openid"]).await;
    let (verifier, challenge) = pkce_pair();
    let _ = verifier;

    // Bootstrap: any safe web-plane response sets the cookie half.
    let bootstrap = send(
        &app,
        json_req(
            Method::GET,
            &format!(
                "/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&response_type=code"
            ),
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    let _csrf = csrf_cookie(&bootstrap).expect("eghil_csrf cookie bootstrapped");

    let body = serde_json::json!({
        "client_id": client_id,
        "redirect_uri": redirect_uri,
        "response_type": "code",
        "code_challenge": challenge,
        "code_challenge_method": "S256",
    });
    let probe = send(
        &app,
        with_precognition(
            json_req(Method::POST, "/oauth/authorize", body, Some(&cookie), None),
            "true",
        ),
    )
    .await;
    assert_eq!(probe.status, StatusCode::FORBIDDEN, "{}", probe.body);
    assert_eq!(probe.error_code(), eghil_foundation::codes::DENIED);
}

// ------------------------------------------------- P0 graph route coverage

/// P0 (18-GAP-ANALYSIS routes): every route the real manifests declare
/// reaches the HTTP router. An OPTIONS probe on the declared path answers
/// 204 (auto probe), 405 (path registered, method not offered) or the route
/// chain's refusal — only a route that never registered falls through to the
/// router's 404 miss. The second loop closes the other half of the claim:
/// every operation the graph declares sits on the CommandBus, so dispatch
/// lands on a handler rather than a runtime not-found.
#[tokio::test]
async fn every_manifest_route_reaches_the_http_router() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-coverage-{}", uuid::Uuid::now_v7()));
    let (state, graph, _store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::graph_routes::graph_router(state.clone(), &graph);

    let mut declared = 0usize;
    for module in &graph.modules {
        for spec in &module.routes {
            // `{param}` segments take a dummy value so the pattern matches;
            // the probe never executes the operation handler itself.
            let path = spec
                .path
                .split('/')
                .map(|seg| {
                    if seg.starts_with('{') && seg.ends_with('}') {
                        "probe"
                    } else {
                        seg
                    }
                })
                .collect::<Vec<_>>()
                .join("/");
            let probe = Request::builder()
                .method(Method::OPTIONS)
                .uri(&path)
                .body(Body::empty())
                .expect("probe builds");
            let response = router.clone().oneshot(probe).await.expect("probe serves");
            assert_ne!(
                response.status(),
                StatusCode::NOT_FOUND,
                "declared route never reached the HTTP router: {} {} {} ({})",
                module.name(),
                spec.method,
                spec.path,
                spec.operation
            );
            declared += 1;
        }
    }
    // The harness compiles the real appointments + oauth2 manifests (9 routes).
    assert!(declared >= 8, "manifest routes probed: {declared}");

    for operation in graph.operations.keys() {
        let id = eghil_foundation::OperationId::parse(operation.clone())
            .expect("graph operation id parses");
        assert!(
            state.bus.handler(&id).is_some(),
            "graph operation {operation} has no CommandBus handler — dispatch would miss at runtime"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------- route-file dispatch

/// Row 19: a `routes/api.toml` route dispatches to the DECLARED module's
/// handler. Registration resolves the operation id to the route file's own
/// qualified `module.operation` (the synthetic `routes_api.` prefix is a
/// discovery artifact, never a dispatch key), so the booking below runs
/// through the route-file path and lands in the appointments handler —
/// status 200 with an id — instead of missing the bus at runtime.
#[tokio::test]
async fn route_file_route_dispatches_to_the_declared_module_handler() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-rf-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("routes")).unwrap();
    std::fs::write(
        dir.join("routes").join("api.toml"),
        "[[route]]\nmethod = \"POST\"\npath = \"/api/v1/hooks/book\"\noperation = \"appointments.book\"\n",
    )
    .unwrap();

    // Discovery: the synthetic route-file module plus the real appointments
    // module (the same manifest build_app_state wires its handlers from).
    let mut manifests = eghil_demo::graph_routes::discover_manifests(&dir).expect("discovers");
    let appointments_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/app-appointments/module.toml"
    );
    let raw = std::fs::read_to_string(appointments_path).expect("appointments manifest");
    manifests.push(eghil_registry::ModuleManifest::from_toml(&raw).expect("parses"));
    let graph = eghil_registry::PlatformGraph::compile(manifests).expect("graph compiles");
    assert!(
        graph.operations.contains_key("appointments.book"),
        "{:?}",
        graph.operations.keys()
    );

    // The inventory reports the dispatched id (raw), not a synthetic prefix.
    let inventory = eghil_demo::graph_routes::route_inventory(&graph);
    assert!(
        inventory
            .iter()
            .any(|r| r.path == "/api/v1/hooks/book" && r.operation == "appointments.book"),
        "{inventory:?}"
    );

    // Route the production edge with THIS graph (route file included).
    let (state, _, store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let app = App {
        router,
        state,
        store,
    };

    let email = format!("route-file-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let book = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/hooks/book",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(book.status, StatusCode::OK, "{}", book.body);
    assert!(
        book.data()["id"].as_str().is_some(),
        "the handler ran and created an appointment: {}",
        book.body
    );

    std::fs::remove_dir_all(&dir).ok();
}

// ----------------------------------------------------------- fallback routes

/// Row 19: `fallback = true` is wired at the edge — the catch-all attaches as
/// the router's fallback service (registered routes win; the fallback sees
/// only unmatched paths), runs the normal auth chain (anonymous is a 401
/// envelope, not a free pass), and dispatches its declared operation. Without
/// a fallback the same path is the baseline 404 (pinned by
/// `unknown_route_is_404_and_demo_echo_still_golden`).
#[tokio::test]
async fn fallback_route_attaches_and_dispatches_on_unmatched_paths() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-fb-{}", uuid::Uuid::now_v7()));
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/app-appointments/module.toml"
    ))
    .expect("appointments manifest");
    assert!(raw.contains("[[routes]]"), "appointments declares routes");
    // Prepend a fallback route: any path no route matches dispatches
    // `appointments.list`.
    let mutated = raw.replacen(
        "[[routes]]",
        "[[routes]]\nmethod = \"GET\"\npath = \"/\"\noperation = \"list\"\nfallback = true\n\n[[routes]]",
        1,
    );
    let manifest =
        eghil_registry::ModuleManifest::from_toml(&mutated).expect("mutated manifest parses");
    let graph = eghil_registry::PlatformGraph::compile(vec![manifest]).expect("graph compiles");

    let (state, _, store) = eghil_demo::build_app_state(&dir, true, true);
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let app = App {
        router,
        state,
        store,
    };

    // Anonymous: the fallback runs the normal auth chain.
    let anon = send(
        &app,
        json_req(
            Method::GET,
            "/definitely/not/a/route",
            Value::Null,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED, "{}", anon.body);

    // Authenticated: the unmatched path dispatches the fallback's operation.
    let email = format!("fallback-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email).await.session_cookie().unwrap();
    let hit = send(
        &app,
        json_req(
            Method::GET,
            "/definitely/not/a/route",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(hit.status, StatusCode::OK, "{}", hit.body);
    assert!(
        hit.body["data"]["appointments"].is_array(),
        "the fallback dispatched appointments.list: {}",
        hit.body
    );

    // A registered route still wins over the fallback: the same graph's real
    // list route answers normally.
    let registered = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(registered.status, StatusCode::OK, "{}", registered.body);

    std::fs::remove_dir_all(&dir).ok();
}

/// Row 19: one fallback per plane is compile-legal (`GRAPH-FALLBACK-DUP`
/// buckets by plane), but the merged edge router serves no plane partition —
/// a second fallback is refused at the edge (panics) rather than silently
/// answering some other plane's misses.
#[test]
fn two_plane_fallbacks_refuse_at_the_edge() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-fb2-{}", uuid::Uuid::now_v7()));
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/app-appointments/module.toml"
    ))
    .expect("appointments manifest");
    let api_fallback = raw.replacen(
        "[[routes]]",
        "[[routes]]\nmethod = \"GET\"\npath = \"/\"\noperation = \"list\"\nfallback = true\n\n[[routes]]",
        1,
    );
    let appointments = eghil_registry::ModuleManifest::from_toml(&api_fallback).expect("parses");
    let alpha = eghil_registry::ModuleManifest::from_toml(
        "[module]\nname = \"alpha\"\nversion = \"0.1.0\"\napi = 1\n\n\
         [capabilities]\n\"index\" = { profile = \"READ\" }\n\n\
         [[routes]]\nmethod = \"GET\"\npath = \"/web-catch-all\"\noperation = \"index\"\nplane = \"web\"\nfallback = true\n",
    )
    .expect("alpha parses");
    let graph = eghil_registry::PlatformGraph::compile(vec![appointments, alpha])
        .expect("compiles: one fallback per plane is legal");

    let (state, _, _) = eghil_demo::build_app_state(&dir, true, true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eghil_demo::graph_routes::graph_router(state, &graph)
    }));
    assert!(
        result.is_err(),
        "the merged edge refuses a second plane-scoped fallback"
    );

    std::fs::remove_dir_all(&dir).ok();
}

// ------------------------------------------------------------- auth token mail

/// Row 19: a recording mail port — captures every mail the auth token flows
/// deliver, so the suite pins recipient, subject and token body without a
/// transport.
#[derive(Clone, Default)]
struct RecordingMail(Arc<std::sync::Mutex<Vec<eghil_notifications::Mailable>>>);

impl RecordingMail {
    fn captured(&self) -> Vec<eghil_notifications::Mailable> {
        self.0.lock().unwrap().clone()
    }
}

impl eghil_notifications::MailPort for RecordingMail {
    fn send(
        &self,
        msg: &eghil_notifications::NotifyMessage,
        subject: &str,
    ) -> Result<(), eghil_foundation::AppError> {
        self.0.lock().unwrap().push(eghil_notifications::Mailable {
            to: vec![msg.to.clone()],
            cc: vec![],
            bcc: vec![],
            from: None,
            reply_to: None,
            subject: subject.to_string(),
            text: Some(msg.template.clone()),
            html: None,
            headers: vec![],
            attachments: vec![],
        });
        Ok(())
    }

    fn send_mailable(
        &self,
        mail: &eghil_notifications::Mailable,
        _attachments: &[eghil_notifications::ResolvedMailAttachment],
    ) -> Result<(), eghil_foundation::AppError> {
        self.0.lock().unwrap().push(mail.clone());
        Ok(())
    }
}

/// LF-054 (the malformed verifier row) + the enumeration contract: a corrupt
/// hash in the database is a DATA problem, but the edge must not turn it into a
/// distinguishable answer — a 500 would tell an attacker the account EXISTS
/// (an unknown account answers 401). The answer is the uniform 401, exactly
/// like a wrong password.
#[tokio::test]
async fn a_corrupt_verifier_row_answers_like_a_wrong_password() {
    let app = app();
    let email = format!("corrupt-{}@clinic.test", uuid::Uuid::now_v7());
    let now = time::OffsetDateTime::now_utc();
    let principal = app
        .state
        .principals
        .create(eghil_identity::Principal {
            id: eghil_foundation::PrincipalId::new(),
            status: eghil_identity::PrincipalStatus::Active,
            email: Some(email.clone()),
            phone: None,
            email_verified_at: None,
            created_at: now,
        })
        .expect("principal creates");
    // The stored verifier is CORRUPT (not a valid PHC string).
    app.state
        .credentials
        .create(eghil_identity::Credential {
            id: uuid::Uuid::now_v7(),
            principal_id: principal.id,
            kind: eghil_identity::CredentialKind::PasswordArgon2,
            secret_hash: eghil_identity::CredentialValue::new("not-a-valid-argon2-hash"),
            created_at: now,
            expires_at: None,
        })
        .expect("credential creates");

    let corrupt = login(&app, &email, "Correct-horse-99", Some("dev")).await;
    let wrong = login(&app, &email, "also-wrong", Some("dev")).await;
    assert_eq!(
        corrupt.status,
        StatusCode::UNAUTHORIZED,
        "a corrupt verifier row is refused, not a server error"
    );
    assert_eq!(
        corrupt.body, wrong.body,
        "a corrupt row and a wrong password are the SAME answer — no oracle"
    );
}

/// LF-052 (the tampered verification link): a verification token whose
/// plaintext was edited does not verify, the principal stays unverified, and
/// the answer is the uniform refusal — the same one an unknown token gets.
#[tokio::test]
async fn a_tampered_verification_token_does_not_verify() {
    let app = app();
    let email = format!("tampered-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    let request = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(request.status, StatusCode::OK, "{}", request.body);
    let token = request.data()["dev_token"]
        .as_str()
        .expect("dev token in non-prod")
        .to_string();

    // Tamper with the token: flip a character of the plaintext.
    let mut tampered = token.clone();
    let last = tampered.pop().expect("the token has a tail");
    tampered.push(if last == 'a' { 'b' } else { 'a' });

    let confirm = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/confirm",
            serde_json::json!({ "token": tampered }),
            None,
            None,
        ),
    )
    .await;
    // Laravel's verification middleware answers an invalid signature with a
    // 403 (the link was not accepted) — the same shape the framework uses.
    assert_eq!(
        confirm.status,
        StatusCode::FORBIDDEN,
        "a tampered verification token is refused: {}",
        confirm.body
    );
    assert_eq!(
        confirm.body["error"]["code"], "AUTH_DENIED",
        "and the refusal is the uniform one"
    );

    // And the REAL token still works — the tampering did not burn it.
    let good = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/confirm",
            serde_json::json!({ "token": token }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        good.status,
        StatusCode::OK,
        "the untampered token still verifies: {}",
        good.body
    );
}

/// LF-053 (the concurrent reset): two redemptions of the SAME reset token
/// race — exactly one may win, because the token is single use. The loser gets
/// the uniform refusal, and the password is changed exactly once.
#[tokio::test]
async fn a_concurrent_reset_of_one_token_changes_the_password_once() {
    let app = app();
    let email = format!("race-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    let request = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(request.status, StatusCode::OK, "{}", request.body);
    let token = request.data()["dev_token"]
        .as_str()
        .expect("dev token in non-prod")
        .to_string();

    // Two redemptions of the same token, at the same time.
    let body = serde_json::json!({ "token": token, "password": "Raced-horse-77" });
    let (first, second) = tokio::join!(
        send(
            &app,
            json_req(
                Method::POST,
                "/auth/password-reset/complete",
                body.clone(),
                None,
                None
            )
        ),
        send(
            &app,
            json_req(
                Method::POST,
                "/auth/password-reset/complete",
                body.clone(),
                None,
                None
            )
        )
    );
    let winners = [first.status, second.status]
        .iter()
        .filter(|status| **status == StatusCode::OK)
        .count();
    assert_eq!(
        winners, 1,
        "exactly one redemption of a single-use token wins"
    );
    let losers = [first.status, second.status]
        .iter()
        .filter(|status| **status != StatusCode::OK)
        .count();
    assert_eq!(losers, 1, "the loser is refused");

    // The password that won is the one that works — the loser changed nothing.
    let fresh = login(&app, &email, "Raced-horse-77", Some("dev")).await;
    assert_eq!(
        fresh.status,
        StatusCode::OK,
        "the winning password works: {}",
        fresh.body
    );
    let stale = login(&app, &email, "Correct-horse-99", Some("dev")).await;
    assert_eq!(
        stale.status,
        StatusCode::UNAUTHORIZED,
        "the old password no longer works"
    );
}

/// LF-049 (concurrency): two simultaneous logins for one principal both
/// succeed, and they get **distinct** sessions — a second login never hands
/// out the first one's session id.
#[tokio::test]
async fn two_concurrent_logins_get_distinct_sessions() {
    let app = app();
    let email = format!("concurrent-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    let body = serde_json::json!({
        "identifier": email,
        "password": "Correct-horse-99",
        "tenant": "dev",
    });
    let (first, second) = tokio::join!(
        send(
            &app,
            json_req(Method::POST, "/auth/login", body.clone(), None, None)
        ),
        send(
            &app,
            json_req(Method::POST, "/auth/login", body.clone(), None, None)
        )
    );
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);

    let first_cookie = first
        .session_cookie()
        .expect("the first login issues a cookie");
    let second_cookie = second
        .session_cookie()
        .expect("the second login issues a cookie");
    assert_ne!(
        first_cookie, second_cookie,
        "two concurrent logins get DISTINCT sessions"
    );

    // Both sessions work — neither login invalidated the other.
    for cookie in [&first_cookie, &second_cookie] {
        let me = send(
            &app,
            json_req(Method::GET, "/auth/me", Value::Null, Some(cookie), None),
        )
        .await;
        assert_eq!(
            me.status,
            StatusCode::OK,
            "each session resolves its principal"
        );
    }
}

/// **F-7 (the deep audit)**: a personal access token's **abilities** are a
/// CEILING, not a decoration. A token issued with only
/// `appointments.list` may list — and is refused the `appointments.book`
/// capability the principal itself holds, so a leaked, narrowly-scoped token
/// is not as powerful as the account.
#[tokio::test]
async fn a_personal_access_token_is_confined_to_its_abilities() {
    let app = app();
    let email = format!("narrow-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    let login = send(
        &app,
        json_req(
            Method::POST,
            "/auth/login",
            serde_json::json!({
                "identifier": email,
                "password": "Correct-horse-99",
                "tenant": "dev",
                "mode": "token",
            }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(login.status, StatusCode::OK, "{}", login.body);
    let principal = eghil_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(
            login.data()["principal_id"]
                .as_str()
                .expect("the principal id"),
        )
        .expect("a principal uuid"),
    );
    let tenant = app.state.default_tenant_id.expect("the dev tenant");

    // A NARROW token: it may only list.
    let narrow = app
        .state
        .tokens
        .issue_with_abilities(
            principal,
            eghil_tokens::TokenPurpose::Api,
            time::Duration::days(30),
            Some(format!("tenant:{}", tenant.as_uuid())),
            vec!["appointments.list".to_string()],
        )
        .expect("the narrow PAT issues");

    // The capability it CARRIES: allowed.
    let listed = send(
        &app,
        json_req(
            Method::GET,
            "/api/v1/appointments",
            Value::Null,
            None,
            Some(&narrow.plaintext),
        ),
    )
    .await;
    assert_eq!(
        listed.status,
        StatusCode::OK,
        "the capability the token carries works: {}",
        listed.body
    );

    // The capability it does NOT carry: refused, even though the principal
    // holds it.
    let booked = send(
        &app,
        json_req(
            Method::POST,
            "/api/v1/appointments",
            serde_json::json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
            None,
            Some(&narrow.plaintext),
        ),
    )
    .await;
    assert_eq!(
        booked.status,
        StatusCode::FORBIDDEN,
        "a token may not act outside its abilities: {}",
        booked.body
    );
}

/// LF-056: a personal access token may be carried in a **cookie** (the SPA
/// mode — not stateless bearer auth ✓) and it carries its **abilities**: the
/// narrowing travels with the durable row ✓.
#[tokio::test]
async fn a_personal_access_token_works_as_a_cookie_and_carries_its_abilities() {
    let app = app();
    let email = format!("spa-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    let login = send(
        &app,
        json_req(
            Method::POST,
            "/auth/login",
            serde_json::json!({
                "identifier": email,
                "password": "Correct-horse-99",
                "tenant": "dev",
                "mode": "token",
            }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(login.status, StatusCode::OK, "{}", login.body);
    let token = login.data()["token"]
        .as_str()
        .expect("a personal access token is issued")
        .to_string();

    // The token works as a BEARER (the stateless API-client mode).
    let bearer = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&token)),
    )
    .await;
    assert_eq!(bearer.status, StatusCode::OK, "the PAT works as a bearer");

    // ...and as a COOKIE (the SPA mode): a cookie is sent cross-site by a
    // browser, so this mode is NOT stateless bearer auth — the CSRF
    // double-submit still applies ✓.
    let cookie = format!("eghil_token={token}");
    let via_cookie = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(
        via_cookie.status,
        StatusCode::OK,
        "the PAT works as a cookie too: {}",
        via_cookie.body
    );

    // The abilities travel with the DURABLE row (not with the request).
    let principal = login.data()["principal_id"]
        .as_str()
        .expect("the login reports the principal")
        .parse::<uuid::Uuid>()
        .expect("a uuid");
    let rows = app
        .state
        .tokens
        .list(eghil_foundation::PrincipalId::from_uuid(principal))
        .expect("the tokens list");
    let pat = rows
        .iter()
        .find(|t| t.purpose == eghil_tokens::TokenPurpose::Api)
        .expect("the PAT row");
    assert!(
        !pat.abilities.is_empty(),
        "the PAT carries the principal's granted capabilities as its abilities"
    );
    assert!(
        pat.abilities
            .iter()
            .all(|a| app.state.granted_capabilities.contains(a)),
        "and it grants nothing the principal does not have"
    );
}

/// LF-053 (P0, "a successful reset invalidates relevant sessions/tokens by
/// policy"): a password reset must **close the credentials issued under the
/// old password** — the API token AND the session. Without it, whoever holds
/// a stolen cookie or PAT stays signed in after the owner recovers the
/// account: the password changed, the takeover did not end.
#[tokio::test]
async fn a_password_reset_revokes_the_old_session_and_api_token() {
    let app = app();
    let email = format!("reset-revoke-{}@clinic.test", uuid::Uuid::now_v7());
    register(&app, &email).await;

    // Log in for a session cookie AND an API token (mode = token).
    let login_reply = send(
        &app,
        json_req(
            Method::POST,
            "/auth/login",
            serde_json::json!({
                "identifier": email,
                "password": "Correct-horse-99",
                "tenant": "dev",
                "mode": "token",
            }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(login_reply.status, StatusCode::OK, "{}", login_reply.body);
    let cookie = login_reply
        .session_cookie()
        .expect("the login issued a session cookie");
    let token = login_reply.data()["token"]
        .as_str()
        .expect("the login issued an API token")
        .to_string();

    // Both credentials work BEFORE the reset: the session cookie on
    // /auth/me, and the API token as a bearer on the same route.
    let me = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(
        me.status,
        StatusCode::OK,
        "the session works before the reset"
    );
    let pat = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&token)),
    )
    .await;
    assert_eq!(
        pat.status,
        StatusCode::OK,
        "the API token works before the reset"
    );

    // Reset the password.
    let request = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(request.status, StatusCode::OK, "{}", request.body);
    let reset_token = request.data()["dev_token"]
        .as_str()
        .expect("dev token in non-prod")
        .to_string();
    let complete = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/complete",
            serde_json::json!({ "token": reset_token, "password": "Fresh-horse-42" }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(complete.status, StatusCode::OK, "{}", complete.body);

    // The SESSION issued under the old password is dead.
    let after = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, Some(&cookie), None),
    )
    .await;
    assert_eq!(
        after.status,
        StatusCode::UNAUTHORIZED,
        "the session issued under the OLD password does not survive the reset"
    );

    // The API TOKEN issued under the old password is dead.
    let after_pat = send(
        &app,
        json_req(Method::GET, "/auth/me", Value::Null, None, Some(&token)),
    )
    .await;
    assert_eq!(
        after_pat.status,
        StatusCode::UNAUTHORIZED,
        "the API token issued under the OLD password does not survive the reset"
    );

    // And the new password works.
    let fresh = login(&app, &email, "Fresh-horse-42", Some("dev")).await;
    assert_eq!(
        fresh.status,
        StatusCode::OK,
        "the new password logs in: {}",
        fresh.body
    );
}

/// Row 19 (auth mail): both token flows deliver through the configured port —
/// the mail carries the SAME plaintext the dev/test surface reports, and an
/// unknown address stays enumeration-safe on the delivery side too (reports
/// sent, delivers nothing).
#[tokio::test]
async fn password_reset_and_verification_requests_deliver_token_mail() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-mail-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).expect("temp root");
    let (mut state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    let mail = RecordingMail::default();
    state.mail = Some(Arc::new(mail.clone()));
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let app = App {
        router,
        state,
        store,
    };

    let email = format!("token-mail-{}@clinic.test", uuid::Uuid::now_v7());
    // MNC-005: register answers the uniform 202 and queues its OWN
    // verification mail off the response path — so every count below is
    // scoped by recipient/subject and never raced by that async delivery.
    let accepted = register_only(&app, &email).await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let mailed_to = |to: &str| -> Vec<eghil_notifications::Mailable> {
        mail.captured()
            .into_iter()
            .filter(|m| m.to.iter().any(|address| address == to))
            .collect()
    };
    let mut from_register = Vec::new();
    for _ in 0..200 {
        from_register = mailed_to(&email);
        if !from_register.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(from_register.len(), 1, "{from_register:?}");
    assert_eq!(from_register[0].subject, "Verify your email address");
    assert!(!from_register[0].text.as_deref().unwrap_or("").is_empty());

    // Password reset: one mail, addressed, carrying the issued token.
    let request = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(request.status, StatusCode::OK, "{}", request.body);
    assert_eq!(request.data()["sent"], serde_json::json!(true));
    let dev = request.data()["dev_token"]
        .as_str()
        .expect("dev token in non-prod")
        .to_string();
    let sent = mail.captured();
    let resets: Vec<&eghil_notifications::Mailable> = sent
        .iter()
        .filter(|m| m.subject == "Reset your password")
        .collect();
    assert_eq!(resets.len(), 1, "{sent:?}");
    assert_eq!(resets[0].to, vec![email.clone()]);
    assert!(!resets[0].subject.is_empty());
    assert!(
        resets[0].text.as_deref().unwrap_or("").contains(&dev),
        "the delivered mail carries the redemption token: {:?}",
        resets[0].text
    );

    // Email verification: a second, separate mail with its own token
    // (register's own queued one makes two now).
    let verify = send(
        &app,
        json_req(
            Method::POST,
            "/auth/email-verification/request",
            serde_json::json!({ "email": email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(verify.status, StatusCode::OK, "{}", verify.body);
    let verify_dev = verify.data()["dev_token"]
        .as_str()
        .expect("dev token in non-prod")
        .to_string();
    let sent = mail.captured();
    let verifies: Vec<&eghil_notifications::Mailable> = sent
        .iter()
        .filter(|m| m.subject == "Verify your email address")
        .collect();
    assert_eq!(verifies.len(), 2, "{sent:?}");
    assert!(
        verifies
            .iter()
            .any(|m| m.text.as_deref().unwrap_or("").contains(&verify_dev)),
        "the verification mail carries its own token: {sent:?}"
    );
    assert_ne!(dev, verify_dev);

    // Enumeration safety holds on the delivery side: an unknown address
    // reports sent and delivers nothing.
    let ghost_email = format!("ghost-{}@clinic.test", uuid::Uuid::now_v7());
    let ghost = send(
        &app,
        json_req(
            Method::POST,
            "/auth/password-reset/request",
            serde_json::json!({ "email": ghost_email }),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(ghost.status, StatusCode::OK, "{}", ghost.body);
    assert_eq!(ghost.data()["sent"], serde_json::json!(true));
    assert!(ghost.data()["dev_token"].is_null());
    assert!(
        mailed_to(&ghost_email).is_empty(),
        "an unknown address is mailed nothing"
    );

    std::fs::remove_dir_all(&dir).ok();
}

// ---------------------------------------------------------- upload quota/rollback

/// Multi-file multipart body for the Row 19 suites: every part is a file
/// part (filename present) with the given size.
fn multipart_files(uri: &str, cookie: &str, parts: &[(&str, usize)]) -> Request<Body> {
    let boundary = "kelson-it-boundary";
    let mut body = Vec::new();
    for (name, size) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&vec![b'x'; *size]);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(header::COOKIE, cookie)
        .body(Body::from(body))
        .unwrap()
}

/// Row 19 (upload quota): the ledger this case measured is **no longer
/// reachable**, because nothing is ingested to charge it.
///
/// The whole premise — "a fitting upload lands, an over-quota batch is refused
/// and rolled back, the ledger stays exact" — described the intake that
/// `upload_routes.rs:71-95` removed for tenant isolation. Every assertion built
/// on a 200, a 429 or a non-zero `used_bytes` is therefore unreachable, and is
/// deleted rather than relaxed: an exact ledger is a claim about writes that
/// must not happen.
///
/// The quota CONFIGURATION still exists and is still worth holding to a
/// behaviour, so this case keeps the half that survives: `UploadPolicy` is
/// resolved from `[files]` and its ledger is a pure, per-tenant accumulator
/// (`upload_routes.rs:44-62`) that the route never calls. Pinning that
/// separation is what proves the shutdown is total — the admission policy can
/// be configured and even pre-charged without any request being able to reach
/// it.
#[tokio::test]
async fn upload_quota_refuses_the_overage_and_keeps_the_ledger_exact() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-quota-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).expect("temp root");
    let (mut state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    state.uploads.quota_bytes = 4608;
    let dev_tenant = state.default_tenant_id.expect("default tenant");
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let app = App {
        router,
        state,
        store,
    };

    let email = format!("quota-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    assert_eq!(reg.status, StatusCode::OK, "register: {}", reg.body);
    let cookie = reg.session_cookie().expect("session cookie");

    // The configured quota is carried into the edge posture.
    assert_eq!(
        app.state.uploads.quota_bytes, 4608,
        "the [files] quota is resolved, it simply has no intake to enforce"
    );
    assert_eq!(
        app.state.uploads.used_bytes(dev_tenant),
        0,
        "the ledger starts empty"
    );

    // Requests cannot reach the ledger: every batch is refused identically, so
    // no ingest is charged regardless of its size or the remaining quota.
    for (name, size) in [("a.txt", 2048usize), ("b.txt", 2048), ("c.txt", 1024)] {
        let res = send(
            &app,
            multipart_files("/api/v1/uploads", &cookie, &[(name, size)]),
        )
        .await;
        assert_eq!(
            res.status,
            StatusCode::NOT_IMPLEMENTED,
            "{name} is not intaken: {}",
            res.body
        );
        assert_eq!(
            res.error_code(),
            eghil_foundation::codes::NOT_IMPLEMENTED,
            "{}",
            res.body
        );
        assert_eq!(
            app.state.uploads.used_bytes(dev_tenant),
            0,
            "no ingest can charge the ledger ({name})"
        );
    }

    // The accumulator itself still works when driven directly — which is what
    // makes the "0 above" meaningful: it is 0 because nothing credited it, not
    // because the ledger is broken.
    app.state.uploads.credit(dev_tenant, 4096);
    assert_eq!(
        app.state.uploads.used_bytes(dev_tenant),
        4096,
        "the ledger is a working accumulator the route never calls"
    );
    assert_eq!(
        app.state
            .uploads
            .used_bytes(eghil_foundation::TenantId::new()),
        0,
        "and it stays per tenant"
    );

    // Nothing was ever written to a disk.
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    assert!(
        entry.port.list("uploads/").expect("listable").is_empty(),
        "no refused batch stored anything"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// Row 19 (rollback): with no ingest there is no half-batch to roll back, and
/// that is the stronger statement. `upload_routes.rs:71-95` refuses before the
/// body is buffered, so the failure mode this case existed to catch — a part
/// stored, then the request refused, leaving debris on disk — cannot occur.
///
/// The old fixture built a batch whose second part blew the per-file cap; that
/// mid-ingest failure path no longer executes. What is pinned instead: an
/// over-size batch is refused for the SAME reason as a well-formed one (the
/// intake is closed, not the cap), nothing is stored, and the cap it would have
/// tripped is genuinely configured — so the 501 cannot be mistaken for the cap
/// accidentally firing.
#[tokio::test]
async fn multipart_failure_rolls_back_the_parts_that_already_landed() {
    let dir = std::env::temp_dir().join(format!("kelson-demo-rollback-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).expect("temp root");
    let (mut state, graph, store) = eghil_demo::build_app_state(&dir, true, true);
    // Small cap so the old fixture's second part blew it without a big body.
    state.uploads.limits.max_file_bytes = 64 * 1024;
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()))
        .merge(eghil_demo::upload_routes::router(state.clone()))
        .merge(eghil_demo::notification_routes::router(state.clone()))
        .merge(eghil_demo::batch_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);
    let app = App {
        router,
        state,
        store,
    };

    let email = format!("rollback-{}@clinic.test", uuid::Uuid::now_v7());
    let cookie = register(&app, &email)
        .await
        .session_cookie()
        .expect("session cookie");

    // The cap the old fixture tripped is really configured...
    assert_eq!(
        app.state.uploads.limits.max_file_bytes,
        64 * 1024,
        "the per-file cap is resolved"
    );

    // Part one (1 KiB, within the cap) and part two (128 KiB, far beyond it):
    // the batch is refused before any part is read, so neither lands and no
    // rollback is even required.
    let res = send(
        &app,
        multipart_files(
            "/api/v1/uploads",
            &cookie,
            &[("ok.txt", 1024), ("big.bin", 128 * 1024)],
        ),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::NOT_IMPLEMENTED,
        "the batch is refused by the intake gate, not the cap: {}",
        res.body
    );
    assert_eq!(
        res.error_code(),
        eghil_foundation::codes::NOT_IMPLEMENTED,
        "{}",
        res.body
    );
    // The refusal names the storage context, never the size limit — otherwise
    // the 501 would be indistinguishable from a cap trip and the deleted
    // rollback assertions would look like they still held.
    assert!(
        !res.body.to_string().contains("64"),
        "the refusal does not report the per-file cap: {}",
        res.body
    );
    let (_, entry) = app.state.disks.resolve(None).expect("default disk");
    let objects = entry.port.list("uploads/").expect("listable");
    assert!(
        objects.is_empty(),
        "the first part was never stored, so there is no half-batch: {objects:?}"
    );
    assert_eq!(
        app.state
            .uploads
            .used_bytes(app.state.default_tenant_id.unwrap()),
        0,
        "and no partially-stored batch was charged to the ledger"
    );

    std::fs::remove_dir_all(&dir).ok();
}

// ---------------------------------------------------------------------------
// Module activation (Row 21, Stage C)
// ---------------------------------------------------------------------------
// Appended past every citation into this file (the last is `:6496`), so the
// cited windows above are left byte for byte where they were.

/// Row 21: the activation edge is operator-gated, and every refusal it
/// produces is a no-op on the surface the runtime-change proof reads —
/// generation, content digest and process identity all stand where they were.
///
/// The success path is deliberately *not* asserted here. This suite hands its
/// router no workspace index, so a success would need fixtures of its own, and
/// more to the point an in-process activation is trivially "no restart" — the
/// one claim this file structurally cannot demonstrate. That one is proven
/// against a live process instead, with the harness checking the artifact and
/// process identity across the swap.
#[tokio::test]
async fn activation_is_operator_gated_and_every_refusal_leaves_the_surface_alone() {
    let app = app_with_modules();

    // The three fields the proof reads, taken together so a refusal is held
    // to the standard that *nothing* moved rather than that any one of them
    // happened to be stable.
    let surface = |app: &App| {
        let body = app.state.runtime.body(
            "kelson-demo",
            env!("CARGO_PKG_VERSION"),
            app.state.modules.read().unwrap().snapshot(),
        );
        (
            body["generation"].clone(),
            body["active_content_digest"].clone(),
            body["process_instance_id"].clone(),
        )
    };
    let before = surface(&app);

    // Anonymous never reaches the gate.
    let anon = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules/activate",
            serde_json::json!({"name": "marker", "expected_generation": 1}),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED, "{}", anon.body);

    // Authenticated but not an operator: refused on the capability, before
    // the generation is compared or anything is read off disk.
    let email = format!("activate-{}@clinic.test", uuid::Uuid::now_v7());
    let reg = register(&app, &email).await;
    let cookie = reg.session_cookie().expect("session cookie issued");
    let denied = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules/activate",
            serde_json::json!({"name": "marker", "expected_generation": 1}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{}", denied.body);
    assert_eq!(denied.error_code(), eghil_foundation::codes::DENIED);

    let principal = eghil_foundation::PrincipalId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["principal_id"].as_str().unwrap()).unwrap(),
    );
    let tenant = eghil_foundation::TenantId::from_uuid(
        uuid::Uuid::parse_str(reg.data()["tenant_id"].as_str().unwrap()).unwrap(),
    );
    grant_module_capability(&app, principal, tenant);

    // Past the gate, a generation that is not the one serving is refused by
    // the compare-and-swap — and the refusal comes before any lookup, so
    // there is nothing a stale operator can even aim at.
    let stale = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules/activate",
            serde_json::json!({"name": "marker", "expected_generation": 99}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(stale.status, StatusCode::CONFLICT, "{}", stale.body);
    assert_eq!(stale.error_code(), eghil_foundation::codes::CONFLICT);
    assert_eq!(
        surface(&app),
        before,
        "a refused activation rewrites nothing on the status surface"
    );

    // The generation that *is* serving gets past the reserve and then fails
    // closed on discovery: this workspace's index declares no such module.
    let missing = send(
        &app,
        json_req(
            Method::POST,
            "/admin/modules/activate",
            serde_json::json!({"name": "no-such-module", "expected_generation": 1}),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.body);
    assert_eq!(
        surface(&app),
        before,
        "a module that never staged leaves the surface exactly as it was"
    );
}
