//! KFA-006 / MNC-032: the degraded-boot refusal is derived from the
//! environment, not from one optional config key. Staging/prod must never
//! fall back to volatile in-memory stores when the database is unreachable —
//! a silently non-durable deployment accepts writes it will lose while
//! looking healthy to a naive monitor. Dev/test keeps the degraded fallback
//! (D-52).
//!
//! MNC-032's finding was that `database.required` defaults to `false`, so the
//! refusal depended on a key no shipped production config set. These cases
//! PIN the derived predicate (`eghil_demo::degraded_boot_refused`) that the
//! boot path now consults, so a future default flip cannot reopen the row.

use eghil_config::Environment;
use eghil_demo::degraded_boot_refused;

#[test]
fn mnc_032_a_prod_boot_refuses_the_degraded_fallback_without_the_flag() {
    // The exact KFA-006 scenario: prod config, `[database].required` absent
    // (serde default false) — the environment alone must refuse.
    assert!(degraded_boot_refused(false, &Environment::Prod));
}

#[test]
fn mnc_032_a_staging_boot_refuses_the_degraded_fallback_without_the_flag() {
    assert!(degraded_boot_refused(false, &Environment::Staging));
}

#[test]
fn mnc_032_dev_and_test_keep_the_degraded_boot() {
    assert!(!degraded_boot_refused(false, &Environment::Dev));
    assert!(!degraded_boot_refused(false, &Environment::Test));
}

#[test]
fn mnc_032_the_required_flag_refuses_in_any_environment() {
    for env in [
        Environment::Dev,
        Environment::Test,
        Environment::Staging,
        Environment::Prod,
    ] {
        assert!(degraded_boot_refused(true, &env), "flag on, env {env:?}");
    }
}
