//! `conformance/exceptions.toml` — the W9 exception register.
//!
//! A `BLOCKED` gate is an honest "attempted, environment refused", not an
//! escape hatch: it must name who owns closing it and by when. This module
//! loads the register so `fault` can attach a registered `owner` + `expiry` to
//! a refused lane. A missing file is not fatal while the spine is being built;
//! callers fall back to a visible `unassigned` block rather than a silent pass.

use std::collections::BTreeMap;
use std::path::Path;

pub const EXCEPTIONS_FILE: &str = "conformance/exceptions.toml";

/// One registered exception, keyed (in the returned map) by the `fault` lane
/// class it covers. `gate` is the canonical `acceptance-matrix.csv` Gate ID the
/// blocked lane answers to (W9 step 7 cross-checks it; the fault evidence bundle
/// uses it to attach the gate-definition digest).
pub struct Exception {
    pub owner: String,
    pub expires: String,
    pub gate: Option<String>,
}

/// Parse `[[exception]]` entries into a class-keyed map. Malformed rows (a
/// missing `class`/`owner`/`expires`) are dropped: the register is advisory
/// metadata, and a lane with no entry still reports `BLOCKED`, just owned by
/// `unassigned` — never green.
pub fn load(root: &Path) -> BTreeMap<String, Exception> {
    let mut out = BTreeMap::new();
    let Ok(raw) = std::fs::read_to_string(root.join(EXCEPTIONS_FILE)) else {
        return out;
    };
    let Ok(value) = raw.parse::<toml::Value>() else {
        return out;
    };
    let Some(entries) = value.get("exception").and_then(|v| v.as_array()) else {
        return out;
    };
    for entry in entries {
        let field = |key: &str| {
            entry
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        if let (Some(class), Some(owner), Some(expires)) =
            (field("class"), field("owner"), field("expires"))
        {
            out.insert(
                class,
                Exception {
                    owner,
                    expires,
                    gate: field("gate"),
                },
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_register(dir: &Path, body: &str) {
        let path = dir.join(EXCEPTIONS_FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(body.as_bytes()).unwrap();
    }

    #[test]
    fn loads_only_complete_exception_rows() {
        let dir = std::env::temp_dir().join(format!("eghil-exc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_register(
            &dir,
            "[[exception]]\nclass = \"persistence\"\nowner = \"DB/platform-infra\"\nexpires = \"2027-01-15\"\nrationale = \"no Postgres in CI\"\n\n[[exception]]\nclass = \"orphan\"\nowner = \"nobody\"\n",
        );
        let map = load(&dir);
        assert_eq!(map.len(), 1, "the row missing `expires` must be dropped");
        assert_eq!(map["persistence"].owner, "DB/platform-infra");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_register_is_not_an_error() {
        let dir = std::env::temp_dir().join(format!("eghil-exc-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load(&dir).is_empty());
    }
}
