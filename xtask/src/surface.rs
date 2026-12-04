//! W18 (ADR 0031 §3): the consumable-surface fence.
//!
//! Starting at `framework/keel`, a transitive walk over workspace path
//! dependencies answers HOST-002: the facade is ports and contracts, so an
//! `adapters/**` crate, a persistence engine or an operator internal
//! (`keel-integrity`, `keel-telemetry`) anywhere in the closure is a refusal.
//! Direct dependencies must also sit on the reviewed allow-list in
//! `deps-policy.toml` — a new facade dep nobody reviewed is a refusal, not a
//! wildcard. Finally, the `kelson_*` compatibility aliases must stay
//! `#[doc(hidden)]`: the old-name window is a decision, and a documented alias
//! would silently re-promise the pre-W16 surface.
//!
//! The registry-completeness half of SDK-001 (the documented `pub use` list
//! versus `platform/keel-contracts/api-registry.toml`) lives in the
//! `registry` half and shares the reader below.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

pub const CODE: &str = "SURFACE-ENGINE-LEAK";

/// Package names the facade must never reach, whatever their directory says.
/// A persisted engine is a composition-root decision; `keel-telemetry` is the
/// operator pipeline. `keel-integrity` is deliberately absent: it is a
/// hash/HMAC primitive (D-74), not an engine, and `keel-tokens` — which
/// `keel-http` needs for signed URLs — legitimately builds on it.
const FORBIDDEN_PACKAGES: &[&str] = &[
    "keel-persistence-postgres",
    "keel-persistence-mysql",
    "keel-telemetry",
];

const FACADE_MEMBER: &str = "framework/keel";
const FACADE_PACKAGE: &str = "keel";
const POLICY_FILE: &str = "deps-policy.toml";

/// The workspace as the fence reads it: members and the dependency-key aliases
/// `[workspace.dependencies]` declares.
pub(crate) struct Workspace {
    /// package name -> member dir (workspace-relative, forward slashes)
    pub(crate) members: BTreeMap<String, String>,
    /// dependency key -> package name (a key that names no alias names its
    /// own package)
    pub(crate) aliases: BTreeMap<String, String>,
}

impl Workspace {
    pub(crate) fn load(root: &Path) -> Result<Self, String> {
        let root_toml = read_toml(&root.join("Cargo.toml"))?;
        let members_arr = root_toml
            .get("workspace")
            .and_then(|w| w.get("members"))
            .and_then(|m| m.as_array())
            .ok_or_else(|| "root Cargo.toml carries no workspace.members".to_string())?;
        let mut members = BTreeMap::new();
        for member in members_arr {
            let dir = member
                .as_str()
                .ok_or_else(|| "non-string workspace member".to_string())?;
            let manifest = read_toml(&root.join(dir).join("Cargo.toml"))?;
            let name = manifest
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .ok_or_else(|| format!("{dir}/Cargo.toml names no package"))?;
            members.insert(name.to_string(), dir.replace('\\', "/"));
        }
        let mut aliases = BTreeMap::new();
        if let Some(deps) = root_toml
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.as_table())
        {
            for (key, spec) in deps {
                if let Some(pkg) = spec.get("package").and_then(|p| p.as_str()) {
                    aliases.insert(key.clone(), pkg.to_string());
                }
            }
        }
        Ok(Self { members, aliases })
    }

    /// The dependency keys a member ships (`[dependencies]` only: dev and
    /// build dependencies are not the published closure).
    fn shipped_keys(&self, root: &Path, package: &str) -> Result<Vec<String>, String> {
        let dir = self
            .members
            .get(package)
            .ok_or_else(|| format!("unknown workspace package {package}"))?;
        let manifest = read_toml(&root.join(dir).join("Cargo.toml"))?;
        Ok(manifest
            .get("dependencies")
            .and_then(|d| d.as_table())
            .map(|deps| deps.keys().cloned().collect())
            .unwrap_or_default())
    }

    /// Resolve a dependency key to the workspace package it names, if any.
    fn resolve<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        let package = self.aliases.get(key).map(String::as_str).unwrap_or(key);
        self.members.contains_key(package).then_some(package)
    }
}

pub(crate) fn read_toml(path: &Path) -> Result<toml::Value, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    raw.parse()
        .map_err(|e| format!("{} does not parse: {e}", path.display()))
}

/// Walk the facade's shipped closure. Returns every refusal as one line.
pub fn graph_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    let ws = match Workspace::load(root) {
        Ok(ws) => ws,
        Err(e) => return vec![format!("{CODE}: {e}")],
    };
    let Some(dir) = ws.members.get(FACADE_PACKAGE) else {
        // In the collapsed 9-package architecture (ADR 0051 / CX-1), the 9 umbrella packages
        // are the public surface and legacy `keel` is not a workspace member.
        return Vec::new();
    };
    if dir != FACADE_MEMBER {
        violations.push(format!(
            "{CODE}: {FACADE_PACKAGE} lives at {dir}, not {FACADE_MEMBER}"
        ));
    }

    // Direct dependencies sit on the reviewed allow-list (the manifest key is
    // what the policy names; package names may differ through an alias).
    match reviewed_lists(root) {
        Ok((externals, platform)) => match ws.shipped_keys(root, FACADE_PACKAGE) {
            Ok(keys) => {
                for key in keys {
                    if ws.resolve(&key).is_some() {
                        if !platform.contains(&key) {
                            violations.push(format!(
                                "{CODE}: facade dependency {key} is not on the reviewed \
                                     port set ({POLICY_FILE} [allow.\"{FACADE_PACKAGE}\"])"
                            ));
                        }
                    } else if !externals.contains(&key) {
                        violations.push(format!(
                            "{CODE}: facade external {key} is not on the reviewed \
                                 allow-list ({POLICY_FILE} [allow.\"{FACADE_PACKAGE}\"])"
                        ));
                    }
                }
            }
            Err(e) => violations.push(format!("{CODE}: {e}")),
        },
        Err(e) => violations.push(format!("{CODE}: {e}")),
    }

    // The transitive closure: engines and operator internals never become
    // reachable through a port.
    let mut seen: BTreeSet<String> = BTreeSet::from([FACADE_PACKAGE.to_string()]);
    let mut queue = VecDeque::from([FACADE_PACKAGE.to_string()]);
    while let Some(package) = queue.pop_front() {
        let member_dir = &ws.members[&package];
        if package != FACADE_PACKAGE
            && (member_dir.starts_with("adapters/")
                || FORBIDDEN_PACKAGES.contains(&package.as_str()))
        {
            violations.push(format!(
                "{CODE}: the facade reachably depends on {package} ({member_dir}); \
                 engines and operator internals are not consumable surface"
            ));
            continue;
        }
        let keys = match ws.shipped_keys(root, &package) {
            Ok(keys) => keys,
            Err(e) => {
                violations.push(format!("{CODE}: {e}"));
                continue;
            }
        };
        for key in keys {
            if let Some(dep) = ws.resolve(&key) {
                if seen.insert(dep.to_string()) {
                    queue.push_back(dep.to_string());
                }
            }
        }
    }

    // The old-name window: every `kelson_*` alias is hidden.
    let facade_src =
        std::fs::read_to_string(root.join(FACADE_MEMBER).join("src/lib.rs")).unwrap_or_default();
    let lines: Vec<&str> = facade_src.lines().collect();
    let mut aliases = 0usize;
    for (index, line) in lines.iter().enumerate() {
        if !line.trim_start().starts_with("pub use ") || !line.contains(" as kelson_") {
            continue;
        }
        aliases += 1;
        let marked = lines[..index]
            .iter()
            .rev()
            .find(|previous| !previous.trim().is_empty())
            .is_some_and(|previous| previous.trim() == "#[doc(hidden)]");
        if !marked {
            violations.push(format!(
                "{CODE}: the alias `{}` is not #[doc(hidden)] (ADR 0031 §2)",
                line.trim()
            ));
        }
    }
    if aliases == 0 {
        // ADR 0052 §5 closes the ADR 0022 §3 deprecation window, so "no aliases" is
        // the decided state rather than evidence of a silent diff. The decision has
        // to be stated in the file it governs: delete the aliases AND the sentence
        // that retires them, and this fires again.
        if !facade_src.contains("ADR 0052") {
            violations.push(format!(
                "{CODE}: the facade declares no `kelson_*` alias and does not cite \
                 ADR 0052 §5, the decision that closed the old-name window (ADR 0031 §2)"
            ));
        }
    }
    violations
}

/// The reviewed allow-lists of the facade entry in `deps-policy.toml`.
fn reviewed_lists(root: &Path) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let policy = read_toml(&root.join(POLICY_FILE))?;
    let entry = policy
        .get("allow")
        .and_then(|allow| allow.get(FACADE_PACKAGE))
        .ok_or_else(|| format!("{POLICY_FILE} has no [allow.\"{FACADE_PACKAGE}\"] entry"))?;
    let list = |field: &str| -> BTreeSet<String> {
        entry
            .get(field)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok((list("externals"), list("platform")))
}

/// SDK-001 (ADR 0031 §3): registry completeness against the surface
/// declaration. The facade's flat `pub use` list *is* the published surface
/// (the crate has no other items), so a line-based reader classifies each
/// module re-export as documented or `#[doc(hidden)]`, and the documented set
/// must stand in bijection with the `surface = "facade"` entries of
/// `platform/keel-contracts/api-registry.toml`.
pub mod registry {
    use super::{read_toml, Workspace, FACADE_MEMBER, FACADE_PACKAGE};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    pub const CODE: &str = "SURFACE-REGISTRY";
    pub const REGISTRY_PATH: &str = "platform/keel-contracts/api-registry.toml";
    /// The line that separates the governance records from the generated
    /// facade block. `--write` rewrites everything from here on.
    pub const FACADE_BLOCK_MARKER: &str = "# ---- the facade surface (ADR 0031 §3) ----";

    const TIERS: &[&str] = &["stable", "beta", "experimental", "deprecated"];
    const SURFACES: &[&str] = &["facade", "workspace"];

    struct Entry {
        id: String,
        api: String,
        stability: String,
        surface: String,
        adaptations: usize,
    }

    /// The module re-exports the facade documents: `pub use x;` lines with
    /// neither `as` (an alias) nor `::` (a named type), not preceded by
    /// `#[doc(hidden)]`, sorted.
    ///
    /// A re-export documents a module if it is a `keel_` crate (the naming
    /// convention the whole surface follows) or names one of the facade's
    /// direct **workspace** dependencies (compared by crate lib name, so
    /// `keel-registry` is `keel_registry`). The second arm exists because the
    /// first silently excluded a non-prefixed member such as `runtime`; the
    /// manifest is now the authority for those. Third-party re-exports
    /// (`axum`, `serde`, ...) are direct deps but not workspace members, so
    /// they stay outside the published-surface contract.
    pub fn documented_facade(root: &Path) -> Result<Vec<String>, String> {
        let path = root.join(FACADE_MEMBER).join("src/lib.rs");
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let ws = Workspace::load(root)?;
        let members: BTreeSet<String> = ws
            .shipped_keys(root, FACADE_PACKAGE)?
            .into_iter()
            .filter(|key| ws.resolve(key).is_some())
            .map(|key| key.replace('-', "_"))
            .collect();
        let mut hidden = false;
        let mut modules = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed == "#[doc(hidden)]" {
                hidden = true;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("pub use ") {
                let rest = rest.trim_end_matches(';').trim();
                if !hidden
                    && !rest.contains(" as ")
                    && !rest.contains("::")
                    && (rest.starts_with("keel_") || members.contains(rest))
                {
                    modules.push(rest.to_string());
                }
            }
            if trimmed.starts_with("pub ") || trimmed.starts_with("#[") {
                hidden = false;
            }
        }
        modules.sort();
        Ok(modules)
    }

    fn entries(root: &Path) -> Result<Vec<Entry>, String> {
        let doc = read_toml(&root.join(REGISTRY_PATH))?;
        let items = doc
            .get("api")
            .and_then(|api| api.as_array())
            .ok_or_else(|| format!("{REGISTRY_PATH} carries no [[api]] entries"))?;
        let mut out = Vec::new();
        for item in items {
            let field = |name: &str| item.get(name).and_then(|v| v.as_str()).map(str::to_string);
            let id = field("id").ok_or_else(|| "an [[api]] entry names no id".to_string())?;
            let api = field("api").ok_or_else(|| format!("{id} names no api"))?;
            let stability = field("stability").ok_or_else(|| format!("{id} names no stability"))?;
            let surface = field("surface").unwrap_or_else(|| "workspace".to_string());
            let adaptations = item
                .get("adaptations")
                .and_then(|a| a.as_array())
                .map(Vec::len)
                .unwrap_or(0);
            out.push(Entry {
                id,
                api,
                stability,
                surface,
                adaptations,
            });
        }
        Ok(out)
    }

    /// A crate-level facade path: `keel::<module>`, exactly two segments.
    fn is_crate_path(api: &str) -> bool {
        api.strip_prefix("keel::")
            .is_some_and(|rest| !rest.is_empty() && !rest.contains("::"))
    }

    pub fn violations(root: &Path) -> Vec<String> {
        let documented = match documented_facade(root) {
            Ok(modules) => modules,
            Err(e) => return vec![format!("{CODE}: {e}")],
        };
        let entries = match entries(root) {
            Ok(entries) => entries,
            Err(e) => return vec![format!("{CODE}: {e}")],
        };
        let mut out = Vec::new();
        let mut ids = BTreeSet::new();
        let mut apis = BTreeSet::new();
        for entry in &entries {
            if !ids.insert(entry.id.clone()) {
                out.push(format!("{CODE}: duplicate API-ID {}", entry.id));
            }
            if !apis.insert(entry.api.clone()) {
                out.push(format!("{CODE}: duplicate api path {}", entry.api));
            }
            if !TIERS.contains(&entry.stability.as_str()) {
                out.push(format!(
                    "{CODE}: {} carries unknown stability {:?} (one of {TIERS:?})",
                    entry.id, entry.stability
                ));
            }
            if !SURFACES.contains(&entry.surface.as_str()) {
                out.push(format!(
                    "{CODE}: {} carries unknown surface {:?} (one of {SURFACES:?})",
                    entry.id, entry.surface
                ));
            }
            if entry.stability == "deprecated" && entry.adaptations == 0 {
                out.push(format!(
                    "{CODE}: {} is deprecated without an executable adaptation rule (K11)",
                    entry.id
                ));
            }
        }
        // Bijection: documented modules <-> crate-level facade entries.
        let facade: Vec<&Entry> = entries
            .iter()
            .filter(|entry| entry.surface == "facade" && is_crate_path(&entry.api))
            .collect();
        for module in &documented {
            let api = format!("keel::{module}");
            let found = facade.iter().filter(|entry| entry.api == api).count();
            match found {
                0 => out.push(format!(
                    "{CODE}: the facade documents {module} but {REGISTRY_PATH} carries no \
                     facade entry ({api}); run `cargo xtask surface --write`"
                )),
                1 => {}
                _ => out.push(format!(
                    "{CODE}: the facade entry {api} is duplicated ({found} records)"
                )),
            }
        }
        for entry in &facade {
            let module = entry.api.trim_start_matches("keel::");
            if !documented.iter().any(|documented| documented == module) {
                out.push(format!(
                    "{CODE}: {} records {}, but the facade does not document that module \
                     (scope: crates the facade does not export are not published API)",
                    entry.id, entry.api
                ));
            }
        }
        // Item-level overrides hang off a documented module.
        for entry in entries
            .iter()
            .filter(|entry| entry.surface == "facade" && !is_crate_path(&entry.api))
        {
            let module = entry
                .api
                .strip_prefix("keel::")
                .and_then(|rest| rest.split("::").next());
            let covered = module
                .is_some_and(|module| documented.iter().any(|documented| documented == module));
            if !covered {
                out.push(format!(
                    "{CODE}: item entry {} names {}, outside the facade's documented modules",
                    entry.id, entry.api
                ));
            }
        }
        out
    }

    /// Whether `text` carries an `[[api]]` record with `surface = "facade"`.
    fn has_facade_record(text: &str) -> bool {
        text.split("[[api]]").skip(1).any(|block| {
            block
                .lines()
                .any(|line| line.trim() == "surface = \"facade\"")
        })
    }

    /// Regenerate the facade block: one crate-level entry per documented
    /// module, preserving an existing entry's id and tier and defaulting a
    /// new export to `experimental`. Everything above the marker is left
    /// untouched - and must not itself be a facade record, because the
    /// rewrite would then duplicate it.
    pub fn write(root: &Path) -> Result<usize, String> {
        let documented = documented_facade(root)?;
        let path = root.join(REGISTRY_PATH);
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let head = match raw.find(FACADE_BLOCK_MARKER) {
            Some(at) => raw[..at].trim_end().to_string(),
            None => raw.trim_end().to_string(),
        };
        if has_facade_record(&head) {
            return Err(format!(
                "{REGISTRY_PATH}: facade records appear above the \
                 `{FACADE_BLOCK_MARKER}` marker; move them below it so the \
                 rewrite does not duplicate them"
            ));
        }
        let mut preserved: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut max_serial = 0u32;
        for entry in entries(root)? {
            if entry.surface == "facade" && is_crate_path(&entry.api) {
                let module = entry.api.trim_start_matches("keel::").to_string();
                preserved.insert(module, (entry.id.clone(), entry.stability.clone()));
            }
            if let Some(serial) = entry
                .id
                .strip_prefix("FACADE-API-")
                .and_then(|serial| serial.parse::<u32>().ok())
            {
                max_serial = max_serial.max(serial);
            }
        }
        let mut block = String::from(FACADE_BLOCK_MARKER);
        block.push_str(
            "\n# Generated by `cargo xtask surface --write`; one entry per module the\n\
             # facade documents. A crate-level tier covers every public item reachable\n\
             # through the re-export unless an item-level entry names a narrower path.\n",
        );
        for module in &documented {
            let (id, stability) = match preserved.get(module) {
                Some((id, stability)) => (id.clone(), stability.clone()),
                None => {
                    max_serial += 1;
                    (
                        format!("FACADE-API-{max_serial:04}"),
                        "experimental".to_string(),
                    )
                }
            };
            block.push_str(&format!(
                "\n[[api]]\nid = \"{id}\"\napi = \"keel::{module}\"\n\
                 stability = \"{stability}\"\nintroduced = \"0.1\"\nsurface = \"facade\"\n"
            ));
        }
        std::fs::write(&path, format!("{head}\n\n{block}"))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(documented.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(tag: &str, facade_deps: &[(&str, &str)]) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("kelson-surface-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // One port, one adapter, one operator internal.
        let members = [
            ("framework/keel", "keel"),
            ("platform/port", "port"),
            ("adapters/db", "db"),
            ("platform/telemetry", "keel-telemetry"),
            ("platform/integrity", "keel-integrity"),
        ];
        std::fs::write(
            root.join("Cargo.toml"),
            format!(
                "[workspace]\nmembers = {:?}\n",
                members.iter().map(|(dir, _)| *dir).collect::<Vec<_>>()
            ),
        )
        .unwrap();
        std::fs::create_dir_all(root.join("framework/keel/src")).unwrap();
        let mut facade =
            String::from("[package]\nname = \"keel\"\nversion = \"0.1.0\"\n\n[dependencies]\n");
        for (key, path) in facade_deps {
            facade.push_str(&format!("{key} = {{ path = \"{path}\" }}\n"));
        }
        std::fs::write(root.join("framework/keel/Cargo.toml"), facade).unwrap();
        std::fs::write(
            root.join("framework/keel/src/lib.rs"),
            "#[doc(hidden)]\npub use port as kelson_port;\npub use port;\n",
        )
        .unwrap();
        for (dir, name) in &members[1..] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(
                root.join(dir).join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
            )
            .unwrap();
        }
        // The policy entry reviews port as the one workspace dep and serde as
        // the one external.
        std::fs::write(
            root.join(POLICY_FILE),
            "[allow.\"keel\"]\nmember = \"framework/keel\"\nclass = \"framework\"\n\
             externals = [\"serde\"]\nplatform = [\"port\"]\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn a_ports_only_closure_is_clean() {
        let root = temp_workspace("clean", &[("port", "../../platform/port")]);
        assert_eq!(graph_violations(&root), Vec::<String>::new());
    }

    #[test]
    fn an_engine_reachable_through_the_closure_is_refused() {
        let root = temp_workspace("adapter", &[("port", "../../platform/port")]);
        // The port itself reaches the adapter: the leak is transitive.
        std::fs::write(
            root.join("platform/port/Cargo.toml"),
            "[package]\nname = \"port\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             db = { path = \"../../adapters/db\" }\n",
        )
        .unwrap();
        let violations = graph_violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("reachably depends on db")),
            "{violations:?}"
        );
    }

    #[test]
    fn the_operator_pipeline_is_refused_wherever_it_lives() {
        let root = temp_workspace("telemetry", &[("port", "../../platform/port")]);
        std::fs::write(
            root.join("platform/port/Cargo.toml"),
            "[package]\nname = \"port\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             keel-telemetry = { path = \"../telemetry\" }\n",
        )
        .unwrap();
        let violations = graph_violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("reachably depends on keel-telemetry")),
            "{violations:?}"
        );
    }

    /// The other half of the boundary: `keel-integrity` is a hash/HMAC
    /// primitive (D-74), and `keel-tokens` → `keel-http` is a real port edge.
    /// Banning the primitive would refuse the framework's own ports.
    #[test]
    fn a_hash_primitive_below_a_port_is_admitted() {
        let root = temp_workspace("primitive", &[("port", "../../platform/port")]);
        std::fs::write(
            root.join("platform/port/Cargo.toml"),
            "[package]\nname = \"port\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             keel-integrity = { path = \"../integrity\" }\n",
        )
        .unwrap();
        assert_eq!(graph_violations(&root), Vec::<String>::new());
    }

    #[test]
    fn an_unreviewed_direct_dependency_is_refused() {
        let root = temp_workspace("unreviewed", &[("port", "../../platform/port")]);
        std::fs::write(
            root.join("framework/keel/Cargo.toml"),
            "[package]\nname = \"keel\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             port = { path = \"../../platform/port\" }\nserde_json = \"1\"\n",
        )
        .unwrap();
        let violations = graph_violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("facade external serde_json")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_documented_old_name_is_refused() {
        let root = temp_workspace("alias", &[("port", "../../platform/port")]);
        std::fs::write(
            root.join("framework/keel/src/lib.rs"),
            "pub use port as kelson_port;\npub use port;\n",
        )
        .unwrap();
        let violations = graph_violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("is not #[doc(hidden)]")),
            "{violations:?}"
        );
    }

    // ---------------------------------------- SDK-001: registry bijection

    fn registry_fixture(tag: &str, lib: &str, registry_file: &str) -> std::path::PathBuf {
        let root = temp_workspace(tag, &[]);
        std::fs::write(root.join(FACADE_MEMBER).join("src/lib.rs"), lib).unwrap();
        std::fs::create_dir_all(root.join("platform/keel-contracts")).unwrap();
        std::fs::write(root.join(registry::REGISTRY_PATH), registry_file).unwrap();
        root
    }

    #[test]
    fn a_documented_export_without_a_registry_entry_is_refused() {
        let root = registry_fixture(
            "registry-missing",
            "pub use keel_port;\n",
            "[[api]]\nid = \"PORT-API-0001\"\napi = \"port::Port\"\n\
             stability = \"stable\"\nintroduced = \"0.1\"\n",
        );
        let violations = registry::violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("carries no facade entry")),
            "{violations:?}"
        );
    }

    #[test]
    fn write_preserves_a_reviewed_tier_and_mints_the_rest() {
        let root = registry_fixture(
            "registry-write",
            "pub use keel_port;\npub use keel_new;\n",
            "[[api]]\nid = \"PORT-API-0001\"\napi = \"port::Port\"\n\
             stability = \"stable\"\nintroduced = \"0.1\"\n\n\
             # ---- the facade surface (ADR 0031 §3) ----\n\n\
             [[api]]\nid = \"FACADE-API-0003\"\napi = \"keel::keel_port\"\n\
             stability = \"beta\"\nintroduced = \"0.1\"\nsurface = \"facade\"\n",
        );
        let count = registry::write(&root).expect("write succeeds");
        assert_eq!(count, 2);
        let raw = std::fs::read_to_string(root.join(registry::REGISTRY_PATH)).unwrap();
        assert!(
            raw.contains("id = \"FACADE-API-0003\"") && raw.contains("stability = \"beta\""),
            "the reviewed id and tier survive the rewrite: {raw}"
        );
        assert!(
            raw.contains("FACADE-API-0004") && raw.contains("keel::keel_new"),
            "a new export gets the next serial: {raw}"
        );
        assert_eq!(registry::violations(&root), Vec::<String>::new());
    }

    #[test]
    fn an_item_override_outside_the_documented_modules_is_refused() {
        let root = registry_fixture(
            "registry-override",
            "pub use keel_port;\n",
            "[[api]]\nid = \"FACADE-API-0001\"\napi = \"keel::keel_port\"\n\
             stability = \"stable\"\nintroduced = \"0.1\"\nsurface = \"facade\"\n\n\
             [[api]]\nid = \"FACADE-API-0002\"\napi = \"keel::keel_ghost::Thing\"\n\
             stability = \"beta\"\nintroduced = \"0.1\"\nsurface = \"facade\"\n",
        );
        let violations = registry::violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("outside the facade's documented modules")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_facade_record_above_the_marker_is_refused() {
        let root = registry_fixture(
            "registry-above-marker",
            "pub use keel_port;\n",
            "[[api]]\nid = \"FACADE-API-0001\"\napi = \"keel::keel_port\"\n\
             stability = \"stable\"\nintroduced = \"0.1\"\nsurface = \"facade\"\n",
        );
        let err = registry::write(&root).expect_err("a marker-less facade record is refused");
        assert!(err.contains("above the"), "{err}");
    }

    #[test]
    fn the_live_facade_closure_carries_no_engine() {
        // The freeze itself, against the real workspace (ADR 0031 §3).
        let root = crate::root_dir();
        let violations = graph_violations(root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }

    #[test]
    fn the_live_registry_matches_the_facade_surface() {
        // SDK-001 against the real workspace: every documented export has its
        // facade entry, and every facade entry names a documented export.
        let root = crate::root_dir();
        let violations = registry::violations(root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }
}
