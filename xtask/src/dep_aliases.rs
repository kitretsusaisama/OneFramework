//! ADR 0051 regression gate: one collapsed package, one alias per member.
//!
//! ADR 0051 collapsed the adapter crates into `crates/adapters` (package
//! `adapters`) and kept the old crate names alive as `[workspace.dependencies]`
//! ALIASES — `eghil-postgres`, `eghil-mysql`, `eghil-cache-redis`, … each pointing
//! at the same path. That is legal right up to the moment one member declares
//! two of them, because Cargo refuses a crate that depends on the same package
//! under two different names:
//!
//! ```text
//! error: the crate `eghil-console v0.1.0 (…/tooling/eghil-console)` depends on
//!   crate `adapters v0.1.0 (…/crates/adapters)` multiple times with different names
//! ```
//!
//! The failure mode is the worst one available: it aborts at manifest
//! resolution, before a single line of the workspace compiles, so every lane
//! that runs `cargo check --workspace`, `cargo test`, `cargo xtask *` or a
//! release build dies at once. Nothing in the existing rule set saw it coming —
//! `eghil-analyzer` judges each dependency alias separately (each resolves to a
//! real member, each is class-legal), so no individual edge was wrong.
//!
//! This module owns the missing invariant: **a member manifest may declare a
//! given package under at most one dependency key per Cargo unit.** A unit is
//! what Cargo actually links: `dependencies` reach the lib, the test/dev/bench
//! units and the build script, `dev-dependencies` only reach the test/dev/bench
//! units, and `build-dependencies` only reach the build script. Two aliases in
//! the same table collide, and any alias in `dependencies` collides with an
//! alias in either other table; a lone `dev-dependencies` + `build-dependencies`
//! pair does NOT share a unit and stays legal — the gate says so rather than
//! over-flagging.
//!
//! Resolution follows Cargo, not the spelling on the page: a `package = "…"`
//! rename wins, `{ workspace = true }` inherits from the root
//! `[workspace.dependencies]` table, and a path dependency is judged by the
//! `[package] name` actually declared at that path. That last step is what makes
//! the gate catch the real defect: `eghil-postgres` and `eghil-mysql` look like
//! two unrelated names, and only the manifest at `crates/adapters` says they are
//! one package.

use std::path::Path;
use std::process::ExitCode;

/// The finding code, printed alongside the member so CI output greps cleanly.
pub(crate) const CODE: &str = "DEP-DUPLICATE-PACKAGE-ALIAS";

/// Where a declaration was written and which Cargo unit it reaches.
struct Decl {
    /// The dependency KEY, i.e. the name the source code writes (`eghil_mysql`).
    key: String,
    /// The package that key resolves to (`adapters`).
    package: String,
    /// Human-readable table, for the message (`dependencies`,
    /// `dev-dependencies`, `target.'cfg(unix)'.dependencies`).
    site: String,
    /// True for a NORMAL dependency: those are linked into every unit, so they
    /// collide with anything else in the manifest.
    normal: bool,
}

impl Decl {
    /// Whether two declarations ever land in one Cargo unit.
    fn shares_unit(&self, other: &Decl) -> bool {
        self.site == other.site || self.normal || other.normal
    }
}

/// `[package] name` at a dependency path, when the path is readable. Cargo
/// identifies a dependency by the package it resolves to, so this — not the
/// alias — is the thing two declarations must not disagree about.
fn package_at(path_toml: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(path_toml).ok()?;
    let value = raw.parse::<toml::Value>().ok()?;
    value
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string)
}

/// The package one dependency specification resolves to.
///
/// A spec's own `path` is relative to the declaring member; an INHERITED path
/// (from `[workspace.dependencies]`) is relative to the workspace root. Cargo
/// keeps those two bases separate, and the gate must too, or a path it cannot
/// read silently degrades the finding to a name comparison.
fn resolve_spec(
    key: &str,
    spec: &toml::Value,
    member_dir: &Path,
    root: &Path,
    inherited: Option<&toml::Value>,
) -> String {
    // A local `package` rename always wins; else an inherited one; else the key.
    let mut package = spec
        .get("package")
        .and_then(|p| p.as_str())
        .or_else(|| {
            inherited
                .and_then(|i| i.get("package"))
                .and_then(|p| p.as_str())
        })
        .unwrap_or(key)
        .to_string();
    // The path decides when there is one to read, because that manifest is the
    // authority on what package lives there.
    if let Some(rel) = spec.get("path").and_then(|p| p.as_str()) {
        if let Some(at) = package_at(&member_dir.join(rel).join("Cargo.toml")) {
            package = at;
        }
    } else if let Some(rel) = inherited
        .and_then(|i| i.get("path"))
        .and_then(|p| p.as_str())
    {
        if let Some(at) = package_at(&root.join(rel).join("Cargo.toml")) {
            package = at;
        }
    }
    package
}

/// Every declaration in one member manifest, in sorted order.
///
/// `{ workspace = true }` entries are expanded against the root
/// `[workspace.dependencies]` table, because that is where ADR 0051 hid the
/// alias — a member that spells `eghil-postgres = { workspace = true }` carries
/// no `package` field of its own.
fn declarations(
    manifest: &toml::Value,
    member_dir: &Path,
    root: &Path,
    workspace_deps: Option<&toml::Table>,
) -> Vec<Decl> {
    let mut out = Vec::new();
    for (table, normal) in [
        ("dependencies", true),
        ("dev-dependencies", false),
        ("build-dependencies", false),
    ] {
        let Some(deps) = manifest.get(table).and_then(|d| d.as_table()) else {
            continue;
        };
        for (key, spec) in deps {
            let inherited = spec
                .get("workspace")
                .and_then(|w| w.as_bool())
                .unwrap_or(false)
                .then(|| workspace_deps.and_then(|w| w.get(key.as_str())))
                .flatten();
            out.push(Decl {
                key: key.clone(),
                package: resolve_spec(key, spec, member_dir, root, inherited),
                site: table.to_string(),
                normal,
            });
        }
    }
    // Target-scoped tables reach a unit only when their cfg matches, so they are
    // judged inside their own table (plus any normal dependency, which is always
    // linked). The repo declares none today; the branch keeps the gate honest if
    // someone adds one.
    if let Some(targets) = manifest.get("target").and_then(|t| t.as_table()) {
        for (cfg, tables) in targets {
            for (table, normal) in [
                ("dependencies", true),
                ("dev-dependencies", false),
                ("build-dependencies", false),
            ] {
                let Some(deps) = tables.get(table).and_then(|d| d.as_table()) else {
                    continue;
                };
                for (key, spec) in deps {
                    out.push(Decl {
                        key: key.clone(),
                        package: resolve_spec(key, spec, member_dir, root, None),
                        site: format!("target.{cfg}.{table}"),
                        normal,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// The duplicate-alias findings for one member manifest text.
///
/// Exposed separately from [`check`] so a test can drive the exact bad pattern
/// without building a fixture tree on disk.
pub fn manifest_violations(
    member_label: &str,
    manifest: &toml::Value,
    member_dir: &Path,
    root: &Path,
    workspace_deps: Option<&toml::Table>,
) -> Vec<String> {
    let decls = declarations(manifest, member_dir, root, workspace_deps);
    let mut violations = Vec::new();
    let mut seen: Vec<(String, Vec<String>)> = Vec::new();
    for (i, a) in decls.iter().enumerate() {
        for b in &decls[i + 1..] {
            if a.key == b.key || a.package != b.package || !a.shares_unit(b) {
                continue;
            }
            // One finding per (package, alias-set): a three-way collision names
            // all three aliases once rather than three times.
            if let Some(slot) = seen.iter_mut().find(|(pkg, _)| *pkg == a.package) {
                for key in [&a.key, &b.key] {
                    if !slot.1.contains(key) {
                        slot.1.push(key.clone());
                    }
                }
                continue;
            }
            seen.push((a.package.clone(), vec![a.key.clone(), b.key.clone()]));
        }
    }
    for (package, keys) in seen {
        violations.push(format!(
            "{member_label}: dependency keys {} all resolve to package `{package}`. Cargo \
             forbids one crate depending on the same package under different names, and it \
             fails at manifest resolution — the whole workspace stops building. Depend on it \
             ONCE with the union of the features the source uses (ADR 0051).",
            keys.iter()
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    violations
}

/// The check `dep-rules` runs: no workspace member names one package twice.
pub fn check(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    let Ok(root_manifest) = std::fs::read_to_string(root.join("Cargo.toml")) else {
        // `eghil-analyzer::analyze_workspace` reports the unreadable root as
        // DEP-MISSING-MANIFEST and fails the same gate; this rule adds nothing.
        return violations;
    };
    let Ok(root_value) = root_manifest.parse::<toml::Value>() else {
        return violations;
    };
    let members = match eghil_analyzer::parse_members(&root_manifest) {
        Ok(members) => members,
        // Same reasoning: an unparseable root manifest is already DEP-MISSING-MANIFEST.
        Err(_) => return violations,
    };
    let workspace_deps = root_value
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table());
    for member in members {
        let member_dir = root.join(&member);
        let Ok(raw) = std::fs::read_to_string(member_dir.join("Cargo.toml")) else {
            continue;
        };
        let Ok(manifest) = raw.parse::<toml::Value>() else {
            continue;
        };
        violations.extend(manifest_violations(
            &member,
            &manifest,
            &member_dir,
            root,
            workspace_deps,
        ));
    }
    violations
}

/// `cargo xtask dep-aliases` — the same rule on its own, for a targeted run.
pub fn run(_args: &[String], root: &Path) -> ExitCode {
    let violations = check(root);
    for violation in &violations {
        println!("dep-aliases [!!] {CODE}: {violation}");
    }
    if violations.is_empty() {
        println!("dep-aliases: clean (no member names one package twice)");
        return ExitCode::SUCCESS;
    }
    println!("dep-aliases: {} violation(s)", violations.len());
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A workspace root whose `[workspace.dependencies]` is the ADR 0051 alias
    /// set: several names, one package (`adapters`, at `crates/adapters`).
    const ROOT: &str = r#"
[workspace]
members = ["tooling/console"]

[workspace.dependencies]
adapters = { version = "0.1.0", path = "crates/adapters" }
eghil-postgres = { package = "adapters", version = "0.1.0", path = "crates/adapters", features = ["postgres"] }
eghil-mysql = { package = "adapters", version = "0.1.0", path = "crates/adapters", features = ["mysql"] }
eghil-cache-redis = { package = "adapters", version = "0.1.0", path = "crates/adapters", features = ["redis"] }
eghil-foundation = { version = "0.1.0", path = "platform/eghil-core" }
"#;

    /// Build the fixture tree: the root manifest, the `adapters` package the
    /// aliases point at, and a member whose manifest is the caller's text.
    fn fixture(tag: &str, member_manifest: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("eghil-dep-aliases-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["crates/adapters", "platform/eghil-core", "tooling/console"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("Cargo.toml"), ROOT).unwrap();
        std::fs::write(
            dir.join("crates/adapters/Cargo.toml"),
            "[package]\nname = \"adapters\"\n\n[features]\npostgres = []\nmysql = []\nredis = []\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("platform/eghil-core/Cargo.toml"),
            "[package]\nname = \"eghil-core\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("tooling/console/Cargo.toml"), member_manifest).unwrap();
        dir
    }

    fn check_fixture(dir: &Path) -> Vec<String> {
        let root_manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        let root_value = root_manifest.parse::<toml::Value>().unwrap();
        let workspace_deps = root_value
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.as_table());
        let member_dir = dir.join("tooling/console");
        let manifest = std::fs::read_to_string(member_dir.join("Cargo.toml"))
            .unwrap()
            .parse::<toml::Value>()
            .unwrap();
        manifest_violations(
            "tooling/console",
            &manifest,
            &member_dir,
            dir,
            workspace_deps,
        )
    }

    /// The exact shape that broke the build: eghil-console declared `eghil-postgres`
    /// and `eghil-mysql`, both `{ workspace = true }`.
    const BAD: &str = r#"
[package]
name = "eghil-console"

[dependencies]
eghil-foundation = { workspace = true }
eghil-postgres = { workspace = true }
eghil-mysql = { workspace = true }
"#;

    #[test]
    fn the_current_bad_pattern_is_caught() {
        // ADR 0051's real regression, spelled the way the manifest spelled it.
        let dir = fixture("bad", BAD);
        let violations = check_fixture(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        let v = &violations[0];
        assert!(v.contains("eghil-postgres"), "{v}");
        assert!(v.contains("eghil-mysql"), "{v}");
        assert!(v.contains("adapters"), "{v}");
        assert!(v.contains("tooling/console"), "{v}");
        assert!(v.contains("manifest resolution"), "{v}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_inlined_path_alias_is_caught_too() {
        // Same defect without the `{ workspace = true }` indirection: two keys,
        // two inline paths, one package at the far end.
        let dir = fixture(
            "inline",
            r#"
[package]
name = "eghil-console"

[dependencies]
pg = { version = "0.1.0", path = "../../crates/adapters", features = ["postgres"] }
my = { version = "0.1.0", path = "../../crates/adapters", features = ["mysql"] }
"#,
        );
        let violations = check_fixture(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(violations[0].contains("`pg`"), "{:?}", violations);
        assert!(violations[0].contains("`my`"), "{:?}", violations);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_fixed_shape_is_clean() {
        // The repair this gate exists to protect: one dependency, union features.
        let dir = fixture(
            "fixed",
            r#"
[package]
name = "eghil-console"

[dependencies]
eghil-foundation = { workspace = true }
adapters = { workspace = true, features = ["postgres", "mysql"] }
"#,
        );
        assert_eq!(check_fixture(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_names_for_two_different_packages_are_clean() {
        // The aliases are only a defect when they collapse onto one package.
        let dir = fixture(
            "distinct",
            r#"
[package]
name = "eghil-console"

[dependencies]
eghil-postgres = { workspace = true }
eghil-foundation = { workspace = true }
"#,
        );
        assert_eq!(check_fixture(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_normal_alias_plus_a_dev_alias_of_one_package_is_caught() {
        // The test unit links `dependencies` AND `dev-dependencies`, so the two
        // names meet in one Cargo unit and Cargo refuses the manifest.
        let dir = fixture(
            "dev",
            r#"
[package]
name = "eghil-console"

[dependencies]
eghil-postgres = { workspace = true }

[dev-dependencies]
eghil-mysql = { workspace = true }
"#,
        );
        let violations = check_fixture(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dev_and_a_build_alias_never_share_a_unit() {
        // Guard against over-flagging: the build script unit and the test unit
        // are different units, so this pair is legal and must stay quiet.
        let dir = fixture(
            "build-dev",
            r#"
[package]
name = "eghil-console"

[dev-dependencies]
eghil-postgres = { workspace = true }

[build-dependencies]
eghil-mysql = { workspace = true }
"#,
        );
        assert_eq!(check_fixture(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_key_in_two_tables_is_one_dependency() {
        // Cargo merges a key across tables (features unify); the name is not
        // duplicated, so there is nothing to report.
        let dir = fixture(
            "same-key",
            r#"
[package]
name = "eghil-console"

[dependencies]
eghil-foundation = { workspace = true }

[dev-dependencies]
eghil-foundation = { workspace = true }
"#,
        );
        assert_eq!(check_fixture(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_three_way_collision_is_one_finding_naming_every_alias() {
        // Actionable output: the developer sees the whole set at once, not three
        // separate messages that each name two of the three.
        let dir = fixture(
            "three",
            r#"
[package]
name = "eghil-console"

[dependencies]
eghil-postgres = { workspace = true }
eghil-mysql = { workspace = true }
eghil-cache-redis = { workspace = true }
"#,
        );
        let violations = check_fixture(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(
            violations[0].contains("eghil-cache-redis"),
            "{:?}",
            violations
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_walks_the_members_list_from_disk() {
        // The end-to-end entry point `dep-rules` calls, against a fixture root.
        let dir = fixture("walk", BAD);
        let violations = check(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        std::fs::write(
            dir.join("tooling/console/Cargo.toml"),
            "[package]\nname = \"eghil-console\"\n\n[dependencies]\nadapters = { workspace = true, features = [\"postgres\", \"mysql\"] }\n",
        )
        .unwrap();
        assert_eq!(check(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_live_member_names_each_package_once() {
        // The gate on the real workspace. This is the assertion that would have
        // failed before ADR 0051's aliases were unified, and fails again the
        // moment one is added back.
        let root = crate::root_dir();
        assert_eq!(check(root), Vec::<String>::new());
    }

    #[test]
    fn the_live_root_manifest_still_carries_the_alias_set() {
        // Tripwire for this rule's own premise: the aliases exist, so the gate
        // above has something to guard. If ADR 0051's aliases are ever retired,
        // this test is the review prompt, not a rubber stamp.
        let root = crate::root_dir();
        let raw = std::fs::read_to_string(root.join("Cargo.toml")).expect("root manifest");
        let value = raw.parse::<toml::Value>().expect("root manifest parses");
        let deps = value
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.as_table())
            .expect("[workspace.dependencies]");
        let aliases: Vec<&str> = deps
            .iter()
            .filter(|(_, spec)| spec.get("package").and_then(|p| p.as_str()) == Some("adapters"))
            .map(|(key, _)| key.as_str())
            .collect();
        assert!(
            aliases.len() >= 2,
            "expected the collapsed-package aliases to still exist, found {aliases:?}"
        );
        // …and none of them may be declared together by a member, which is what
        // the fixture-shaped test above proves on the real tree.
        assert!(check(root).is_empty());
    }
}
