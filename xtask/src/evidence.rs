//! W9 step 3: evidence bundles.
//!
//! A `cargo xtask fault` outcome is only worth believing if a reader can
//! re-derive the bytes behind it. `--bundle <dir>` writes one JSON record per
//! lane that pins the **commit**, the **Cargo.lock digest**, the **tool +
//! host triple**, the **gate-definition digest** (so a later definition edit
//! silently invalidates this record) and a **timestamp** that honours
//! `SOURCE_DATE_EPOCH` exactly like the SBOM. The bundle is a side-channel
//! superset of the `--json` scoreboard: it never changes the console log or the
//! exit code, and every field is re-derivable — nothing is asserted that a
//! reader cannot recompute.

use std::path::Path;

/// The run identity every evidence record carries, computed once per run.
pub struct Identity {
    pub tool: String,
    pub host_triple: String,
    pub commit: Option<String>,
    pub dirty: Option<bool>,
    pub cargo_lock: String,
}

/// Gather the run identity from the working tree. Best-effort: outside a git
/// repository the commit fields are `None`, and a missing lockfile records the
/// honest `"unavailable"` digest rather than a fabricated hash.
pub fn identity(root: &Path) -> Identity {
    let (commit, dirty) = eghil_deployment::git_identity(root);
    Identity {
        tool: format!("xtask {}", env!("CARGO_PKG_VERSION")),
        host_triple: host_triple(),
        commit,
        dirty,
        cargo_lock: cargo_lock_digest(root),
    }
}

/// SHA-256 of the lockfile the run was resolved against, or `"unavailable"`.
pub fn cargo_lock_digest(root: &Path) -> String {
    match std::fs::read(root.join("Cargo.lock")) {
        Ok(bytes) => eghil_deployment::sha256_hex(&bytes),
        Err(_) => "unavailable".to_string(),
    }
}

/// The build host's target triple, from `rustc -Vv`'s `host:` line, or
/// `"unknown"` when the toolchain cannot be queried. (A `Command`, not an
/// environment read, so it stays clear of the boot env-var lint.)
fn host_triple() -> String {
    std::process::Command::new("rustc")
        .arg("-Vv")
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|line| line.strip_prefix("host:"))
                .map(|host| host.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string())
}

/// Fold the run identity + gate binding onto one scoreboard row, in the order a
/// reader expects to verify them. Pure: identical inputs, identical bytes.
pub fn record(
    ident: &Identity,
    row: &serde_json::Map<String, serde_json::Value>,
    gate_def_digest: Option<&str>,
    timestamp: &str,
) -> serde_json::Value {
    let mut record = serde_json::Map::new();
    record.insert("schema".to_string(), serde_json::json!("eghil-evidence/1"));
    record.insert("tool".to_string(), serde_json::json!(ident.tool));
    record.insert(
        "host_triple".to_string(),
        serde_json::json!(ident.host_triple),
    );
    record.insert("git_commit".to_string(), serde_json::json!(ident.commit));
    record.insert("git_dirty".to_string(), serde_json::json!(ident.dirty));
    record.insert(
        "cargo_lock_sha256".to_string(),
        serde_json::json!(ident.cargo_lock),
    );
    record.insert(
        "gate_def_sha256".to_string(),
        serde_json::json!(gate_def_digest),
    );
    record.insert("timestamp".to_string(), serde_json::json!(timestamp));
    for (key, value) in row {
        record.insert(key.clone(), value.clone());
    }
    serde_json::Value::Object(record)
}

/// Write `<dir>/<gate>.json`. A failure to write is reported to the caller; it
/// never changes the lane's outcome or the runner's exit code.
pub fn write_bundle(dir: &Path, gate: &str, value: &serde_json::Value) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{gate}.json"));
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&path, format!("{json}\n")).map_err(|e| format!("write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("eghil-ev-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn row() -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        m.insert("gate".into(), serde_json::json!("persistence"));
        m.insert("outcome".into(), serde_json::json!("BLOCKED"));
        m
    }

    #[test]
    fn the_record_is_byte_deterministic() {
        let ident = Identity {
            tool: "xtask 0.0.0".into(),
            host_triple: "x86_64-test".into(),
            commit: Some("abc".into()),
            dirty: Some(true),
            cargo_lock: "deadbeef".into(),
        };
        let a = serde_json::to_string(&record(&ident, &row(), Some("ff"), "2020-01-01T00:00:00Z"))
            .unwrap();
        let b = serde_json::to_string(&record(&ident, &row(), Some("ff"), "2020-01-01T00:00:00Z"))
            .unwrap();
        assert_eq!(a, b, "identical inputs must hash to identical bytes");
        assert!(a.contains("eghil-evidence/1"));
        assert!(a.contains("\"gate\":\"persistence\""));
    }

    #[test]
    fn the_lock_digest_flips_when_the_lock_changes() {
        let dir = temp("lock");
        std::fs::write(dir.join("Cargo.lock"), b"version = 3\n").unwrap();
        let first = cargo_lock_digest(&dir);
        assert_eq!(first.len(), 64, "a sha256 hex digest");
        std::fs::write(dir.join("Cargo.lock"), b"version = 4\n").unwrap();
        let second = cargo_lock_digest(&dir);
        assert_ne!(first, second, "lock byte change must move the digest");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_lock_is_recorded_not_invented() {
        let dir = temp("nolock");
        assert_eq!(cargo_lock_digest(&dir), "unavailable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_timestamp_is_pinned_when_given() {
        // The explicit path mirrors SOURCE_DATE_EPOCH handling without touching
        // the process environment; the env-fallback itself is covered in sbom.
        let pinned = crate::sbom::resolve_timestamp(Some("2020-01-01T00:00:00Z")).unwrap();
        assert_eq!(pinned, "2020-01-01T00:00:00Z");
    }

    #[test]
    fn a_written_bundle_round_trips_and_binds_the_gate_digest() {
        let dir = temp("round");
        let ident = Identity {
            tool: "xtask 1".into(),
            host_triple: "t".into(),
            commit: None,
            dirty: None,
            cargo_lock: "c".into(),
        };
        let value = record(&ident, &row(), Some("gatedigest"), "2021-01-01T00:00:00Z");
        write_bundle(&dir, "persistence", &value).unwrap();
        let text = std::fs::read_to_string(dir.join("persistence.json")).unwrap();
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["gate_def_sha256"], serde_json::json!("gatedigest"));
        assert_eq!(back["outcome"], serde_json::json!("BLOCKED"));
        assert_eq!(back["git_commit"], serde_json::Value::Null);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
