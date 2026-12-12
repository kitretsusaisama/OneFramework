#![cfg(feature = "serving-bridge-http")]
//! B4 single-authority bridge — LIVE SOCKET proof (KDEF Wave 7 remainder,
//! ADR-0047 + ADR-0052 §3, invariant K-001).
//!
//! `serving_bridge_tests` proves the bridge in-process through `ServingPlane::handle`;
//! `runtime`'s `live_serving_cutover_tests` proves the plane over TCP but publishes by
//! hand. Neither proves the thing B4's target flow (§3.3) actually claims: that the
//! control plane's gates govern what a **network client** sees, end to end through the
//! one authority. This lane closes that gap — a real TCP server is spawned on the
//! canonical plane, and every publication goes through `ServingBridge::activate`
//! (Activator epoch/approval/stale CAS/journal first, then one serving publication).
//!
//! Proven over the wire:
//! - a new request sees the behaviour the Activator just accepted;
//! - an in-flight request completes on the generation it pinned (K-001);
//! - publication happens exactly once and the old generation drains;
//! - a stale / lower-epoch / unapproved candidate is refused by the control gates and
//!   never changes what the socket serves (fail-closed);
//! - authorization fails closed at the operation boundary across an activation.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use eghil_foundation::{AuthorizationRevision, FeatureRevision};
use eghil_runtime_control::{
    serving_generation_for_snapshot, ActivationError, BridgeError, Candidate, ControlEpoch,
    RiskLevel, ServingBridge, ValidationReport,
};
use eghil_runtime_data_plane::{
    ConfigRevision, Generation as DigestGeneration, ModulePins, PublishError, RouteRevision,
    RuntimeSnapshot,
};
use kernel::identity::{PrincipalId, TenantId};
use runtime::generation::ResolvedBehaviour;
use runtime::routing::RadixRouter;
use runtime::serving::http::{spawn, HeaderMap, PrincipalResolver};
use runtime::serving::{ServingPlane, ServingRequest, VerifiedPrincipal};

// ------------------------------------------------------------------ fixtures

/// A bearer-token resolver: `admin-token` carries the `admin` capability, any other
/// valid token authenticates without it. Tenancy derives from the verified credential,
/// never from a request header (AGENTS.md §5.3).
struct TokenResolver;

impl PrincipalResolver for TokenResolver {
    fn resolve(&self, headers: &HeaderMap) -> Option<VerifiedPrincipal> {
        let value = headers.get("authorization")?.to_str().ok()?;
        let token = value.strip_prefix("Bearer ")?;
        let mut caps = BTreeSet::new();
        if token == "admin-token" {
            caps.insert("admin".to_string());
        }
        Some(VerifiedPrincipal {
            tenant_id: TenantId::new(),
            principal_id: PrincipalId::new(),
            capabilities: caps,
        })
    }
}

fn snapshot(generation: u64) -> RuntimeSnapshot {
    RuntimeSnapshot::new(
        DigestGeneration::new(generation),
        RouteRevision {
            manifests_hash: format!("{:0>2x}", generation).repeat(32),
            artifact_digest: "b".repeat(64),
        },
        ConfigRevision {
            version: generation,
            hash: "c".repeat(64),
        },
        FeatureRevision(generation),
        AuthorizationRevision(generation),
        ModulePins::default(),
    )
}

fn candidate(generation: u64, epoch: ControlEpoch) -> Candidate {
    Candidate::prepare(
        snapshot(generation),
        epoch,
        RiskLevel::Standard,
        ValidationReport::all_passing(),
        None,
    )
    .expect("prepared")
}

fn behaviour_v1() -> ResolvedBehaviour {
    let mut router = RadixRouter::new();
    router.get("/api/data", "api.data");
    router.get("/api/slow", "api.slow");
    router.get("/api/admin", "api.admin");
    ResolvedBehaviour::new(router)
        .with_config("data.value", "alpha")
        .with_policy("api.admin", "admin")
}

fn behaviour_v2() -> ResolvedBehaviour {
    let mut router = RadixRouter::new();
    router.get("/api/data", "api.data");
    router.get("/api/slow", "api.slow");
    router.get("/api/admin", "api.admin");
    router.get("/api/v2/new", "api.data");
    ResolvedBehaviour::new(router)
        .with_config("data.value", "beta")
        .with_flag("new_ui", true)
        .with_policy("api.admin", "admin")
}

fn register_controllers(plane: &ServingPlane) {
    plane.register("api.data", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let value = lease
                .behaviour()
                .and_then(|b| b.config("data.value"))
                .unwrap_or("unknown");
            Ok(runtime::ServingResponse::json(serde_json::json!({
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
            Ok(runtime::ServingResponse::json(serde_json::json!({
                "value": value,
                "pinned_generation": pinned,
            })))
        })
    });
    plane.register("api.admin", |req: ServingRequest, _lease, _ctx| {
        Box::pin(async move {
            let p = req.principal()?;
            Ok(runtime::ServingResponse::json(serde_json::json!({
                "admin": true,
                "tenant": p.tenant_id.as_uuid().to_string(),
            })))
        })
    });
}

/// A scratch root, removed before use so a previous run's journal cannot
/// masquerade as this run's evidence.
fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("eghil-bridge-live-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    dir
}

/// Boot the bridge bound to a real plane, then spawn that plane over a real TCP
/// socket. The bridge is the sole publisher; the server only serves.
async fn boot_and_spawn(
    dir: &Path,
    generation: u64,
    epoch: ControlEpoch,
) -> (
    ServingBridge,
    Arc<ServingPlane>,
    String,
    // `spawn` from `runtime::serving::http` reports the kernel error type, not
    // the foundation alias this crate's own surface uses.
    tokio::task::JoinHandle<Result<(), kernel::error::AppError>>,
) {
    let plane = Arc::new(ServingPlane::new(serving_generation_for_snapshot(
        &snapshot(generation),
        "boot",
        behaviour_v1(),
    )));
    register_controllers(&plane);
    let mut bridge = ServingBridge::boot(
        dir,
        Arc::new(snapshot(generation)),
        epoch,
        format!("proc-{generation}"),
        plane
            .claim_activation_authority()
            .expect("claim sole serving publisher"),
    )
    .expect("boot binds a synchronized serving plane");
    let boot_token = bridge.readiness_token().expect("boot readiness token");
    bridge
        .mark_converged(&boot_token)
        .expect("boot readiness passed");
    let (addr, server) = spawn(
        Arc::clone(&plane),
        Arc::new(TokenResolver),
        "127.0.0.1:0".parse().unwrap(),
    )
    .await
    .expect("server must bind");
    (bridge, plane, format!("http://{addr}"), server)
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
        .get("x-eghil-generation")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = resp
        .json::<serde_json::Value>()
        .await
        .unwrap_or(serde_json::Value::Null);
    (status, gen, body)
}

// -------------------------------------------------------------------- tests

/// The single authority governs a live request: an activation accepted by the
/// Activator changes what a NEW network client sees, while an in-flight client
/// completes on the generation it pinned (K-001), publication is exactly once,
/// the old generation drains, and a stale candidate cannot roll the socket back.
#[tokio::test]
async fn live_single_authority_hot_cutover_pins_one_generation_per_request() {
    let dir = root("cutover");
    let (mut bridge, plane, base, server) = boot_and_spawn(&dir, 1, ControlEpoch::FIRST).await;
    let client = reqwest::Client::new();

    // 1. Generation 1 serves over the wire.
    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "1");
    assert_eq!(data["value"], "alpha");

    // 2. A slow request pins generation 1.
    let slow_client = client.clone();
    let slow_base = base.clone();
    let slow =
        tokio::spawn(async move { get_json(&slow_client, &slow_base, "/api/slow", None).await });
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(
        plane.registry().in_flight(),
        1,
        "the slow request holds a gen1 lease"
    );

    // 3. Hot-publish generation 2 THROUGH the bridge — control gates first.
    let seq = bridge
        .activate(&candidate(2, ControlEpoch::FIRST), behaviour_v2())
        .expect("accepted");
    assert_eq!(seq, 2);
    assert_eq!(bridge.generation(), 2);
    assert_eq!(
        bridge.serving_generation(),
        2,
        "the planes advance in lockstep"
    );
    assert_eq!(
        plane.registry().publication_count(),
        1,
        "exactly-once publication"
    );
    let readiness = bridge
        .readiness_token()
        .expect("generation readiness token");
    bridge
        .mark_converged(&readiness)
        .expect("generation health checks passed");

    // 4. A NEW network request sees the new behaviour only after readiness.
    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "2", "new request must pin generation 2");
    assert_eq!(data["value"], "beta", "new request must read gen2 config");
    let (status, gen, _) = get_json(&client, &base, "/api/v2/new", None).await;
    assert_eq!(status, 200, "gen2 route must exist");
    assert_eq!(gen, "2");

    // 5. The in-flight request completes on generation 1, unchanged.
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

    // 6. The old generation drains and is pruned.
    plane.registry().prune_drained();
    assert!(
        plane.registry().draining().is_empty(),
        "retired generation must drain"
    );

    // 7. A stale candidate refused by the control gates cannot roll the socket back.
    let stale = candidate(1, ControlEpoch::FIRST);
    assert!(
        bridge.activate(&stale, behaviour_v1()).is_err(),
        "stale sequence refused"
    );
    assert_eq!(bridge.serving_generation(), 2);
    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "2");
    assert_eq!(
        data["value"], "beta",
        "the socket still serves the accepted generation"
    );

    server.abort();
    std::fs::remove_dir_all(&dir).ok();
}

/// Authorization fails closed at the operation boundary over the wire, and keeps
/// failing closed on the new generation after an activation through the bridge.
#[tokio::test]
async fn live_authorization_fails_closed_through_the_single_authority() {
    let dir = root("authz");
    let (mut bridge, _plane, base, server) = boot_and_spawn(&dir, 1, ControlEpoch::FIRST).await;
    let client = reqwest::Client::new();

    // Generation 1: anonymous rejected, missing capability denied, held capability served.
    let (status, _, _) = get_json(&client, &base, "/api/admin", None).await;
    assert_eq!(status, 401, "anonymous must be rejected");
    let (status, _, _) = get_json(&client, &base, "/api/admin", Some("user-token")).await;
    assert_eq!(status, 403, "missing capability must be denied");
    let (status, gen, body) = get_json(&client, &base, "/api/admin", Some("admin-token")).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "1");
    assert_eq!(body["admin"], true);

    // Activate generation 2 through the bridge; the policy is still enforced.
    bridge
        .activate(&candidate(2, ControlEpoch::FIRST), behaviour_v2())
        .expect("activate");
    let readiness = bridge
        .readiness_token()
        .expect("generation readiness token");
    bridge
        .mark_converged(&readiness)
        .expect("generation health checks passed");
    let (status, _, _) = get_json(&client, &base, "/api/admin", None).await;
    assert_eq!(status, 401, "anonymous still rejected on gen2");
    let (status, _, _) = get_json(&client, &base, "/api/admin", Some("user-token")).await;
    assert_eq!(status, 403, "missing capability still denied on gen2");
    let (status, gen, body) = get_json(&client, &base, "/api/admin", Some("admin-token")).await;
    assert_eq!(status, 200);
    assert_eq!(
        gen, "2",
        "the admin operation now runs on the accepted generation"
    );
    assert_eq!(body["admin"], true);

    server.abort();
    std::fs::remove_dir_all(&dir).ok();
}

/// Fail-closed over the wire: a stale generation, a lower control epoch, and an
/// unapproved high-risk candidate are all refused by the control gates and never
/// change what the socket serves; once approved, the same candidate activates and
/// the socket serves the new behaviour.
#[tokio::test]
async fn live_refused_candidate_never_changes_what_the_socket_serves() {
    let dir = root("refused");
    let (mut bridge, plane, base, server) = boot_and_spawn(&dir, 1, ControlEpoch::FIRST).await;
    let client = reqwest::Client::new();

    // Stale (equal) generation refused.
    let err = bridge
        .activate(&candidate(1, ControlEpoch::FIRST), behaviour_v2())
        .expect_err("a non-advancing generation is refused");
    assert!(
        matches!(
            err,
            BridgeError::Activation(ActivationError::Publish(PublishError::Stale { .. }))
        ),
        "{err}"
    );
    // Lower control epoch refused.
    let err = bridge
        .activate(&candidate(2, ControlEpoch::ZERO), behaviour_v2())
        .expect_err("a lower control epoch is refused");
    assert!(
        matches!(err, BridgeError::Activation(ActivationError::Epoch { .. })),
        "{err}"
    );
    // Unapproved high risk refused.
    let unapproved = Candidate::prepare(
        snapshot(2),
        ControlEpoch::FIRST,
        RiskLevel::High,
        ValidationReport::all_passing(),
        Some(1_000),
    )
    .expect("prepared");
    let err = bridge
        .activate(&unapproved, behaviour_v2())
        .expect_err("unapproved high risk is refused");
    assert!(
        matches!(
            err,
            BridgeError::Activation(ActivationError::Unapproved { .. })
        ),
        "{err}"
    );

    // The socket is exactly as it was: no publication, still generation 1.
    assert_eq!(plane.registry().publication_count(), 0);
    assert_eq!(bridge.serving_generation(), 1);
    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "1");
    assert_eq!(
        data["value"], "alpha",
        "refused candidates change nothing on the wire"
    );

    // Once approved, the same candidate activates and the socket serves gen2.
    let approved = unapproved.with_approval("ops-lead");
    let seq = bridge
        .activate(&approved, behaviour_v2())
        .expect("approved activates");
    assert_eq!(seq, 2);
    assert_eq!(plane.registry().publication_count(), 1);
    let readiness = bridge
        .readiness_token()
        .expect("approved generation readiness");
    bridge
        .mark_converged(&readiness)
        .expect("approved generation passed readiness");
    let (status, gen, data) = get_json(&client, &base, "/api/data", None).await;
    assert_eq!(status, 200);
    assert_eq!(gen, "2");
    assert_eq!(data["value"], "beta");

    server.abort();
    std::fs::remove_dir_all(&dir).ok();
}
