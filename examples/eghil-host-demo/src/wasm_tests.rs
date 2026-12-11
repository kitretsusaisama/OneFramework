//! Wave 9 B-30 facet suite: the WASM plugin runtime over the real edge.
//!
//! Covers the documented gates end to end against the checked-in fixtures
//! (platform/eghil-wasm/fixtures): loader + guest-manifest refusal paths
//! (the exact `load_wasm_plugins` call production boot makes), bus
//! dispatch roundtrips, the engine's pre-dispatch authorization denial,
//! `host.capability_check` declared/scope verdicts, and the pinned
//! `KSN_WASM_FUEL` -> 503 envelope.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eghil_context::{
    ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
    ExecutionContext, InMemoryContextReplayGuard, PrincipalContext, ScopeNodeRef, ScopeSnapshot,
    TenantContext,
};
use eghil_execution::{
    AuthorizationPort, AuthzDecision, AuthzRequest, Engine, IdempotencyKey, InMemoryBackend,
    InMemoryIdempotency, OperationOutcome,
};
use eghil_foundation::{
    codes, AppError, AuthorizationRevision, ExecutionProfileKind, OperationId, PrincipalId,
    ScopeNodeId, SecurityPlane, TenantId,
};
use eghil_registry::{PackageIndex, WasmModuleEntry};
use serde_json::{json, Value};

/// The checked-in plugin fixtures live with the runtime crate that hosts
/// them (Design C: kelson-demo tests read them by path, nothing embeds wasm).
fn fixtures_dir() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../platform/eghil-wasm/fixtures"
    ))
}

fn temp_root(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "kelson-wasm-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp root");
    dir
}

/// ADR 0029's containment gate refuses an ABSOLUTE index path outright: the
/// workspace root is the only base an index may resolve from, so a path that
/// names one cannot be the same path a test can write. Every fixture here is
/// checked into the source tree, so each test stages a copy inside its own temp
/// root and indexes the relative name — which is exactly what a real deployment
/// does with the bundle it ships next to its `packages.toml`.
///
/// Files that do not exist are relativized without copying: the missing-binary
/// and native-image cases want the index to name something discovery cannot
/// open, and that refusal must still be attributable to the bytes.
fn stage_under_root(root: &Path, raw: &str) -> String {
    let path = Path::new(raw);
    if !path.is_absolute() {
        return raw.to_string();
    }
    if let Ok(rel) = path.strip_prefix(root) {
        return rel.display().to_string();
    }
    let name = path
        .file_name()
        .unwrap_or_else(|| panic!("fixture path {raw:?} names no file"));
    if path.exists() {
        std::fs::copy(path, root.join(name)).unwrap_or_else(|e| panic!("stage {raw:?}: {e}"));
    }
    name.to_string_lossy().into_owned()
}

fn write_index(root: &Path, wasm: Vec<WasmModuleEntry>) {
    let wasm = wasm
        .into_iter()
        .map(|mut entry| {
            entry.path = stage_under_root(root, &entry.path);
            entry.manifest = stage_under_root(root, &entry.manifest);
            entry
        })
        .collect();
    PackageIndex {
        package: Vec::new(),
        wasm,
    }
    .save(root)
    .expect("index writes");
}

/// An index entry pointing at a checked-in fixture (guest + sidecar). The
/// fixture sidecars have `version = "0.1.0"`, matching the index entry.
fn fixture_entry(name: &str) -> WasmModuleEntry {
    let dir = fixtures_dir();
    WasmModuleEntry {
        name: name.to_string(),
        version: "0.1.0".to_string(),
        path: dir.join(format!("{name}.wat")).display().to_string(),
        manifest: dir
            .join(format!("{name}.module.toml"))
            .display()
            .to_string(),
        attestation: None,
    }
}

fn op(name: &str) -> OperationId {
    OperationId::parse(name.to_string()).expect("operation parses")
}

fn ctx() -> Arc<ExecutionContext> {
    let now = time::OffsetDateTime::now_utc();
    ExecutionContext::builder(ExecutionProfileKind::Read, now)
        .principal(PrincipalContext {
            id: PrincipalId::new(),
            display: None,
        })
        .tenant(TenantContext {
            id: TenantId::new(),
            slug: "acme".into(),
            plan: "standard".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: now,
        })
        .build()
        .expect("context builds")
}

/// The same context with one resolved scope node on the execution (the
/// materialized path `host.capability_check` matches against).
fn scoped_ctx(path: &str) -> Arc<ExecutionContext> {
    let now = time::OffsetDateTime::now_utc();
    let tenant_id = TenantId::new();
    ExecutionContext::builder(ExecutionProfileKind::Read, now)
        .principal(PrincipalContext {
            id: PrincipalId::new(),
            display: None,
        })
        .tenant(TenantContext {
            id: tenant_id,
            slug: "acme".into(),
            plan: "standard".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![ScopeNodeRef {
                id: ScopeNodeId::new(),
                kind: "LOCATION".into(),
                path: path.to_string(),
            }],
            tenant_id: Some(tenant_id),
            revision: AuthorizationRevision(1),
            computed_at: now,
        })
        .build()
        .expect("context builds")
}

struct AllowAll;
impl AuthorizationPort for AllowAll {
    fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
        AuthzDecision::allow("wasm.test.allow-all")
    }
}

struct DenyAll;
impl AuthorizationPort for DenyAll {
    fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
        AuthzDecision::deny("wasm.test.deny-all", "pre-dispatch denial")
    }
}

/// The issuer/verifier pair every engine in this suite is pinned to.
///
/// `Engine::execute` is deliberately fail-closed (see
/// `platform/eghil-engine/src/engine.rs`), so a dispatch may only reach the real
/// pipeline through a signed host context. That makes the signing key and the
/// verification trust root one shared fixture, exactly as the host's
/// `HostContextSecurity` pins one issuer to one verifier at boot: an engine
/// built with a verifier that does not trust this issuer rejects the envelope
/// with "untrusted context issuer key" before the handler ever runs.
///
/// The pattern is the one `platform/eghil-engine/src/lib.rs`,
/// `platform/eghil-command/src/lib.rs` and `platform/eghil-jobs/tests` already
/// use: a fixed Ed25519 PKCS#8 seed, a single-key trust root derived from the
/// issuer's own public key, and the process-local replay guard the dev/test
/// path is qualified for.
const TEST_ISSUER_ID: &str = "wasm-test-issuer";
const TEST_KEY_ID: &str = "wasm-test-key";
const TEST_AUDIENCE: &str = "keel-engine";
const TEST_TTL_MS: i64 = 30_000;

fn test_issuer() -> Arc<ContextIssuer> {
    // RFC 8410 Ed25519 PKCS#8 header plus a fixed 32-byte test seed.
    let mut pkcs8 = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    pkcs8.extend_from_slice(&[0x42; 32]);
    Arc::new(
        ContextIssuer::from_pkcs8_der(
            TEST_ISSUER_ID,
            TEST_KEY_ID,
            TEST_AUDIENCE,
            TEST_TTL_MS,
            &pkcs8,
        )
        .expect("test signing key"),
    )
}

fn test_attestor() -> (Arc<ContextIssuer>, Arc<ContextVerifier>) {
    let issuer = test_issuer();
    let trust = ContextTrustRoot {
        schema_version: ContextTrustRoot::VERSION,
        keys: vec![ContextTrustKey {
            issuer_id: TEST_ISSUER_ID.into(),
            key_id: TEST_KEY_ID.into(),
            public_key_hex: issuer.public_key_hex(),
            audiences: vec![TEST_AUDIENCE.into()],
            max_ttl_ms: TEST_TTL_MS,
            revoked: false,
        }],
    };
    let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
    let verifier = Arc::new(
        ContextVerifier::new_local_for_development(trust, TEST_AUDIENCE, 1_000, replay)
            .expect("test verifier"),
    );
    (issuer, verifier)
}

fn engine(authz: Arc<dyn AuthorizationPort>) -> Arc<Engine> {
    Arc::new(
        Engine::new(
            authz,
            Arc::new(InMemoryBackend::new()),
            Arc::new(InMemoryIdempotency::new()),
        )
        .with_context_verifier(test_attestor().1),
    )
}

/// Same engine over a caller-held backend, so tests can assert committed
/// stones after dispatch.
fn engine_with(
    backend: Arc<eghil_execution::InMemoryBackend>,
    authz: Arc<dyn AuthorizationPort>,
) -> Arc<Engine> {
    Arc::new(
        Engine::new(authz, backend, Arc::new(InMemoryIdempotency::new()))
            .with_context_verifier(test_attestor().1),
    )
}

/// Sign a builder-origin context the way host ingress does, then dispatch it
/// through the supporting attested path.
///
/// `CommandBus::dispatch`/`Engine::execute` are the disabled raw-context
/// entry points and answer every call with AUTH_DENIED by design. A test that
/// wants to observe the engine's real behaviour — authorization, deltas,
/// fuel/deadline/memory/lifecycle refusals — has to arrive the way the host
/// does: sign at ingress, verify against the boot-pinned trust root, then
/// dispatch the verified capability. `examples/eghil-host-demo/src/routes.rs`
/// (`BootRuntime::dispatch`) is the production spelling of this same pair.
///
/// A fresh envelope is signed per call on purpose: verification reserves the
/// one-time nonce, so replaying one envelope across two dispatches would be
/// refused as a replay rather than testing what the caller means.
async fn dispatch_attested(
    bus: &eghil_command::CommandBus,
    ctx: Arc<ExecutionContext>,
    operation: &OperationId,
    input: Value,
    key: Option<IdempotencyKey>,
) -> Result<OperationOutcome, AppError> {
    let signed = test_issuer()
        .sign_context(ctx.as_ref())
        .expect("host ingress signs the builder context");
    let verified = bus
        .verify_context(signed)
        .await
        .expect("the engine trusts the ingress issuer");
    bus.dispatch_verified(&verified, operation, input, key)
        .await
}

/// The loader's boot-refusal gates: absent index, happy path with plan
/// assertions, then every refusal (missing binary, non-READ capability,
/// malformed guest manifest, guest/sidecar drift).
#[test]
fn wasm_loader_gates_discovery_and_the_guest_abi() {
    // Absent index = Ok(None): the default path loads nothing, changes nothing.
    let empty = temp_root("none");
    assert!(crate::load_wasm_plugins(&empty)
        .expect("absent index is empty")
        .is_none());

    // Happy path: the echo fixture compiles, links, passes the ABI gate and
    // drift check, yielding one handler with the sidecar-verified plan.
    let root = temp_root("echo");
    write_index(&root, vec![fixture_entry("echo")]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("echo loads")
        .expect("bundle present");
    assert_eq!(bundle.0.len(), 1);
    let plan = bundle.0[0].plan();
    assert_eq!(plan.operation.to_string(), "echo.echo");
    assert_eq!(plan.authorization.capability.as_deref(), Some("echo.echo"));
    assert_eq!(plan.plane, SecurityPlane::Tenant);
    assert!(plan.profile.is_readonly(), "plugins are read-only ABI v1");

    // Missing binary: refused at discovery, before any wasm is touched.
    let root = temp_root("missing");
    let mut entry = fixture_entry("echo");
    entry.path = fixtures_dir().join("absent.wasm").display().to_string();
    write_index(&root, vec![entry]);
    let err = crate::load_wasm_plugins(&root).expect_err("missing binary refuses");
    assert!(err.contains("does not exist"), "{err}");

    // A COMMAND-profiled capability: ACCEPTED under Phase 3 Ã‚Â§5.3 Ã¢â‚¬â€ the
    // op profile maps to the ReadWrite guest profile (the same rule `kelson
    // check`/the console apply at graph discovery). The guest can only
    // use what its sidecar declares; the write imports enforce the
    // profile per call.
    let root = temp_root("readwrite");
    write_index(&root, vec![fixture_entry("mutate")]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("command profile loads")
        .expect("bundle present");
    assert_eq!(bundle.0.len(), 1, "one handler per declared capability");
    let plan = bundle.0[0].plan();
    assert_eq!(plan.operation.to_string(), "mutate.write_all");
    assert!(
        !plan.profile.is_readonly(),
        "the plan keeps its Command semantics"
    );

    // A malformed guest manifest (the garbage fixture returns "not json"):
    // refused with plugin context BEFORE any drift comparison runs.
    let root = temp_root("garbage");
    write_index(&root, vec![fixture_entry("garbage")]);
    let err = crate::load_wasm_plugins(&root).expect_err("malformed manifest refuses");
    assert!(err.contains("wasm plugin garbage"), "{err}");
    assert!(err.contains("manifest parse failed"), "{err}");

    // Drift: the sidecar passes every discovery rule but disagrees with the
    // guest's own kelson_manifest() (inputs declared only on the reviewed
    // side) Ã¢â‚¬â€ boot refused with both documents in the message.
    let root = temp_root("drift");
    let sidecar = root.join("drift.toml");
    std::fs::write(
        &sidecar,
        "[module]\nname = \"echo\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.echo]\nprofile = \"READ\"\ninputs = [\"msg\"]\n",
    )
    .expect("sidecar writes");
    let mut entry = fixture_entry("echo");
    entry.manifest = sidecar.display().to_string();
    write_index(&root, vec![entry]);
    let err = crate::load_wasm_plugins(&root).expect_err("drift refuses");
    assert!(err.contains("drifts from its sidecar"), "{err}");
}

/// The plugin boundary is WASM-only, enforced by construction: kelson ships no
/// native-loading primitive anywhere in the dependency graph (no libloading,
/// no dlopen, no `.so`/`.dll`/`.dylib` handling), and discovery hands raw bytes
/// to wasmtime, which validates the binary format before anything else runs.
///
/// That guarantee is structural rather than a filter, so it is easy to break
/// silently later - a future "just also load native plugins" change would look
/// harmless. This pins it: an ELF/PE/Mach-O image offered as a plugin is
/// refused at boot with its load stage named, never opened as a library.
#[test]
fn wasm_only_boundary_refuses_native_images() {
    // Container magics for the three native plugin formats, each padded so the
    // bytes reach wasmtime's validator instead of failing as an empty file.
    let elf = {
        let mut v = b"\x7fELF\x02\x01\x01\x00".to_vec(); // Linux `.so`
        v.extend_from_slice(b"kelson-native-plugin-payload");
        v
    };
    let pe = {
        let mut v = b"MZ\x90\x00".to_vec(); // Windows `.dll`
        v.extend_from_slice(&[0u8; 12]);
        v.extend_from_slice(b"PE\0\0kelson-native-plugin-payload");
        v
    };
    let macho = {
        let mut v = b"\xcf\xfa\xed\xfe".to_vec(); // macOS `.dylib`
        v.extend_from_slice(b"kelson-native-plugin-payload");
        v
    };

    for (tag, bytes) in [("elf", &elf), ("pe", &pe), ("macho", &macho)] {
        let root = temp_root(&format!("native-{tag}"));
        let binary = root.join(format!("plugin-{tag}.wasm"));
        std::fs::write(&binary, bytes).expect("image writes");

        // A valid sidecar keeps the refusal attributable to the BYTES: the
        // manifest is well-formed, so failure cannot be explained by it.
        let mut entry = fixture_entry("echo");
        entry.path = binary.display().to_string();
        write_index(&root, vec![entry]);

        // `expect_err` would need the success type to be Debug; match instead.
        let err = match crate::load_wasm_plugins(&root) {
            Err(e) => e,
            Ok(_) => panic!(
                "{tag}: a native image was accepted - the WASM-only plugin boundary is broken"
            ),
        };
        assert!(err.contains("wasm plugin echo"), "{tag}: {err}");
        // The refusal happens at compile/validate, before linking or the ABI
        // gate - the image is never treated as a candidate library.
        assert!(err.contains("compile"), "{tag}: {err}");
    }
}

/// Loaded plugins dispatch through the CommandBus exactly like
/// first-party handlers: JSON in, JSON out, guest computation intact.
#[tokio::test]
async fn wasm_operations_dispatch_through_the_bus() {
    let root = temp_root("dispatch");
    write_index(&root, vec![fixture_entry("echo"), fixture_entry("fib")]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("both plugins load")
        .expect("bundle present");
    assert_eq!(bundle.0.len(), 2, "one handler per declared capability");

    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in &bundle.0 {
        bus.register(handler.clone()).expect("registers");
    }

    let out = dispatch_attested(&bus, ctx(), &op("echo.echo"), json!({"msg": "hi"}), None)
        .await
        .expect("echo dispatches");
    assert_eq!(out.result, json!({"echo": {"msg": "hi"}}));

    // The fib plugin parses the decimal digits out of the JSON input and
    // runs an iterated Fibonacci inside the fuel budget: F(10) = 55.
    let out = dispatch_attested(&bus, ctx(), &op("fib.fib"), json!({"n": 10}), None)
        .await
        .expect("fib dispatches");
    assert_eq!(out.result, json!({"fib": 55}));
}

/// The engine's pre-dispatch authorization gate answers with the denied
/// error Ã¢â‚¬â€ the guest never executes (the 403 facet is AppError::denied).
#[tokio::test]
async fn wasm_dispatch_denies_before_the_guest_runs() {
    let root = temp_root("denied");
    write_index(&root, vec![fixture_entry("echo")]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("echo loads")
        .expect("bundle present");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(DenyAll)));
    for handler in &bundle.0 {
        bus.register(handler.clone()).expect("registers");
    }

    let err = dispatch_attested(&bus, ctx(), &op("echo.echo"), json!({"msg": "hi"}), None)
        .await
        .expect_err("denied before dispatch");
    assert_eq!(err.code, codes::DENIED);
}

/// `host.capability_check` verdicts: declared set + scope chain, with the
/// no-scope and out-of-scope cases fail-closed to `false`.
#[tokio::test]
async fn guest_capability_checks_fail_closed_declared_and_scoped() {
    let root = temp_root("capcheck");
    write_index(&root, vec![fixture_entry("capcheck")]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("capcheck loads")
        .expect("bundle present");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in &bundle.0 {
        bus.register(handler.clone()).expect("registers");
    }

    async fn probe(
        bus: &eghil_command::CommandBus,
        ctx: Arc<ExecutionContext>,
        input: Value,
    ) -> Value {
        dispatch_attested(bus, ctx, &op("capcheck.probe"), input, None)
            .await
            .expect("probe dispatches")
            .result
    }

    // Execution carries the resolved scope chain `LE1|LOC5`.
    let scoped = || scoped_ctx("LE1|LOC5");
    // Declared action, no path: allowed from the sidecar-verified set.
    assert_eq!(
        probe(&bus, scoped(), json!("probe")).await,
        json!({"allowed": true})
    );
    // Ancestor path within the scope (prefix chain): allowed.
    assert_eq!(
        probe(&bus, scoped(), json!("probe|LE1")).await,
        json!({"allowed": true})
    );
    // Exact node path: allowed.
    assert_eq!(
        probe(&bus, scoped(), json!("probe|LE1|LOC5")).await,
        json!({"allowed": true})
    );
    // Sibling outside the resolved scope: denied.
    assert_eq!(
        probe(&bus, scoped(), json!("probe|LOC5")).await,
        json!({"allowed": false})
    );
    // An action the plugin never declared can never be allowed Ã¢â‚¬â€ a guest
    // cannot elevate itself past the reviewed sidecar.
    assert_eq!(
        probe(&bus, scoped(), json!("admin.wipe")).await,
        json!({"allowed": false})
    );
    // No scope on the execution: any non-empty path check fail-closes.
    assert_eq!(
        probe(&bus, ctx(), json!("probe|LE1")).await,
        json!({"allowed": false})
    );
    // The declared action with no path still answers without a scope.
    assert_eq!(
        probe(&bus, ctx(), json!("probe")).await,
        json!({"allowed": true})
    );
}

/// The same context shape with a Command profile (the write-path
/// tests dispatch a COMMAND capability, whose plan is writable).
fn command_ctx() -> Arc<ExecutionContext> {
    let now = time::OffsetDateTime::now_utc();
    ExecutionContext::builder(ExecutionProfileKind::Command, now)
        .principal(PrincipalContext {
            id: PrincipalId::new(),
            display: None,
        })
        .tenant(TenantContext {
            id: TenantId::new(),
            slug: "acme".into(),
            plan: "standard".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: now,
        })
        .build()
        .expect("context builds")
}

fn load_bundle(tag: &str, name: &str) -> (PathBuf, eghil_wasm::WasmHandlerBundle) {
    let root = temp_root(tag);
    write_index(&root, vec![fixture_entry(name)]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("fixture loads")
        .expect("bundle present");
    (root, bundle)
}

/// Ã‚Â§5.3 profile mapping: the guest profile derives from the sidecar's op
/// profile Ã¢â‚¬â€ Read/Report stay read-only, System is Admin, the
/// Command-family writes. ReadOnly holds exactly when the engine judges
/// the operation read-only, so a guest can never record a delta the
/// engine would refuse to commit.
#[test]
fn wasm_capability_profiles_map_from_op_profiles() {
    use eghil_foundation::ExecutionProfileKind as Kind;
    use eghil_wasm::WasmCapabilityProfile as Profile;
    assert_eq!(Profile::from_op_profile(Kind::Read), Profile::ReadOnly);
    assert_eq!(Profile::from_op_profile(Kind::Report), Profile::ReadOnly);
    assert_eq!(Profile::from_op_profile(Kind::System), Profile::Admin);
    for kind in [
        Kind::Command,
        Kind::Workflow,
        Kind::Inventory,
        Kind::Financial,
        Kind::Batch,
        Kind::Replay,
    ] {
        assert_eq!(
            Profile::from_op_profile(kind),
            Profile::ReadWrite,
            "{kind:?} writes"
        );
    }
    assert!(!Profile::ReadOnly.can_write());
    assert!(Profile::ReadWrite.can_write());
    assert!(Profile::Admin.can_write());
}

/// Ã‚Â§5.3 end to end: a COMMAND guest's `capability_write` records a delta
/// the handler commits through the execution unit (visible as a delta
/// stone), and `capability_audit` is accepted Ã¢â‚¬â€ the verdicts echo in the
/// guest output.
#[tokio::test]
async fn wasm_write_imports_commit_deltas_through_the_unit() {
    let (_root, bundle) = load_bundle("mutwrite", "mutate");
    assert_eq!(bundle.0.len(), 1);
    let backend = Arc::new(eghil_execution::InMemoryBackend::new());
    let mut bus = eghil_command::CommandBus::new(engine_with(backend.clone(), Arc::new(AllowAll)));
    for handler in &bundle.0 {
        bus.register(handler.clone()).expect("registers");
    }

    let out = dispatch_attested(
        &bus,
        command_ctx(),
        &op("mutate.write_all"),
        json!("write_all"),
        None,
    )
    .await
    .expect("write dispatches")
    .result;
    assert_eq!(out, json!({"write": 1, "audit": 1}));

    let stones = backend.stones();
    let note = stones
        .iter()
        .find(|s| s.resource_type == "notes")
        .expect("guest delta committed as a stone");
    assert_eq!(note.after["text"], json!("hi"));
}

/// Undeclared actions stay refused on the write imports too Ã¢â‚¬â€ a guest
/// cannot elevate itself past the reviewed sidecar, even for audit. The
/// refused call emits no mutations, so the engine rejects the no-op
/// command itself (`KSN_NO_EFFECT`): nothing is committed anywhere.
#[tokio::test]
async fn wasm_undeclared_write_and_audit_refuse() {
    let (_root, bundle) = load_bundle("mutrefuse", "mutate");
    let backend = Arc::new(eghil_execution::InMemoryBackend::new());
    let mut bus = eghil_command::CommandBus::new(engine_with(backend.clone(), Arc::new(AllowAll)));
    for handler in &bundle.0 {
        bus.register(handler.clone()).expect("registers");
    }

    let err = dispatch_attested(
        &bus,
        command_ctx(),
        &op("mutate.write_all"),
        json!("admin.wipe"),
        None,
    )
    .await
    .expect_err("refused writes emit no mutations");
    assert_eq!(err.code, codes::NO_EFFECT);
    assert!(backend.stones().is_empty(), "refused writes commit nothing");
}

/// The profile gates per CALL, not per plugin: the same COMMAND guest run
/// under a ReadOnly profile records no deltas, while audit (append-only)
/// still records.
#[test]
fn wasm_readonly_profile_refuses_writes_but_keeps_audit() {
    let root = temp_root("mutro");
    write_index(&root, vec![fixture_entry("mutate")]);
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("reads");
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let plugin = host.load(&bytes, &sidecar).expect("mutate loads");

    let out = plugin
        .call(
            "write_all",
            "\"write_all\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
        .expect("call runs");
    assert_eq!(out.body, "{\"write\":0,\"audit\":1}");
    assert!(out.deltas.is_empty(), "no delta recorded");
    assert_eq!(out.audits.len(), 1, "audit still recorded");

    // And under its own ReadWrite profile the same bytes record both.
    let out = plugin
        .call(
            "write_all",
            "\"write_all\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadWrite,
        )
        .expect("call runs");
    assert_eq!(out.body, "{\"write\":1,\"audit\":1}");
    assert_eq!(out.deltas.len(), 1);
    assert_eq!(out.audits.len(), 1);
}

/// Fuel exhaustion becomes KSN_WASM_FUEL, and the pinned renderer (both
/// boot sites set the same pin) serves it at HTTP 503.
#[tokio::test]
async fn wasm_fuel_exhaustion_serves_the_pinned_503_envelope() {
    let root = temp_root("fuel");
    write_index(&root, vec![fixture_entry("spin")]);

    // A tiny budget: instantiation + the manifest scan fit, the guest's
    // infinite loop does not.
    let host = eghil_wasm::WasmHost::with_fuel(50_000).expect("host builds");
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");
    let plugin = Arc::new(host.load(&bytes, &sidecar).expect("spin loads"));
    let handlers = eghil_wasm::handlers(plugin).expect("handlers build");
    assert_eq!(handlers.len(), 1);

    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers {
        bus.register(handler).expect("registers");
    }
    let err = dispatch_attested(&bus, ctx(), &op("spin.spin"), json!({}), None)
        .await
        .expect_err("fuel runs out");
    assert_eq!(err.code, codes::WASM_FUEL);

    // Production renderer parity: the harness pin (mirroring the boot pin)
    // serves the envelope at 503 with the append-only code.
    let dir = temp_root("fuel-render");
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let (status, envelope) = state.error_envelope(&err);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_FUEL");
    assert_eq!(body["error"]["retryable"], true);
}

/// The memory leg (ADR 0033 §1). `hog` grows 16 pages at a time until the
/// sandbox says no, then — because the specification lets it — answers
/// `"grow-refused-by-value"` with a 200. The fixture exists so this test fails
/// if the host ever goes back to trusting that 200: the dispatch must be
/// KSN_WASM_MEMORY, and the guest's coping body must be withheld.
#[tokio::test]
async fn wasm_memory_cap_refusal_serves_the_pinned_503_envelope() {
    let root = temp_root("memory");
    write_index(&root, vec![fixture_entry("hog")]);
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");
    // Host ceiling 2 MiB, sidecar tightens to 1 MiB: the effective cap is the
    // guest's own reviewed declaration, and one `memory.grow 16` overshoots it.
    let host = eghil_wasm::WasmHost::with_limits(eghil_wasm::DEFAULT_FUEL, 2 * 1024 * 1024)
        .expect("host builds");
    let plugin = host.load(&bytes, &sidecar).expect("hog loads");

    // The typed verdict, before any rendering: the cap value travels with it.
    let err = plugin
        .call(
            "hog",
            "\"hog\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
        .expect_err("the cap refuses the growth");
    assert_eq!(
        err,
        eghil_wasm::WasmError::Memory { limit: 1024 * 1024 },
        "the sandbox's own cap is the number the operator sees"
    );

    // And through the door a dispatch uses, plus the pinned 503 envelope.
    let handlers = eghil_wasm::handlers(Arc::new(plugin)).expect("handlers build");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers {
        bus.register(handler).expect("registers");
    }
    let err = dispatch_attested(&bus, ctx(), &op("hog.hog"), json!({}), None)
        .await
        .expect_err("the guest's 200 does not escape its sandbox");
    assert_eq!(err.code, codes::WASM_MEMORY);

    let dir = temp_root("memory-render");
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let (status, envelope) = state.error_envelope(&err);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_MEMORY");
    assert_eq!(body["error"]["retryable"], true);
}

// ---------------------------------------------------- Wave M1: module pins

/// Write a pin file into a temp root, in the shape `ModulePinAdapter` writes.
fn write_pins(root: &Path, json: &str) {
    let dir = root.join("storage").join("framework");
    std::fs::create_dir_all(&dir).expect("pins dir");
    std::fs::write(dir.join("module-pins.json"), json).expect("pins write");
}

#[test]
fn pin_mismatch_refuses_boot_before_any_plugin_loads() {
    // The exact defect Wave M1 closes: pins were written by `kelson promote`
    // and restored by `kelson rollback`, but nothing that executed read them.
    // A pin naming 0.3.1 while 0.4.0 sat installed was silently ignored and
    // the unpinned bytes ran.
    //
    // The `echo` fixture loads cleanly on its own, so the ONLY reason boot
    // fails here is the pin. The refusal must also name the pin, not a
    // plugin Ã¢â‚¬â€ that is what proves the check ran BEFORE instantiation rather
    // than after.
    let root = temp_root("pins-drift");
    write_index(&root, vec![fixture_entry("echo")]);
    write_pins(&root, r#"{"echo": "0.3.1"}"#);

    let err = crate::load_wasm_plugins(&root)
        .expect_err("a drifted pin refuses boot rather than running");
    assert!(err.contains("module pins"), "names the gate: {err}");
    assert!(err.contains("0.3.1"), "names the pinned version: {err}");
    assert!(err.contains("0.1.0"), "names the installed version: {err}");
    assert!(
        !err.contains("wasm plugin"),
        "refused by the pin gate, not by a plugin load: {err}"
    );
    assert!(
        err.contains("refusing to boot"),
        "says what it is doing and why: {err}"
    );
}

#[test]
fn a_pin_matching_the_index_still_boots_and_loads_the_plugin() {
    // The gate must not become an obstacle: a workspace that pins what it has
    // installed boots exactly as an unpinned one does, and the caller is told
    // how many pins were checked.
    let root = temp_root("pins-match");
    write_index(&root, vec![fixture_entry("echo")]);
    // The fixture sidecars have `version = "0.1.0"`, matching the index entry.
    write_pins(&root, r#"{"echo": "0.1.0"}"#);

    let bundle = crate::load_wasm_plugins(&root)
        .expect("a matching pin boots")
        .expect("bundle present");
    assert_eq!(bundle.0.len(), 1, "the plugin still loads");
}

#[test]
fn an_absent_pin_file_is_not_an_error_so_unpinned_workspaces_keep_booting() {
    // Pinning is opt-in. If a missing pin file refused boot, every workspace
    // that had never run `kelson promote` Ã¢â‚¬â€ including this fixture tree Ã¢â‚¬â€
    // would break on upgrade.
    let root = temp_root("pins-absent");
    write_index(&root, vec![fixture_entry("echo")]);

    let bundle = crate::load_wasm_plugins(&root)
        .expect("an absent pin file is not an error")
        .expect("bundle present");
    assert_eq!(bundle.0.len(), 1);
}

#[test]
fn a_malformed_pin_file_refuses_boot_rather_than_being_ignored() {
    // Fail-closed on the file itself: an operator who wrote pins and mistyped
    // one must not have every pin silently skipped.
    let root = temp_root("pins-malformed");
    write_index(&root, vec![fixture_entry("echo")]);
    write_pins(&root, "{not json");

    let err = crate::load_wasm_plugins(&root).expect_err("a malformed pin file refuses boot");
    assert!(err.contains("module pins"), "{err}");
    assert!(err.contains("invalid JSON"), "{err}");
}

// ------------------------------------------------------ Wave M2: [budget]

/// An index entry pairing an existing guest `.wat` with a DIFFERENT sidecar.
///
/// The M2 fixtures vary only `[budget]`, which a guest cannot declare, so the
/// checked-in `.wat` binaries are reused as-is. The drift check still has to
/// pass: it compares the guest's self-declared manifest against the sidecar's
/// name and capabilities, so those stay exactly what the guest says and only
/// the budget section differs between this sidecar and the plain one.
fn fixture_entry_with(wat: &str, sidecar: &str) -> WasmModuleEntry {
    let dir = fixtures_dir();
    WasmModuleEntry {
        name: wat.to_string(),
        version: "0.1.0".to_string(),
        path: dir.join(format!("{wat}.wat")).display().to_string(),
        manifest: dir
            .join(format!("{sidecar}.module.toml"))
            .display()
            .to_string(),
        attestation: None,
    }
}

#[test]
fn a_budget_asking_for_more_sandbox_than_the_host_refuses_boot() {
    // Tighten-only is the whole safety property of `[budget]`: a third-party
    // module must not be able to widen the sandbox an operator configured.
    // The refusal happens in `load`, so it is a boot refusal rather than a
    // surprising per-call failure.
    let root = temp_root("budget-raise");
    write_index(&root, vec![fixture_entry_with("echo", "budget")]);

    let err =
        crate::load_wasm_plugins(&root).expect_err("an over-declared budget refuses the plugin");
    // BOTH violations in one message. A check that stopped at the first would
    // send an operator back to their editor once per attempt, and the second
    // violation would still be waiting to fail their next run.
    assert!(
        err.contains("max_memory_mb"),
        "names the memory field: {err}"
    );
    assert!(err.contains("max_fuel"), "names the fuel field: {err}");
    assert!(
        err.contains("only LOWER"),
        "states the rule it broke: {err}"
    );
    // And it names the offending plugin, so the operator knows which sidecar
    // to open.
    assert!(err.contains("echo"), "names the plugin: {err}");
}

#[tokio::test]
async fn a_wall_clock_deadline_interrupts_a_spinning_guest_and_pins_503() {
    // `spin.wat`'s kelson_call loops forever. Against a host whose fuel cap
    // is effectively unbounded, fuel can no longer be what stops it Ã¢â‚¬â€ so the
    // interrupt is unambiguously the epoch deadline, not instruction
    // metering wearing a different hat.
    let root = temp_root("budget-deadline");
    write_index(&root, vec![fixture_entry_with("spin", "spin_timeout")]);

    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");
    let plugin = Arc::new(host.load(&bytes, &sidecar).expect("spin loads"));

    // The deadline is enforced, not merely parsed: the epoch ticker it depends
    // on exists and is held by this plugin. Checking this matters because a
    // deadline with no ticker behind it would never fire, and an operator
    // sizing their fleet to a bound that is documented but inert would be
    // sized to nothing at all.
    assert!(
        plugin.budget().has_deadline(),
        "the budget resolved a wall-clock deadline"
    );
    assert!(plugin.deadline_enforced(), "the epoch ticker is live");

    let handlers = eghil_wasm::handlers(Arc::clone(&plugin)).expect("handlers build");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers {
        bus.register(handler).expect("registers");
    }

    let started = std::time::Instant::now();
    let err = dispatch_attested(&bus, ctx(), &op("spin.spin"), json!({}), None)
        .await
        .expect_err("the deadline interrupts the guest");
    let elapsed = started.elapsed();

    assert_eq!(err.code, codes::WASM_DEADLINE, "the deadline, not fuel");
    // Not EARLY: the budget declares 250ms and the epoch counts real elapsed
    // milliseconds, so an interrupt sooner than that would mean the clock was
    // never consulted. Slack is allowed on the far side only Ã¢â‚¬â€ a deadline may
    // run late (it is bounded by one sleep interval and OS timer slop), never
    // early, and never as a multiple of what was asked for.
    assert!(
        elapsed >= std::time::Duration::from_millis(200),
        "interrupted before its 250ms budget elapsed: {elapsed:?}"
    );

    // Production renderer parity: the harness pin (mirroring the boot pin)
    // serves it at 503, not the ResourceExhausted default of 429 Ã¢â‚¬â€ this is
    // our plugin's clock running out, not the caller sending too fast.
    let dir = temp_root("deadline-render");
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let (status, envelope) = state.error_envelope(&err);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_DEADLINE");
    assert_eq!(body["error"]["retryable"], true);
}

/// MNC-034: the proof the row asks for — a slow guest dispatch does not
/// occupy the async worker. The guest call is synchronous, so the dispatch
/// hands it to the blocking pool and parks the caller through
/// `block_in_place`; a ticker on the same runtime keeps being polled while
/// the guest spins. On the pre-fix inline path the one worker would be
/// inside the guest, so the 80ms sample would see zero ticks. The sample is
/// taken from a blocking thread (not a runtime timer) so it lands while the
/// guest is still inside its 250ms budget even when the runtime is starved.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_slow_guest_dispatch_leaves_the_async_worker_free() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let root = temp_root("blocking-dispatch");
    write_index(&root, vec![fixture_entry_with("spin", "spin_timeout")]);

    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");
    let plugin = Arc::new(host.load(&bytes, &sidecar).expect("spin loads"));
    let handlers = eghil_wasm::handlers(Arc::clone(&plugin)).expect("handlers build");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers {
        bus.register(handler).expect("registers");
    }

    let ticks = Arc::new(AtomicUsize::new(0));
    let ticker = {
        let ticks = Arc::clone(&ticks);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                ticks.fetch_add(1, Ordering::SeqCst);
            }
        })
    };

    let dispatch = tokio::spawn(async move {
        dispatch_attested(&bus, ctx(), &op("spin.spin"), json!({}), None).await
    });

    // Sample while the guest is still inside its 250ms deadline.
    let sampled = Arc::new(AtomicUsize::new(0));
    let sampler = {
        let sampled = Arc::clone(&sampled);
        let ticks = Arc::clone(&ticks);
        tokio::task::spawn_blocking(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            sampled.store(ticks.load(Ordering::SeqCst), Ordering::SeqCst);
        })
    };

    let err = dispatch
        .await
        .expect("the dispatch task does not panic")
        .expect_err("the deadline interrupts the guest");
    sampler.await.expect("sampler joins");
    ticker.abort();

    assert_eq!(err.code, codes::WASM_DEADLINE);
    assert!(
        sampled.load(Ordering::SeqCst) > 0,
        "the async worker kept polling the ticker while the guest blocked"
    );
}

/// A draining/drained plugin refuses calls with KSN_WASM_LIFECYCLE at 503.
/// This is the generation-swap path's mid-drain refusal: the plugin is
/// retiring, so the service is temporarily unavailable.
#[tokio::test]
async fn wasm_lifecycle_refusal_serves_the_pinned_503_envelope() {
    let root = temp_root("lifecycle");
    write_index(&root, vec![fixture_entry("echo")]);

    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");
    let plugin = Arc::new(host.load(&bytes, &sidecar).expect("echo loads"));
    let handlers = eghil_wasm::handlers(Arc::clone(&plugin)).expect("handlers build");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers {
        bus.register(handler).expect("registers");
    }

    // Commit the generation so it can be drained.
    plugin.commit().expect("commit");

    // Drain the generation — it's idle so this returns immediately.
    plugin
        .drain(std::time::Duration::from_secs(5))
        .expect("drain");

    // Now dispatch — the generation is drained, so the call is refused
    // with KSN_WASM_LIFECYCLE at 503.
    let err = dispatch_attested(&bus, ctx(), &op("echo.echo"), json!({"msg": "hi"}), None)
        .await
        .expect_err("drained generation refuses calls");

    assert_eq!(err.code, codes::WASM_LIFECYCLE, "lifecycle refusal code");

    // Production renderer parity: the harness pin (mirroring the boot pin)
    // serves it at 503 — a draining plugin is a service availability signal.
    let dir = temp_root("lifecycle-render");
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let (status, envelope) = state.error_envelope(&err);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_LIFECYCLE");
    assert_eq!(body["error"]["retryable"], true);
}

/// MNC-037: the live generation set is the host half of the swap. Recording
/// boot, replacing a module's generation returns exactly the generation it
/// replaced, and that generation goes through the same bounded drain the
/// activation edge calls. The 503 rendering for a call that pinned the retired
/// generation is pinned by the lifecycle test above.
#[tokio::test]
async fn a_generation_swap_returns_the_superseded_plugin_to_the_drain_path() {
    let (_root, bundle) = load_bundle("runtime-swap", "echo");
    let runtime = crate::wasm_runtime::WasmRuntime::new(std::env::temp_dir());
    runtime.record(&bundle.1);
    let old = runtime
        .current("echo")
        .expect("the boot generation is recorded");

    let promoted = Arc::new(old.reinstantiate());
    promoted.commit().expect("a fresh generation commits");
    let retired = runtime
        .swap("echo", Arc::clone(&promoted))
        .expect("the superseded generation is returned");
    assert!(
        Arc::ptr_eq(&retired, &old),
        "the map handed back the generation it replaced"
    );
    assert!(
        Arc::ptr_eq(
            &runtime.current("echo").expect("a generation serves"),
            &promoted
        ),
        "the promoted generation is what the runtime now serves"
    );

    crate::wasm_runtime::drain_generation(Arc::clone(&retired), std::time::Duration::from_secs(1))
        .expect("an idle generation drains under the ceiling");
    assert_eq!(retired.state(), eghil_wasm::PluginState::Drained);
    assert_eq!(promoted.state(), eghil_wasm::PluginState::Ready);

    let refused = retired
        .call(
            "echo",
            "\"hi\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
        .expect_err("a drained generation refuses new calls");
    assert!(
        matches!(refused, eghil_wasm::WasmError::Lifecycle(_)),
        "expected a lifecycle refusal, got {refused:?}"
    );
}

/// A saturated plugin refuses a call *before* a guest is instantiated: the
/// second caller must not burn a sandbox slot, must not run guest code, and
/// must see `WASM_SATURATED` rather than `WASM_DEADLINE`.
///
/// The holder's sidecar declares a 2 s wall-clock budget rather than the
/// checked-in fixture's 250 ms. The property under test is "the probe is
/// refused while the slot is genuinely occupied", and the assertion window is
/// whatever is left of the holder's budget when the probe runs. At 250 ms a
/// loaded runner can spend that between `in_flight` becoming non-zero and the
/// probe dispatch, the holder then expires, and the probe sees a free slot and
/// runs a guest — reporting `KSN_WASM_DEADLINE`, which this test previously
/// mis-attributed to a real regression. 2 s is the same remedy `ext_003`
/// already uses for the same fixture ("the checked-in fixture's 250 ms is too
/// short to park eight threads at the barrier").
#[tokio::test]
async fn a_saturated_plugin_refuses_a_call_before_a_guest_is_instantiated() {
    let root = temp_root("budget-saturated");
    std::fs::write(
        root.join("spin_long.module.toml"),
        "[module]\nname = \"spin\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.spin]\nprofile = \"READ\"\n\n[budget]\nexecution_timeout_ms = 2000\nmax_concurrency = 1\n",
    )
    .expect("long-holder sidecar writes");
    let mut spin_entry = fixture_entry_with("spin", "spin_timeout");
    spin_entry.manifest = "spin_long.module.toml".to_string();
    write_index(&root, vec![spin_entry]);

    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");
    let plugin = Arc::new(host.load(&bytes, &sidecar).expect("spin loads"));
    assert_eq!(
        plugin.budget().max_concurrency,
        Some(1),
        "the concurrency cap resolved"
    );

    let handlers = eghil_wasm::handlers(Arc::clone(&plugin)).expect("handlers build");
    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers {
        bus.register(handler).expect("registers");
    }

    // Occupy the plugin's single slot with a call that spins until its 2s
    // deadline releases it. Driven directly rather than through a second bus
    // because it is the same `WasmPlugin::call` the dispatch edge makes, and a
    // plain thread keeps it running while this thread drives its own Ã¢â‚¬â€ on the
    // current-thread runtime a spawned task would block this one instead.
    let holder = Arc::clone(&plugin);
    let holder_thread = std::thread::spawn(move || {
        holder.call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
    });

    // Wait for the slot to be genuinely occupied instead of guessing a delay.
    // A fixed sleep would be a race with the scheduler: too short and the test
    // would pass without ever testing the cap, too long and it would slow
    // every run for nothing.
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while plugin.in_flight() == 0 {
        assert!(
            std::time::Instant::now() < wait_until,
            "the holding call never took its slot Ã¢â‚¬â€ spin_timeout.module.toml's \
             execution_timeout_ms may be shorter than scheduler jitter"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    let err = dispatch_attested(&bus, ctx(), &op("spin.spin"), json!({}), None)
        .await
        .expect_err("the only slot is occupied");

    // Refusal, not queueing, and without running a guest. Both halves are
    // load-independent STATE, so no clock is involved: `WasmError::Saturated`
    // is returned by `WasmPlugin::call` before the store is opened, the module
    // compiled or an instance created (a `fetch_add` plus the
    // `max_concurrency` compare, keel-wasm/src/lib.rs:1618-1646), and a call
    // that had reached guest code would have bumped the in-flight count (or
    // reported KSN_WASM_DEADLINE after spinning out the holder's budget).
    //
    // An elapsed-time bound used to guard this and was removed: it measured
    // scheduler latency rather than the property, and under parallel load it
    // failed by running long, not by observing a guest. G-15 in
    // hot_reload.rs states the rule this follows — assert the state the
    // refusal leaves behind, never a wall-clock budget.
    assert_eq!(err.code, codes::WASM_SATURATED);
    assert_eq!(
        plugin.in_flight(),
        1,
        "the refused call did not consume a slot of its own"
    );

    // The slot is released when the holder ends, so the cap sheds load
    // instead of latching the plugin shut forever.
    let held = holder_thread.join().expect("holder thread finishes");
    assert_eq!(
        held.expect_err("the holder is stopped by its deadline")
            .to_string(),
        "wasm plugin exceeded its wall-clock deadline"
    );
    assert_eq!(plugin.in_flight(), 0, "the slot was returned");

    let dir = temp_root("saturated-render");
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let (status, envelope) = state.error_envelope(&err);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_SATURATED");
}

/// ADR 0019 Ã‚Â§6 Ã¢â‚¬â€ **prepare** stops short of registration. The guest compiles,
/// links, passes the ABI gate and drift check, and is still refused every call
/// until the HOST commits; building the dispatchers does not commit it either,
/// so the staging window is real rather than nominal.
#[test]
fn prepared_generation_refuses_dispatch_until_the_host_commits() {
    let root = temp_root("lifecycle-prepare");
    write_index(&root, vec![fixture_entry("mutate")]);
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("reads");
    let host = eghil_wasm::WasmHost::new().expect("host builds");

    let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("mutate prepares"));
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Prepared);

    // Fully validated and still dispatching nothing Ã¢â‚¬â€ refused before a store,
    // an instance or a guest exists, so a prepare that failed this late would
    // never have disturbed whatever was already serving.
    let refused = plugin
        .call(
            "write_all",
            "\"write_all\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadWrite,
        )
        .expect_err("a prepared generation dispatches nothing");
    assert!(
        matches!(refused, eghil_wasm::WasmError::Lifecycle(_)),
        "expected a lifecycle refusal, got {refused:?}"
    );
    assert!(refused.to_string().contains("prepared"), "{refused}");

    // The demo boot path builds the handlers first and commits afterwards, so
    // handler construction must not be what promotes the generation.
    let _handlers = eghil_wasm::handlers(Arc::clone(&plugin)).expect("handlers build");
    assert_eq!(
        plugin.state(),
        eghil_wasm::PluginState::Prepared,
        "building handlers committed the generation"
    );

    plugin.commit().expect("the host commits");
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Ready);
    // Committing the same generation twice describes one host decision, not
    // two Ã¢â‚¬â€ the thing that must never be idempotent is the move *out* of a
    // retire, which `drain_is_a_one_way_retire` pins below.
    plugin.commit().expect("commit is idempotent");

    let out = plugin
        .call(
            "write_all",
            "\"write_all\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadWrite,
        )
        .expect("a committed generation dispatches");
    assert_eq!(out.deltas.len(), 1, "the guest ran and recorded its delta");
}

/// ADR 0019 Ã‚Â§6 Ã¢â‚¬â€ **drain** is a one-way retire: it stops accepting calls,
/// a second caller joins the same wait, and nothing can put the generation
/// back in service afterwards.
#[test]
fn drain_is_a_one_way_retire_that_refuses_calls_and_cannot_be_undone() {
    let root = temp_root("lifecycle-drain");
    write_index(&root, vec![fixture_entry("mutate")]);
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("reads");
    let host = eghil_wasm::WasmHost::new().expect("host builds");

    let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("mutate prepares"));
    plugin.commit().expect("the host commits");
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Ready);

    // Nothing in flight, so an idle generation retires immediately.
    plugin
        .drain(std::time::Duration::from_millis(250))
        .expect("an idle generation drains");
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Drained);

    // Drained means drained: dispatch is refused on the same gate that held it
    // before commit, so a generation only ever serves between those two points.
    let refused = plugin
        .call(
            "write_all",
            "\"write_all\"",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadWrite,
        )
        .expect_err("a drained generation dispatches nothing");
    assert!(
        matches!(refused, eghil_wasm::WasmError::Lifecycle(_)),
        "expected a lifecycle refusal, got {refused:?}"
    );
    assert!(refused.to_string().contains("drained"), "{refused}");

    // The asymmetry that matters: commit is idempotent going *forward*, but
    // never resurrects a retired generation. Without this a swap that drained
    // the old one could accidentally re-arm it on a second commit call.
    let err = plugin
        .commit()
        .expect_err("a drained generation cannot be recommitted");
    assert!(err.to_string().contains("drained"), "{err}");

    // Draining again is a joiner, not an error: idempotent all the way down.
    plugin
        .drain(std::time::Duration::from_millis(250))
        .expect("drain is idempotent");
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Drained);
}

/// A generation the host never committed accepted no work, so a drain request
/// for it means the caller has lost track of which generation it holds Ã¢â‚¬â€
/// refused rather than silently answered.
#[test]
fn draining_a_never_committed_generation_is_refused() {
    let root = temp_root("lifecycle-drain-uncommitted");
    write_index(&root, vec![fixture_entry("mutate")]);
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("reads");
    let host = eghil_wasm::WasmHost::new().expect("host builds");

    let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("mutate prepares"));
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Prepared);

    let err = plugin
        .drain(std::time::Duration::from_millis(250))
        .expect_err("there is nothing to retire");
    assert!(err.to_string().contains("never committed"), "{err}");
    // Refused without moving it: the caller still owns the same staged
    // generation it started with, free to commit it or drop it.
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Prepared);
}

/// Drain has to prove it *waits*: a guest genuinely inside the guest must hold
/// it, the deadline must report the calls it did not see finish instead of
/// claiming a success it never observed, and the generation must stay retired
/// across that failure.
#[test]
fn drain_waits_for_in_flight_calls_and_reports_the_wait_it_could_not_finish() {
    let root = temp_root("lifecycle-drain-wait");
    // 2 s wall-clock budget, not the checked-in fixture's 250 ms. The property
    // under test is "the drain observes a guest still inside the generation",
    // and that window is whatever is left of the holder's budget when the 20 ms
    // drain runs. At 250 ms a loaded runner can spend it between `in_flight`
    // becoming non-zero and the drain call, the holder then expires, and the
    // drain legitimately SUCCEEDS — so `expect_err` fails for a reason that has
    // nothing to do with drain waiting. Same remedy the saturation and ext_003
    // lanes already document for this fixture.
    std::fs::write(
        root.join("spin_long.module.toml"),
        "[module]\nname = \"spin\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.spin]\nprofile = \"READ\"\n\n[budget]\nexecution_timeout_ms = 2000\nmax_concurrency = 1\n",
    )
    .expect("long-holder sidecar writes");
    let mut spin_entry = fixture_entry_with("spin", "spin_timeout");
    spin_entry.manifest = "spin_long.module.toml".to_string();
    write_index(&root, vec![spin_entry]);
    // Unbounded fuel, so what stops the spinning guest is unambiguously its
    // wall-clock budget rather than instruction metering.
    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let index = PackageIndex::load(&root).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&root, entry).expect("sidecar verifies");
    let bytes = std::fs::read(
        PackageIndex::resolve_path(&root, &entry.path).expect("index path contained"),
    )
    .expect("binary reads");

    let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("spin prepares"));
    plugin.commit().expect("the host commits");

    // A plain thread, not a spawned task: on a current-thread runtime the task
    // would block this one instead of running alongside it.
    let holder = Arc::clone(&plugin);
    let holder_thread = std::thread::spawn(move || {
        holder.call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
    });

    // Wait for the slot to be genuinely occupied rather than guessing a delay.
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while plugin.in_flight() == 0 {
        assert!(
            std::time::Instant::now() < wait_until,
            "the holding call never took its slot"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(plugin.in_flight(), 1, "the guest is inside the generation");

    // 20ms against a guest spinning for its whole 2s budget: drain cannot
    // finish, and must name the calls it is still waiting on rather than
    // reporting a completion it never saw.
    let err = plugin
        .drain(std::time::Duration::from_millis(20))
        .expect_err("a running guest holds the drain");
    assert!(err.to_string().contains("still in flight"), "{err}");

    // A timed-out drain does not reopen the generation. It has already stopped
    // accepting calls, and putting it back in service mid-retire is precisely
    // what drain exists to prevent Ã¢â‚¬â€ so the caller's move is to drain again,
    // not to give up and route traffic back through it.
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Draining);
    let refused = plugin
        .call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
        .expect_err("a draining generation dispatches nothing");
    assert!(
        matches!(refused, eghil_wasm::WasmError::Lifecycle(_)),
        "expected a lifecycle refusal, got {refused:?}"
    );

    // Let the in-flight call retire on its own deadline, then a second drain
    // observes the completion the first one could not.
    let held = holder_thread.join().expect("holder finishes");
    held.expect_err("the holder is stopped by its deadline");
    assert_eq!(plugin.in_flight(), 0, "the in-flight work retired");

    plugin
        .drain(std::time::Duration::from_secs(5))
        .expect("the second drain observes the completion");
    assert_eq!(plugin.state(), eghil_wasm::PluginState::Drained);
}

/// ADR 0019's first unproven claim: *"hand-authoring a component fixture
/// without guest-side `wit-bindgen`"*. `wast` 261 ships `component-model` as a
/// **default** feature (`wast-261.0.0/Cargo.toml`, `default = ["wasm-module",
/// "component-model"]`), and `wat` 1.261 defaults the same feature on, so the
/// text parser already routes a top-level `(component ...)` to the component
/// encoder (`wast-261.0.0/src/wat.rs:44-45` -> `component/binary.rs:13`);
/// wasmtime's own doctest takes that text directly
/// (`wasmtime-36.0.17/src/runtime/component/component.rs:156-164`, which routes
/// through `wat::parse_bytes`). What had never been tested is that the round
/// trip yields something *loadable and callable*, so this fixture is written
/// entirely by hand: no `wit` file, no `wit-bindgen`, no guest code generator
/// anywhere in the workspace.
#[cfg(feature = "component-model")]
#[test]
fn a_hand_authored_component_fixture_round_trips_without_guest_side_wit_bindgen() {
    // Hand-written component text: a core guest module, a core instance built
    // from it, a core function aliased out of that instance's exports, and that
    // core function lifted back to a component-level export. Every line here is
    // authored by hand rather than generated.
    const COMPONENT: &str = r#"
        (component
          (core module $guest
            (func (export "answer") (result i32) (i32.const 42))
          )
          (core instance $inst (instantiate $guest))
          (core func $answer (alias core export $inst "answer"))
          (func (export "answer") (result s32) (canon lift (core func $answer)))
        )
    "#;

    let mut config = wasmtime::Config::new();
    config.wasm_component_model(true);
    let engine = wasmtime::Engine::new(&config).expect("engine with the component model");

    // The claim under test: the hand-authored text parses, encodes to a
    // component binary, validates and compiles without any generated guest code.
    let component = wasmtime::component::Component::new(&engine, COMPONENT)
        .expect("the hand-authored component text must load");

    // Loaded is not enough Ã¢â‚¬â€ it has to be callable through the host side.
    let mut store = wasmtime::Store::new(&engine, ());
    let linker = wasmtime::component::Linker::new(&engine);
    let instance = linker
        .instantiate(&mut store, &component)
        .expect("the fixture instantiates with no imports to satisfy");
    let func = instance
        .get_func(&mut store, "answer")
        .expect("the lifted function is exported");

    let mut results = [wasmtime::component::Val::S32(0)];
    func.call(&mut store, &[], &mut results)
        .expect("the host can call the lifted core function");
    assert_eq!(
        results[0],
        wasmtime::component::Val::S32(42),
        "the hand-authored guest computed the expected value"
    );
}

/// ADR 0019 section 5's world is now a *compiled* artifact rather than a code
/// block inside a decision record: `eghil_wasm::component` runs
/// `wasmtime::component::bindgen!` over `wit/kelson-plugin.wit`, so if the
/// package stops parsing or the `plugin` world stops resolving, the
/// feature-on build fails instead of the defect surfacing later. What this
/// case pins is the design point that would be easiest to lose in a refactor:
/// a denial is a `false` the guest sees, never a trap the host has to survive.
#[cfg(feature = "component-model")]
#[test]
fn the_v2_wit_world_compiles_and_a_denying_host_returns_false_instead_of_trapping() {
    // `bindgen!` mirrors the WIT package path rather than flattening it, so
    // the host interface lands at `kelson::plugin::host` and the export at
    // `exports::kelson::plugin::dispatch` Ã¢â‚¬â€ the same nesting a WIT
    // `use kelson:plugin/{host}` would address.
    use eghil_wasm::component::exports::kelson::plugin::dispatch::CallError;
    use eghil_wasm::component::kelson::plugin::host::Host;

    // Naming the world type is what makes "`plugin` resolved" a compiled and
    // executed fact rather than a comment: `bindgen!` emits a `Plugin` struct
    // per world, and it only exists if the package resolved end to end.
    let world = core::any::type_name::<eghil_wasm::component::Plugin>();
    assert!(
        world.ends_with("Plugin"),
        "the WIT world should resolve to a `Plugin` type, got {world}"
    );

    /// A host that denies everything Ã¢â‚¬â€ what a plugin whose sidecar declares no
    /// capabilities meets at runtime, and the shape the fail-closed rule
    /// requires.
    struct DenyingHost;

    impl Host for DenyingHost {
        fn log(&mut self, _message: String) {}

        fn capability_check(&mut self, _action: String, _path: String) -> bool {
            false
        }

        fn capability_write(&mut self, _action: String, _delta: String) -> bool {
            false
        }

        fn capability_audit(&mut self, _action: String, _record: String) -> bool {
            false
        }
    }

    let mut host = DenyingHost;
    // The refusals are values, not panics: a hostile guest cannot turn a
    // denial into an unwinding path through the host.
    assert!(!host.capability_check("appointments.read".into(), "patients/1".into()));
    assert!(!host.capability_write("appointments.write".into(), "{}".into()));
    assert!(!host.capability_audit("appointments.read".into(), "{}".into()));

    // The two failures v1 reported through bare return codes are now distinct
    // values the guest can name.
    assert!(matches!(CallError::Failed, CallError::Failed));
    assert!(!matches!(CallError::Failed, CallError::OutOfFuel));
}

/// The ABI v2 fixture's guest manifest: a minimal but *real* `module.toml`
/// shape (`module.name` and `module.api` are required; the version and
/// maturity must agree with the sidecar's normalized form). Mirrored by
/// [`V2_SIDECAR_TOML`], so `WasmHost::prepare`'s normalized comparison
/// between the two passes — and fails loudly as
/// [`eghil_wasm::WasmError::Drift`] if anyone edits one without the other.
#[cfg(feature = "component-model")]
const V2_MANIFEST_JSON: &str = r#"{"module":{"name":"v2-fixture","version":"0.1.0","api":1},"capabilities":{"appointments.read":{"profile":"READ"}}}"#;

/// The reviewed sidecar that [`V2_MANIFEST_JSON`] must serialize identically
/// to, declared as TOML because that is how a sidecar actually ships.
///
/// `capabilities."appointments.read"` is not decoration: `prepare` copies the
/// guest manifest's capability keys into the host's `declared` set, and the
/// ABI v2 guest passes `appointments.read` to `capability_check`, so a name
/// that did not appear here would be refused by the very check the test is
/// there to exercise.
///
/// Not gated on `component-model`: the review-gate test below runs in a
/// default build too, because detection reads the *artifact* and the refusal
/// that keeps a default build from silently accepting a component has to be
/// reachable there.
const V2_SIDECAR_TOML: &str = r#"
[module]
name = "v2-fixture"
version = "0.1.0"
api = 1

[capabilities."appointments.read"]
profile = "READ"
"#;

/// Build the ABI v2 guest fixture: a hand-authored canonical-ABI component
/// importing `kelson:plugin/host@0.2.0` and exporting
/// `kelson:plugin/dispatch@0.2.0`.
///
/// Two parts vary — `manifest_json`, which `dispatch.manifest()` returns and
/// which [`eghil_wasm::WasmHost::prepare`] normalized-compares against the
/// reviewed sidecar; and `body_json`, what an allowed `dispatch.call()`
/// returns. Supplying a marker `body_json` is what lets a test tell *which*
/// generation served a call rather than having to infer it.
///
/// Authored as WAT rather than checked in as a `.wat` fixture or a prebuilt
/// blob: the guest and its expected memory layout stay reviewable side by
/// side, and neither this file nor the boundary test needs a `wit-bindgen`
/// dependency or a binary in git.
///
/// Memory map of the one shared linear memory — `$guest` imports
/// `canonical_abi`'s memory rather than defining its own, so these segments
/// land in the same bytes the canonical ABI allocates from:
///
/// | range     | contents                                          |
/// |-----------|---------------------------------------------------|
/// | 64..192   | `manifest_json`                                   |
/// | 192..209  | the `appointments.read` action string             |
/// | 224..288  | `body_json`                                       |
/// | 512..     | `cabi_realloc`'s bump: host-lowered `op`/`input`   |
/// | 4000/4016 | the `manifest` and `call` return areas            |
#[cfg(feature = "component-model")]
fn v2_component_wat(manifest_json: &str, body_json: &str) -> String {
    /// WAT string escaping: backslashes first, then quotes. The reverse
    /// order would escape the backslashes it had just inserted.
    fn wat_string(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    const MANIFEST_CAP: usize = 128;
    const BODY_CAP: usize = 64;

    // Asserted rather than assumed: a manifest that outgrew its slot would
    // silently overwrite the action string, and the capability check would
    // then see garbage instead of the test failing.
    assert!(
        manifest_json.len() <= MANIFEST_CAP,
        "guest manifest is {} bytes but only {MANIFEST_CAP} are reserved at offset 64",
        manifest_json.len()
    );
    assert!(
        body_json.len() <= BODY_CAP,
        "call body is {} bytes but only {BODY_CAP} are reserved at offset 224",
        body_json.len()
    );

    const TEMPLATE: &str = r#"
        (component
          (type $host-ty (instance
            (type $log-ty (func (param "message" string)))
            (type $check-ty (func (param "action" string) (param "path" string) (result bool)))
            (type $write-ty (func (param "action" string) (param "delta" string) (result bool)))
            (type $audit-ty (func (param "action" string) (param "record" string) (result bool)))
            (export "log" (func (type $log-ty)))
            (export "capability-check" (func (type $check-ty)))
            (export "capability-write" (func (type $write-ty)))
            (export "capability-audit" (func (type $audit-ty)))))
          (import "kelson:plugin/host@0.2.0" (instance $h (type $host-ty)))

          (alias export $h "log" (func $log))
          (alias export $h "capability-check" (func $check))
          (alias export $h "capability-write" (func $write))
          (alias export $h "capability-audit" (func $audit))

          ;; memory + realloc live in their own core module so the lowered host
          ;; imports can be built before the guest is instantiated
          (core module $canon
            (memory (export "memory") 1)
            (global $bump (mut i32) (i32.const 512))
            (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
              (local $p i32)
              (local.set $p (global.get $bump))
              (global.set $bump (i32.add (global.get $bump) (local.get 3)))
              (local.get $p))
            (func (export "cabi_free") (param i32 i32 i32)))

          (core instance $canon-inst (instantiate $canon))
          (alias core export $canon-inst "memory" (core memory $memory))
          (alias core export $canon-inst "cabi_realloc" (core func $realloc))

          (core func $log-low
            (canon lower (func $log) (memory $memory) (realloc $realloc) string-encoding=utf8))
          (core func $check-low
            (canon lower (func $check) (memory $memory) (realloc $realloc) string-encoding=utf8))
          (core func $write-low
            (canon lower (func $write) (memory $memory) (realloc $realloc) string-encoding=utf8))
          (core func $audit-low
            (canon lower (func $audit) (memory $memory) (realloc $realloc) string-encoding=utf8))

          (core module $guest
            (import "canonical_abi" "memory" (memory 1))
            (import "canonical_abi" "realloc" (func (param i32 i32 i32 i32) (result i32)))
            (import "host" "log" (func $log (param i32 i32)))
            (import "host" "capability-check" (func $check (param i32 i32 i32 i32) (result i32)))
            (import "host" "capability-write" (func $write (param i32 i32 i32 i32) (result i32)))
            (import "host" "capability-audit" (func $audit (param i32 i32 i32 i32) (result i32)))

            ;; static strings: manifest at 64, the action at 192, the returned
            ;; body at 224. Return areas sit far above the realloc bump.
            (data (i32.const 64) "@MANIFEST@")
            (data (i32.const 192) "appointments.read")
            (data (i32.const 224) "@BODY@")

            (func (export "manifest_impl") (result i32)
              (i32.store (i32.const 4000) (i32.const 64))
              (i32.store (i32.const 4004) (i32.const @MANIFEST_LEN@))
              (i32.const 4000))

            (func (export "call_impl")
              (param $op i32) (param $opn i32) (param $in i32) (param $inn i32) (result i32)
              (call $log (local.get $op) (local.get $opn))
              ;; `result<string, call-error>` in the return area: the variant
              ;; discriminant sits at byte 0, the payload at
              ;; `align_to(1, align(payload))` = 4 (string is 4-aligned).
              (if (i32.eqz (call $check
                    (i32.const 192) (i32.const 17) (local.get $in) (local.get $inn)))
                (then
                  (i32.store8 (i32.const 4016) (i32.const 1))
                  (i32.store8 offset=4 (i32.const 4016) (i32.const 0))
                  (return (i32.const 4016))))
              (i32.store8 (i32.const 4016) (i32.const 0))
              (i32.store offset=4 (i32.const 4016) (i32.const 224))
              (i32.store offset=8 (i32.const 4016) (i32.const @BODY_LEN@))
              (i32.const 4016))

            (func (export "post_return") (param i32)))

          (core instance $guest-inst (instantiate $guest
            (with "canonical_abi" (instance
              (export "memory" (memory $memory))
              (export "realloc" (func $realloc))))
            (with "host" (instance
              (export "log" (func $log-low))
              (export "capability-check" (func $check-low))
              (export "capability-write" (func $write-low))
              (export "capability-audit" (func $audit-low))))))

          (alias core export $guest-inst "manifest_impl" (core func $mi))
          (alias core export $guest-inst "call_impl" (core func $ci))
          (alias core export $guest-inst "post_return" (core func $post))

          (type $e (enum "failed" "out-of-fuel"))
          (type $r2 (result string (error $e)))
          (type $manifest-ty (func (result string)))
          (type $call-ty (func (param "op" string) (param "input" string) (result $r2)))

          (func $manifest (type $manifest-ty)
            (canon lift (core func $mi) (memory $memory) (realloc $realloc)
              string-encoding=utf8 (post-return $post)))
          (func $call (type $call-ty)
            (canon lift (core func $ci) (memory $memory) (realloc $realloc)
              string-encoding=utf8 (post-return $post)))

          (instance $dispatch
            (export "call-error" (type $e))
            (export "manifest" (func $manifest))
            (export "call" (func $call)))
          (export "kelson:plugin/dispatch@0.2.0" (instance $dispatch)))
    "#;

    TEMPLATE
        .replace("@MANIFEST@", &wat_string(manifest_json))
        .replace("@MANIFEST_LEN@", &manifest_json.len().to_string())
        .replace("@BODY@", &wat_string(body_json))
        .replace("@BODY_LEN@", &body_json.len().to_string())
}

/// The ABI v2 guest, built here as a hand-authored canonical-ABI component and
/// then **called** through the generated `kelson:plugin/dispatch` bindings.
///
/// This is the executable half of ADR 0019 §6's upgrade proof: before a v1 → v2
/// swap can be claimed, the v2 side must demonstrably serve under the same
/// `WasmHost`. It settles three things by round-trip rather than by reading the
/// spec:
///
/// 1. **Detection & instantiation.** The artifact is a Component Model component
///    exporting `kelson:plugin/dispatch@0.2.0` — the structural rule of ADR 0019
///    §2 — and it loads through the same `Plugin` handle as a v1 core module.
/// 2. **Both directions of the canonical ABI.**
///    * guest → host: the lowered `log` / `capability-check` imports deliver
///      `("appointments.read", "{\"id\":1}")` intact;
///    * host → guest: `manifest` returns a plain `string`, and `call` returns
///      `result<string, call-error>` whose payload sits at the variant's
///      `payload_offset` (discriminant at byte 0, payload at 4).
/// 3. **Refusal is a value, not a trap.** With the scope unresolvable the guest
///    returns `Err(CallError::Failed)`; the call does not unwind, so a
///    capability denial can never be mistaken for a crash.
///
/// The component is authored inline in WAT rather than shipped as a fixture: it
/// keeps the boundary test free of a `wit-bindgen` dependency and of any
/// prebuilt binary blob, so the guest and its expected layout are reviewable
/// side by side in this file.
#[cfg(feature = "component-model")]
#[test]
fn v2_world_guest_round_trip() {
    use eghil_wasm::component::exports::kelson::plugin::dispatch::CallError;
    use eghil_wasm::component::kelson::plugin::host::Host;
    use eghil_wasm::component::Plugin;
    use wasmtime::component::{HasSelf, Linker};
    use wasmtime::{Engine, Store};

    let world = v2_component_wat(V2_MANIFEST_JSON, "{\"echo\":true}");

    let mut config = wasmtime::Config::new();
    config.wasm_component_model(true);
    let engine = Engine::new(&config).unwrap();
    let component = match wasmtime::component::Component::new(&engine, &world) {
        Ok(c) => c,
        Err(e) => panic!("component failed to build: {e:?}"),
    };

    /// Stands in for the real `Rec` capability host: records everything the
    /// guest managed to pass across the four `kelson:plugin/host` imports so
    /// the test can assert on the *lowered* direction as well as the return.
    #[derive(Default)]
    struct Rec {
        allow: bool,
        logs: Vec<String>,
        checks: Vec<(String, String)>,
    }
    impl Host for Rec {
        fn log(&mut self, message: String) {
            self.logs.push(message);
        }
        fn capability_check(&mut self, action: String, path: String) -> bool {
            self.checks.push((action, path));
            self.allow
        }
        fn capability_write(&mut self, _action: String, _delta: String) -> bool {
            false
        }
        fn capability_audit(&mut self, _action: String, _record: String) -> bool {
            false
        }
    }

    let mut linker = Linker::new(&engine);
    Plugin::add_to_linker::<Rec, HasSelf<Rec>>(&mut linker, |x| x).expect("add_to_linker");

    let mut store = Store::new(
        &engine,
        Rec {
            allow: true,
            ..Rec::default()
        },
    );
    let plugin = Plugin::instantiate(&mut store, &component, &linker).expect("instantiate");

    // (1) `manifest: func() -> string` — a plain string result round-trips.
    let m = plugin
        .eghil_plugin_dispatch()
        .call_manifest(&mut store)
        .expect("manifest");
    assert_eq!(m, V2_MANIFEST_JSON);

    // (2) `call(op, input) -> result<string, call-error>` with the scope
    //     resolving: the Ok payload must decode as the guest's echo, and the
    //     two lowered strings must have reached the host intact.
    let ok = plugin
        .eghil_plugin_dispatch()
        .call_call(&mut store, "read", "{\"id\":1}")
        .expect("call(allow)");
    match ok {
        Ok(s) => assert_eq!(s, "{\"echo\":true}"),
        Err(e) => panic!("expected Ok from an allowed call, got {e:?}"),
    }
    assert_eq!(store.data().logs, ["read".to_string()]);
    assert_eq!(
        store.data().checks,
        [("appointments.read".to_string(), "{\"id\":1}".to_string())]
    );

    // (3) Same call with the scope unresolvable: the guest returns Err rather
    //     than trapping, so a refusal stays a refusal and not a crash.
    store.data_mut().allow = false;
    let denied = plugin
        .eghil_plugin_dispatch()
        .call_call(&mut store, "read", "{\"id\":1}")
        .expect("call(deny)");
    match denied {
        Err(CallError::Failed) => {}
        other => panic!("a denial should surface as CallError::Failed, got {other:?}"),
    }
    assert_eq!(store.data().logs.len(), 2, "each call logs exactly once");
    assert_eq!(
        store.data().checks.len(),
        2,
        "each call consults the capability exactly once"
    );
}

/// The operation every frame of the upgrade proof probes with. The ABI v2
/// fixture's guest forwards it to `host.log`, so a successful probe also
/// exercises the production `Host for CallState` implementation.
#[cfg(feature = "component-model")]
const UPGRADE_PROBE_OP: &str = "appointments.read";

/// Probe one generation with `input`.
///
/// `Ok(body)` means this generation ran a guest and returned its output.
/// `Err` covers everything that counts as "does not answer right now": a
/// lifecycle refusal (not committed, or already draining) and a capability
/// denial, both of which the swap below must not mistake for service.
#[cfg(feature = "component-model")]
fn upgrade_probe(g: &eghil_wasm::WasmPlugin, input: &str) -> Result<String, eghil_wasm::WasmError> {
    g.call(
        UPGRADE_PROBE_OP,
        input,
        None,
        eghil_wasm::WasmCapabilityProfile::ReadOnly,
    )
    .map(|o| o.body)
}

/// The no-gap invariant ADR 0019 §6 asks of a generation swap: does at least
/// one of `gens` answer *right now*?
///
/// It issues a real call rather than reading `state()`, so `Some(body)` means
/// guest code actually ran and produced output. A generation that is merely
/// staged, or already draining, refuses with `WasmError::Lifecycle` and
/// contributes nothing — which is precisely the bookkeeping a swap can lose.
#[cfg(feature = "component-model")]
fn upgrade_serving(gens: &[&eghil_wasm::WasmPlugin]) -> Option<String> {
    gens.iter().find_map(|g| upgrade_probe(g, "").ok())
}

/// ADR 0019 §6's three upgrade cases, all under **one** [`eghil_wasm::WasmHost`]:
///
/// 1. **v1 against v1** — the status-quo upgrade, run first so the new
///    detection cannot be what broke it. `echo.module.toml` declares no `abi`
///    key at all, and "absent means v1" has to stay enough.
/// 2. **v1 against v2** — the cross-generation swap, checked frame by frame
///    against [`upgrade_serving`]: there must be no window in which neither
///    generation answers.
/// 3. **v2 against v2** — the upgrade *after* that one, so the component
///    generation is not a one-off that only ever replaces a module.
///
/// The three are sequenced inside one test rather than split across three
/// because the claim is about one host: with a host per case, "they coexist"
/// would be an inference from three separate runs rather than an observation.
#[cfg(feature = "component-model")]
#[test]
fn three_upgrade_cases_under_one_host_leave_no_window_where_neither_serves() {
    use eghil_registry::ModuleManifest;
    use eghil_wasm::{GuestAbi, PluginState, WasmError, WasmHost};

    let host = WasmHost::new().expect("host builds");

    // ---- the two artifacts, one of each generation ----------------------
    // v1 arrives exactly as production ships it: a checked-in `.wat` fixture
    // and a sidecar TOML that declares no `abi` key.
    let v1_bytes = std::fs::read(fixtures_dir().join("echo.wat")).expect("v1 fixture reads");
    let v1_sidecar = ModuleManifest::from_toml(
        &std::fs::read_to_string(fixtures_dir().join("echo.module.toml"))
            .expect("v1 sidecar reads"),
    )
    .expect("v1 sidecar parses");
    // v2 arrives as the hand-authored component, carrying a real `module.toml`
    // shape so `prepare` runs its full normalized comparison rather than
    // being waved past it.
    let mut v2_sidecar = ModuleManifest::from_toml(V2_SIDECAR_TOML).expect("v2 sidecar parses");
    let v2a_wat = v2_component_wat(V2_MANIFEST_JSON, "{\"gen\":2}");
    let v2b_wat = v2_component_wat(V2_MANIFEST_JSON, "{\"gen\":2,\"slot\":\"b\"}");

    // The review gate fires before a byte is compiled: `V2_SIDECAR_TOML`
    // deliberately omits `abi`, so the first attempt at the v2 generation must
    // be refused rather than silently promoted. Declaring the generation and
    // loading the very same artifact immediately after is what makes the
    // refusal a rule rather than an obstacle.
    let undeclared = match host.prepare(v2a_wat.as_bytes(), &v2_sidecar) {
        Ok(_) => panic!("an undeclared component must be refused"),
        Err(e) => e,
    };
    assert!(
        undeclared.to_string().contains("guest ABI mismatch"),
        "{undeclared}"
    );
    v2_sidecar.abi = Some(2);

    // ---- case 1: v1 against v1 ------------------------------------------
    let v1a = host
        .prepare(&v1_bytes, &v1_sidecar)
        .expect("v1 #1 prepares");
    assert_eq!(v1a.abi(), GuestAbi::V1, "a core module is guest ABI v1");
    assert_eq!(v1a.state(), PluginState::Prepared);
    assert!(
        upgrade_probe(&v1a, "").is_err(),
        "a prepared generation dispatches nothing"
    );
    v1a.commit().expect("v1 #1 commits");

    let v1b = host
        .prepare(&v1_bytes, &v1_sidecar)
        .expect("v1 #2 prepares");
    assert_eq!(v1b.abi(), GuestAbi::V1);
    assert!(
        upgrade_serving(&[&v1a, &v1b]).is_some(),
        "case 1: the incumbent answers while its replacement is only staged"
    );
    assert!(
        upgrade_probe(&v1b, "").is_err(),
        "case 1: the staged replacement serves nothing yet"
    );
    v1b.commit().expect("v1 #2 commits");
    assert!(
        upgrade_serving(&[&v1a, &v1b]).is_some(),
        "case 1: both generations answer"
    );
    v1a.drain(std::time::Duration::from_secs(5))
        .expect("v1 #1 drains");
    let after1 = upgrade_serving(&[&v1a, &v1b]).expect("case 1: still serving");
    assert_eq!(after1, upgrade_probe(&v1b, "").expect("v1 #2 answers"));
    assert!(
        upgrade_probe(&v1a, "").is_err(),
        "case 1: the drained generation is retired"
    );

    // ---- case 2: v1 against v2 ------------------------------------------
    // v1b is still Ready from case 1 — it never stopped serving while its
    // successor was compiled, linked and checked, which is the whole point.
    let v2a = host
        .prepare(v2a_wat.as_bytes(), &v2_sidecar)
        .expect("v2 prepares");
    assert_eq!(v2a.abi(), GuestAbi::V2, "a component is guest ABI v2");
    assert!(
        upgrade_serving(&[&v1b, &v2a]).is_some(),
        "case 2: the v1 incumbent answers while its v2 replacement is only staged"
    );
    assert!(
        upgrade_probe(&v2a, "").is_err(),
        "case 2: a prepared component dispatches nothing"
    );
    v2a.commit().expect("v2 commits");

    // Without two distinguishable bodies, "the component took over" below
    // could not be told apart from the module still answering.
    let v1_body = upgrade_probe(&v1b, "").expect("v1 serves");
    let v2_body = upgrade_probe(&v2a, "").expect("v2 serves");
    assert_ne!(
        v1_body, v2_body,
        "the generations must answer differently or the handover is unobservable"
    );

    // The v2 guest forwards `input` to `capability_check` as the path, and the
    // real `CallState` rule denies a non-empty path to an unscoped execution.
    // A test double that simply returned "allowed" would not fail here, so
    // this is what pins the production `Host for CallState` into the link.
    let unscoped = upgrade_probe(&v2a, "patients/1");
    assert!(
        matches!(unscoped, Err(WasmError::Call(_))),
        "the real fail-closed scope rule must run for the v2 guest, got {unscoped:?}"
    );
    // ...while the v1 guest never consults it, and still answers.
    assert!(
        upgrade_probe(&v1b, "patients/1").is_ok(),
        "case 2: the v1 guest is unaffected by a check it never makes"
    );

    v1b.drain(std::time::Duration::from_secs(5))
        .expect("v1 #2 drains");
    let after2 = upgrade_serving(&[&v1b, &v2a])
        .expect("case 2: no window in which neither generation serves");
    assert_eq!(after2, v2_body, "case 2: the component took the handover");
    assert!(
        upgrade_probe(&v1b, "").is_err(),
        "case 2: the v1 generation is retired"
    );

    // ---- case 3: v2 against v2 ------------------------------------------
    let v2b = host
        .prepare(v2b_wat.as_bytes(), &v2_sidecar)
        .expect("v2 #2 prepares");
    assert_eq!(v2b.abi(), GuestAbi::V2);
    assert!(
        upgrade_serving(&[&v2a, &v2b]).is_some(),
        "case 3: the incumbent component answers while its replacement is staged"
    );
    assert!(
        upgrade_probe(&v2b, "").is_err(),
        "case 3: the staged component serves nothing yet"
    );
    v2b.commit().expect("v2 #2 commits");
    let v2b_body = upgrade_probe(&v2b, "").expect("v2 #2 serves");
    assert_ne!(
        v2_body, v2b_body,
        "case 3: the two components must be distinguishable"
    );
    v2a.drain(std::time::Duration::from_secs(5))
        .expect("v2 #1 drains");
    let after3 = upgrade_serving(&[&v2a, &v2b]).expect("case 3: still serving");
    assert_eq!(
        after3, v2b_body,
        "case 3: the newer component took the handover"
    );
    assert!(
        upgrade_probe(&v2a, "").is_err(),
        "case 3: the retired component is out"
    );
}

/// ADR 0019 §2's fail-closed review gate: the `[[wasm]]` sidecar's optional
/// `abi` key must equal the artifact's actual shape, and absent means v1.
///
/// Deliberately feature-independent. Detection reads the *artifact*, so this
/// refusal has to fire in a default build — that is the build which must never
/// quietly accept a component it was never told to expect.
#[test]
fn a_component_is_refused_when_the_sidecar_never_declared_one() {
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let sidecar =
        eghil_registry::ModuleManifest::from_toml(V2_SIDECAR_TOML).expect("sidecar parses");
    assert_eq!(
        sidecar.abi, None,
        "the fixture sidecar deliberately omits `abi`, so absent must mean v1"
    );

    // The first token is the whole of detection here: nothing is compiled,
    // linked or instantiated before the refusal.
    // `expect_err` would need `WasmPlugin: Debug`, which the type deliberately
    // does not carry; matching keeps the refusal observable without adding a
    // trait impl purely for a test.
    let err = match host.prepare(b"(component)", &sidecar) {
        Ok(_) => panic!("a component with no declared generation must be refused"),
        Err(e) => e,
    };
    assert!(
        matches!(err, eghil_wasm::WasmError::Load(_)),
        "expected a load refusal, got {err:?}"
    );
    let text = err.to_string();
    assert!(text.contains("guest ABI mismatch"), "{text}");
    assert!(text.contains("Component Model component"), "{text}");
}

/// ADR 0019 §4's off-by-default posture, on its refusal path: a host built
/// without the `component-model` feature must *refuse* a declared component
/// rather than downgrade it to a module or ignore it.
///
/// The sidecar here approves `abi = 2`, so the gate above passes and what is
/// being observed is the feature-off build's own answer.
#[cfg(not(feature = "component-model"))]
#[test]
fn a_declared_component_still_refuses_in_a_build_without_the_feature() {
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let mut sidecar =
        eghil_registry::ModuleManifest::from_toml(V2_SIDECAR_TOML).expect("sidecar parses");
    sidecar.abi = Some(2);

    let err = match host.prepare(b"(component)", &sidecar) {
        Ok(_) => panic!("a default build must refuse a component rather than downgrade it"),
        Err(e) => e,
    };
    let text = err.to_string();
    assert!(text.contains("component-model"), "{text}");
    assert!(text.contains("refusing"), "{text}");
}

/// HOST-003's contract matrix: the reviewed sidecar's optional `abi` key is
/// negotiated against the artifact's *structural* generation, per module,
/// under one host — and the feature-on host is the N generation that must
/// keep serving an N-1 artifact while a v2 component serves beside it.
///
/// Six cells (declared, actual): (absent, v1) accept · (`abi = 1`, v1)
/// accept · (`abi = 2`, v2) accept · (absent, v2) refuse · (`abi = 1`, v2)
/// refuse · (`abi = 2`, v1) refuse. Absent means v1 (ADR 0019 §2), so the
/// three refusals are exactly the cells where the declaration contradicts
/// the container.
///
/// Every refusal is asserted to come from the declaration gate rather than
/// the compiler: the gate runs before a byte is compiled, so a payload that
/// carries only a container prefix and cannot parse still fails with the
/// mismatch text instead of a `compile:` refusal.
#[cfg(feature = "component-model")]
#[test]
fn host_003_negotiates_the_generation_per_module_and_proves_the_n_minus_one_skew() {
    use eghil_registry::ModuleManifest;
    use eghil_wasm::{GuestAbi, WasmCapabilityProfile, WasmError, WasmHost};

    fn sidecar(toml: &str) -> ModuleManifest {
        ModuleManifest::from_toml(toml).expect("sidecar parses")
    }

    /// The v1 fixture's sidecar exactly as it ships: no `abi` key at all.
    fn v1_sidecar() -> ModuleManifest {
        let m = sidecar(
            &std::fs::read_to_string(fixtures_dir().join("echo.module.toml"))
                .expect("v1 sidecar reads"),
        );
        assert_eq!(m.abi, None, "the shipped v1 sidecar declares no `abi`");
        m
    }

    fn v2_sidecar(abi: Option<u8>) -> ModuleManifest {
        let mut m = sidecar(V2_SIDECAR_TOML);
        m.abi = abi;
        m
    }

    /// One refusal cell: a `WasmError::Load` whose text names the declaration
    /// the sidecar actually made and the generation the artifact actually is.
    fn refused(
        host: &WasmHost,
        bytes: &[u8],
        side: &ModuleManifest,
        declared: &str,
        actual_shape: &str,
        actual_abi: &str,
    ) {
        let err = match host.prepare(bytes, side) {
            Ok(_) => panic!("a declared/actual ABI mismatch must be refused"),
            Err(e) => e,
        };
        assert!(
            matches!(err, WasmError::Load(_)),
            "expected a load refusal, got {err:?}"
        );
        let text = err.to_string();
        assert!(text.contains("guest ABI mismatch"), "{text}");
        assert!(
            text.contains(declared),
            "the refusal must name the declaration: {text}"
        );
        assert!(
            text.contains(actual_shape),
            "the refusal must name the artifact shape: {text}"
        );
        assert!(
            text.contains(actual_abi),
            "the refusal must name the artifact generation: {text}"
        );
    }

    let host = WasmHost::new().expect("host builds");
    let v1_bytes = std::fs::read(fixtures_dir().join("echo.wat")).expect("v1 fixture reads");
    let v2_wat = v2_component_wat(V2_MANIFEST_JSON, "{\"gen\":2}");

    // ---- the three accepting cells --------------------------------------
    // (absent, v1): the shipped contract — absence is a declaration of v1.
    let v1_absent = host
        .prepare(&v1_bytes, &v1_sidecar())
        .expect("(absent, v1) accepts");
    assert_eq!(v1_absent.abi(), GuestAbi::V1);

    // (`abi = 1`, v1): the explicit spelling of the same statement.
    let mut v1_explicit = v1_sidecar();
    v1_explicit.abi = Some(1);
    let v1_declared = host
        .prepare(&v1_bytes, &v1_explicit)
        .expect("(abi = 1, v1) accepts");
    assert_eq!(v1_declared.abi(), GuestAbi::V1);

    // (`abi = 2`, v2): the only declaration under which a component loads.
    let v2 = host
        .prepare(v2_wat.as_bytes(), &v2_sidecar(Some(2)))
        .expect("(abi = 2, v2) accepts");
    assert_eq!(v2.abi(), GuestAbi::V2);

    // ---- the three refusing cells ---------------------------------------
    // (absent, v2): the silent-upgrade attempt — absent means v1, and the
    // text says the key was never there rather than inventing a value.
    refused(
        &host,
        v2_wat.as_bytes(),
        &v2_sidecar(None),
        "no `abi` key",
        "Component Model component",
        "guest ABI v2",
    );

    // (`abi = 1`, v2): a review that names the wrong generation.
    refused(
        &host,
        v2_wat.as_bytes(),
        &v2_sidecar(Some(1)),
        "declares abi = 1",
        "Component Model component",
        "guest ABI v2",
    );

    // (`abi = 2`, v1): a review that promises a component and ships a module.
    let mut v1_as_v2 = v1_sidecar();
    v1_as_v2.abi = Some(2);
    refused(
        &host,
        &v1_bytes,
        &v1_as_v2,
        "declares abi = 2",
        "core module",
        "guest ABI v1",
    );

    // ---- the gate precedes the compiler ---------------------------------
    // Container prefixes only: neither payload can parse. If compilation ran
    // first these would fail as `compile:`, so the mismatch text proves the
    // review gate answered before any byte was compiled or instantiated.
    refused(
        &host,
        b"(component",
        &v2_sidecar(Some(1)),
        "declares abi = 1",
        "Component Model component",
        "guest ABI v2",
    );
    refused(
        &host,
        b"(module",
        &v1_as_v2,
        "declares abi = 2",
        "core module",
        "guest ABI v1",
    );

    // ---- one host, both generations, each negotiating its own -----------
    // The N host (feature-on build) prepares the N-1 core module and the N
    // component through the same engine and linker; each reports its own
    // generation rather than the host's, and both serve at once — the skew
    // this row exists to prove.
    let host = WasmHost::new().expect("host builds");
    let n_minus_one = host
        .prepare(&v1_bytes, &v1_sidecar())
        .expect("the N-1 module prepares under the N host");
    let n = host
        .prepare(v2_wat.as_bytes(), &v2_sidecar(Some(2)))
        .expect("the N component prepares under the same host");
    assert_eq!(n_minus_one.abi(), GuestAbi::V1);
    assert_eq!(n.abi(), GuestAbi::V2);

    n_minus_one.commit().expect("the N-1 module commits");
    n.commit().expect("the N component commits");
    let v1_body = n_minus_one
        .call("echo.echo", "{}", None, WasmCapabilityProfile::ReadOnly)
        .expect("the N-1 module serves under the N host")
        .body;
    assert_eq!(v1_body, "{\"echo\": {}}");
    let v2_body = n
        .call(
            "appointments.read",
            "",
            None,
            WasmCapabilityProfile::ReadOnly,
        )
        .expect("the N component serves beside it")
        .body;
    assert_eq!(v2_body, "{\"gen\":2}");
}

// ------------------------------------------------ EXT-004: production swap

/// The stores a promoted generation's seam imports reach. The harness's
/// `WasmRuntime` starts with none installed; activation refuses to publish a
/// generation that cannot reach the data plane, so every test here wires them
/// first — exactly what the boot provider does.
fn activation_services() -> eghil_wasm::ModuleHostServices {
    eghil_wasm::ModuleHostServices::new(
        Arc::new(eghil_models::InMemoryModelStore::new()),
        Arc::new(eghil_tokens::InMemoryTokenStore::new()),
    )
}

/// The incumbent generation, wired and committed the way boot does it:
/// prepare, install the deployment's stores, then commit.
fn seed_incumbent(
    host: &eghil_wasm::WasmHost,
    bytes: &[u8],
    sidecar: &eghil_registry::ModuleManifest,
    services: &eghil_wasm::ModuleHostServices,
) -> Arc<eghil_wasm::WasmPlugin> {
    let plugin = Arc::new(
        host.prepare(bytes, sidecar)
            .expect("the incumbent prepares"),
    );
    plugin
        .install_services(services.clone())
        .expect("the incumbent is wired");
    plugin.commit().expect("the incumbent commits");
    plugin
}

/// EXT-004's happy path, driven through the production entry point
/// (`module_routes::activate_module`) rather than `WasmRuntime` directly:
/// one accepted activation, the promoted generation serving, the incumbent
/// drained, a fresh dispatch answered by the new code, and the pinned old
/// handler rendered as the pinned 503.
#[tokio::test]
async fn ext_004_activation_through_the_production_path_swaps_serves_and_drains() {
    let dir = temp_root("ext004-happy");
    write_index(&dir, vec![fixture_entry("echo")]);
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let services = activation_services();
    assert!(
        state.wasm.set_services(services.clone()).is_ok(),
        "the boot services install once"
    );

    let sidecar = eghil_registry::ModuleManifest::from_toml(
        &std::fs::read_to_string(fixtures_dir().join("echo.module.toml")).expect("sidecar reads"),
    )
    .expect("sidecar parses");
    let bytes = std::fs::read(fixtures_dir().join("echo.wat")).expect("fixture reads");
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let old = seed_incumbent(&host, &bytes, &sidecar, &services);
    state.wasm.record(&[Arc::clone(&old)]);
    for handler in eghil_wasm::handlers(Arc::clone(&old)).expect("incumbent handlers") {
        state
            .bus
            .register(handler)
            .expect("the boot generation registers");
    }
    // A handler map pinned before the swap: this is the population `drain`
    // exists for.
    let mut pinned = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in eghil_wasm::handlers(Arc::clone(&old)).expect("pinned handlers") {
        pinned.register(handler).expect("pinned registers");
    }

    let before = state.runtime.generation();
    let body = crate::routes::module_routes::activate_module(&state, "echo")
        .expect("the activation is accepted");
    assert_eq!(
        body.generation,
        before + 1,
        "one accepted activation advances the generation once"
    );
    assert_eq!(state.runtime.generation(), before + 1);

    let new = state
        .wasm
        .current("echo")
        .expect("the map serves a generation");
    assert!(!Arc::ptr_eq(&new, &old), "the map replaced the incumbent");
    assert_eq!(
        new.state(),
        eghil_wasm::PluginState::Ready,
        "the promoted generation serves"
    );
    assert_eq!(
        old.state(),
        eghil_wasm::PluginState::Drained,
        "an idle incumbent retires under the ceiling"
    );

    // A fresh dispatch resolves the handler the activation published. The
    // boot bus's engine owns authorization and this harness's context carries
    // no hydrated membership snapshot, so the published handler is what is
    // under test here — pulled out of the aggregate and driven through the
    // same allow-all bus the other wasm tests use.
    let published = state
        .bus
        .handler(&op("echo.echo"))
        .expect("the published aggregate serves echo.echo");
    let mut fresh = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    fresh
        .register(published)
        .expect("the published handler registers");
    let out = dispatch_attested(
        &fresh,
        ctx(),
        &op("echo.echo"),
        json!({"msg": "after"}),
        None,
    )
    .await
    .expect("the new generation serves");
    assert_eq!(out.result, json!({"echo": {"msg": "after"}}));

    // The pinned incumbent is the mid-drain refusal the row names: 503 with
    // the pinned lifecycle code.
    let err = dispatch_attested(
        &pinned,
        ctx(),
        &op("echo.echo"),
        json!({"msg": "stale"}),
        None,
    )
    .await
    .expect_err("the retired generation refuses");
    assert_eq!(err.code, codes::WASM_LIFECYCLE);
    let (status, envelope) = state.error_envelope(&err);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_LIFECYCLE");
}

/// EXT-004's fault-injection half, one case per failure mode the activation
/// edge documents. Every case asserts the same invariants: the generation did
/// not move, the incumbent still serves from the runtime's map, and dispatch
/// still answers — nothing half-published.
#[tokio::test]
async fn ext_004_every_production_fault_leaves_the_incumbent_serving() {
    let dir = temp_root("ext004-faults");
    write_index(&dir, vec![fixture_entry("echo")]);
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let services = activation_services();
    assert!(
        state.wasm.set_services(services.clone()).is_ok(),
        "the boot services install once"
    );

    let sidecar = eghil_registry::ModuleManifest::from_toml(
        &std::fs::read_to_string(fixtures_dir().join("echo.module.toml")).expect("sidecar reads"),
    )
    .expect("sidecar parses");
    let bytes = std::fs::read(fixtures_dir().join("echo.wat")).expect("fixture reads");
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let old = seed_incumbent(&host, &bytes, &sidecar, &services);
    state.wasm.record(&[Arc::clone(&old)]);
    for handler in eghil_wasm::handlers(Arc::clone(&old)).expect("incumbent handlers") {
        state
            .bus
            .register(handler)
            .expect("the boot generation registers");
    }

    let baseline = state.runtime.generation();
    fn untouched(state: &crate::routes::AppState, baseline: u64, old: &Arc<eghil_wasm::WasmPlugin>) {
        assert_eq!(
            state.runtime.generation(),
            baseline,
            "a refused activation moves no generation"
        );
        assert!(
            Arc::ptr_eq(
                &state
                    .wasm
                    .current("echo")
                    .expect("the incumbent still serves"),
                old
            ),
            "a refused activation must not replace the incumbent"
        );
    }

    // (1) Sidecar drift: the guest manifest and the reviewed sidecar disagree.
    std::fs::write(
        dir.join("echo-drift.module.toml"),
        "[module]\nname = \"echo\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.echo]\nprofile = \"READ\"\ninputs = [\"msg\"]\n",
    )
    .expect("drift sidecar writes");
    write_index(
        &dir,
        vec![WasmModuleEntry {
            name: "echo".to_string(),
            version: "0.1.0".to_string(),
            path: "echo.wat".to_string(),
            manifest: "echo-drift.module.toml".to_string(),
            attestation: None,
        }],
    );
    let err = crate::routes::module_routes::activate_module(&state, "echo")
        .expect_err("drift refuses the activation");
    assert_eq!(err.code, codes::VALIDATION, "{err}");
    untouched(&state, baseline, &old);

    // (2) Declared/actual ABI mismatch (the HOST-003 refusal, through this
    // edge). `abi` is a TOP-LEVEL module.toml key, a sibling of `[module]` —
    // inside that table serde would ignore it and the review gate would pass.
    std::fs::write(
        dir.join("echo-abi2.module.toml"),
        "abi = 2\n\n[module]\nname = \"echo\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.echo]\nprofile = \"READ\"\n",
    )
    .expect("abi sidecar writes");
    write_index(
        &dir,
        vec![WasmModuleEntry {
            name: "echo".to_string(),
            version: "0.1.0".to_string(),
            path: "echo.wat".to_string(),
            manifest: "echo-abi2.module.toml".to_string(),
            attestation: None,
        }],
    );
    let err = crate::routes::module_routes::activate_module(&state, "echo")
        .expect_err("an ABI mismatch refuses the activation");
    assert_eq!(err.code, codes::VALIDATION, "{err}");
    assert!(
        err.public_message.contains("guest ABI mismatch"),
        "{}",
        err.public_message
    );
    untouched(&state, baseline, &old);

    // (3) A pin that disagrees with the index: the same gate boot enforces.
    write_index(&dir, vec![fixture_entry("echo")]);
    write_pins(&dir, r#"{"echo": "9.9.9"}"#);
    let err = crate::routes::module_routes::activate_module(&state, "echo")
        .expect_err("a drifted pin refuses the activation");
    assert_eq!(err.code, codes::CONFLICT, "{err}");
    assert!(
        err.public_message.contains("module pins"),
        "{}",
        err.public_message
    );
    untouched(&state, baseline, &old);
    std::fs::remove_file(
        dir.join("storage")
            .join("framework")
            .join("module-pins.json"),
    )
    .expect("the pin file is removed");

    // (4) A budget that asks for more sandbox than the host.
    write_index(&dir, vec![fixture_entry_with("echo", "budget")]);
    let err = crate::routes::module_routes::activate_module(&state, "echo")
        .expect_err("an over-declared budget refuses the activation");
    assert_eq!(err.code, codes::VALIDATION, "{err}");
    assert!(
        err.public_message.contains("only LOWER"),
        "{}",
        err.public_message
    );
    untouched(&state, baseline, &old);

    // (5) A stale compare-and-swap: the request staged against an older
    // generation than the one serving.
    write_index(&dir, vec![fixture_entry("echo")]);
    let err = crate::routes::module_routes::publish_activation(
        &state,
        &crate::routes::module_routes::ActivateRequest {
            name: "echo".to_string(),
            expected_generation: baseline.saturating_sub(1),
        },
    )
    .expect_err("a stale expectation refuses before anything is staged");
    assert_eq!(err.code, codes::CONFLICT, "{err}");
    assert!(
        err.public_message.contains("no longer serving"),
        "{}",
        err.public_message
    );
    untouched(&state, baseline, &old);

    // The incumbent answers after every refusal above. Same shape as the
    // happy path: the aggregate's handler, driven through the test's own
    // allow-all authorization rather than the boot policy's.
    let serving = state
        .bus
        .handler(&op("echo.echo"))
        .expect("the incumbent is still the published handler");
    let mut fresh = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    fresh.register(serving).expect("the incumbent registers");
    let out = dispatch_attested(
        &fresh,
        ctx(),
        &op("echo.echo"),
        json!({"msg": "still"}),
        None,
    )
    .await
    .expect("the incumbent still answers");
    assert_eq!(out.result, json!({"echo": {"msg": "still"}}));

    // (6) Missing module-host services: a deployment that never built the
    // store set refuses to publish a generation that cannot reach the data
    // plane, rather than publishing one that will fail at first dispatch.
    let dir2 = temp_root("ext004-no-services");
    write_index(&dir2, vec![fixture_entry("echo")]);
    let (bare, _, _) = crate::build_app_state(&dir2, false, true);
    let generation = bare.runtime.generation();
    let err = crate::routes::module_routes::activate_module(&bare, "echo")
        .expect_err("no services means no publish");
    assert_eq!(err.code, codes::CONFLICT, "{err}");
    assert!(
        err.public_message.contains("no module host services"),
        "{}",
        err.public_message
    );
    assert_eq!(bare.runtime.generation(), generation);
    assert!(bare.wasm.current("echo").is_none(), "nothing was published");
}

/// EXT-004's drain-under-load half, through the production entry point: a
/// guest call pinned to the incumbent is inside it when the swap lands. The
/// activation must wait for that call (the drain observes the completion),
/// then the retired generation refuses new calls while the promoted one
/// serves.
#[tokio::test]
async fn ext_004_swap_waits_for_an_in_flight_call_then_refuses_new_ones() {
    let dir = temp_root("ext004-inflight");
    // 2 s wall-clock budget, not the checked-in fixture's 250 ms. `waited >=
    // 100ms` below is a real property — the drain must actually wait for the
    // in-flight call — but it can only be observed if the guest is still inside
    // its budget when the drain starts. At 250 ms a loaded runner lets the
    // holder expire first, the drain returns immediately, and `waited` is a few
    // ms for a reason that has nothing to do with draining. Same remedy the
    // saturation and ext_003 lanes already document for this fixture.
    std::fs::write(
        dir.join("spin_long.module.toml"),
        "[module]\nname = \"spin\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.spin]\nprofile = \"READ\"\n\n[budget]\nexecution_timeout_ms = 2000\nmax_concurrency = 1\n",
    )
    .expect("long-holder sidecar writes");
    let mut spin_entry = fixture_entry_with("spin", "spin_timeout");
    spin_entry.manifest = "spin_long.module.toml".to_string();
    write_index(&dir, vec![spin_entry]);
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let services = activation_services();
    assert!(
        state.wasm.set_services(services.clone()).is_ok(),
        "the boot services install once"
    );

    let index = PackageIndex::load(&dir).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&dir, entry).expect("sidecar verifies");
    let bytes =
        std::fs::read(PackageIndex::resolve_path(&dir, &entry.path).expect("index path contained"))
            .expect("binary reads");
    // Unbounded fuel, so the incumbent's own 250ms wall-clock budget is what
    // ends the in-flight call.
    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let old = seed_incumbent(&host, &bytes, &sidecar, &services);
    state.wasm.record(&[Arc::clone(&old)]);

    let holder = Arc::clone(&old);
    let holder_thread = std::thread::spawn(move || {
        holder.call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
    });
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while old.in_flight() == 0 {
        assert!(
            std::time::Instant::now() < wait_until,
            "the holding call never took its slot"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    let before = state.runtime.generation();
    let started = std::time::Instant::now();
    let body = crate::routes::module_routes::activate_module(&state, "spin")
        .expect("the swap lands once the in-flight call finishes");
    let waited = started.elapsed();
    assert_eq!(body.generation, before + 1);
    assert_eq!(
        old.state(),
        eghil_wasm::PluginState::Drained,
        "the drain observed the in-flight call finish"
    );
    assert!(
        waited >= std::time::Duration::from_millis(100),
        "the drain actually waited for the call: {waited:?}"
    );

    let held = holder_thread.join().expect("holder joins");
    held.expect_err("the guest is stopped by its own deadline");
    assert_eq!(old.in_flight(), 0, "the in-flight work retired");

    let new = state.wasm.current("spin").expect("a generation serves");
    assert!(!Arc::ptr_eq(&new, &old));
    assert_eq!(new.state(), eghil_wasm::PluginState::Ready);

    // New calls into the retired generation are lifecycle refusals.
    let refused = old
        .call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
        .expect_err("a drained generation dispatches nothing");
    assert!(
        matches!(refused, eghil_wasm::WasmError::Lifecycle(_)),
        "expected a lifecycle refusal, got {refused:?}"
    );
}

/// EXT-004's recorded decision: a drain that hits the ceiling is logged, not a
/// failed activation. The swap has already landed and the promoted generation
/// serves; the timed-out incumbent stays latched to `Draining` (never reopened)
/// and a second drain observes the straggler's completion.
#[tokio::test]
async fn ext_004_a_drain_ceiling_expiry_is_logged_not_a_failed_activation() {
    let dir = temp_root("ext004-ceiling");
    // 2 s wall-clock budget, not the checked-in fixture's 250 ms: the straggler
    // has to still be inside its call when the 50 ms drain ceiling expires AND
    // when the assertions below run. At 250 ms a loaded runner lets the guest's
    // own deadline fire first, the plugin moves Draining -> Drained, and the
    // "latched, not reopened" assertion fails for a reason that has nothing to
    // do with latching. Same remedy ext_003 already documents for this fixture.
    //
    // Measured headroom at 2 s (PROBE during the fix, since removed): the whole
    // `activate_module` call — prepare + commit + publish + the 50 ms drain
    // ceiling — took 125 ms, and `in_flight` was still 1 immediately after, so
    // the straggler had ~1.87 s of its budget left when the assertions ran. 2 s
    // is therefore ~15x the observed work rather than a guess; a runner would
    // have to be an order of magnitude slower than this one to cross it.
    std::fs::write(
        dir.join("spin_long.module.toml"),
        "[module]\nname = \"spin\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.spin]\nprofile = \"READ\"\n\n[budget]\nexecution_timeout_ms = 2000\nmax_concurrency = 1\n",
    )
    .expect("long-holder sidecar writes");
    let mut spin_entry = fixture_entry_with("spin", "spin_timeout");
    spin_entry.manifest = "spin_long.module.toml".to_string();
    write_index(&dir, vec![spin_entry]);
    let (mut state, _, _) = crate::build_app_state(&dir, false, true);
    state.wasm = Arc::new(
        crate::wasm_runtime::WasmRuntime::new(dir.clone())
            .with_drain_ceiling(std::time::Duration::from_millis(50)),
    );
    let services = activation_services();
    assert!(
        state.wasm.set_services(services.clone()).is_ok(),
        "the boot services install once"
    );

    let index = PackageIndex::load(&dir).expect("index loads");
    let entry = &index.wasm[0];
    let sidecar = index.wasm_manifest(&dir, entry).expect("sidecar verifies");
    let bytes =
        std::fs::read(PackageIndex::resolve_path(&dir, &entry.path).expect("index path contained"))
            .expect("binary reads");
    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let old = seed_incumbent(&host, &bytes, &sidecar, &services);
    state.wasm.record(&[Arc::clone(&old)]);

    let holder = Arc::clone(&old);
    let holder_thread = std::thread::spawn(move || {
        holder.call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
    });
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while old.in_flight() == 0 {
        assert!(
            std::time::Instant::now() < wait_until,
            "the holding call never took its slot"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    let before = state.runtime.generation();
    let body = crate::routes::module_routes::activate_module(&state, "spin")
        .expect("a drain timeout is not a failed activation");
    assert_eq!(body.generation, before + 1);
    assert_eq!(
        state.runtime.generation(),
        before + 1,
        "the generation is not reverted when the drain times out"
    );
    assert_eq!(
        old.state(),
        eghil_wasm::PluginState::Draining,
        "the timed-out generation is latched, not reopened"
    );
    assert_eq!(old.in_flight(), 1, "the straggler is still inside");

    let new = state
        .wasm
        .current("spin")
        .expect("the promoted generation serves");
    assert!(!Arc::ptr_eq(&new, &old));
    assert_eq!(new.state(), eghil_wasm::PluginState::Ready);

    // The call retires on its own deadline; a second drain observes it.
    let held = holder_thread.join().expect("holder joins");
    held.expect_err("the guest is stopped by its own deadline");
    crate::wasm_runtime::drain_generation(Arc::clone(&old), std::time::Duration::from_secs(5))
        .expect("the second drain observes the completion");
    assert_eq!(old.state(), eghil_wasm::PluginState::Drained);
    assert_eq!(old.in_flight(), 0);
}

// ------------------------------------------------ W22: EXT-003 overload

/// EXT-003's overload half, tenant-parallel: one module's only call slot is
/// held, and eight distinct tenant contexts all try to enter it at once. Every
/// one must be shed as `KSN_WASM_SATURATED` before a guest exists (the
/// admission reads the slot before store work, compile or instantiation),
/// a second module must keep answering throughout, and the slot must reopen
/// once the holder leaves — load shedding, not a latch.
///
/// The holder's sidecar declares a 2 s wall-clock budget (the checked-in
/// fixture's 250 ms is too short to park eight threads at the barrier), so
/// the burst is released only after the slot is genuinely occupied.
/// Memory stays bounded by the per-call sandbox cap EXT-001 proved; this lane
/// records the resolved caps rather than measuring process RSS.
#[tokio::test]
async fn ext_003_parallel_tenants_shed_load_before_guest_work_and_a_bystander_module_serves() {
    let dir = temp_root("ext003-overload");
    std::fs::write(
        dir.join("spin_long.module.toml"),
        "[module]\nname = \"spin\"\nversion = \"0.1.0\"\napi = 1\n\n[capabilities.spin]\nprofile = \"READ\"\n\n[budget]\nexecution_timeout_ms = 2000\nmax_concurrency = 1\n",
    )
    .expect("long-holder sidecar writes");
    // The checked-in spin.wat, but this lane's longer-budget sidecar (staged
    // into the temp root by write_index because it is already relative).
    let mut spin_entry = fixture_entry_with("spin", "spin_timeout");
    spin_entry.manifest = "spin_long.module.toml".to_string();
    write_index(&dir, vec![spin_entry, fixture_entry("echo")]);
    let index = PackageIndex::load(&dir).expect("index loads");
    // Unbounded fuel so the 250 ms wall-clock budget is what releases the
    // holder's slot, exactly as the saturation test arranges it.
    let host = eghil_wasm::WasmHost::with_limits(1_000_000_000_000, eghil_wasm::DEFAULT_MEMORY_BYTES)
        .expect("host builds");
    let mut handlers = Vec::new();
    let mut spin = None;
    let mut echo = None;
    for entry in &index.wasm {
        let sidecar = index.wasm_manifest(&dir, entry).expect("sidecar verifies");
        let bytes = std::fs::read(
            PackageIndex::resolve_path(&dir, &entry.path).expect("index path contained"),
        )
        .expect("binary reads");
        let plugin = Arc::new(host.prepare(&bytes, &sidecar).expect("plugin prepares"));
        plugin.commit().expect("plugin commits");
        handlers.extend(eghil_wasm::handlers(Arc::clone(&plugin)).expect("handlers build"));
        match entry.name.as_str() {
            "spin" => spin = Some(plugin),
            _ => echo = Some(plugin),
        }
    }
    let spin = spin.expect("spin loaded");
    let echo = echo.expect("echo loaded");
    assert_eq!(
        spin.budget().max_concurrency,
        Some(1),
        "the sidecar's cap resolved"
    );
    assert_eq!(spin.budget().memory_bytes, eghil_wasm::DEFAULT_MEMORY_BYTES);
    assert_eq!(echo.budget().memory_bytes, eghil_wasm::DEFAULT_MEMORY_BYTES);

    let holder = Arc::clone(&spin);
    let holder_thread = std::thread::spawn(move || {
        holder.call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
    });
    let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while spin.in_flight() == 0 {
        assert!(
            std::time::Instant::now() < wait_until,
            "the holding call never took its slot"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // Eight tenants, released together, one shared single-slot module. The
    // barrier holds them parked until the holder really owns the slot, so the
    // burst is not racing the holder's own start-up.
    let tenants = 8usize;
    let barrier = Arc::new(std::sync::Barrier::new(tenants + 1));
    let mut threads = Vec::new();
    for _ in 0..tenants {
        let handlers = handlers.clone();
        let barrier = Arc::clone(&barrier);
        threads.push(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("thread runtime builds");
            let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
            for handler in handlers {
                bus.register(handler).expect("registers");
            }
            barrier.wait();
            let started = std::time::Instant::now();
            let result = runtime.block_on(dispatch_attested(
                &bus,
                ctx(),
                &op("spin.spin"),
                json!({}),
                None,
            ));
            (result, started.elapsed())
        }));
    }

    // Release the burst now that the slot is provably occupied. The main
    // thread then dispatches the bystander while the tenants are being shed.
    barrier.wait();

    // While the slot is held and the burst is being shed, the other module
    // answers its own tenants from its own slot.
    let mut bystander_bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in handlers.clone() {
        bystander_bus.register(handler).expect("registers");
    }
    let bystander_started = std::time::Instant::now();
    let bystander = dispatch_attested(&bystander_bus, ctx(), &op("echo.echo"), json!({}), None)
        .await
        .expect("the bystander module keeps serving under overload");
    let bystander_elapsed = bystander_started.elapsed();
    assert_eq!(bystander.result, json!({"echo": {}}));

    let mut refusals = 0usize;
    let mut slowest_refusal = std::time::Duration::ZERO;
    let mut first_refusal = None;
    for thread in threads {
        let (result, elapsed) = thread.join().expect("tenant thread joins");
        let err = result.expect_err("the only slot is held by another tenant");
        assert_eq!(
            err.code,
            codes::WASM_SATURATED,
            "a shed call is the pinned saturation code: {err}"
        );
        // No elapsed bound here. "Shed before instantiation" is proven by the
        // CODE plus the in-flight count below: `WasmError::Saturated` comes from
        // `WasmPlugin::call` before store/compile/instance work
        // (keel-wasm/src/lib.rs:1618-1646), and a tenant that had reached guest
        // code would have bumped `in_flight` (asserted == 1 after the burst) or
        // surfaced KSN_WASM_DEADLINE. A wall-clock window would instead measure
        // how starved eight tenant threads plus the holder are on a loaded
        // runner, which is why it flaked. G-15 (hot_reload.rs): assert state,
        // never a budget. `slowest_refusal` is kept as a diagnostic only.
        if first_refusal.is_none() {
            first_refusal = Some(err);
        }
        refusals += 1;
        slowest_refusal = slowest_refusal.max(elapsed);
    }
    assert_eq!(refusals, tenants);
    assert_eq!(
        spin.in_flight(),
        1,
        "the refusals took no slots of their own"
    );

    let held = holder_thread.join().expect("holder joins");
    assert_eq!(
        held.expect_err("the holder is stopped by its deadline")
            .to_string(),
        "wasm plugin exceeded its wall-clock deadline"
    );
    assert_eq!(spin.in_flight(), 0, "the slot was returned");

    // The cap sheds burst load instead of latching the plugin shut.
    let after = spin
        .call(
            "spin.spin",
            "{}",
            None,
            eghil_wasm::WasmCapabilityProfile::ReadOnly,
        )
        .expect_err("spin always ends on its own deadline");
    assert!(
        matches!(after, eghil_wasm::WasmError::Deadline),
        "the reopened slot admitted the call: {after:?}"
    );

    // The refusal renders as the pinned 503 envelope; rendered through the
    // real edge's envelope path from a refusal this burst actually produced.
    let refusal = first_refusal.expect("at least one tenant was refused");
    let render_dir = temp_root("ext003-render");
    let (state, _, _) = crate::build_app_state(&render_dir, false, true);
    let (status, envelope) = state.error_envelope(&refusal);
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    let body = serde_json::to_value(envelope).expect("envelope serializes");
    assert_eq!(body["error"]["code"], "KSN_WASM_SATURATED");

    eprintln!(
        "ext003 overload: tenants={tenants} shed={refusals} slowest_refusal={slowest_refusal:?} bystander={bystander_elapsed:?}"
    );
}

/// EXT-003's queue-bound half: activation is serialized by the dispatch bus'
/// guard, so two operators staging against the same generation cannot both
/// publish. One commit-and-swap wins and the other is refused as stale — the
/// loser is not queued behind the winner and published against a moved
/// generation; there is no unbounded activation queue to fill.
#[tokio::test]
async fn ext_003_racing_activations_serialize_and_the_stale_stager_is_refused() {
    let dir = temp_root("ext003-race");
    write_index(&dir, vec![fixture_entry("echo")]);
    let (state, _, _) = crate::build_app_state(&dir, false, true);
    let services = activation_services();
    assert!(
        state.wasm.set_services(services).is_ok(),
        "the boot services install once"
    );

    let baseline = state.runtime.generation();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut threads = Vec::new();
    for _ in 0..2 {
        let state = state.clone();
        let barrier = Arc::clone(&barrier);
        threads.push(std::thread::spawn(move || {
            barrier.wait();
            crate::routes::module_routes::publish_activation(
                &state,
                &crate::routes::module_routes::ActivateRequest {
                    name: "echo".to_string(),
                    expected_generation: baseline,
                },
            )
        }));
    }

    let mut accepted = Vec::new();
    let mut refused = Vec::new();
    for thread in threads {
        match thread.join().expect("racer joins") {
            Ok(body) => accepted.push(body),
            Err(err) => refused.push(err),
        }
    }
    assert_eq!(accepted.len(), 1, "exactly one racer publishes");
    assert_eq!(refused.len(), 1, "exactly one racer is refused");
    assert_eq!(
        accepted[0].generation,
        baseline + 1,
        "one accepted activation advances the generation once"
    );
    assert_eq!(refused[0].code, codes::CONFLICT);
    assert!(
        refused[0].public_message.contains("no longer serving"),
        "{}",
        refused[0].public_message
    );
    assert_eq!(
        state.runtime.generation(),
        baseline + 1,
        "the loser published nothing"
    );

    let serving = state.wasm.current("echo").expect("a generation serves");
    assert_eq!(serving.state(), eghil_wasm::PluginState::Ready);
    let published = state
        .bus
        .handler(&op("echo.echo"))
        .expect("the winner's handler is the published aggregate");
    let mut fresh = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    fresh.register(published).expect("registers");
    let out = dispatch_attested(
        &fresh,
        ctx(),
        &op("echo.echo"),
        json!({"msg": "race"}),
        None,
    )
    .await
    .expect("the winning generation serves");
    assert_eq!(out.result, json!({"echo": {"msg": "race"}}));
}

// ------------------------------------------------- Stage C module artifact

/// The Stage C marker module: compiled artifact plus reviewed sidecar, pointed
/// at the way a `packages.toml` `[[wasm]]` entry points at one. Absolute, so
/// the test's temp index resolves them from any temp root.
fn marker_entry() -> WasmModuleEntry {
    let dir = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tooling/eghil-module-marker"
    ));
    WasmModuleEntry {
        name: "marker".to_string(),
        version: "0.1.0".to_string(),
        path: dir
            .join("artifact/eghil_module_marker.wasm")
            .display()
            .to_string(),
        manifest: dir.join("module.toml").display().to_string(),
        attestation: None,
    }
}

/// Stage C.5: the workspace's first compiled module artifact loads through the
/// exact `load_wasm_plugins` call production boot makes, and answers with the
/// marker its build embedded.
///
/// The load alone proves two separate things. The guest links against the
/// host's hand-rolled `wasi_snapshot_preview1` shim — an import the shim does
/// not supply fails at `instantiate_pre`, before anything below runs — and the
/// guest's `kelson_manifest()` JSON normalizes to the identical document as
/// `module.toml`, since drift refuses the load rather than running one of the
/// two.
///
/// The marker asserted is the one THIS test was built with: rebuild the
/// artifact as `KELSON_MODULE_MARKER=v2` and build the test with the same
/// variable, and the assertion follows it. A fixture moved to v2 while the
/// tree still builds the test as v1 fails loudly instead of quietly serving
/// bytes nobody reviewed.
#[tokio::test]
async fn compiled_marker_module_loads_and_answers_with_its_build_marker() {
    let root = temp_root("marker");
    write_index(&root, vec![marker_entry()]);
    let bundle = crate::load_wasm_plugins(&root)
        .expect("the marker artifact links and its manifest does not drift")
        .expect("bundle present");
    assert_eq!(bundle.0.len(), 1, "one handler per declared capability");

    let mut bus = eghil_command::CommandBus::new(engine(Arc::new(AllowAll)));
    for handler in &bundle.0 {
        bus.register(handler.clone()).expect("registers");
    }

    let out = dispatch_attested(&bus, ctx(), &op("marker.read"), json!({}), None)
        .await
        .expect("the marker dispatches");
    let expected = option_env!("KELSON_MODULE_MARKER").unwrap_or("v1");
    assert_eq!(out.result["marker"], json!(expected), "{}", out.result);
    assert_eq!(
        out.result["operation"],
        json!("marker.read"),
        "{}",
        out.result
    );
    assert_eq!(
        out.result["received"],
        json!(2),
        "the empty object round-tripped through kelson_alloc: {}",
        out.result
    );
}

// ---------------------------------------------------------------------------
// The seam contract (ADR 0020)
// ---------------------------------------------------------------------------
//
// `kelson-module-contract` sets `test = false`. An argument shape is only
// meaningful against a live dispatch, and this suite is where the seam is
// exercised end to end anyway, so its assertions ride here - the suite count
// stays 150 (the oauth2 precedent).

#[test]
fn seam_reply_envelope_separates_stored_from_refused() {
    // The empty string is what a gate refusal answers with, so a
    // `()`-returning method answering with one would make "stored" and
    // "refused" the same bytes on the wire. `{"ok":null}` is the answer that
    // keeps them apart.
    let stored = eghil_module_contract::SeamResult::Ok(serde_json::Value::Null).encode();
    assert_eq!(stored, r#"{"ok":null}"#);
    assert!(!stored.is_empty(), "a success is never the refusal bytes");

    let answered = eghil_module_contract::SeamResult::Ok(serde_json::json!({ "id": 7 })).encode();
    assert_eq!(answered, r#"{"ok":{"id":7}}"#);
}

#[test]
fn seam_reply_carries_a_store_failure_intact() {
    let wire = eghil_module_contract::SeamResult::Err(eghil_foundation::AppError::not_found("model"))
        .encode();
    assert!(
        wire.starts_with(r#"{"err":"#),
        "a failure rides the error arm, not a generic body: {wire}"
    );

    let back = eghil_module_contract::SeamResult::decode(&wire).expect("decodes");
    assert_eq!(
        back.encode(),
        wire,
        "a store failure loses nothing crossing the seam: the module answers \
         with the status it would have produced locally"
    );
}

#[test]
fn seam_dispatch_without_a_store_is_an_error_not_a_silence() {
    // A host that was not wired for the seam is a boot misconfiguration, not
    // a policy verdict. Answering with the refusal bytes would tell the
    // module its request was denied, which is a different fact entirely.
    let wire = eghil_module_contract::model_read(None, "list", "{}");
    assert!(
        !wire.is_empty(),
        "an unwired host must never answer with the refusal bytes"
    );
    assert!(wire.starts_with(r#"{"err":"#), "{wire}");
}

#[test]
fn seam_arguments_are_a_named_object_not_a_position() {
    let id = uuid::Uuid::new_v4();
    let at = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).expect("valid instant");
    let wire =
        serde_json::to_value(eghil_module_contract::MarkConsumedArgs { id, at }).expect("encodes");

    let object = wire
        .as_object()
        .expect("an argument struct is an object, never an array");
    assert_eq!(
        object.len(),
        2,
        "every argument is named, so the guest and the host cannot drift on order"
    );
    assert!(
        object.contains_key("id"),
        "the named form carries an id field: {object:?}"
    );
    assert!(
        object.contains_key("at"),
        "the named form carries an at field: {object:?}"
    );

    let back: eghil_module_contract::MarkConsumedArgs =
        serde_json::from_value(wire).expect("decodes back");
    assert_eq!(back.id, id);
    assert_eq!(back.at, at);
}

#[test]
fn seam_arguments_of_a_positional_array_do_not_decode() {
    // What a hand-rolled ABI would have sent. Serde would decode a derived
    // struct from this in field declaration order, which is exactly the drift
    // the contract exists to make impossible - so the seam refuses it at the
    // one place arguments are decoded, and the guest is told so rather than
    // answered as though it had asked for something.
    let id = uuid::Uuid::new_v4();
    let at = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).expect("valid instant");
    let positional = serde_json::json!([id.to_string(), "2026-01-02T03:04:05Z"]).to_string();

    let refused =
        eghil_module_contract::arguments::<eghil_module_contract::MarkConsumedArgs>(&positional);
    assert!(
        refused.is_err(),
        "a positional array must not decode, or the fields could land in the wrong place"
    );

    let named =
        serde_json::to_string(&eghil_module_contract::MarkConsumedArgs { id, at }).expect("encodes");
    let accepted =
        eghil_module_contract::arguments::<eghil_module_contract::MarkConsumedArgs>(&named)
            .expect("the named form is the form");
    assert_eq!(accepted.id, id);
    assert_eq!(accepted.at, at);
}

/// Stage C.2: the two ported module artifacts are checked in, indexed by
/// `packages.toml` and reviewed by their sidecars, so the exact call
/// production boot makes -- `load_wasm_plugins` over the workspace root --
/// has to compile them, clear the ABI, capability and manifest-drift gates,
/// and hand back their handlers.
///
/// Drift is the failure that only ever shows up here: a route added to
/// `applications/*/module.toml` and not to the guest's `kelson_manifest()`
/// (or the reverse) is invisible until someone boots. The wall clock below
/// is what the integration harness would pay per `build_app_state` call if it
/// re-prepared on every one, which is why that path caches instead.
#[test]
fn the_ported_module_artifacts_load_from_the_index_and_pass_drift() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let started = std::time::Instant::now();
    let bundle = crate::load_wasm_plugins(&root)
        .expect("the indexed artifacts prepare")
        .expect("packages.toml indexes the modules");
    let elapsed = started.elapsed();

    let ops: Vec<String> = bundle
        .0
        .iter()
        .map(|h| h.plan().operation.as_str().to_string())
        .collect();
    for expected in [
        "appointments.book",
        "appointments.cancel",
        "appointments.list",
        "appointments.availability",
        "oauth2.authorize",
        "oauth2.token",
        "oauth2.revoke",
        "oauth2.clients.manage",
        "orders.place",
        "orders.pay",
        "orders.issue_invoice",
        "orders.get",
        "orders.list",
    ] {
        assert!(
            ops.iter().any(|o| o == expected),
            "the {expected} handler never reached the bus; loaded {ops:?}"
        );
    }
    assert_eq!(
        bundle.1.len(),
        6,
        "marker, appointments, oauth2, echo, counter and orders are all indexed"
    );
    eprintln!("load_wasm_plugins over 6 artifacts: {elapsed:?}");
}

/// **MNC-029** — a guest that declares NO `[budget]` inherits the HOST
/// posture: a real wall-clock deadline and a real in-flight ceiling, never
/// an unbounded sandbox. A declared budget still wins (the guest tightens
/// its own leash), and the waiver lives on the host
/// (`WasmHost::with_posture`), not in the accident of a silent manifest.
#[test]
fn mnc_029_undeclared_budgets_inherit_the_host_defaults() {
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let inherited = host
        .resolve_budget(&eghil_registry::ModuleBudget::default())
        .expect("the empty budget is legal");
    assert_eq!(
        inherited.deadline_ticks,
        eghil_wasm::DEFAULT_DEADLINE_TICKS,
        "an undeclared timeout takes the host default deadline"
    );
    assert!(
        inherited.has_deadline(),
        "the default deadline is enforceable"
    );
    assert_eq!(
        inherited.max_concurrency,
        Some(eghil_wasm::DEFAULT_MAX_CONCURRENCY),
        "an undeclared cap takes the host default ceiling"
    );

    let tightened = host
        .resolve_budget(&eghil_registry::ModuleBudget {
            execution_timeout_ms: Some(250),
            max_concurrency: Some(3),
            ..Default::default()
        })
        .expect("tighten-only numbers are legal");
    assert_eq!(tightened.deadline_ticks, 250, "the guest may tighten");
    assert_eq!(tightened.max_concurrency, Some(3));

    let waived = eghil_wasm::WasmHost::with_posture(
        eghil_wasm::DEFAULT_FUEL,
        eghil_wasm::DEFAULT_MEMORY_BYTES,
        eghil_wasm::NO_DEADLINE_TICKS,
        None,
    )
    .expect("waived host builds");
    let free = waived
        .resolve_budget(&eghil_registry::ModuleBudget::default())
        .expect("the empty budget stays legal under a waiver");
    assert!(!free.has_deadline(), "the waiver restores deadline-free");
    assert_eq!(free.max_concurrency, None, "the waiver restores unbounded");
}

/// **MNC-038** — a guest-originated INTERNAL failure answers with the
/// fixed public message (the 500 is the platform's voice; third-party
/// text — leaked SQL, PHI, topology — must never speak in it). The
/// wording survives in `internal` for operators, and every non-Internal
/// category crosses the seam whole by contract.
#[test]
fn mnc_038_guest_internal_errors_answer_with_the_fixed_message() {
    use eghil_foundation::{AppError, ErrorCategory, Retryability, Severity};

    let leaky = AppError::new(
        codes::INTERNAL,
        ErrorCategory::Internal,
        Severity::High,
        Retryability::NotRetryable,
        "SQL error near patient_ssn in table appointments",
    );
    let fixed = eghil_wasm::sanitize_guest_error("appointments", leaky);
    assert_eq!(fixed.public_message, "module reported an internal failure");
    assert_eq!(fixed.code, codes::INTERNAL, "the identity crosses");
    assert_eq!(fixed.category, ErrorCategory::Internal);
    assert_eq!(fixed.severity, Severity::High);
    let detail = fixed.internal.expect("the wording survives for operators");
    assert!(
        detail.contains("appointments") && detail.contains("SQL error"),
        "the detail names the module and keeps the original: {detail}"
    );

    let refusal = AppError::new(
        codes::VALIDATION,
        ErrorCategory::Validation,
        Severity::Low,
        Retryability::NotRetryable,
        "slot is already booked",
    );
    let whole = eghil_wasm::sanitize_guest_error("appointments", refusal.clone());
    assert_eq!(
        whole.public_message, refusal.public_message,
        "a guest VALIDATION refusal reaches the caller whole"
    );
}

// ------------------------------------------------ ADR 0033: import granting
//
// EXT-002's deny matrix. The grant view is derived at `prepare` from the
// sidecar-verified capabilities, and a withheld import is simply NOT DEFINED
// in the serving linker — so a module with no reviewed capability fails to
// link at all, not to call. A reviewed module links the host import world
// (the module SDK's import set is static), and the per-dispatch closures
// decide what each call may actually do. These cells drive the wall through
// the public `WasmHost` door and assert `WasmError::Grant` names the import.

/// One `host` import and the core-wasm signature it is linked at — the
/// matrix is driven from this table, and its length is asserted, so a new
/// import that forgets to join either the grant table or this table fails a
/// count instead of passing silently.
struct HostImport {
    name: &'static str,
    params: &'static str,
    result: &'static str,
}

const HOST_IMPORTS: &[HostImport] = &[
    // A structured log line.
    HostImport {
        name: "log",
        params: "i32 i32",
        result: "",
    },
    // Pre-dispatch probe against the sidecar-verified set.
    HostImport {
        name: "capability_check",
        params: "i32 i32 i32 i32",
        result: "i32",
    },
    // Write-capable closure: records a mutation delta (refused per dispatch).
    HostImport {
        name: "capability_write",
        params: "i32 i32 i32 i32",
        result: "i32",
    },
    // Audit is append-only, so every profile may record it.
    HostImport {
        name: "capability_audit",
        params: "i32 i32 i32 i32",
        result: "i32",
    },
    // Tenant scoping is `ModelStore`'s own job, enforced in the args.
    HostImport {
        name: "model_read",
        params: "i32 i32 i32 i32",
        result: "i64",
    },
    // Write-capable closure: mutates the model store.
    HostImport {
        name: "model_write",
        params: "i32 i32 i32 i32",
        result: "i64",
    },
    // Reads are tenant-scoped by the token store itself.
    HostImport {
        name: "token_read",
        params: "i32 i32 i32 i32",
        result: "i64",
    },
    // Write-capable closure: writes the token store.
    HostImport {
        name: "token_write",
        params: "i32 i32 i32 i32",
        result: "i64",
    },
    // Write-capable closure: delivery is an effect.
    HostImport {
        name: "notify_enqueue",
        params: "i32 i32",
        result: "i32",
    },
    // Write-capable closure: argon2 is host CPU, gated on the write profile.
    HostImport {
        name: "password_hash",
        params: "i32 i32 i32 i32",
        result: "i64",
    },
    // A READ operation opens envelopes on every row it returns.
    HostImport {
        name: "phi",
        params: "i32 i32 i32 i32",
        result: "i64",
    },
];

/// The document a guest's `kelson_manifest()` returns, built from the same
/// shapes the sidecars use (the drift check compares the two re-serialized
/// documents, not the source text).
fn guest_manifest(name: &str, capabilities: &str) -> String {
    format!(
        "{{\"module\":{{\"name\":\"{name}\",\"version\":\"0.1.0\",\"api\":1}},\"capabilities\":{capabilities}}}"
    )
}

fn granting_sidecar(name: &str, capabilities: &str) -> eghil_registry::ModuleManifest {
    let raw = format!("[module]\nname = \"{name}\"\nversion = \"0.1.0\"\napi = 1\n{capabilities}");
    eghil_registry::ModuleManifest::from_toml(&raw).expect("sidecar parses")
}

/// A guest that imports exactly `imports` and answers `kelson_manifest()`
/// with `manifest`. It exports the full ABI-v1 surface so the SCAN link (the
/// full linker) instantiates it and reads the manifest — the refusal has to
/// come from the grant, not from a missing export or a link signature.
fn guest_importing(manifest: &str, imports: &[&HostImport]) -> String {
    let mut wat = String::from("(module\n");
    for (i, import) in imports.iter().enumerate() {
        let result = if import.result.is_empty() {
            String::new()
        } else {
            format!(" (result {})", import.result)
        };
        wat.push_str(&format!(
            "  (import \"host\" \"{}\" (func $i{i} (param {}){}))\n",
            import.name, import.params, result
        ));
    }
    let escaped = manifest.replace('\\', "\\\\").replace('"', "\\\"");
    wat.push_str(&format!(
        "  (memory (export \"memory\") 1)\n  (data (i32.const 1024) \"{escaped}\\00\")\n  (func (export \"kelson_alloc\") (param i32) (result i32) (i32.const 2048))\n  (func (export \"kelson_manifest\") (result i64)\n    (i64.or (i64.shl (i64.extend_i32_u (i32.const 1024)) (i64.const 32))\n            (i64.extend_i32_u (i32.const {}))))\n  (func (export \"kelson_call\") (param i32 i32 i32 i32) (result i64) (i64.const 0)))\n",
        manifest.len()
    ));
    wat
}

/// The eleven per-import cells: a module importing ONLY that function,
/// against an empty grant view, is refused at boot with `WasmError::Grant`
/// naming it.
#[test]
fn zero_grant_denies_each_of_the_eleven_host_imports_by_name() {
    assert_eq!(HOST_IMPORTS.len(), 11, "one cell per host import");
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let manifest = guest_manifest("zero_grant", "{}");
    let sidecar = granting_sidecar("zero_grant", "");

    for import in HOST_IMPORTS {
        let wat = guest_importing(&manifest, &[import]);
        let err = match host.load(wat.as_bytes(), &sidecar) {
            Ok(_) => panic!("host.{} was linked beyond the reviewed set", import.name),
            Err(err) => err,
        };
        let eghil_wasm::WasmError::Grant {
            import: named,
            reason,
        } = err
        else {
            panic!(
                "host.{} should be refused by grant, got {err:?}",
                import.name
            )
        };
        assert_eq!(named, format!("host.{}", import.name));
        assert!(
            reason.contains("declares none"),
            "host.{} reason states what is missing: {reason}",
            import.name
        );
    }
}

/// The whole-module cell: the fixture imports all eleven and its sidecar
/// declares none, so it cannot even be linked — the row's literal wording,
/// "zero-grant instantiation denies every host call".
#[test]
fn a_zero_grant_module_cannot_even_be_linked() {
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let sidecar = granting_sidecar("zero_grant", "");
    let bytes =
        std::fs::read(fixtures_dir().join("zero_grant.wat")).expect("zero_grant fixture reads");

    let err = match host.load(&bytes, &sidecar) {
        Ok(_) => panic!("a module with no reviewed capability was linked"),
        Err(err) => err,
    };
    let eghil_wasm::WasmError::Grant { import, reason } = err else {
        panic!("expected a grant refusal, got {err:?}")
    };
    // The first import the fixture asks for, in its own import order.
    assert_eq!(import, "host.log");
    assert!(
        reason.contains("declares none"),
        "the ambient rule states what is missing: {reason}"
    );
}

/// The read-only cell, as the tree measured it: a reviewed module links the
/// host world whatever its profiles are, because a compiled module's import
/// set is static (the SDK's `emit` dispatches to both write functions from
/// shared runtime code — the shipped READ `echo` artifact imports
/// `capability_write` without ever calling it). POWER is still the
/// per-dispatch closure's decision, which the existing cells prove:
/// `wasm_readonly_profile_refuses_writes_but_keeps_audit` and
/// `wasm_undeclared_write_and_audit_refuse`.
#[test]
fn a_reviewed_module_links_the_host_world_and_the_closure_decides_power() {
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let manifest = guest_manifest("grant_read", "{\"read_only\":{\"profile\":\"READ\"}}");
    let sidecar = granting_sidecar(
        "grant_read",
        "\n[capabilities.read_only]\nprofile = \"READ\"\n",
    );

    let all: Vec<&HostImport> = HOST_IMPORTS.iter().collect();
    let wat = guest_importing(&manifest, &all);
    host.load(wat.as_bytes(), &sidecar)
        .expect("a reviewed module links the host import world");
}

/// The write cell: a COMMAND capability makes the module reviewed, so all
/// eleven imports link. What each CALL may then do is still the per-dispatch
/// closure's decision — `wasm_readonly_profile_refuses_writes_but_keeps_
/// audit` and `wasm_undeclared_write_and_audit_refuse` are that half of the
/// wall, re-run rather than re-argued.
#[test]
fn a_write_capable_sidecar_links_all_eleven_imports() {
    let host = eghil_wasm::WasmHost::new().expect("host builds");
    let manifest = guest_manifest("grant_write", "{\"write_all\":{\"profile\":\"COMMAND\"}}");
    let sidecar = granting_sidecar(
        "grant_write",
        "\n[capabilities.write_all]\nprofile = \"COMMAND\"\n",
    );

    let all: Vec<&HostImport> = HOST_IMPORTS.iter().collect();
    let wat = guest_importing(&manifest, &all);
    host.load(wat.as_bytes(), &sidecar)
        .expect("a write-capable module links every host import");
}

/// A non-development environment must never silently execute legacy plaintext
/// WASM package entries. Until encrypted registry + durable trust/KMS providers
/// are wired, staging and production fail closed at the host boot boundary.
#[test]
fn staging_and_production_refuse_plaintext_wasm_package_entries() {
    let root = temp_root("plaintext-production-refusal");
    write_index(&root, vec![fixture_entry("echo")]);

    for env in [
        eghil_config::Environment::Staging,
        eghil_config::Environment::Prod,
    ] {
        let error = match crate::load_wasm_plugins_for_environment(&root, &env) {
            Ok(_) => panic!("durable environment must reject plaintext WASM"),
            Err(error) => error,
        };
        assert!(error.contains("refuses"));
        assert!(error.contains("plaintext WASM"));
    }

    std::fs::remove_dir_all(root).expect("remove temporary package root");
}
