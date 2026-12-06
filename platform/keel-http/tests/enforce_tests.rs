use keel_http::enforce::{EnforcementError, EnforcementOutcome};
use platform_services::authorization::{Permission, PolicyEvaluator};

#[test]
fn missing_ability_is_denied_by_default() {
    let evaluator = PolicyEvaluator::new();
    let perm = Permission::new("appointment", "create");
    let outcome = keel_http::enforce::decide(&evaluator, &[], &perm);
    assert_eq!(outcome, EnforcementOutcome::Denied);
    let _ = EnforcementError::Denied;
}

use keel_http::enforce::TenantBudget;

#[test]
fn reservation_releases_on_drop_and_enforces_limit() {
    let budget = TenantBudget::new(2);
    let t = "tenant-7".to_string();
    let r1 = budget.try_reserve(&t).expect("first under limit");
    let _r2 = budget.try_reserve(&t).expect("second under limit");
    assert!(budget.try_reserve(&t).is_none(), "third exceeds limit");
    drop(r1); // releases
    assert!(budget.try_reserve(&t).is_some(), "slot freed after drop");
}

#[test]
fn separate_tenants_have_separate_budgets() {
    let budget = TenantBudget::new(1);
    let _a = budget.try_reserve("a").unwrap();
    assert!(budget.try_reserve("b").is_some(), "b is not limited by a");
}

use axum::routing::get;
use axum::Router;
use keel_http::enforce::Enforcer;
use tower::ServiceExt;

fn protected_app(enforcer: Enforcer) -> Router {
    Router::new()
        .route("/ok", get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(enforcer, keel_http::enforce::enforce_fn))
}

#[tokio::test]
async fn anonymous_request_on_protected_route_is_401() {
    let evaluator = std::sync::Arc::new(PolicyEvaluator::new());
    let enforcer = Enforcer::new(evaluator, "appointment:create", 10);
    let res = protected_app(enforcer)
        .oneshot(axum::http::Request::builder().uri("/ok").body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::UNAUTHORIZED);
}

use keel_http::guard::{guarded_unchecked_with_abilities, GuardStrategy};
use platform_services::authorization::Role;

fn app_with(roles: &[(&str, &[&str])], required: &str, max: usize) -> Router {
    let mut ev = PolicyEvaluator::new();
    for (name, allows) in roles {
        let mut role = Role::new(*name);
        for p in *allows {
            let (r, a) = p.split_once(':').unwrap();
            role = role.with_permission(Permission::new(r, a));
        }
        ev.register_role(role);
    }
    let enforcer = Enforcer::new(std::sync::Arc::new(ev), required, max);
    protected_app(enforcer)
}

fn req_with_principal(p: keel_http::guard::GuardedPrincipal) -> axum::http::Request<axum::body::Body> {
    let mut r = axum::http::Request::builder().uri("/ok").body(axum::body::Body::empty()).unwrap();
    r.extensions_mut().insert(p);
    r
}

#[tokio::test]
async fn allowed_principal_reaches_handler() {
    let app = app_with(&[("admin", &["appointment:create"])], "appointment:create", 10);
    let p = guarded_unchecked_with_abilities(
        keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        Some(keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4())),
        GuardStrategy::Token,
        vec!["admin".to_string()],
    );
    let res = app.oneshot(req_with_principal(p)).await.unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::OK);
}

#[tokio::test]
async fn principal_without_permission_is_forbidden() {
    let app = app_with(&[("viewer", &["appointment:read"])], "appointment:create", 10);
    let p = guarded_unchecked_with_abilities(
        keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        Some(keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4())),
        GuardStrategy::Token,
        vec!["viewer".to_string()],
    );
    let res = app.oneshot(req_with_principal(p)).await.unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::FORBIDDEN);
}

#[test]
fn require_wraps_a_router_without_panicking() {
    let evaluator = std::sync::Arc::new(PolicyEvaluator::new());
    let enforcer = Enforcer::new(evaluator, "x:y", 4);
    let _ = enforcer.require(Router::new());
}

use keel_contracts::{AuthzDecision, AuthzRequest, AuthorizationPort};
use keel_context::ExecutionContext;

struct TestPort {
    allow: Vec<&'static str>,
}
impl AuthorizationPort for TestPort {
    fn authorize(&self, _ctx: &ExecutionContext, req: &AuthzRequest<'_>) -> AuthzDecision {
        match req.capability {
            Some(c) if self.allow.contains(&c) => AuthzDecision::allow("test"),
            _ => AuthzDecision::deny("test", "not granted"),
        }
    }
}

#[test]
fn port_denies_when_capability_absent() {
    let port = TestPort { allow: vec![] };
    // ExecutionProfileKind lives in keel_foundation (crate keel-core), not keel_context.
    // Read is readonly, so tenant-plane build needs no resolved scope snapshot.
    let ctx = keel_context::ExecutionContext::builder(
        keel_foundation::ExecutionProfileKind::Read,
        time::OffsetDateTime::now_utc(),
    )
    .principal(keel_context::PrincipalContext {
        id: keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        display: None,
    })
    .tenant(keel_context::TenantContext {
        id: keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4()),
        slug: String::new(),
        plan: String::new(),
    })
    .build()
    .unwrap();
    let d = port.authorize(
        &ctx,
        &AuthzRequest {
            capability: Some("appointment:create"),
            resource_owner_path: None,
            resource_state: None,
            module_enabled: Some(true),
            attributes: None,
        },
    );
    assert!(!d.allowed);
}
