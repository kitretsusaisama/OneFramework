//! Public API registry (blueprint item 49, L70): every public framework API
//! owns a stable API-ID plus governance metadata (stability, introduced,
//! deprecated, replacement, breaking-version). `kelson upgrade` reads this
//! registry; CI gates breaking changes against it (G14, and K11: a deprecated
//! or renamed surface must ship an executable adaptation rule).
//!
//! An **adaptation rule** is a codemod, not prose: the upgrader rewrites the
//! project artifact named by `file` with one literal `find` -> `replace`.
//! Rules are inert data — they cannot execute code, and a rule whose path
//! escapes the project root is refused at parse time.

use serde::{Deserialize, Serialize};

/// The registry source, compiled into the binary so tools and tests always
/// agree with the checked-in file.
pub const API_REGISTRY_TOML: &str = include_str!("../api-registry.toml");

/// Contract-surface dimensions a codemod may legitimately change. Anything
/// not listed here is either not part of the boot contract or must be an
/// undeclared mutation — which the upgrade gate reverts.
pub const GATE_DIMENSIONS: &[&str] = &[
    "graph",
    "routes",
    "views",
    "events",
    "capabilities",
    "config",
    "profile",
    "migrations",
    "packages",
];

/// One mechanical adaptation an upgrade applies to written-down project
/// artifacts (directive/config key/manifest field/route attribute).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdaptationRule {
    /// Codemod id, unique within the registry (e.g. `CFG-ADAPT-0001`).
    pub id: String,
    /// Architecture decision that approved the change, as an ADR number or
    /// file stem under `specs/ADR` (CI checks it resolves).
    pub adr: String,
    /// Project-relative file the rule rewrites. `*` walks every source/config
    /// file (`.rs`, `.toml`, `.js`, `.ts`, `.html`) outside build/VCS dirs.
    pub file: String,
    /// Exact literal to find. Empty is refused — a rule that matches the empty
    /// string would rewrite every byte of every file.
    pub find: String,
    /// The version whose projects already use the new spelling. A rule fires
    /// only while upgrading from an older version TO this one or later; when
    /// omitted, the parent entry's `deprecated` version is the window start.
    #[serde(default)]
    pub since: Option<String>,
    /// Exact literal that replaces `find`. Empty deletes the match.
    #[serde(default)]
    pub replace: String,
    /// Boot-contract dimension this rewrite is allowed to move. Omitted means
    /// the rewrite is expected to be contract-neutral (the gate enforces it).
    #[serde(default)]
    pub dimension: Option<String>,
    /// Why the rewrite exists, shown in the upgrade plan.
    #[serde(default)]
    pub note: Option<String>,
}

/// One governed public API.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ApiEntry {
    /// Stable governance id, e.g. `AUTH-API-0042`.
    pub id: String,
    /// The public surface this entry governs.
    pub api: String,
    /// `stable` | `beta` | `experimental` | `deprecated`.
    pub stability: String,
    /// Framework version that introduced the API.
    pub introduced: String,
    /// Version that deprecated the API (only for deprecated entries).
    pub deprecated: Option<String>,
    /// Successor API (required together with deprecation).
    pub replacement: Option<String>,
    /// Next major version allowed to remove the API.
    pub breaking_version: Option<String>,
    /// Mechanical adaptations carried by this API. Required (at least one)
    /// when `stability = "deprecated"` — K11: no removal without a codemod.
    #[serde(default)]
    pub adaptations: Vec<AdaptationRule>,
}

#[derive(Debug, Deserialize)]
struct RegistryFile {
    api: Vec<ApiEntry>,
}

/// Parse the compiled-in registry. Panics only on a corrupt checked-in file
/// (caught by `registry_is_valid` long before runtime).
pub fn load_registry() -> Vec<ApiEntry> {
    parse_registry(API_REGISTRY_TOML).expect("api-registry.toml is valid")
}

/// Parse registry TOML text (exposed for the CLI upgrade report).
pub fn parse_registry(raw: &str) -> Result<Vec<ApiEntry>, String> {
    let file: RegistryFile = toml::from_str(raw).map_err(|e| e.to_string())?;
    validate(&file.api).map_err(|e| e.to_string())?;
    Ok(file.api)
}

fn validate(entries: &[ApiEntry]) -> Result<(), String> {
    if entries.is_empty() {
        return Err("api registry is empty".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut codemods = std::collections::BTreeSet::new();
    for entry in entries {
        if !seen.insert(entry.id.clone()) {
            return Err(format!("duplicate API-ID {}", entry.id));
        }
        let valid_shape = entry
            .id
            .rsplit_once("-API-")
            .map(|(prefix, serial)| {
                !prefix.is_empty()
                    && !serial.is_empty()
                    && serial.chars().all(|c| c.is_ascii_digit())
            })
            .unwrap_or(false);
        if !valid_shape {
            return Err(format!(
                "API-ID {} must look like PREFIX-API-0001",
                entry.id
            ));
        }
        if !matches!(
            entry.stability.as_str(),
            "stable" | "beta" | "experimental" | "deprecated"
        ) {
            return Err(format!(
                "{}: unknown stability {:?}",
                entry.id, entry.stability
            ));
        }
        if entry.stability == "deprecated" {
            if entry.deprecated.is_none() {
                return Err(format!(
                    "{}: deprecated without a deprecation version",
                    entry.id
                ));
            }
            if entry.replacement.is_none() && entry.breaking_version.is_none() {
                return Err(format!(
                    "{}: deprecated without replacement or breaking-version",
                    entry.id
                ));
            }
            if entry.adaptations.is_empty() {
                return Err(format!(
                    "{}: deprecated without an executable adaptation rule (K11 — \
                     a surface cannot be removed or renamed without a codemod)",
                    entry.id
                ));
            }
        }
        for rule in &entry.adaptations {
            validate_adaptation(entry, rule)?;
            if !codemods.insert(rule.id.clone()) {
                return Err(format!("duplicate adaptation id {}", rule.id));
            }
        }
    }
    Ok(())
}

fn validate_adaptation(entry: &ApiEntry, rule: &AdaptationRule) -> Result<(), String> {
    if rule.id.trim().is_empty() {
        return Err(format!("{}: adaptation with an empty id", entry.id));
    }
    if rule.adr.trim().is_empty() {
        return Err(format!(
            "{}: adaptation {} carries no ADR reference",
            entry.id, rule.id
        ));
    }
    if rule.file.trim().is_empty() {
        return Err(format!(
            "{}: adaptation {} names no file",
            entry.id, rule.id
        ));
    }
    if rule.find.is_empty() {
        return Err(format!(
            "{}: adaptation {} has an empty `find` (it would rewrite every byte)",
            entry.id, rule.id
        ));
    }
    if let Some(since) = &rule.since {
        let valid = {
            let parts: Vec<&str> = since.split('.').collect();
            parts.len() == 3 && parts.iter().all(|p| p.parse::<u64>().is_ok())
        };
        if !valid {
            return Err(format!(
                "{}: adaptation {} declares since {:?}, expected MAJOR.MINOR.PATCH",
                entry.id, rule.id, since
            ));
        }
    }
    let path = std::path::Path::new(&rule.file);
    let escapes = path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir));
    if escapes && rule.file != "*" {
        return Err(format!(
            "{}: adaptation {} targets {:?}, which escapes the project root",
            entry.id, rule.id, rule.file
        ));
    }
    if let Some(dimension) = &rule.dimension {
        if !GATE_DIMENSIONS.contains(&dimension.as_str()) {
            return Err(format!(
                "{}: adaptation {} declares unknown contract dimension {:?} (one of {:?})",
                entry.id, rule.id, dimension, GATE_DIMENSIONS
            ));
        }
    }
    Ok(())
}

/// K11 coverage gate: every rule must resolve, and every deprecated API must
/// carry at least one. Returned violations are publish blockers.
///
/// `adr_exists` is supplied by the caller because registry parsing is
/// deliberately I/O-free (it runs inside the shipped binary too).
pub fn adaptation_coverage(entries: &[ApiEntry], adr_exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut violations = Vec::new();
    for entry in entries {
        if entry.stability == "deprecated" && entry.adaptations.is_empty() {
            violations.push(format!(
                "{}: deprecated without an executable adaptation rule",
                entry.id
            ));
        }
        for rule in &entry.adaptations {
            if !adr_exists(&rule.adr) {
                violations.push(format!(
                    "{}: adaptation {} references ADR {:?}, which does not resolve under specs/ADR",
                    entry.id, rule.id, rule.adr
                ));
            }
        }
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_valid() {
        let entries = load_registry();
        assert!(entries.len() >= 10, "registry covers the public surface");
        assert!(entries.iter().all(|e| !e.api.is_empty()));
    }

    #[test]
    fn deprecated_entries_carry_migration_data() {
        let raw = r#"
[[api]]
id = "DEMO-API-0001"
api = "demo.old"
stability = "deprecated"
introduced = "0.1"
deprecated = "0.9"
replacement = "DEMO-API-0002"
breaking_version = "1.0"

[[api.adaptations]]
id = "DEMO-ADAPT-0001"
adr = "0021"
file = "kelson.toml"
find = "old_key = true"
replace = "new_key = true"

[[api]]
id = "DEMO-API-0002"
api = "demo.new"
stability = "stable"
introduced = "0.9"
"#;
        let entries = parse_registry(raw).expect("valid deprecated entry parses");
        let old = entries.iter().find(|e| e.id == "DEMO-API-0001").unwrap();
        assert_eq!(old.replacement.as_deref(), Some("DEMO-API-0002"));
        assert_eq!(old.breaking_version.as_deref(), Some("1.0"));
    }

    #[test]
    fn invalid_entries_is_rejected() {
        let raw = r#"
[[api]]
id = "bad-id"
api = "demo.old"
stability = "deprecated"
introduced = "0.1"
"#;
        let err = parse_registry(raw).unwrap_err();
        assert!(err.contains("bad-id"), "reports the offending id: {err}");
    }

    #[test]
    fn a_deprecated_api_without_a_codemod_is_refused() {
        let raw = r#"
[[api]]
id = "DEMO-API-0001"
api = "demo.old"
stability = "deprecated"
introduced = "0.1"
deprecated = "0.9"
replacement = "DEMO-API-0002"
breaking_version = "1.0"
"#;
        let err = parse_registry(raw).unwrap_err();
        assert!(
            err.contains("executable adaptation rule"),
            "K11 names the missing codemod: {err}"
        );
    }

    #[test]
    fn a_deprecated_api_with_a_codemod_parses_and_reports_coverage() {
        let raw = r#"
[[api]]
id = "DEMO-API-0001"
api = "demo.old"
stability = "deprecated"
introduced = "0.1"
deprecated = "0.9"
replacement = "DEMO-API-0002"
breaking_version = "1.0"

[[api.adaptations]]
id = "DEMO-ADAPT-0001"
adr = "0021"
file = "kelson.toml"
find = "old_key = true"
replace = "new_key = true"
dimension = "profile"
note = "rename the profile key"
"#;
        let entries = parse_registry(raw).expect("deprecated entry carries its codemod");
        assert_eq!(entries[0].adaptations.len(), 1);
        assert_eq!(
            entries[0].adaptations[0].dimension.as_deref(),
            Some("profile")
        );
        let missing = adaptation_coverage(&entries, |_| false);
        assert_eq!(missing.len(), 1);
        assert!(missing[0].contains("does not resolve"), "{:?}", missing);
        assert!(adaptation_coverage(&entries, |adr| adr == "0021").is_empty());
    }

    #[test]
    fn an_escaping_or_empty_codemod_is_refused() {
        let escaping = r#"
[[api]]
id = "DEMO-API-0001"
api = "demo.old"
stability = "stable"
introduced = "0.1"

[[api.adaptations]]
id = "DEMO-ADAPT-0001"
adr = "0021"
file = "../outside.toml"
find = "x"
"#;
        let err = parse_registry(escaping).unwrap_err();
        assert!(err.contains("escapes the project root"), "{err}");

        let empty_find = escaping
            .replace("../outside.toml", "kelson.toml")
            .replace("find = \"x\"", "find = \"\"");
        let err = parse_registry(&empty_find).unwrap_err();
        assert!(err.contains("empty `find`"), "{err}");

        let unknown_dimension = escaping
            .replace("../outside.toml", "kelson.toml")
            .replace("find = \"x\"", "find = \"x\"\ndimension = \"everything\"");
        let err = parse_registry(&unknown_dimension).unwrap_err();
        assert!(err.contains("unknown contract dimension"), "{err}");
    }

    #[test]
    fn the_shipped_registry_has_complete_adaptation_coverage() {
        let entries = load_registry();
        let mut rules = 0usize;
        for entry in &entries {
            rules += entry.adaptations.len();
        }
        // `adr_exists` is exercised by the xtask gate against the real ADR
        // directory; here we only prove the shipped registry is internally
        // complete (parse already refuses a deprecated API without a codemod).
        assert_eq!(
            adaptation_coverage(&entries, |_| true).len(),
            0,
            "shipped registry violates K11"
        );
        let deprecated = entries
            .iter()
            .filter(|e| e.stability == "deprecated")
            .count();
        assert!(
            rules >= deprecated,
            "every deprecated API must carry at least one codemod ({deprecated} deprecated, {rules} rules)"
        );
    }
}
