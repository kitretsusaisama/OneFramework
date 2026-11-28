//! AGENTS.md §5.3 / cx.md DEF-01 / CX-2.1: request metadata selects a tenant, it
//! never authorises one.
//!
//! `TenantResolver::resolve_from_header` used to turn `x-tenant-id` into a valid
//! `TenantId` with no identity binding, and `crates/adapters/src/database/
//! connection_pool.rs` then wrote that value as the RLS GUC — so Postgres isolated
//! faithfully for the tenant an attacker chose to name. These tests are the shape
//! that bug can never take again.

use kernel::error::ErrorCategory;
use kernel::identity::TenantId;
use platform_services::tenancy::{confirm, selection_hint, TenantResolver};
use std::collections::HashMap;

fn headers(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// The tenant the credential names, and a different one the client names.
fn pair() -> (TenantId, TenantId) {
    (TenantId::new(), TenantId::new())
}

#[test]
fn a_forged_header_alone_yields_no_tenant() {
    // The exact exploit DEF-01 describes: send a victim's tenant id, get it back.
    let (_verified, claimed) = pair();
    let forged = headers(&[("x-tenant-id", &claimed.as_uuid().to_string())]);

    let err = confirm(selection_hint(&forged), None)
        .expect_err("a header with no credential behind it is not an identity");
    assert!(
        matches!(err.category, ErrorCategory::Authentication),
        "{err}"
    );
    let text = err.to_string();
    assert!(
        text.contains("verified credential"),
        "the refusal must name the missing authority, not the malformed input: {text}"
    );
}

#[test]
fn a_hint_outside_the_credential_is_refused_and_the_credential_wins_nowhere_by_default() {
    let (verified, other) = pair();
    let mismatched = headers(&[("x-tenant-id", &other.as_uuid().to_string())]);

    let err = confirm(selection_hint(&mismatched), Some(verified))
        .expect_err("selecting a tenant the principal does not belong to is forbidden");
    assert!(
        matches!(err.category, ErrorCategory::Authorization),
        "{err}"
    );
    // The caller's own claim must not be echoed into the error: it is copied into
    // logs, traces and audit rows that outlive the request.
    assert!(
        !err.to_string().contains(&other.as_uuid().to_string()),
        "the refusal must not carry a tenant identifier: {err}"
    );
}

#[test]
fn a_hint_the_credential_already_grants_is_accepted_unchanged() {
    let (verified, _) = pair();
    let matching = headers(&[("x-tenant-id", &verified.as_uuid().to_string())]);

    assert_eq!(
        confirm(selection_hint(&matching), Some(verified)).expect("granted"),
        verified,
        "the answer is always the verified tenant"
    );
}

/// No input shape produces a tenant the credential did not already carry — the
/// property the whole module exists to hold.
#[test]
fn confirm_never_invents_a_tenant() {
    let (verified, other) = pair();
    for hint in [None, Some(verified), Some(other), Some(TenantId::new())] {
        match confirm(hint, Some(verified)) {
            Ok(resolved) => assert_eq!(resolved, verified, "verified is the only answer"),
            Err(err) => assert!(
                matches!(err.category, ErrorCategory::Authorization),
                "the only refusal with a verified tenant is a mismatch: {err}"
            ),
        }
    }
    assert!(
        confirm(Some(verified), None).is_err(),
        "and with no verified tenant there is no success path at all"
    );
}

#[test]
fn a_malformed_or_absent_hint_is_not_a_tenant() {
    for bad in [
        headers(&[("x-tenant-id", "not-a-uuid")]),
        headers(&[("x-tenant-id", "")]),
        headers(&[("x-tenant-id", "1")]),
        headers(&[]),
        headers(&[("x-tenant-wrong", &TenantId::new().as_uuid().to_string())]),
    ] {
        assert_eq!(
            selection_hint(&bad),
            None,
            "nothing parseable as a tenant identifier means no hint"
        );
    }
}

#[test]
fn the_resolver_is_the_same_rule_spelled_once() {
    let (verified, other) = pair();
    let granted = headers(&[("x-tenant-id", &verified.as_uuid().to_string())]);
    let foreign = headers(&[("x-tenant-id", &other.as_uuid().to_string())]);

    assert_eq!(
        TenantResolver::resolve(&granted, Some(verified)).expect("granted"),
        verified
    );
    assert!(TenantResolver::resolve(&foreign, Some(verified)).is_err());
    assert!(TenantResolver::resolve(&granted, None).is_err());
}
