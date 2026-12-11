//! Authentication (ADR 0032 §1): the credential, the membership edge and the
//! session lifecycle — reached through the facade door, probed through the
//! testkit door. Nothing here names an internal crate: every type arrives
//! qualified by one of the two doors.

use eghil_framework::axum::http::{
    header::{HeaderMap, SET_COOKIE},
    StatusCode,
};
use eghil_framework::axum::routing::{get, post};
use eghil_framework::axum::{Extension, Router};
use eghil_framework::eghil_foundation::MembershipId;
use eghil_framework::eghil_identity::{
    hash_password, password_params_of, verify_credential, Credential, CredentialKind,
    CredentialStore, InMemoryCredentialStore, InMemoryMembershipStore, InMemoryPrincipalStore,
    Membership, MembershipStatus, MembershipStore, Principal, PrincipalStatus, PrincipalStore,
    Secret,
};
use eghil_framework::eghil_http::{
    guarded, parse_session_cookie, BearerGuard, BearerVerifier, CookieJar, Guard, GuardStrategy,
    GuardedPrincipal, ResolvedSession, SessionMiddleware, SESSION_COOKIE,
};
use eghil_framework::eghil_session::{
    InMemorySessionStore, SessionManager, SessionPolicy,
};
use eghil_framework::serde_json::json;
use eghil_framework::time::OffsetDateTime;
use eghil_framework::tokio;
use eghil_framework::uuid::Uuid;
use eghil_framework::{AppError, PrincipalId, TenantId};
use eghil_testkit::{TestApp, ACTOR_HEADER, TENANT_HEADER};
use std::sync::Arc;

fn epoch() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH
}

fn new_principal(email: &str) -> Principal {
    Principal {
        id: PrincipalId::new(),
        status: PrincipalStatus::Active,
        email: Some(email.to_string()),
        phone: None,
        email_verified_at: None,
        created_at: epoch(),
    }
}

fn password_credential(id: PrincipalId, password: &Secret) -> Credential {
    Credential {
        id: Uuid::now_v7(),
        principal_id: id,
        kind: CredentialKind::PasswordArgon2,
        secret_hash: Secret::new(hash_password(password).expect("argon2id hashes")),
        created_at: epoch(),
        expires_at: None,
    }
}

#[test]
fn a_password_hash_never_reads_back_as_the_password() {
    let password = Secret::new("correct horse battery staple");
    let encoded = hash_password(&password).expect("a hash");
    assert!(
        !encoded.contains(password.expose()),
        "the stored form is not the secret"
    );
    assert!(
        password_params_of(&encoded).is_some(),
        "the encoded form carries its own parameters"
    );

    let stored = password_credential(PrincipalId::new(), &password);
    assert!(
        verify_credential(&stored, &password).expect("a verdict, never a failure"),
        "the right password verifies"
    );
    assert!(
        !verify_credential(&stored, &Secret::new("wrong horse battery staple"))
            .expect("a wrong password is a false, not an error"),
        "the wrong password does not verify"
    );

    // A kind mismatch is a plain `false`: the port hands the caller nothing
    // that distinguishes "not a password credential" from "no such principal".
    let otp = Credential {
        kind: CredentialKind::Otp,
        ..password_credential(PrincipalId::new(), &Secret::new("123456"))
    };
    assert!(
        !verify_credential(&otp, &password).expect("a mismatch is false, never an error"),
        "an OTP credential is not a password credential"
    );

    // Debug output redacts: the secret cannot leak through a `{:?}` in a log.
    assert!(
        format!("{:?}", stored.secret_hash).contains("redacted"),
        "a Secret debug-prints redacted"
    );
}

#[test]
fn the_membership_edge_is_the_thing_authz_reads() {
    let principals = InMemoryPrincipalStore::new();
    let credentials = InMemoryCredentialStore::new();
    let memberships = InMemoryMembershipStore::new();
    let tenant = TenantId::new();

    let ada = principals
        .create(new_principal("ada@clinic.test"))
        .expect("the principal is created");
    let credential = credentials
        .create(password_credential(
            ada.id,
            &Secret::new("a long enough secret"),
        ))
        .expect("one password credential per principal");
    assert_eq!(
        credentials
            .password_for(ada.id)
            .expect("a read")
            .expect("the credential is there")
            .id,
        credential.id,
        "the store answers with the stored credential"
    );

    let edge = memberships
        .grant(Membership {
            id: MembershipId::new(),
            principal_id: ada.id,
            tenant_id: tenant,
            status: MembershipStatus::Active,
            joined_at: epoch(),
        })
        .expect("the edge is granted");
    assert!(
        memberships
            .active_for(ada.id, tenant)
            .expect("a read")
            .is_some(),
        "an active edge reads back"
    );

    // The same pair twice is a conflict, never a second edge.
    assert!(
        memberships
            .grant(Membership {
                id: MembershipId::new(),
                ..edge.clone()
            })
            .is_err(),
        "one edge per (principal, tenant)"
    );

    // Suspending the edge removes it from what authz reads; the row survives.
    memberships
        .update_status(edge.id, MembershipStatus::Suspended)
        .expect("the edge is suspended");
    assert!(
        memberships
            .active_for(ada.id, tenant)
            .expect("a read")
            .is_none(),
        "a suspended edge is not active"
    );
    assert!(
        memberships
            .find(ada.id, tenant)
            .expect("a read")
            .is_some(),
        "the edge row still exists"
    );

    assert!(
        principals
            .by_email("ada@clinic.test")
            .expect("a read")
            .expect("email lookup")
            .is_valid(),
        "an active principal is valid"
    );
    principals
        .update_status(ada.id, PrincipalStatus::Suspended)
        .expect("suspended");
    assert!(
        !principals
            .by_id(ada.id)
            .expect("a read")
            .expect("still there")
            .is_valid(),
        "a suspended principal is not valid"
    );

    // A credential change closes the sessions issued under the old one.
    let store = InMemorySessionStore::new();
    let manager = SessionManager::new(Arc::new(store), SessionPolicy::default(), b"sweep-secret");
    manager
        .start(ada.id, Some(tenant), epoch())
        .expect("a session starts");
    assert_eq!(manager.store().count(), 1, "one session is live");
    manager
        .store()
        .delete_principal_sessions(ada.id)
        .expect("the principal's sessions go");
    assert_eq!(
        manager.store().count(),
        0,
        "a password change closes the old sessions"
    );
}

/// The session round trip through the harness: a login issues the cookie the
/// middleware resolves, the resolved session carries its own data, and a
/// logout ends it server-side as well as in the cookie jar.
#[eghil_framework::tokio::test]
async fn a_login_issues_the_cookie_the_middleware_resolves() {
    let manager = Arc::new(SessionManager::new(
        InMemorySessionStore::shared(),
        SessionPolicy::default(),
        b"authn-suite-secret",
    ));
    let mw = SessionMiddleware::new(Arc::clone(&manager), b"authn-suite-cookie-secret");
    let in_manager = Arc::clone(&manager);
    let in_mw = mw.clone();
    let out_manager = Arc::clone(&manager);
    let out_mw = mw.clone();

    let router = Router::new()
        .route(
            "/login",
            post(move |headers: HeaderMap| {
                let manager = Arc::clone(&in_manager);
                let mw = in_mw.clone();
                async move {
                    let actor = headers
                        .get(ACTOR_HEADER)
                        .expect("the harness names the actor")
                        .to_str()
                        .expect("utf8 actor");
                    let raw_tenant = headers
                        .get(TENANT_HEADER)
                        .expect("the harness names the tenant")
                        .to_str()
                        .expect("utf8 tenant");
                    let principal = PrincipalId::from_uuid(Uuid::parse_str(actor).expect("uuid"));
                    let tenant =
                        TenantId::from_uuid(Uuid::parse_str(raw_tenant).expect("uuid tenant"));
                    let mut session = manager
                        .start(principal, Some(tenant), mw.now())
                        .expect("a session starts");
                    session
                        .data
                        .insert("cart".to_string(), json!("appointment:42"));
                    manager
                        .store()
                        .save(&session)
                        .expect("the session data persists");
                    let cookie = mw.issue_cookie(&session).expect("a cookie");
                    ([(SET_COOKIE, cookie)], "signed in")
                }
            }),
        )
        .route(
            "/me",
            get(|Extension(resolved): Extension<ResolvedSession>| async move {
                resolved.session.principal.to_string()
            }),
        )
        .route(
            "/logout",
            post(move |headers: HeaderMap| {
                let manager = Arc::clone(&out_manager);
                let mw = out_mw.clone();
                async move {
                    if let Some(raw) = CookieJar::from_headers(&headers).get(SESSION_COOKIE) {
                        if let Some(id) = parse_session_cookie(raw, &mw.secret) {
                            manager.destroy(&id).expect("logout ends the session");
                        }
                    }
                    let clear = mw.clear_cookie().expect("an expiring cookie");
                    ([(SET_COOKIE, clear)], "signed out")
                }
            }),
        );

    let actor = Uuid::now_v7();
    let principal = PrincipalId::from_uuid(actor);
    let app = TestApp::new(mw.clone().apply(router))
        .with_session(mw)
        .acting_as(actor.to_string())
        .tenant(TenantId::new().to_string());

    let signed_in = app.post("/login").send().await;
    let cookie = signed_in
        .header(SET_COOKIE.as_str())
        .expect("login sets a cookie")
        .split(';')
        .next()
        .expect("a name=value pair")
        .to_string();
    assert!(
        cookie.starts_with(&format!("{SESSION_COOKIE}=")),
        "the session cookie is the one the middleware names: {cookie}"
    );
    assert_eq!(manager.store().count(), 1, "one server-side session");

    // The login response itself resolves, and it carries the session's data.
    signed_in
        .assert_status(200)
        .assert_cookie(SESSION_COOKIE, None)
        .assert_authenticated_as(principal)
        .assert_session_has("cart");

    // The same cookie presented on a later request resolves to the same
    // principal: the session, not the header, is the authority.
    let who = app
        .get("/me")
        .header("cookie", &cookie)
        .send()
        .await
        .assert_status(200)
        .assert_authenticated_as(principal);
    assert_eq!(who.body_text(), actor.to_string(), "the route reads the session");

    app.post("/logout")
        .header("cookie", &cookie)
        .send()
        .await
        .assert_status(200)
        .assert_guest();
    assert_eq!(
        manager.store().count(),
        0,
        "logout destroys the session server-side"
    );

    // A cookie that is not the middleware's is resolved as nothing: the
    // logout that carries it answers exactly like the logout that carries a
    // real one, so a caller learns nothing about whether the value was valid.
    let forged = format!("{SESSION_COOKIE}=not-a-real-session");
    app.post("/logout")
        .header("cookie", &forged)
        .send()
        .await
        .assert_status(200)
        .assert_guest();
    assert_eq!(manager.store().count(), 0, "a forged cookie resolves nothing");
}

/// The guard is the framework's, the verifier is the application's: a request
/// that proves nothing is refused, a credential that does not verify is
/// refused the same way, and only an issued credential crosses.
#[eghil_framework::tokio::test]
async fn the_guard_decides_what_a_request_proved() {
    struct Clinic {
        issued: PrincipalId,
        tenant: TenantId,
    }

    impl BearerVerifier for Clinic {
        fn verify_bearer(&self, token: &str) -> Result<Option<GuardedPrincipal>, AppError> {
            Ok(
                (token == "issued-once").then(|| {
                    guarded(self.issued, Some(self.tenant), GuardStrategy::Token)
                }),
            )
        }
    }

    let issued = PrincipalId::new();
    let tenant = TenantId::new();
    let guard = Arc::new(BearerGuard::new(
        Arc::new(Clinic { issued, tenant }),
        GuardStrategy::Token,
    ));
    let crossed = Arc::clone(&guard);
    let router = Router::new().route(
        "/report",
        get(move |headers: HeaderMap| {
            let guard = Arc::clone(&crossed);
            async move {
                match guard.resolve(&headers, None) {
                    Ok(Some(principal)) => (StatusCode::OK, principal.principal_id.to_string()),
                    // A guest and a bad credential answer alike: the refusal
                    // says nothing about which of the two it was.
                    Ok(None) | Err(_) => (StatusCode::UNAUTHORIZED, String::new()),
                }
            }
        }),
    );

    let app = TestApp::new(router);
    let guest = app.get("/report").send().await;
    let forged = app
        .get("/report")
        .header("authorization", "Bearer not-issued")
        .send()
        .await;
    let forged_cookie = forged.header(SET_COOKIE.as_str()).map(str::to_string);
    guest.assert_status(401);
    forged.assert_status(401);
    assert_eq!(
        forged_cookie, None,
        "the refusal carries nothing a caller can probe"
    );

    let accepted = app
        .get("/report")
        .header("authorization", "Bearer issued-once")
        .send()
        .await;
    assert_eq!(
        accepted.body_text(),
        issued.to_string(),
        "the guard's answer is the identity the route serves"
    );
    accepted.assert_status(200);
    assert_eq!(
        guard.strategy(),
        GuardStrategy::Token,
        "the guard says how it proved the request"
    );
}
