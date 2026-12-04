#![cfg(feature = "legacy-serving-bridge")]
//! B4 single-authority bridge proof (KDEF Wave 3 remainder, ADR-0047 + ADR-0052 §3).
//!
//! Drives the canonical `runtime` serving plane through the real control-plane
//! `Activator` (epoch / approval / journal gates + compare-and-set), then executes
//! real requests through `ServingPlane::handle`. Proves the two planes are one
//! authority:
//! - boot binds them in lockstep and refuses a desynchronized start;
//! - an accepted activation makes a NEW request see the new behaviour while an
//!   IN-FLIGHT request completes on the generation it pinned (K-001);
//! - publication happens exactly once per accepted candidate;
//! - a refused candidate (stale generation, lower epoch, unapproved high risk)
//!   never reaches the serving plane — fail-closed;
//! - authorization still fails closed at the operation boundary through the bridge.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use keel_foundation::{AuthorizationRevision, FeatureRevision};
use keel_runtime_control::{
    serving_generation_for_snapshot, ActivationError, Candidate, ControlEpoch, RiskLevel,
    ServingBridge, ValidationReport,
};
use keel_runtime_data_plane::{
    ConfigRevision, Generation as DigestGeneration, ModulePins, PublishError, RouteRevision,
    RuntimeSnapshot,
};
use kernel::error::ErrorCategory;
use kernel::identity::{PrincipalId, TenantId};
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::routing::RadixRouter;
use runtime::serving::{
    ResponseBody, ServingHandler, ServingPlane, ServingRequest, VerifiedPrincipal,
};
use serde_json::Value;

// ------------------------------------------------------------------ fixtures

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
                "tenant": p.tenant_id().as_uuid().to_string(),
            })))
        })
    });
}

fn request(path: &str, principal: Option<VerifiedPrincipal>) -> ServingRequest {
    ServingRequest {
        method: "GET".into(),
        path: path.into(),
        params: BTreeMap::new(),
        query: BTreeMap::new(),
        body: Value::Null,
        principal,
        accepts_html: false,
    }
}

fn json_value(resp: &runtime::ServingResponse) -> &Value {
    match &resp.body {
        ResponseBody::Json(v) => v,
        other => panic!("expected a JSON body, got {other:?}"),
    }
}

/// A scratch root, removed before use so a previous run's journal cannot
/// masquerade as this run's evidence.
fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kelson-bridge-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    dir
}

fn boot_bridge(
    dir: &Path,
    generation: u64,
    epoch: ControlEpoch,
) -> (ServingBridge, Arc<ServingPlane>) {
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
    (bridge, plane)
}

// -------------------------------------------------------------------- tests

#[tokio::test]
async fn failed_bridge_boot_keeps_serving_ingress_blocked() {
    let dir = root("desynchronized-boot-blocks-ingress");
    let plane = Arc::new(ServingPlane::new(
        Generation::new(2, "unexpected-serving-generation").with_behaviour(behaviour_v1()),
    ));
    register_controllers(&plane);

    let error = ServingBridge::boot(
        &dir,
        Arc::new(snapshot(1)),
        ControlEpoch::FIRST,
        "proc-mismatch",
        plane
            .claim_activation_authority()
            .expect("claim sole serving publisher"),
    )
    .expect_err("different generation sequence must refuse boot");
    assert!(matches!(
        error,
        keel_runtime_control::BridgeError::Desynchronized { .. }
    ));
    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "a serving plane must not accept traffic after bridge boot failed"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// Claiming control authority closes ingress and makes every direct publisher
/// path fail, even when another component still holds the ServingPlane Arc.
#[tokio::test]
async fn claimed_serving_plane_rejects_direct_publication_and_unready_ingress() {
    let plane = Arc::new(ServingPlane::new(serving_generation_for_snapshot(
        &snapshot(1),
        "boot",
        behaviour_v1(),
    )));
    register_controllers(&plane);
    let _authority = plane
        .claim_activation_authority()
        .expect("first claim succeeds");

    let direct = plane
        .publish(serving_generation_for_snapshot(
            &snapshot(2),
            "bypass",
            behaviour_v2(),
        ))
        .expect_err("raw plane handle must not bypass the claimed control authority");
    assert!(direct.to_string().contains("ERR_SERVING_PUBLISHER_CLAIMED"));
    assert_eq!(
        plane.current_generation(),
        1,
        "rejected bypass must not mutate active state"
    );
    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "claiming authority is not readiness; ingress remains sealed"
    );
    assert!(
        plane.claim_activation_authority().is_err(),
        "the control authority is single-claim"
    );
}

/// Boot binds the control and serving planes at the same generation, and a real
/// request reads the boot behaviour through the canonical plane.
#[tokio::test]
async fn boot_binds_control_and_serving_in_lockstep() {
    let dir = root("lockstep-boot");
    let (bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);
    assert_eq!(bridge.generation(), 1);
    assert_eq!(bridge.serving_generation(), 1);
    assert_eq!(
        plane.registry().publication_count(),
        0,
        "boot is generation zero"
    );

    let resp = plane
        .handle(request("/api/data", None))
        .await
        .expect("served");
    assert_eq!(resp.generation, 1);
    assert_eq!(json_value(&resp)["value"], "alpha");
    std::fs::remove_dir_all(&dir).ok();
}

/// Equal sequence numbers are insufficient: the serving generation UUID must
/// be deterministically derived from the control snapshot content digest.
#[tokio::test]
async fn equal_sequence_with_wrong_generation_identity_is_refused_at_boot() {
    let dir = root("boot-identity-mismatch");
    let plane = Arc::new(ServingPlane::new(
        Generation::new(1, "same sequence but foreign identity").with_behaviour(behaviour_v1()),
    ));
    register_controllers(&plane);
    let error = ServingBridge::boot(
        &dir,
        Arc::new(snapshot(1)),
        ControlEpoch::FIRST,
        "proc-identity-mismatch",
        plane
            .claim_activation_authority()
            .expect("claim sole serving publisher"),
    )
    .expect_err("same sequence without content-derived identity must be rejected");
    assert!(matches!(
        error,
        keel_runtime_control::BridgeError::GenerationIdentityMismatch { .. }
    ));
    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "identity mismatch keeps ingress sealed"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Publication and sequence equality are not readiness. Boot ingress remains
/// blocked until the generation-bound readiness token is acknowledged.
#[tokio::test]
async fn boot_keeps_ingress_blocked_until_exact_readiness_acknowledgement() {
    let dir = root("boot-readiness-gate");
    let plane = Arc::new(ServingPlane::new(serving_generation_for_snapshot(
        &snapshot(1),
        "boot",
        behaviour_v1(),
    )));
    register_controllers(&plane);
    let mut bridge = ServingBridge::boot(
        &dir,
        Arc::new(snapshot(1)),
        ControlEpoch::FIRST,
        "proc-boot-readiness",
        plane
            .claim_activation_authority()
            .expect("claim sole serving publisher"),
    )
    .expect("synchronized boot");

    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "unready boot must reject ingress"
    );
    let token = bridge.readiness_token().expect("boot readiness token");
    bridge
        .mark_converged(&token)
        .expect("boot readiness passes");
    let response = plane
        .handle(request("/api/data", None))
        .await
        .expect("ready boot serves");
    assert_eq!(response.generation, 1);
    std::fs::remove_dir_all(&dir).ok();
}

/// A second activation cannot supersede a generation while its readiness is
/// unresolved; the first generation remains the only active serving generation.
#[tokio::test]
async fn second_activation_is_rejected_until_first_generation_is_ready() {
    let dir = root("activation-readiness-serialization");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);

    bridge
        .activate(&candidate(2, ControlEpoch::FIRST), behaviour_v2())
        .expect("first activation");
    let err = bridge
        .activate(&candidate(3, ControlEpoch::FIRST), behaviour_v1())
        .expect_err("second activation must wait for readiness");
    assert!(matches!(
        err,
        keel_runtime_control::BridgeError::Activation(ActivationError::ReadinessPending { .. })
    ));
    assert_eq!(bridge.generation(), 2);
    assert_eq!(bridge.serving_generation(), 2);
    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "generation 2 still awaits readiness"
    );

    let token = bridge
        .readiness_token()
        .expect("generation 2 readiness token");
    bridge
        .mark_converged(&token)
        .expect("generation 2 readiness passes");
    let response = plane
        .handle(request("/api/data", None))
        .await
        .expect("ready generation serves");
    assert_eq!(response.generation, 2);
    std::fs::remove_dir_all(&dir).ok();
}

/// An accepted activation drives a NEW request to the new behaviour and the new
/// route, with exactly one publication on each plane.
#[tokio::test]
async fn accepted_activation_drives_a_new_request_to_new_behaviour() {
    let dir = root("accepted-activation");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);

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
    assert_eq!(bridge.pin().generation, DigestGeneration::new(2));
    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "published is not ready"
    );
    let readiness = bridge
        .readiness_token()
        .expect("generation readiness token");
    bridge
        .mark_converged(&readiness)
        .expect("generation health checks passed");

    let resp = plane
        .handle(request("/api/data", None))
        .await
        .expect("served");
    assert_eq!(resp.generation, 2);
    assert_eq!(
        json_value(&resp)["value"],
        "beta",
        "new request reads gen2 config"
    );

    let new_route = plane
        .handle(request("/api/v2/new", None))
        .await
        .expect("gen2 route");
    assert_eq!(new_route.generation, 2);
    std::fs::remove_dir_all(&dir).ok();
}

/// K-001: an in-flight request completes on the generation it pinned, even after
/// the bridge hot-publishes a new generation; the old generation then drains.
#[tokio::test]
async fn in_flight_request_completes_on_the_old_pin() {
    let dir = root("in-flight-drain");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);

    let slow_plane = Arc::clone(&plane);
    let slow = tokio::spawn(async move { slow_plane.handle(request("/api/slow", None)).await });
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(
        plane.registry().in_flight(),
        1,
        "the slow request holds a gen1 lease"
    );

    bridge
        .activate(&candidate(2, ControlEpoch::FIRST), behaviour_v2())
        .expect("hot activation");
    assert_eq!(plane.current_generation(), 2);
    assert!(
        plane.handle(request("/api/data", None)).await.is_err(),
        "new ingress waits for readiness"
    );
    let readiness = bridge
        .readiness_token()
        .expect("generation readiness token");
    bridge
        .mark_converged(&readiness)
        .expect("generation health checks passed");

    // A new request sees gen2 only after the exact generation passed readiness.
    let fresh = plane
        .handle(request("/api/data", None))
        .await
        .expect("served");
    assert_eq!(json_value(&fresh)["value"], "beta");

    // The in-flight request completes on gen1, unchanged.
    let slow_resp = slow.await.unwrap().expect("slow served");
    assert_eq!(
        slow_resp.generation, 1,
        "in-flight request keeps its pinned generation"
    );
    assert_eq!(json_value(&slow_resp)["value"], "alpha");
    assert_eq!(json_value(&slow_resp)["pinned_generation"], 1);

    plane.registry().prune_drained();
    assert!(
        plane.registry().draining().is_empty(),
        "retired gen1 must drain"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Fail-closed: a stale generation or a lower control epoch is refused by the
/// control gates and NEVER reaches the serving plane.
#[tokio::test]
async fn a_stale_or_lower_epoch_candidate_never_reaches_the_serving_plane() {
    let dir = root("refused-candidates");
    let (mut bridge, plane) = boot_bridge(&dir, 5, ControlEpoch::new(3));

    for stale in [
        candidate(4, ControlEpoch::new(3)),
        candidate(5, ControlEpoch::new(3)),
    ] {
        let err = bridge
            .activate(&stale, behaviour_v2())
            .expect_err("a non-advancing generation is refused");
        assert!(
            matches!(
                err,
                keel_runtime_control::BridgeError::Activation(ActivationError::Publish(
                    PublishError::Stale { .. }
                ))
            ),
            "{err}"
        );
    }

    let lower_epoch = candidate(6, ControlEpoch::new(2));
    let err = bridge
        .activate(&lower_epoch, behaviour_v2())
        .expect_err("a lower control epoch is refused");
    assert!(
        matches!(
            err,
            keel_runtime_control::BridgeError::Activation(ActivationError::Epoch { .. })
        ),
        "{err}"
    );

    // The serving plane is exactly as it was: no publication, no behaviour change.
    assert_eq!(bridge.serving_generation(), 5);
    assert_eq!(plane.registry().publication_count(), 0);
    let resp = plane
        .handle(request("/api/data", None))
        .await
        .expect("served");
    assert_eq!(resp.generation, 5);
    assert_eq!(
        json_value(&resp)["value"],
        "alpha",
        "refused candidates change nothing"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Fail-closed: an unapproved high-risk candidate never reaches the serving plane;
/// once approved, the same candidate activates and publishes.
#[tokio::test]
async fn an_unapproved_high_risk_candidate_never_reaches_the_serving_plane() {
    let dir = root("unapproved-high-risk");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);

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
            keel_runtime_control::BridgeError::Activation(ActivationError::Unapproved { .. })
        ),
        "{err}"
    );
    assert_eq!(bridge.serving_generation(), 1);
    assert_eq!(plane.registry().publication_count(), 0);

    let approved = unapproved.with_approval("ops-lead");
    let seq = bridge
        .activate(&approved, behaviour_v2())
        .expect("approved activates");
    assert_eq!(seq, 2);
    assert_eq!(plane.registry().publication_count(), 1);
    assert_eq!(bridge.status().high_risk_deadline_ms, Some(1_000));
    let readiness = bridge
        .readiness_token()
        .expect("approved generation readiness");
    bridge
        .mark_converged(&readiness)
        .expect("approved generation health checks passed");
    std::fs::remove_dir_all(&dir).ok();
}

/// A serving plane initialized to a different generation than the control boot is
/// refused — the bridge will not bind two planes that disagree.
#[tokio::test]
async fn a_desynchronized_boot_is_refused() {
    let dir = root("desync-boot");
    let plane = Arc::new(ServingPlane::new(
        Generation::new(5, "foreign").with_behaviour(behaviour_v1()),
    ));
    let err = ServingBridge::boot(
        &dir,
        Arc::new(snapshot(1)),
        ControlEpoch::FIRST,
        "proc-1",
        plane
            .claim_activation_authority()
            .expect("claim sole serving publisher"),
    )
    .expect_err("a desynchronized boot must refuse");
    assert!(
        matches!(
            err,
            keel_runtime_control::BridgeError::Desynchronized {
                control: 1,
                serving: 5
            }
        ),
        "{err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Authorization still fails closed at the operation boundary when the plane is
/// driven through the bridge: anonymous -> authentication, no capability ->
/// authorization, held capability -> served.
#[tokio::test]
async fn authorization_fails_closed_through_the_bridged_plane() {
    let dir = root("bridged-authz");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);
    bridge
        .activate(&candidate(2, ControlEpoch::FIRST), behaviour_v2())
        .expect("activate");
    let readiness = bridge
        .readiness_token()
        .expect("generation readiness token");
    bridge
        .mark_converged(&readiness)
        .expect("generation health checks passed");

    let anon = plane.handle(request("/api/admin", None)).await.unwrap_err();
    assert!(
        matches!(anon.category, ErrorCategory::Authentication),
        "{anon}"
    );

    let user = plane.principal_issuer().issue(
        TenantId::new(),
        PrincipalId::new(),
        std::iter::empty::<String>(),
    );
    let denied = plane
        .handle(request("/api/admin", Some(user)))
        .await
        .unwrap_err();
    assert!(
        matches!(denied.category, ErrorCategory::Authorization),
        "{denied}"
    );

    let admin =
        plane
            .principal_issuer()
            .issue(TenantId::new(), PrincipalId::new(), ["admin".to_string()]);
    let ok = plane
        .handle(request("/api/admin", Some(admin)))
        .await
        .expect("admin served");
    assert_eq!(ok.status, 200);
    assert_eq!(ok.generation, 2);
    assert_eq!(json_value(&ok)["admin"], true);
    std::fs::remove_dir_all(&dir).ok();
}

/// Exactly-once publication holds across several activations, and the planes stay
/// in lockstep at every step.
#[tokio::test]
async fn exactly_once_publication_across_multiple_activations() {
    let dir = root("multi-activation");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);

    for gen in [2u64, 3, 4] {
        let behaviour = if gen % 2 == 0 {
            behaviour_v2()
        } else {
            behaviour_v1()
        };
        let seq = bridge
            .activate(&candidate(gen, ControlEpoch::FIRST), behaviour)
            .expect("activate");
        assert_eq!(seq, gen);
        assert_eq!(bridge.generation(), gen);
        assert_eq!(bridge.serving_generation(), gen);
        assert_eq!(plane.registry().publication_count(), gen - 1);
        let readiness = bridge
            .readiness_token()
            .expect("generation readiness token");
        bridge
            .mark_converged(&readiness)
            .expect("generation readiness passed");
    }

    let resp = plane
        .handle(request("/api/data", None))
        .await
        .expect("served");
    assert_eq!(resp.generation, 4);
    assert_eq!(
        json_value(&resp)["value"],
        "beta",
        "gen4 (even) carries v2 behaviour"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn bridge_blocks_ingress_and_reconciles_exact_handler_bundle_after_serving_rejects() {
    let dir = root("pending-serving-publication");
    let (mut bridge, plane) = boot_bridge(&dir, 1, ControlEpoch::FIRST);

    let mut router = RadixRouter::new();
    router.get("/api/new", "api.new");
    let behaviour = ResolvedBehaviour::new(router);
    let failure = bridge
        .activate(&candidate(2, ControlEpoch::FIRST), behaviour)
        .expect_err("incomplete handler bundle must leave a pending publication");
    assert!(matches!(
        failure,
        keel_runtime_control::BridgeError::Serving(_)
    ));
    assert!(bridge.has_pending_reconciliation());
    assert_eq!(bridge.generation(), 2, "control committed the candidate");
    assert_eq!(
        bridge.serving_generation(),
        1,
        "serving pointer did not advance"
    );
    assert!(
        plane.handle(request("/api/new", None)).await.is_err(),
        "ingress is blocked during divergence"
    );

    let new_handler: ServingHandler = Arc::new(|_request, _lease, _ctx| {
        Box::pin(async move {
            Ok(runtime::ServingResponse::json(
                serde_json::json!({"implementation": "new"}),
            ))
        })
    });
    bridge
        .reconcile_with_handlers(HashMap::from([("api.new".to_string(), new_handler)]))
        .expect("reconciliation installs the exact pending generation bundle");
    assert!(!bridge.has_pending_reconciliation());
    assert_eq!(bridge.serving_generation(), 2);
    assert!(
        plane.handle(request("/api/new", None)).await.is_err(),
        "publication alone is not readiness"
    );
    let readiness = bridge
        .readiness_token()
        .expect("reconciled generation readiness");
    bridge
        .mark_converged(&readiness)
        .expect("reconciled generation passed readiness");
    let response = plane
        .handle(request("/api/new", None))
        .await
        .expect("admission reopens after readiness");
    assert_eq!(response.generation, 2);
    assert_eq!(json_value(&response)["implementation"], "new");

    std::fs::remove_dir_all(&dir).ok();
}
