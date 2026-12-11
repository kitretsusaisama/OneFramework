//! Fail-not-skip helpers for live-service integration suites (`TST-06` / `MNC-P1-2`).
//!
//! A live suite whose feature flag is enabled (`pg-tests`, `mysql-tests`,
//! `live-tests`) must NEVER return early and report `PASS` when its service
//! environment variable is unset.

use std::path::Path;

/// Require a non-empty service environment variable, panicking on absence so
/// the test harness reports a gate failure rather than a silent skip.
pub fn require_service_env(var: &str) -> String {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => v,
        _ => panic!(
            "live suite enabled ({}) but {var} is unset — this is a gate FAILURE, not a skip (MNC-P1-2, Assurance invariant #17)",
            env!("CARGO_PKG_NAME")
        ),
    }
}

/// Require `var` to be set and start with one of `prefixes` (e.g. `postgres://`).
pub fn require_service_url(var: &str, prefixes: &[&str]) -> String {
    let val = require_service_env(var);
    if !prefixes.iter().any(|p| val.starts_with(p)) {
        panic!(
            "live suite enabled ({}) but {var} does not match expected scheme {prefixes:?} — gate FAILURE (MNC-P1-2)",
            env!("CARGO_PKG_NAME")
        );
    }
    val
}

/// Record an honest `BLOCKED` status for a gate whose prerequisite service or
/// role does not yet exist in the environment (e.g. RLS roles before P6.1.2).
pub fn record_blocked(evidence_dir: &Path, gate_id: &str, reason: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(evidence_dir)?;
    let path = evidence_dir.join(format!("{}.json", gate_id.to_lowercase()));
    let body = format!(
        "{{\n  \"schema\": \"kelson.evidence/v1\",\n  \"gate_id\": \"{gate_id}\",\n  \"status\": \"BLOCKED\",\n  \"reason\": \"{reason}\"\n}}\n"
    );
    std::fs::write(path, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "this is a gate FAILURE, not a skip")]
    fn require_service_env_panics_when_unset() {
        let missing_var = "EGHIL_TEST_DEFINITELY_UNSET_SERVICE_VAR_12345";
        std::env::remove_var(missing_var);
        let _ = require_service_env(missing_var);
    }

    #[test]
    fn record_blocked_writes_honest_json() {
        let dir = std::env::temp_dir().join(format!("eghil_live_blocked_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        record_blocked(&dir, "TST-06-RLS", "awaiting P6.1.2 non-superuser roles").unwrap();
        let written = std::fs::read_to_string(dir.join("tst-06-rls.json")).unwrap();
        assert!(written.contains("\"status\": \"BLOCKED\""));
        assert!(written.contains("TST-06-RLS"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
