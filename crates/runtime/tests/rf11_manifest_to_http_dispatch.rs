#![cfg(feature = "http")]
//! RF11 item 6 — end-to-end: a discovered module manifest reaches a real HTTP
//! request, and the request executes only through the pinned command bus.
//!
//! This is the acceptance path the facade unit tests stop short of. Every hop
//! is the production hop:
//!
//!   `modules/<name>/module.toml`
//!     -> `discover_manifests` (filesystem, same walker the facade boots with)
//!     -> `PlatformGraph::compile` (ABI/uniqueness/route gates)
//!     -> `ApplicationPlan::from_graph` (canonical plan + service table)
//!     -> `CommandBus::from_declared_operations` (exact plan/handler closure)
//!     -> `ServingPlane` generation 1 + radix router keyed on `route.qualified`
//!     -> real TCP `GET` via `runtime::serving::http::spawn`
//!     -> `CommandBus::verify_context` / `dispatch_verified` (signed context)
//!
//! The negative cases pin two of the bypasses the acceptance row names: an
//! undeclared operation has no bus handler (dispatch cannot invent one), and a
//! published route whose handler id was never registered fails closed at the
//! serving boundary before any handler runs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use keel_command::CommandBus;
use keel_context::{ContextIssuer, ContextTrustKey, ContextTrustRoot, InMemoryContextReplayGuard};
use keel_execution::{
    AuthorizationPort, AuthzDecision, AuthzRequest, BoxFuture, Engine, ExecutionPlan,
    ExecutionUnit, InMemoryBackend, InMemoryIdempotency, OperationHandler, OperationOutcome,
};
use keel_foundation::{AppError, ExecutionProfileKind, OperationId, SecurityPlane};
use keel_registry::{discover_manifests, ApplicationPlan, MiddlewareCatalog, PlatformGraph};
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::routing::RadixRouter;
use runtime::serving::http::{spawn, HeaderMap, PrincipalResolver};
use runtime::serving::{
    PrincipalIssuer, ServingFuture, ServingPlane, ServingRequest, ServingResponse,
    VerifiedPrincipal,
};
use serde_json::{json, Value};

// The two operations the discovered manifest declares. `index` is reached by
// the route; `health` is a route-less service entry — exactly the case a
// route-only projection would have missed.
const MODULE: &str = "things";
const INDEX_OP: &str = "things.index";
const HEALTH_OP: &str = "things.health";
const ROUTE_PATH: &str = "/api/v1/things";

// ---------------------------------------------------------------- fixture

fn fresh_root(tag: &str) -> PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "kelson-rf11-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(root.join("modules").join(MODULE)).expect("create module dir");
    root
}

/// Write the manifest through the real file layout `discover_manifests` walks.
fn write_manifest(root: &Path) {
    let toml = format!(
        r#"
[module]
name = "{MODULE}"
version = "0.1.0"
api = 1

[capabilities]
index = {{ profile = "READ" }}
health = {{ profile = "READ" }}

[[routes]]
method = "GET"
path = "{ROUTE_PATH}"
operation = "index"
"#
    );
    std::fs::write(root.join("modules").join(MODULE).join("module.toml"), toml)
        .expect("write module manifest");
}

// ------------------------------------------------------------- attestation

/// Signing key + trust root, copied from the `keel-command` test recipe: a
/// fixed PKCS#8 Ed25519 seed so the test needs no key generation.
fn attestor() -> (Arc<ContextIssuer>, Arc<keel_context::ContextVerifier>) {
    let mut pkcs8 = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    pkcs8.extend_from_slice(&[0x53; 32]);
    let issuer =
        ContextIssuer::from_pkcs8_der("rf11-issuer", "rf11-key", "keel-engine", 30_000, &pkcs8)
            .expect("test signing key");
    let trust = ContextTrustRoot {
        schema_version: ContextTrustRoot::VERSION,
        keys: vec![ContextTrustKey {
            issuer_id: "rf11-issuer".into(),
            key_id: "rf11-key".into(),
            public_key_hex: issuer.public_key_hex(),
            audiences: vec!["keel-engine".into()],
            max_ttl_ms: 30_000,
            revoked: false,
        }],
    };
    let verifier = keel_context::ContextVerifier::new_local_for_development(
        trust,
        "keel-engine",
        1_000,
        Arc::new(InMemoryContextReplayGuard::default()),
    )
    .expect("test verifier");
    (Arc::new(issuer), Arc::new(verifier))
}

struct AllowAll;
impl AuthorizationPort for AllowAll {
    fn authorize(
        &self,
        _ctx: &keel_context::ExecutionContext,
        _req: &AuthzRequest,
    ) -> AuthzDecision {
        AuthzDecision::allow("rf11-test")
    }
}

// -------------------------------------------------------------- handlers

/// Echoes the operation it was constructed for, so the HTTP body proves the
/// dispatch went through this handler rather than returning a canned reply.
struct EchoHandler {
    plan: ExecutionPlan,
}

impl OperationHandler for EchoHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        _ctx: Arc<keel_context::ExecutionContext>,
        _input: Value,
        _unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let qualified = self.plan.operation.to_string();
        Box::pin(async move { Ok(json!({ "served": qualified })) })
    }
}

/// One `Read` handler per declared service, so the plan/handler closure can
/// only succeed when every service entry has a handler.
fn handlers_for(plan: &ApplicationPlan) -> Vec<Arc<dyn OperationHandler>> {
    plan.services
        .iter()
        .map(|service| {
            let id = OperationId::parse(service.qualified.clone()).expect("valid operation id");
            Arc::new(EchoHandler {
                plan: ExecutionPlan::new(id, ExecutionProfileKind::Read),
            }) as Arc<dyn OperationHandler>
        })
        .collect()
}

// ----------------------------------------------------------- composition

/// Build the whole chain from a filesystem root, exactly as the facade does.
async fn compose(root: &Path) -> (Arc<ServingPlane>, Arc<CommandBus>) {
    // 1. discover -> 2. compile -> 3. canonical plan
    let manifests = discover_manifests(root).expect("manifests discover");
    let graph = PlatformGraph::compile(manifests).expect("graph compiles");
    let plan =
        ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin()).expect("plan builds");

    // 4. exact plan/handler closure — a missing or extra handler, or one that
    //    compiled different semantics than the plan declared, refuses here.
    let declared: Vec<keel_command::DeclaredService> = plan
        .services_with_versions()
        .into_iter()
        .map(|(s, version)| keel_command::DeclaredService {
            qualified: s.qualified.clone(),
            profile: s.profile,
            version: version.map(str::to_string),
        })
        .collect();
    let (issuer, verifier) = attestor();
    let engine = Arc::new(
        Engine::new(
            Arc::new(AllowAll),
            Arc::new(InMemoryBackend::new()),
            Arc::new(InMemoryIdempotency::new()),
        )
        .with_context_verifier(verifier),
    );
    let bus = Arc::new(
        CommandBus::from_declared_operations(engine, &declared, handlers_for(&plan))
            .expect("declared operations and handlers close exactly"),
    );

    // 5. one route per resolved RoutePlan, keyed on the qualified operation id.
    let mut router = RadixRouter::new();
    for route in &plan.routes {
        router
            .try_insert(&route.method, &route.path, route.qualified.clone())
            .expect("each plan route registers once");
    }
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "rf11").with_behaviour(ResolvedBehaviour::new(router)),
    ));

    // 6. publish each route's handler. The handler runs the real bus: it mints
    //    a signed host context for the request, verifies it once, and
    //    dispatches the pinned operation.
    for route in &plan.routes {
        let bus = Arc::clone(&bus);
        let issuer = Arc::clone(&issuer);
        let operation = route.qualified.clone();
        plane.register(
            operation.clone(),
            move |_req: ServingRequest, _lease, _ctx| -> ServingFuture {
                let bus = Arc::clone(&bus);
                let issuer = Arc::clone(&issuer);
                let operation = operation.clone();
                Box::pin(async move {
                    let context = request_context();
                    let signed = issuer.sign_context(&context).expect("sign request context");
                    let verified = bus
                        .verify_context(signed)
                        .await
                        .expect("context verifies against the bus engine");
                    let id = OperationId::parse(operation).expect("valid id");
                    let outcome: OperationOutcome = bus
                        .dispatch_verified(&verified, &id, Value::Null, None)
                        .await?;
                    Ok(ServingResponse::json(outcome.result))
                })
            },
        );
    }

    (plane, bus)
}

fn request_context() -> Arc<keel_context::ExecutionContext> {
    use keel_context::{PrincipalContext, ScopeSnapshot, TenantContext};
    use keel_foundation::{AuthorizationRevision, TenantId};
    keel_context::ExecutionContext::builder(
        ExecutionProfileKind::Read,
        time::OffsetDateTime::now_utc(),
    )
    .principal(PrincipalContext {
        id: keel_foundation::PrincipalId::new(),
        display: Some("rf11-test".into()),
    })
    .plane(SecurityPlane::Tenant)
    .tenant(TenantContext {
        id: TenantId::new(),
        slug: "rf11".into(),
        plan: "test".into(),
    })
    .scope(ScopeSnapshot {
        nodes: vec![],
        tenant_id: None,
        revision: AuthorizationRevision(1),
        computed_at: time::OffsetDateTime::now_utc(),
    })
    .build()
    .expect("valid request context")
}

// -------------------------------------------------------------- ingress

struct TokenResolver;
impl PrincipalResolver for TokenResolver {
    fn resolve(&self, issuer: &PrincipalIssuer, headers: &HeaderMap) -> Option<VerifiedPrincipal> {
        let token = headers
            .get("authorization")?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?;
        let caps: Vec<String> = if token == "rf11-token" {
            vec!["rf11".to_string()]
        } else {
            Vec::new()
        };
        Some(issuer.issue(
            keel_foundation::TenantId::new(),
            keel_foundation::PrincipalId::new(),
            caps,
        ))
    }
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
    .expect("server binds");
    (format!("http://{addr}"), server)
}

// ---------------------------------------------------------------- tests

#[tokio::test]
async fn a_discovered_manifest_serves_http_through_the_pinned_bus() {
    let root = fresh_root("serves");
    write_manifest(&root);
    let (plane, bus) = compose(&root).await;

    // Both declared capabilities reached the bus; only one is routed.
    let executable: Vec<String> = bus.operations().iter().map(ToString::to_string).collect();
    assert!(
        executable.contains(&INDEX_OP.to_string()),
        "the routed operation is dispatchable: {executable:?}"
    );
    assert!(
        executable.contains(&HEALTH_OP.to_string()),
        "the route-less declared operation is still a bus service: {executable:?}"
    );

    let (base, server) = boot(plane).await;
    let resp = reqwest::Client::new()
        .get(format!("{base}{ROUTE_PATH}"))
        .bearer_auth("rf11-token")
        .send()
        .await
        .expect("request succeeds");

    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(
        resp.headers()
            .get("x-kelson-generation")
            .unwrap()
            .to_str()
            .unwrap(),
        "1",
        "the response is stamped with the pinned generation"
    );
    let body: Value = resp.json().await.expect("json body");
    assert_eq!(
        body["served"], INDEX_OP,
        "the HTTP body names the dispatched operation"
    );

    server.abort();
    std::fs::remove_dir_all(&root).ok();
}

/// A plane whose router publishes an operation id that was never registered as
/// a handler must fail closed at the serving boundary — the request never
/// reaches a handler, and the answer is a 404, not a 500 or a fabricated reply.
#[tokio::test]
async fn a_published_route_with_no_handler_cannot_execute() {
    let mut router = RadixRouter::new();
    router
        .try_insert("GET", "/api/v1/orphan", "things.orphan")
        .expect("route registers");
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "rf11-orphan").with_behaviour(ResolvedBehaviour::new(router)),
    ));
    // Deliberately register no handler for `things.orphan`.

    let (base, server) = boot(plane).await;
    let resp = reqwest::Client::new()
        .get(format!("{base}/api/v1/orphan"))
        .bearer_auth("rf11-token")
        .send()
        .await
        .expect("request completes");

    assert_eq!(
        resp.status().as_u16(),
        404,
        "an unhandled route is not found"
    );
    let body: Value = resp.json().await.expect("json error body");
    assert_eq!(body["ok"], false);
    // The public envelope carries the stable code, not internal detail.
    assert_eq!(body["error"]["code"], "ERR_NOT_FOUND");

    server.abort();
}

/// The bus refuses to dispatch an operation the plan never declared: an
/// unknown operation cannot be executed even with a valid signed context.
#[tokio::test]
async fn an_undeclared_operation_is_refused_by_the_bus() {
    let root = fresh_root("undeclared");
    write_manifest(&root);
    let (_plane, bus) = compose(&root).await;

    let (issuer, _verifier) = attestor();
    let context = request_context();
    let verified = bus
        .verify_context(issuer.sign_context(&context).expect("sign"))
        .await
        .expect("verifies");

    let unknown = OperationId::parse("things.ghost".to_string()).expect("valid id shape");
    let error = bus
        .dispatch_verified(&verified, &unknown, Value::Null, None)
        .await
        .expect_err("an undeclared operation has no handler");
    assert!(
        error.to_string().contains("things.ghost"),
        "the refusal names the undeclared operation: {error}"
    );

    std::fs::remove_dir_all(&root).ok();
}
