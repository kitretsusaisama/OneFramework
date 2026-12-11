//! P3.3 Verification Suite:
//! - Typed ActionRegistry restricting reactive actions from becoming arbitrary RPC endpoints.
//! - Per-action authorization and capability enforcement.
//! - Monotonic revision CAS preventing stale client updates and lost mutations.
//! - Minimal leaf diff emission over live updates.

use eghil_views::action::{
    ActionRegistry, MvvcAction, ACTION_STALE_REVISION, ACTION_UNAUTHORIZED, ACTION_UNREGISTERED,
};
use eghil_views::live::LiveSession;
use eghil_views::viewmodel::{FieldKind, FieldSchema, ViewModel};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

static COUNTER_SCHEMA: &[FieldSchema] = &[
    FieldSchema::required("count", FieldKind::Int),
    FieldSchema::required("label", FieldKind::String),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CounterVm {
    pub count: i64,
    pub label: String,
}

impl ViewModel for CounterVm {
    const VIEW: &'static str = "counter";

    fn schema() -> &'static [FieldSchema] {
        COUNTER_SCHEMA
    }
}

#[test]
fn test_p33_typed_action_dispatch_and_revision_advancement() {
    let mut registry = ActionRegistry::new();

    // Register typed action 'increment'
    registry.register("counter", "increment", None, |state, payload| {
        let amount = payload.get("amount").and_then(|v| v.as_i64()).unwrap_or(1);
        let current = state.get("count").and_then(|v| v.as_i64()).unwrap_or(0);
        state["count"] = json!(current + amount);
        Ok(json!({"status": "incremented"}))
    });

    let session = LiveSession::new(
        "counter",
        CounterVm {
            count: 10,
            label: "Clicks".to_string(),
        },
    );
    assert_eq!(session.revision(), 0);

    let action = MvvcAction {
        action_id: "act-1".to_string(),
        view_model: "counter".to_string(),
        action_name: "increment".to_string(),
        payload: json!({"amount": 5}),
        expected_revision: 0,
    };

    let caps = BTreeSet::new();
    let res = session.dispatch_action(&registry, &action, &caps).unwrap();

    assert_eq!(res.action_id, "act-1");
    assert_eq!(res.previous_revision, 0);
    assert_eq!(res.new_revision, 1);
    assert_eq!(session.revision(), 1);

    // Verify minimal state diff
    assert_eq!(res.diff.len(), 1);
    assert_eq!(res.diff[0].path, "count");
    assert_eq!(res.diff[0].after, json!(15));

    // Verify current state is updated
    let state_val = session.state_value().unwrap();
    assert_eq!(state_val["count"], json!(15));
}

#[test]
fn test_p33_unregistered_action_refusal() {
    let registry = ActionRegistry::new(); // Empty registry

    let session = LiveSession::new(
        "counter",
        CounterVm {
            count: 0,
            label: "Clicks".to_string(),
        },
    );

    let malicious_action = MvvcAction {
        action_id: "act-exploit".to_string(),
        view_model: "counter".to_string(),
        action_name: "eval_code".to_string(), // Unregistered action
        payload: json!({"exec": "malicious"}),
        expected_revision: 0,
    };

    let caps = BTreeSet::new();
    let err = session
        .dispatch_action(&registry, &malicious_action, &caps)
        .unwrap_err();

    assert_eq!(err.code, ACTION_UNREGISTERED);
    assert!(err.message.contains("not registered"));
    assert_eq!(
        session.revision(),
        0,
        "Revision must not advance on rejected action"
    );
    assert_eq!(session.state_value().unwrap()["count"], json!(0));
}

#[test]
fn test_p33_per_action_authorization_enforcement() {
    let mut registry = ActionRegistry::new();

    // Register privileged action 'reset' requiring 'admin:reset' capability
    registry.register(
        "counter",
        "reset",
        Some("admin:reset"),
        |state, _payload| {
            state["count"] = json!(0);
            Ok(json!({"status": "reset"}))
        },
    );

    let session = LiveSession::new(
        "counter",
        CounterVm {
            count: 42,
            label: "Clicks".to_string(),
        },
    );

    let action = MvvcAction {
        action_id: "act-reset".to_string(),
        view_model: "counter".to_string(),
        action_name: "reset".to_string(),
        payload: json!({}),
        expected_revision: 0,
    };

    // 1. Unprivileged caller: must fail closed with ACTION_UNAUTHORIZED
    let mut unprivileged_caps = BTreeSet::new();
    unprivileged_caps.insert("user:read".to_string());

    let authz_err = session
        .dispatch_action(&registry, &action, &unprivileged_caps)
        .unwrap_err();

    assert_eq!(authz_err.code, ACTION_UNAUTHORIZED);
    assert!(authz_err
        .message
        .contains("missing required capability 'admin:reset'"));
    assert_eq!(session.revision(), 0);

    // 2. Privileged caller with 'admin:reset': succeeds
    let mut privileged_caps = BTreeSet::new();
    privileged_caps.insert("admin:reset".to_string());

    let authz_ok = session
        .dispatch_action(&registry, &action, &privileged_caps)
        .unwrap();

    assert_eq!(authz_ok.new_revision, 1);
    assert_eq!(session.revision(), 1);
    assert_eq!(session.state_value().unwrap()["count"], json!(0));
}

#[test]
fn test_p33_monotonic_revision_cas_stale_rejection() {
    let mut registry = ActionRegistry::new();
    registry.register("counter", "increment", None, |state, _payload| {
        let current = state["count"].as_i64().unwrap_or(0);
        state["count"] = json!(current + 1);
        Ok(json!({}))
    });

    let session = LiveSession::new(
        "counter",
        CounterVm {
            count: 0,
            label: "Clicks".to_string(),
        },
    );

    // Action 1 on revision 0 succeeds -> session moves to revision 1
    let act1 = MvvcAction {
        action_id: "act-1".to_string(),
        view_model: "counter".to_string(),
        action_name: "increment".to_string(),
        payload: json!({}),
        expected_revision: 0,
    };
    let caps = BTreeSet::new();
    let res1 = session.dispatch_action(&registry, &act1, &caps).unwrap();
    assert_eq!(res1.new_revision, 1);
    assert_eq!(session.revision(), 1);

    // Action 2 from a concurrent stale tab expected revision 0 -> must be rejected by CAS
    let stale_act = MvvcAction {
        action_id: "act-stale".to_string(),
        view_model: "counter".to_string(),
        action_name: "increment".to_string(),
        payload: json!({}),
        expected_revision: 0, // Stale!
    };
    let stale_err = session
        .dispatch_action(&registry, &stale_act, &caps)
        .unwrap_err();

    assert_eq!(stale_err.code, ACTION_STALE_REVISION);
    assert!(stale_err
        .message
        .contains("expected revision 0, current revision is 1"));
    assert_eq!(
        session.revision(),
        1,
        "State must not be corrupted by stale update"
    );

    // Action 3 with valid current revision 1 succeeds -> moves to revision 2
    let act3 = MvvcAction {
        action_id: "act-3".to_string(),
        view_model: "counter".to_string(),
        action_name: "increment".to_string(),
        payload: json!({}),
        expected_revision: 1, // Valid!
    };
    let res3 = session.dispatch_action(&registry, &act3, &caps).unwrap();
    assert_eq!(res3.new_revision, 2);
    assert_eq!(session.revision(), 2);
}
