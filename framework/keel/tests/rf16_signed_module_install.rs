//! RF16-001: install a signed module while the host is running.
//!
//! The acceptance row asks for four things and this test does all four against
//! the real production path, not a mock of it:
//!
//!   * no host rebuild — the guest is an artifact on disk the running process
//!     reads (`packages.toml` -> `wasm_manifest` -> `fs::read` -> `prepare`);
//!   * activation only after verification — `wasm_manifest` runs the ADR 0034
//!     attestation gate (trust root, detached signature, subject digest,
//!     module identity, capability set) before a byte is compiled;
//!   * activation only after readiness — `WasmPlugin::prepare` yields a
//!     `Prepared` plugin that refuses every call; `commit` is what makes it
//!     serve, and it happens after the plane publishes the bundle;
//!   * the running host keeps answering — the listener is already serving
//!     generation 1 when the module is installed, an in-flight generation-1
//!     lease survives the cutover, and only a request that arrived after the
//!     publication pins the module.
//!
//! The negative half is the same running plane: bytes that diverge from their
//! signature are refused and the active generation is untouched.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::Notify;

use keel_framework::keel_context::{PrincipalContext, ScopeSnapshot, TenantContext};
use keel_framework::keel_execution::{AuditRecord, ExecutionUnit, MutationRecord, OutboxMessage};
use keel_framework::keel_foundation::{PrincipalId, SecurityPlane};
use keel_framework::keel_registry::{PackageIndex, WasmModuleEntry, PACKAGE_ATTESTATION_FILE};
use keel_framework::keel_wasm::WasmHost;
use keel_framework::runtime::generation::{Generation, ResolvedBehaviour};
use keel_framework::runtime::routing::RadixRouter;
use keel_framework::runtime::serving::http::{spawn, Anonymous};
use keel_framework::runtime::serving::{
    ServingFuture, ServingPlane, ServingRequest, ServingResponse,
};
use keel_framework::{serde_json, time, AuthorizationRevision, ExecutionProfileKind, TenantId};
use keel_integrity::signature::{sha256_hex, signature_path, ModuleAttestation, SigningKey};

const TEST_KEY_ID: &str = "release-test";

// ---------------------------------------------------------------- staging

fn fresh_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kelson-rf16-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create application root");
    dir
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../platform/keel-wasm/fixtures"
    ))
}

/// The checked-in `echo` fixture staged the way a shipped bundle is: an
/// artifact and its sidecar under the workspace root, indexed by a relative
/// path (ADR 0029 refuses an absolute one).
fn stage_echo(root: &Path) -> WasmModuleEntry {
    let dir = root.join("plugins").join("echo");
    std::fs::create_dir_all(&dir).expect("create plugin directory");
    for file in ["echo.wat", "echo.module.toml"] {
        std::fs::copy(fixtures_dir().join(file), dir.join(file))
            .unwrap_or_else(|e| panic!("stage {file}: {e}"));
    }
    WasmModuleEntry {
        name: "echo".to_string(),
        version: "0.1.0".to_string(),
        path: "plugins/echo/echo.wat".to_string(),
        manifest: "plugins/echo/echo.module.toml".to_string(),
        attestation: None,
    }
}

fn write_trust_root(root: &Path, signing: &SigningKey) {
    std::fs::create_dir_all(root.join("trust")).expect("create trust directory");
    std::fs::write(
        root.join(keel_integrity::signature::TRUST_ROOT_FILE),
        format!(
            "[[key]]\nid = \"{TEST_KEY_ID}\"\npublic_key = \"{}\"\n",
            signing.public_key_hex()
        ),
    )
    .expect("write trust root");
}

/// Sign the staged artifact's digest: the statement names the bytes that are
/// actually on disk, so any later divergence fails the gate.
fn attest(root: &Path, entry: &mut WasmModuleEntry, signing: &SigningKey, capabilities: &[&str]) {
    let artifact = root.join(&entry.path);
    let bytes = std::fs::read(&artifact).expect("read staged artifact");
    let capabilities: Vec<String> = capabilities.iter().map(|c| c.to_string()).collect();
    let name = artifact
        .file_name()
        .and_then(|n| n.to_str())
        .expect("artifact name");
    let statement = ModuleAttestation::new(
        name,
        &sha256_hex(&bytes),
        &entry.name,
        &entry.version,
        &capabilities,
        None,
    );
    let path = root
        .join("plugins")
        .join(&entry.name)
        .join(PACKAGE_ATTESTATION_FILE);
    let raw = statement.to_json_pretty();
    std::fs::write(&path, &raw).expect("write attestation");
    std::fs::write(
        signature_path(&path),
        signing.sign(TEST_KEY_ID, raw.as_bytes()).to_json_pretty(),
    )
    .expect("write detached signature");
    entry.attestation = Some(format!("plugins/{}/{PACKAGE_ATTESTATION_FILE}", entry.name));
}

/// The trust root, with `revoked` appended to `[policy].revoked_keys`.
fn write_trust_root_revoking(root: &Path, signing: &SigningKey) {
    std::fs::create_dir_all(root.join("trust")).expect("create trust directory");
    std::fs::write(
        root.join(keel_integrity::signature::TRUST_ROOT_FILE),
        format!(
            "[[key]]\nid = \"{TEST_KEY_ID}\"\npublic_key = \"{}\"\n\n[policy]\nrevoked_keys = [\"{TEST_KEY_ID}\"]\n",
            signing.public_key_hex()
        ),
    )
    .expect("write trust root");
}

// ------------------------------------------------------------- dispatch

/// `MemoryUnit` is private to the engine, so a handler dispatched outside it
/// needs its own unit. This is the same eight-line shape the orders example
/// uses; `echo` declares no delta, so nothing is ever recorded.
#[derive(Default)]
struct CapturingUnit {
    outbox: Vec<OutboxMessage>,
    mutations: usize,
}

impl ExecutionUnit for CapturingUnit {
    fn tenant_id(&self) -> Option<TenantId> {
        None
    }
    fn record_mutation(&mut self, _mutation: MutationRecord) {
        self.mutations += 1;
    }
    fn record_audit(&mut self, _audit: AuditRecord) {}
    fn queue_outbox(&mut self, message: OutboxMessage) {
        self.outbox.push(message);
    }
    fn mutation_count(&self) -> usize {
        self.mutations
    }
}

fn module_context() -> Arc<keel_framework::ExecutionContext> {
    keel_framework::ExecutionContext::builder(
        ExecutionProfileKind::Read,
        time::OffsetDateTime::now_utc(),
    )
    .principal(PrincipalContext {
        id: PrincipalId::new(),
        display: Some("rf16-test".into()),
    })
    .plane(SecurityPlane::Tenant)
    .tenant(TenantContext {
        id: TenantId::new(),
        slug: "rf16".into(),
        plan: "test".into(),
    })
    .scope(ScopeSnapshot {
        nodes: vec![],
        tenant_id: None,
        revision: AuthorizationRevision(1),
        computed_at: time::OffsetDateTime::now_utc(),
    })
    .build()
    .expect("valid module context")
}

// --------------------------------------------------------------- ingress

async fn request(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr)
        .await
        .expect("connect to the host listener");
    let body = body.unwrap_or("");
    stream
        .write_all(
            format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\n\
                 Content-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read response");
    String::from_utf8_lossy(&raw).to_string()
}

async fn wait_until_serving(addr: std::net::SocketAddr) -> String {
    for _ in 0..200 {
        if let Ok(response) = tokio::time::timeout(
            std::time::Duration::from_millis(50),
            request(addr, "GET", "/api/work", None),
        )
        .await
        {
            if response.starts_with("HTTP/1.1 200") {
                return response;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the host listener never answered on {addr}");
}

fn work_routes() -> RadixRouter {
    let mut router = RadixRouter::new();
    router
        .try_insert("GET", "/api/work", "api.work")
        .expect("work route registers");
    router
        .try_insert("GET", "/api/hold", "api.hold")
        .expect("hold route registers");
    router
}

// ------------------------------------------------------------------ test

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signed_module_installs_into_a_running_host_and_activates_only_after_readiness() {
    let root = fresh_root("install");
    let signing = SigningKey::from_seed(&[7u8; 32]).expect("fixture signing key");
    write_trust_root(&root, &signing);

    // Stage, attest, publish the index. Nothing here touches the host process.
    let mut entry = stage_echo(&root);
    attest(&root, &mut entry, &signing, &["echo"]);
    PackageIndex {
        package: Vec::new(),
        wasm: vec![entry.clone()],
    }
    .save(&root)
    .expect("index writes");

    let index = PackageIndex::load(&root).expect("index reloads");
    assert_eq!(
        index.verify_pinned_boot(&root).expect("no pins to enforce"),
        0
    );

    // The host is already running generation 1 before the module exists.
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "rf16-pre-install").with_behaviour(ResolvedBehaviour::new(work_routes())),
    ));
    plane.register(
        "api.work",
        |_req: ServingRequest, lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
            Box::pin(async move {
                Ok(ServingResponse::json(serde_json::json!({
                    "served": "api.work",
                    "generation": lease.sequence(),
                })))
            })
        },
    );
    // A route whose handler parks until the test releases it, so a real
    // generation-1 lease is still live when the module is installed.
    let entered = Arc::new(Notify::new());
    let gate = Arc::new(Notify::new());
    {
        let entered = Arc::clone(&entered);
        let gate = Arc::clone(&gate);
        plane.register(
            "api.hold",
            move |_req: ServingRequest, lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
                let entered = Arc::clone(&entered);
                let gate = Arc::clone(&gate);
                Box::pin(async move {
                    entered.notify_one();
                    gate.notified().await;
                    Ok(ServingResponse::json(serde_json::json!({
                        "held": "api.hold",
                        "generation": lease.sequence(),
                    })))
                })
            },
        );
    }

    let (addr, server) = spawn(Arc::clone(&plane), Arc::new(Anonymous), "127.0.0.1:0".parse().unwrap())
        .await
        .expect("host listener binds");
    let before = wait_until_serving(addr).await;
    assert!(before.contains("\"generation\":1"), "{before}");

    // One generation-1 request is in flight when the module is installed. It is
    // parked inside its handler, holding a real generation-1 lease open.
    let in_flight_plane = Arc::clone(&plane);
    let in_flight = tokio::spawn(async move {
        in_flight_plane
            .handle(ServingRequest {
                method: "GET".into(),
                path: "/api/hold".into(),
                params: Default::default(),
                query: Default::default(),
                body: serde_json::Value::Null,
                principal: None,
                accepts_html: false,
            })
            .await
    });
    entered.notified().await;
    assert_eq!(
        plane.registry().in_flight(),
        1,
        "the generation-1 request has pinned its lease"
    );

    // ---- verification gate, on the running host -------------------------
    let sidecar = index
        .wasm_manifest(&root, &entry)
        .expect("an attested artifact is accepted");
    assert_eq!(sidecar.name(), "echo");

    // ---- load + readiness ----------------------------------------------
    let binary = PackageIndex::resolve_path(&root, &entry.path).expect("contained artifact path");
    let bytes = std::fs::read(&binary).expect("read artifact bytes");
    let host = WasmHost::new().expect("wasm host");
    let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("artifact compiles and links"));
    assert_eq!(
        plugin.state(),
        keel_framework::keel_wasm::PluginState::Prepared,
        "a prepared plugin must refuse dispatch until it is committed"
    );
    let handlers = keel_framework::keel_wasm::handlers(Arc::clone(&plugin)).expect("handlers build");
    assert_eq!(handlers.len(), 1, "one handler for the one declared capability");
    let echo = Arc::clone(&handlers[0]);
    assert_eq!(echo.plan().operation.as_str(), "echo.echo");

    // ---- publish: generation 2 carries the module's route --------------
    // Built fresh rather than from `work_routes()`: generation 2 no longer
    // serves `/api/hold` (the closure gate requires every routed id to have a
    // handler), which is exactly the shape of a real bundle swap.
    let mut router = RadixRouter::new();
    router
        .try_insert("GET", "/api/work", "api.work")
        .expect("work route registers");
    router
        .try_insert("POST", "/api/echo", "echo.echo")
        .expect("module route registers");
    let gen2 = Generation::new(2, "rf16-echo-installed")
        .with_behaviour(ResolvedBehaviour::new(router));

    let work: keel_framework::runtime::serving::ServingHandler = Arc::new(
        |_req: ServingRequest, _lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
            Box::pin(async {
                Ok(ServingResponse::json(serde_json::json!({
                    "served": "api.work",
                    "generation": 2
                })))
            })
        },
    );
    let echo_route: keel_framework::runtime::serving::ServingHandler =
        Arc::new(move |req: ServingRequest, _lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
            let echo = Arc::clone(&echo);
            Box::pin(async move {
                let mut unit = CapturingUnit::default();
                let value = echo.handle(module_context(), req.body, &mut unit).await?;
                Ok(ServingResponse::json(value))
            })
        });
    plane
        .publish_with_handlers(
            gen2,
            HashMap::from([("api.work".to_string(), work), ("echo.echo".to_string(), echo_route)]),
        )
        .expect("generation 2 publishes with the module's handler");

    // Readiness before serving: only now does the plugin accept calls.
    plugin.commit().expect("the installed generation becomes ready");
    assert_eq!(plugin.state(), keel_framework::keel_wasm::PluginState::Ready);
    assert_eq!(plane.registry().current_sequence(), 2);
    assert_eq!(
        plane.registry().draining(),
        vec![1],
        "the superseded generation drains rather than vanishes"
    );
    assert_eq!(
        plane.prune_drained(),
        0,
        "the live generation-1 lease blocks retirement of its bundle"
    );

    // ---- the running host now serves the module -------------------------
    let echoed = request(addr, "POST", "/api/echo", Some(r#"{"hello":"world"}"#)).await;
    assert!(echoed.starts_with("HTTP/1.1 200"), "{echoed}");
    assert!(
        echoed.contains(r#""echo":{"hello":"world"}"#),
        "the installed guest answered: {echoed}"
    );
    assert!(
        echoed.contains("x-kelson-generation: 2"),
        "the module is served from the new generation: {echoed}"
    );

    // ---- negative: bytes that diverge from their signature --------------
    let generation_before = plane.current_generation();
    let id_before = plane.current_generation_id();
    let mut tampered = std::fs::read(&binary).expect("read artifact bytes");
    tampered.extend_from_slice(b"\n;; tampered after signing\n");
    std::fs::write(&binary, &tampered).expect("tamper artifact");
    let refusal = index
        .wasm_manifest(&root, &entry)
        .expect_err("an artifact whose digest diverges from its statement is refused");
    assert!(
        refusal.contains(keel_integrity::signature::SUBJECT_MISMATCH),
        "refused at the digest, not somewhere later: {refusal}"
    );
    assert_eq!(
        plane.current_generation(),
        generation_before,
        "a refused install must not move the serving generation"
    );
    assert_eq!(plane.current_generation_id(), id_before);
    let still_serving = request(addr, "POST", "/api/echo", Some(r#"{"ok":true}"#)).await;
    assert!(
        still_serving.starts_with("HTTP/1.1 200"),
        "the refused artifact left the running host untouched: {still_serving}"
    );

    // ---- leases: the old generation retires only when it is drained -----
    gate.notify_one();
    let held = in_flight
        .await
        .expect("in-flight join")
        .expect("generation 1 served");
    assert_eq!(
        held.generation, 1,
        "a request that arrived before the cutover completes on generation 1"
    );
    assert_eq!(plane.prune_drained(), 1, "the drained bundle is freed");

    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(&root).ok();
}

// -------------------------------------------------------------- RF16-002

fn get(path: &str) -> ServingRequest {
    ServingRequest {
        method: "GET".into(),
        path: path.into(),
        params: Default::default(),
        query: Default::default(),
        body: serde_json::Value::Null,
        principal: None,
        accepts_html: false,
    }
}

/// RF16-002: revoke an installed module while a request is still inside it.
///
/// The control plane's revocation sequence is the admission gate: block
/// admission, publish a generation that no longer routes the revoked module,
/// reopen admission. The claims this pins:
///
///   * while admission is blocked no new request pins anything;
///   * after the publish, no new request pins the revoked generation — the
///     revoked route is gone from the router, not merely deprioritised;
///   * a request that was already inside the revoked module keeps its lease,
///     still runs the revoked guest, and completes on its own generation;
///   * the revoked bundle is freed only after that last lease drains.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoking_an_installed_module_fences_new_admission_and_drains_old_leases() {
    let root = fresh_root("revoke");
    let signing = SigningKey::from_seed(&[9u8; 32]).expect("fixture signing key");
    write_trust_root(&root, &signing);

    let mut entry = stage_echo(&root);
    attest(&root, &mut entry, &signing, &["echo"]);
    PackageIndex {
        package: Vec::new(),
        wasm: vec![entry.clone()],
    }
    .save(&root)
    .expect("index writes");
    let index = PackageIndex::load(&root).expect("index reloads");

    // Installed and serving before revocation, exactly as RF16-001 leaves it.
    let sidecar = index.wasm_manifest(&root, &entry).expect("attested");
    let binary = PackageIndex::resolve_path(&root, &entry.path).expect("contained path");
    let bytes = std::fs::read(&binary).expect("read artifact");
    let host = WasmHost::new().expect("wasm host");
    let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("artifact compiles"));
    let handlers = keel_framework::keel_wasm::handlers(Arc::clone(&plugin)).expect("handlers");
    let echo = Arc::clone(&handlers[0]);

    let mut router = RadixRouter::new();
    router.try_insert("GET", "/api/work", "api.work").expect("work route");
    router
        .try_insert("POST", "/api/echo", "echo.echo")
        .expect("module route");

    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "rf16-revoke-armed").with_behaviour(ResolvedBehaviour::new(router)),
    ));
    plane.register(
        "api.work",
        |_req: ServingRequest, lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
            Box::pin(async move {
                Ok(ServingResponse::json(serde_json::json!({
                    "served": "api.work",
                    "generation": lease.sequence(),
                })))
            })
        },
    );

    // The module handler parks *inside the guest path* until released, so the
    // lease under test is a lease on the revoked module, not on a stand-in.
    let entered = Arc::new(Notify::new());
    let gate = Arc::new(Notify::new());
    {
        let entered = Arc::clone(&entered);
        let gate = Arc::clone(&gate);
        let echo = Arc::clone(&echo);
        plane.register(
            "echo.echo",
            move |req: ServingRequest, _lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
                let entered = Arc::clone(&entered);
                let gate = Arc::clone(&gate);
                let echo = Arc::clone(&echo);
                Box::pin(async move {
                    entered.notify_one();
                    gate.notified().await;
                    let mut unit = CapturingUnit::default();
                    let value = echo.handle(module_context(), req.body, &mut unit).await?;
                    Ok(ServingResponse::json(value))
                })
            },
        );
    }
    plugin.commit().expect("installed module is ready");

    // The control plane takes publication and admission authority; a claim is
    // not readiness, so admission stays blocked until it is acknowledged.
    let controller = plane
        .claim_activation_authority()
        .expect("control plane claims activation authority");
    controller.set_admission_blocked(false);

    let (addr, server) = spawn(
        Arc::clone(&plane),
        Arc::new(Anonymous),
        "127.0.0.1:0".parse().unwrap(),
    )
    .await
    .expect("host listener binds");
    let before = wait_until_serving(addr).await;
    assert!(before.contains("\"generation\":1"), "{before}");

    // A request enters the module and pins generation 1.
    let in_flight_plane = Arc::clone(&plane);
    let in_flight = tokio::spawn(async move {
        in_flight_plane
            .handle(ServingRequest {
                method: "POST".into(),
                path: "/api/echo".into(),
                params: Default::default(),
                query: Default::default(),
                body: serde_json::json!({"hello": "revoked"}),
                principal: None,
                accepts_html: false,
            })
            .await
    });
    entered.notified().await;
    assert_eq!(plane.registry().in_flight(), 1);

    // ---- revocation: fence admission, publish without the module --------
    controller.set_admission_blocked(true);
    let fenced = plane
        .handle(get("/api/work"))
        .await
        .expect_err("a blocked plane admits nothing");
    assert!(
        fenced.to_string().contains("ERR_SERVING_ADMISSION_BLOCKED"),
        "admission is fenced, not degraded: {fenced}"
    );

    let mut revoked_router = RadixRouter::new();
    revoked_router
        .try_insert("GET", "/api/work", "api.work")
        .expect("work route");
    let work: keel_framework::runtime::serving::ServingHandler = Arc::new(
        |_req: ServingRequest, lease: Arc<_>, _ctx: Arc<_>| -> ServingFuture {
            Box::pin(async move {
                Ok(ServingResponse::json(serde_json::json!({
                    "served": "api.work",
                    "generation": lease.sequence(),
                })))
            })
        },
    );
    controller
        .publish_with_handlers(
            Generation::new(2, "rf16-echo-revoked")
                .with_behaviour(ResolvedBehaviour::new(revoked_router)),
            HashMap::from([("api.work".to_string(), work)]),
        )
        .expect("the revoked generation publishes");

    assert_eq!(plane.registry().current_sequence(), 2);
    assert_eq!(plane.registry().draining(), vec![1]);
    controller.set_admission_blocked(false);

    // ---- no new request pins the revoked generation ---------------------
    let fresh = plane.handle(get("/api/work")).await.expect("generation 2 serves");
    assert_eq!(fresh.generation, 2);
    let revoked = plane
        .handle(get("/api/echo"))
        .await
        .expect_err("the revoked route is not routable");
    assert_eq!(
        revoked.category,
        keel_framework::keel_foundation::ErrorCategory::NotFound,
        "{revoked}"
    );

    // The revocation did not strand the request that was already inside the
    // module: its generation's bundle is still there while the lease is live.
    assert_eq!(
        plane.prune_drained(),
        0,
        "the revoked bundle outlives its generation while a lease is live"
    );

    // ---- the old lease drains on its own generation ---------------------
    gate.notify_one();
    let done = in_flight
        .await
        .expect("in-flight join")
        .expect("the revoked module finished the request it had already accepted");
    assert_eq!(done.generation, 1);
    let body = match &done.body {
        keel_framework::runtime::serving::ResponseBody::Json(value) => value.to_string(),
        other => panic!("expected a json body from the guest, got {other:?}"),
    };
    assert!(body.contains("revoked"), "the revoked guest answered: {body}");

    assert_eq!(plane.prune_drained(), 1, "the drained revoked bundle is freed");

    // ---- the publisher key itself is revoked ---------------------------
    // Fencing the plane is one half; the artifact must also be refused at the
    // gate the next time anyone tries to install it, or revocation only lasts
    // as long as the current process.
    write_trust_root_revoking(&root, &signing);
    let refused = index
        .wasm_manifest(&root, &entry)
        .expect_err("an artifact signed by a revoked key is refused");
    assert!(
        refused.contains(keel_integrity::signature::REVOKED_KEY),
        "refused at the key, not somewhere later: {refused}"
    );

    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(&root).ok();
}
