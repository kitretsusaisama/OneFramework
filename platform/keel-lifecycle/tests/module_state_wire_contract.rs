//! RF09 — the serialized state contract, pinned.
//!
//! `ModuleState` is the one lifecycle enum with a hand-written serde
//! implementation, and it deliberately accepts *both* a name (`"Ready"`) and a
//! legacy numeric ordinal (`4`). Nothing pinned either form, so a renumbered
//! variant or a renamed one would have shipped silently and re-read persisted
//! rows as the wrong state — an old `6` (Disabled) becoming a serving state, or
//! an old `"Degraded"` row failing to load at all.
//!
//! These assertions are the migration contract: renumbering or renaming a
//! variant is a breaking change that must also bump the persisted format, and
//! this file is what refuses it.

use keel_lifecycle::ModuleState;

/// Every variant, in declaration order. The index IS the legacy ordinal.
const ORDINALS: [(u64, ModuleState, &str); 9] = [
    (0, ModuleState::Discovered, "Discovered"),
    (1, ModuleState::Validated, "Validated"),
    (2, ModuleState::Registered, "Registered"),
    (3, ModuleState::Initialized, "Initialized"),
    (4, ModuleState::Ready, "Ready"),
    (5, ModuleState::Degraded, "Degraded"),
    (6, ModuleState::Disabled, "Disabled"),
    (7, ModuleState::Stopped, "Stopped"),
    (8, ModuleState::Failed, "Failed"),
];

#[test]
fn each_variant_keeps_its_persisted_name() {
    for (_, state, name) in ORDINALS {
        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            format!("\"{name}\""),
            "{state:?} must keep serializing as {name:?}"
        );
        let decoded: ModuleState = serde_json::from_str(&format!("\"{name}\"")).unwrap();
        assert_eq!(decoded, state);
    }
}

#[test]
fn each_variant_keeps_its_legacy_numeric_ordinal() {
    for (ordinal, state, _) in ORDINALS {
        let decoded: ModuleState = serde_json::from_str(&ordinal.to_string()).unwrap();
        assert_eq!(
            decoded, state,
            "legacy ordinal {ordinal} must still decode to {state:?}"
        );
    }
}

#[test]
fn an_unknown_name_or_ordinal_is_refused_rather_than_defaulted() {
    // A persisted value the code no longer understands must fail loudly. A
    // default would silently resume a module in the wrong state.
    assert!(serde_json::from_str::<ModuleState>("\"Restarting\"").is_err());
    assert!(serde_json::from_str::<ModuleState>("9").is_err());
    assert!(serde_json::from_str::<ModuleState>("-1").is_err());
}
