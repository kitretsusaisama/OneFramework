//! Authorization (ADR 0032 §1, §5): the ALLOW conjunction behind the facade
//! door. Nothing in the facade hydrates an `AccessSnapshot` — that is the
//! adapter's job — so the suite builds the snapshot the way a hydrated one
//! arrives and reads the decisions back.

use eghil_framework::eghil_foundation::{
    AuthorizationRevision, FeatureRevision, ModuleRevision,
};
use eghil_framework::eghil_policy::{
    AccessSnapshot, AuthorizationPort, AuthzDecision, AuthzRequest, CondOp, Condition,
    DecisionInput, PolicyEngine,
};
use eghil_framework::serde_json::json;
use eghil_framework::time::OffsetDateTime;
use eghil_framework::{PrincipalId, TenantId};

fn snapshot(principal: PrincipalId, tenant: TenantId, capabilities: &[&str]) -> AccessSnapshot {
    AccessSnapshot {
        principal_id: principal,
        tenant_id: tenant,
        membership_active: true,
        capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        capability_condition_sets: std::collections::BTreeMap::new(),
        valid_until: None,
        scope_paths: ["clinic/1".to_string()].into_iter().collect(),
        authorization_revision: AuthorizationRevision::ZERO,
        feature_revision: FeatureRevision::ZERO,
        module_revision: ModuleRevision::ZERO,
        computed_at: OffsetDateTime::UNIX_EPOCH,
    }
}

fn input<'a>(
    principal: PrincipalId,
    tenant: TenantId,
    capability: &'a str,
) -> DecisionInput<'a> {
    DecisionInput {
        principal,
        tenant,
        capability,
        resource_owner_path: None,
        resource_state: None,
        module_enabled: true,
        attributes: None,
        conditions: &[],
        credential_abilities: None,
    }
}

#[test]
fn an_undecidable_request_is_denied_and_says_which_conjunct_refused_it() {
    let engine = PolicyEngine::new();
    let principal = PrincipalId::new();
    let tenant = TenantId::new();

    // No snapshot: membership was never hydrated, so nothing is granted.
    let cold = engine.decide(&input(principal, tenant, "patient.read"));
    assert!(!cold.allowed);
    assert_eq!(cold.via, "policy.no-snapshot");
    assert!(cold.reason.is_some(), "a denial carries a reason");

    engine.install_snapshot(snapshot(principal, tenant, &["patient.read"]));
    let granted: AuthzDecision = engine.decide(&input(principal, tenant, "patient.read"));
    assert!(granted.allowed, "the granted capability passes the conjunction");

    // Every conjunct refuses for its own reason, in the engine's order.
    let missing = engine.decide(&input(principal, tenant, "patient.write"));
    assert_eq!(missing.via, "policy.capability", "not granted is not allowed");

    let inactive_principal = PrincipalId::new();
    engine.install_snapshot(AccessSnapshot {
        membership_active: false,
        ..snapshot(inactive_principal, tenant, &["patient.read"])
    });
    let inactive = engine.decide(&input(inactive_principal, tenant, "patient.read"));
    assert_eq!(
        inactive.via, "policy.membership",
        "the edge is what disappeared, not the capability"
    );

    let off = engine.decide(&DecisionInput {
        module_enabled: false,
        ..input(principal, tenant, "patient.read")
    });
    assert_eq!(off.via, "policy.module", "a disabled module refuses");

    let posted = engine.decide(&DecisionInput {
        resource_state: Some("posted"),
        ..input(principal, tenant, "patient.read")
    });
    assert!(posted.allowed, "an ordinary lifecycle state allows");
    let locked = engine.decide(&DecisionInput {
        resource_state: Some("locked"),
        ..input(principal, tenant, "patient.read")
    });
    assert_eq!(locked.via, "policy.state", "a locked resource refuses");

    let inside = engine.decide(&DecisionInput {
        resource_owner_path: Some("clinic/1"),
        ..input(principal, tenant, "patient.read")
    });
    assert!(inside.allowed, "a resource inside the scope is reachable");
    let outside = engine.decide(&DecisionInput {
        resource_owner_path: Some("clinic/2"),
        ..input(principal, tenant, "patient.read")
    });
    assert_eq!(
        outside.via, "policy.scope",
        "a resource outside the scope is not"
    );

    // The credential's narrowing is a CEILING: a capability the principal
    // holds is refused when the credential does not carry it.
    let narrowed = engine.decide(&DecisionInput {
        credential_abilities: Some(&["visit.schedule".to_string()][..]),
        ..input(principal, tenant, "patient.read")
    });
    assert_eq!(narrowed.via, "policy.credential-ability");
    let carried = engine.decide(&DecisionInput {
        credential_abilities: Some(&["patient.read".to_string()][..]),
        ..input(principal, tenant, "patient.read")
    });
    assert!(carried.allowed, "a carried ability decides as the principal does");
}

#[test]
fn a_stale_snapshot_forces_the_safe_path_instead_of_a_ttl() {
    let engine = PolicyEngine::new();
    let principal = PrincipalId::new();
    let tenant = TenantId::new();
    engine.install_snapshot(snapshot(principal, tenant, &["patient.read"]));

    assert!(engine
        .decide(&input(principal, tenant, "patient.read"))
        .allowed);

    // The revision moves; the pinned snapshot does not. The refusal is the
    // safe path (re-hydrate), never a silent "close enough".
    let current = engine.bump_revision();
    let stale = engine.decide(&input(principal, tenant, "patient.read"));
    assert!(!stale.allowed);
    assert_eq!(stale.via, "policy.stale-revision");
    assert_eq!(engine.revision(), current, "the engine carries the new revision");

    // Re-hydration at the current revision decides again.
    engine.install_snapshot(AccessSnapshot {
        authorization_revision: current,
        ..snapshot(principal, tenant, &["patient.read"])
    });
    assert!(
        engine
            .decide(&input(principal, tenant, "patient.read"))
            .allowed,
        "a fresh snapshot decides"
    );
}

#[test]
fn an_abac_condition_reads_only_the_safe_metadata_it_is_given() {
    let engine = PolicyEngine::new();
    let principal = PrincipalId::new();
    let tenant = TenantId::new();
    engine.install_snapshot(snapshot(principal, tenant, &["patient.read"]));

    let cond = [Condition {
        field: "department".to_string(),
        op: CondOp::Eq,
        value: json!("cardiology"),
    }];

    let holds = engine.decide(&DecisionInput {
        attributes: Some(&json!({"department": "cardiology"})),
        conditions: &cond,
        ..input(principal, tenant, "patient.read")
    });
    assert!(holds.allowed, "the attribute satisfies the condition");

    let fails = engine.decide(&DecisionInput {
        attributes: Some(&json!({"department": "radiology"})),
        conditions: &cond,
        ..input(principal, tenant, "patient.read")
    });
    assert!(!fails.allowed, "a mismatched attribute refuses");

    // No attributes at all: the condition cannot be proven, so it does not
    // hold — absence of evidence is refusal, not permission.
    let blind = engine.decide(&DecisionInput {
        conditions: &cond,
        ..input(principal, tenant, "patient.read")
    });
    assert!(!blind.allowed, "an unprovable condition refuses");

    let in_set = [Condition {
        field: "grade".to_string(),
        op: CondOp::In,
        value: json!(["senior", "consultant"]),
    }];
    assert!(
        engine
            .decide(&DecisionInput {
                attributes: Some(&json!({"grade": "consultant"})),
                conditions: &in_set,
                ..input(principal, tenant, "patient.read")
            })
            .allowed,
        "membership of the allowed set satisfies `in`"
    );
    assert!(
        !engine
            .decide(&DecisionInput {
                attributes: Some(&json!({"grade": "junior"})),
                conditions: &in_set,
                ..input(principal, tenant, "patient.read")
            })
            .allowed,
        "outside the set refuses"
    );
}

/// The decision type and the port are one contract: an engine answer is the
/// port's answer, so a caller can hold the boundary without the engine.
#[test]
fn the_decision_is_the_ports_answer() {
    // Building an `ExecutionContext` is the host's job (ADR 0032 §5), so this
    // proves the boundary's shape: the port call type-checks through the door
    // and hands back the same `AuthzDecision` the engine answers with.
    fn _through_the_port(
        port: &dyn AuthorizationPort,
        ctx: &eghil_framework::eghil_context::ExecutionContext,
        request: &AuthzRequest<'_>,
    ) -> AuthzDecision {
        port.authorize(ctx, request)
    }
    let _ = _through_the_port;

    let request = AuthzRequest {
        capability: Some("patient.read"),
    };
    assert_eq!(request.capability, Some("patient.read"));
    assert_eq!(
        AuthzRequest::default().capability,
        None,
        "an authenticated-only request names no capability"
    );

    let allowed = AuthzDecision::allow("fixture.allow");
    assert!(allowed.allowed);
    assert_eq!(allowed.reason, None);
    let refused = AuthzDecision::deny("fixture.deny", "the reason a caller sees");
    assert!(!refused.allowed);
    assert_eq!(refused.reason.as_deref(), Some("the reason a caller sees"));
}
