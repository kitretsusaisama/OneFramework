//! Dev-loop change analysis (D21/D23).
//!
//! Three layers, each usable on its own:
//!
//! 1. [`classify`] maps one changed path to the semantic class that owns it.
//! 2. [`snapshot_tree`]/[`changed_between`] fingerprint every watched input by
//!    content — an mtime-preserving rewrite still counts as a change.
//! 3. [`unit_digests`]/[`unit_schedule`] fold the tree into content-digested
//!    compilation units, so `kelson dev` builds exactly the units whose
//!    semantics moved and cargo is skipped entirely when digests match the
//!    last successful build.
//!
//! The module is deliberately free of Cargo, clocks and environment reads:
//! the console owns the supervisor and the durable cache file, and xtask reads
//! the same classifier so the bench, the loop and the release gate cannot
//! drift apart.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::Serialize;
use sha2::Digest;

// ------------------------------------------------------------------ classify

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeClass {
    Ignored,
    Migration,
    Config,
    Flag,
    Route,
    Policy,
    ModuleManifest,
    ModuleSource,
    SdkContract,
    Kernel,
}

impl ChangeClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ignored => "ignored",
            Self::Migration => "migration",
            Self::Config => "config",
            Self::Flag => "flag",
            Self::Route => "route",
            Self::Policy => "policy",
            Self::ModuleManifest => "module-manifest",
            Self::ModuleSource => "module-source",
            Self::SdkContract => "sdk-contract",
            Self::Kernel => "kernel",
        }
    }

    /// Data-only classes are validated and activated in the running host;
    /// they never invoke Cargo (contract rows 1, 2, 3, 8).
    pub fn data_only(self) -> bool {
        matches!(
            self,
            Self::Config | Self::Flag | Self::Route | Self::Policy | Self::Migration
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Classification {
    pub path: String,
    pub class: ChangeClass,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    pub reason: String,
}

fn cls(path: &str, class: ChangeClass, reason: &str) -> Classification {
    Classification {
        path: path.to_string(),
        class,
        module: None,
        package: None,
        reason: reason.to_string(),
    }
}

/// Normalize an input path to a workspace-relative slash path.
pub fn normalize_path(root: &Path, raw: &str) -> String {
    let mut text = raw.replace('\\', "/");
    if let Ok(stripped) = Path::new(raw).strip_prefix(root) {
        text = stripped.to_string_lossy().replace('\\', "/");
    }
    while let Some(rest) = text.strip_prefix("./") {
        text = rest.to_string();
    }
    text
}

fn ignored(path: &str, reason: &str) -> Classification {
    cls(path, ChangeClass::Ignored, reason)
}

/// Classify one changed path. Rules are ordered from most specific to most
/// conservative; an unknown source file falls through to the kernel because
/// guessing "no rebuild" is the one mistake this classifier must not make.
pub fn classify(root: &Path, raw: &str) -> Classification {
    let path = normalize_path(root, raw);
    let lowered = path.to_ascii_lowercase();

    if path.is_empty() {
        return ignored(&path, "empty path");
    }
    if path.starts_with("target/")
        || path.contains("/target/")
        || path.starts_with("storage/")
        || path.starts_with(".git/")
        || path.starts_with(".qoder/")
        || path.starts_with("node_modules/")
    {
        return ignored(&path, "generated build/runtime output");
    }
    if lowered.ends_with(".swp")
        || lowered.ends_with('~')
        || lowered.ends_with(".tmp")
        || lowered.ends_with(".orig")
        || lowered.ends_with(".rej")
        || path
            .rsplit('/')
            .next()
            .is_some_and(|name| name == ".DS_Store" || name.starts_with(".#"))
    {
        return ignored(&path, "editor temporary file");
    }
    if path.starts_with("docs/")
        || path.starts_with("specs/")
        || path.starts_with("harness-tester/")
        || lowered.ends_with(".md")
        || path.starts_with(".github/")
    {
        return ignored(&path, "documentation");
    }
    // The architecture suite moved with its crate in R6; it is still the only
    // tree a change to which means "run the tests", not "rebuild the host".
    if path.starts_with("conformance/eghil-arch-validation/tests/") {
        return ignored(&path, "test-only change (run `kelson test`)");
    }

    // Module source and manifests: examples/app-<name>/...
    if let Some(rest) = path.strip_prefix("examples/app-") {
        let mut segments = rest.split('/');
        let name = segments.next().unwrap_or_default();
        let inner = segments.collect::<Vec<_>>().join("/");
        if name.is_empty() {
            return cls(&path, ChangeClass::Kernel, "application root changed");
        }
        if inner.starts_with("artifact/") {
            return ignored(&path, "generated module artifact");
        }
        let package = module_package(root, name);
        if inner == "module.toml" {
            return Classification {
                path: path.clone(),
                class: ChangeClass::ModuleManifest,
                module: Some(name.to_string()),
                package,
                reason: "manifest/schema declaration: validate compatibility; no build unless glue changes"
                    .into(),
            };
        }
        return Classification {
            path: path.clone(),
            class: ChangeClass::ModuleSource,
            module: Some(name.to_string()),
            package,
            reason: "module implementation: build only this module package and its closure".into(),
        };
    }

    if path.starts_with("config/") || path == "config.toml" || path == "kelson.toml" {
        return cls(
            &path,
            ChangeClass::Config,
            "configuration is parsed at boot and polled by the running host",
        );
    }
    if path == "flags.json" {
        return cls(
            &path,
            ChangeClass::Flag,
            "flag values are re-resolved on the next config poll",
        );
    }
    if path.starts_with("routes/") {
        return cls(
            &path,
            ChangeClass::Route,
            "route manifests compile into the in-memory route table",
        );
    }
    if path.starts_with("policies/") {
        return cls(
            &path,
            ChangeClass::Policy,
            "policy mappings validate against the action registry",
        );
    }
    if path.starts_with("database/migrations/") {
        return cls(
            &path,
            ChangeClass::Migration,
            "migrations validate only; SQL runs on an explicit migrate command",
        );
    }
    if path == "packages.toml" {
        return Classification {
            path: path.clone(),
            class: ChangeClass::ModuleManifest,
            module: None,
            package: None,
            reason: "package index: validate entries and pins; activation stays an explicit step"
                .into(),
        };
    }
    if path.starts_with("platform/eghil-contract/")
        || path.starts_with("platform/eghil-sdk/")
        || path.ends_with(".wit")
        || path.starts_with("wit/")
    {
        return cls(
            &path,
            ChangeClass::SdkContract,
            "module SDK/WIT contract: version the boundary and rebuild affected modules",
        );
    }

    let kernel_owned = path == "Cargo.toml"
        || path == "Cargo.lock"
        || path == "rust-toolchain.toml"
        || path == "deps-policy.toml"
        || path == "deny.toml"
        || path == "justfile"
        || path.starts_with("platform/")
        || path.starts_with("framework/")
        || path.starts_with("adapters/")
        || path.starts_with("automation/")
        || path.starts_with("tooling/")
        || path.starts_with("examples/");
    if kernel_owned {
        return cls(
            &path,
            ChangeClass::Kernel,
            "kernel-owned source: full build and controlled restart",
        );
    }

    if lowered.ends_with(".rs") || lowered.ends_with(".toml") {
        return cls(
            &path,
            ChangeClass::Kernel,
            "conservative fallback: an unknown source path rebuilds the kernel",
        );
    }
    ignored(&path, "not a watched build input")
}

/// The crate name a module directory builds, from its own manifest.
pub fn module_package(root: &Path, name: &str) -> Option<String> {
    let manifest = root
        .join("examples")
        .join(format!("app-{name}"))
        .join("Cargo.toml");
    let raw = std::fs::read_to_string(manifest).ok()?;
    let parsed: toml::Value = raw.parse().ok()?;
    parsed
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BuildScope {
    /// No Cargo invocation at all.
    None,
    /// Build only the affected module package(s).
    Modules,
    /// Rebuild the host and restart it under the supervisor.
    Host,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatchReport {
    pub changes: Vec<Classification>,
    pub scope: BuildScope,
    pub kernel_rebuild: bool,
    pub build_targets: Vec<String>,
    pub reason: String,
}

/// Fold a batch of changed paths into one build decision. Kernel wins over
/// contract, contract over module, module over data-only — the supervisor
/// performs exactly one build per debounced batch.
pub fn classify_batch(root: &Path, paths: &[String]) -> BatchReport {
    let mut changes: Vec<Classification> = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in paths {
        let change = classify(root, raw);
        if seen.insert(change.path.clone()) {
            changes.push(change);
        }
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));

    let classes: BTreeSet<ChangeClass> = changes.iter().map(|c| c.class).collect();
    let mut targets: BTreeSet<String> = changes
        .iter()
        .filter(|c| c.class == ChangeClass::ModuleSource)
        .filter_map(|c| c.package.clone())
        .collect();

    if classes.contains(&ChangeClass::Kernel) {
        return BatchReport {
            changes,
            scope: BuildScope::Host,
            kernel_rebuild: true,
            build_targets: vec!["kelson-demo".to_string()],
            reason: "kernel-owned source changed: full build, gates and controlled restart".into(),
        };
    }
    if classes.contains(&ChangeClass::SdkContract) {
        return BatchReport {
            changes,
            scope: BuildScope::Host,
            kernel_rebuild: true,
            build_targets: vec!["kelson-demo".to_string()],
            reason: "contract crates link into the host in this workspace layout, so the host rebuilds; separately compiled modules are versioned at the boundary".into(),
        };
    }
    if classes.contains(&ChangeClass::ModuleSource) {
        if targets.is_empty() {
            return BatchReport {
                changes,
                scope: BuildScope::Modules,
                kernel_rebuild: false,
                build_targets: Vec::new(),
                reason: "module source changed but no package name resolved from examples/app-<name>/Cargo.toml: the host must be rebuilt instead".into(),
            };
        }
        return BatchReport {
            changes,
            scope: BuildScope::Modules,
            kernel_rebuild: false,
            build_targets: targets.into_iter().collect(),
            reason: "module implementation changed: build only the affected package(s); the host keeps serving.".into(),
        };
    }
    if classes.is_empty() || classes.iter().all(|c| *c == ChangeClass::Ignored) {
        return BatchReport {
            changes,
            scope: BuildScope::None,
            kernel_rebuild: false,
            build_targets: Vec::new(),
            reason: "no watched build input changed".into(),
        };
    }
    targets.clear();
    BatchReport {
        changes,
        scope: BuildScope::None,
        kernel_rebuild: false,
        build_targets: Vec::new(),
        reason: "data-only change: validate in the running host; no Cargo invocation".into(),
    }
}

// ------------------------------------------------------------- fingerprints

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFingerprint {
    pub mtime_ns: u128,
    pub len: u64,
    pub digest: String,
}

pub const WATCHED_ROOTS: &[&str] = &[
    "config",
    // W11 R1–R6: every member now lives in a KSAE-ARCH-002 §3.4 group, so the
    // watch list is exactly those groups plus the runtime-declared roots.
    // `crates/` emptied in R5 and `applications/`, `runtime/`, `templates/`,
    // `testing/`, `xtask/`, `tests/` in R6 - watching them would subscribe to
    // directories this tree no longer has.
    "platform",
    "framework",
    "adapters",
    "examples",
    "automation",
    "tooling",
    "routes",
    "policies",
    "database/migrations",
];
pub const WATCHED_FILES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "kelson.toml",
    "config.toml",
    "flags.json",
    "packages.toml",
];

/// Hex SHA-256 of `bytes`, formatted identically to
/// `eghil_deployment::sha256_hex` (the analyzer cannot depend on the
/// deployment crate; a cross-crate test pins the encoding with the published
/// empty-string digest).
pub fn sha256_hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn ignored_for_watch(rel: &str) -> bool {
    rel.starts_with("target/")
        || rel.contains("/target/")
        || rel.starts_with("storage/")
        || rel.starts_with(".git/")
        || rel.starts_with(".qoder/")
        || rel.starts_with("node_modules/")
        || rel.contains("/artifact/")
        || rel.contains("/__pycache__/")
        || rel.ends_with(".swp")
        || rel.ends_with('~')
        || rel.ends_with(".tmp")
        || rel.ends_with(".pyc")
}

fn fingerprint_file(path: &Path) -> Option<FileFingerprint> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    let bytes = std::fs::read(path).ok()?;
    Some(FileFingerprint {
        mtime_ns: since.as_nanos(),
        len: meta.len(),
        digest: sha256_hex(&bytes),
    })
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, FileFingerprint>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if ignored_for_watch(&rel) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(root, &path, out, depth + 1);
        } else if kind.is_file() {
            if let Some(fp) = fingerprint_file(&path) {
                out.insert(rel, fp);
            }
        }
    }
}

/// Content fingerprints for every watched input. Digests (not just mtimes)
/// mean a rewritten file with a preserved timestamp still counts as a change.
pub fn snapshot_tree(root: &Path) -> BTreeMap<String, FileFingerprint> {
    let mut out = BTreeMap::new();
    for rel in WATCHED_ROOTS {
        let dir = root.join(rel);
        if dir.is_dir() {
            walk(root, &dir, &mut out, 0);
        }
    }
    for rel in WATCHED_FILES {
        let path = root.join(rel);
        if path.is_file() {
            if let Some(fp) = fingerprint_file(&path) {
                out.insert((*rel).to_string(), fp);
            }
        }
    }
    out
}

pub fn changed_between(
    before: &BTreeMap<String, FileFingerprint>,
    after: &BTreeMap<String, FileFingerprint>,
) -> Vec<String> {
    let mut changed = BTreeSet::new();
    for (path, fp) in after {
        if before.get(path) != Some(fp) {
            changed.insert(path.clone());
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) {
            changed.insert(path.clone());
        }
    }
    changed.into_iter().collect()
}

/// Digest of an arbitrary source tree (the fused package has a `src/` layout
/// no workspace classifier knows about). Same exclusions as the watcher, but
/// every remaining file counts — a cache key may never ignore an input.
pub fn tree_digest(root: &Path) -> String {
    let mut files = BTreeMap::new();
    walk(root, root, &mut files, 0);
    let mut material = String::new();
    for (path, fp) in &files {
        material.push_str(path);
        material.push('\0');
        material.push_str(&fp.digest);
        material.push('\n');
    }
    sha256_hex(material.as_bytes())
}

// ------------------------------------------------------------------- units

pub const UNIT_KERNEL: &str = "kernel";
pub const UNIT_CONFIG: &str = "config";
pub const UNIT_FLAGS: &str = "flags";
pub const UNIT_ROUTES: &str = "routes";
pub const UNIT_POLICIES: &str = "policies";
pub const UNIT_MIGRATIONS: &str = "migrations";
pub const MODULE_UNIT_PREFIX: &str = "module:";

/// The compilation unit a classified path belongs to. Data-only units exist
/// so a reverted config file is noticed without building anything; ignored
/// paths belong to no unit at all.
pub fn unit_of(change: &Classification) -> Option<String> {
    match change.class {
        ChangeClass::Ignored => None,
        ChangeClass::ModuleSource | ChangeClass::ModuleManifest => change
            .module
            .as_ref()
            .map(|m| format!("{MODULE_UNIT_PREFIX}{m}")),
        ChangeClass::Config => Some(UNIT_CONFIG.to_string()),
        ChangeClass::Flag => Some(UNIT_FLAGS.to_string()),
        ChangeClass::Route => Some(UNIT_ROUTES.to_string()),
        ChangeClass::Policy => Some(UNIT_POLICIES.to_string()),
        ChangeClass::Migration => Some(UNIT_MIGRATIONS.to_string()),
        // The contract links into the host in this layout, so it belongs to
        // the kernel unit rather than pretending to be separately compilable.
        ChangeClass::SdkContract | ChangeClass::Kernel => Some(UNIT_KERNEL.to_string()),
    }
}

/// Content digest per unit over every watched input. Sorted path+digest
/// material means the digest is order-independent and reverting a file
/// restores the earlier digest exactly — the property the scheduler relies
/// on to skip a rebuild after an edit is undone.
pub fn unit_digests(root: &Path) -> BTreeMap<String, String> {
    let snapshot = snapshot_tree(root);
    let mut groups: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (path, fp) in snapshot {
        let change = classify(root, &path);
        if let Some(unit) = unit_of(&change) {
            groups.entry(unit).or_default().push((path, fp.digest));
        }
    }
    groups
        .into_iter()
        .map(|(unit, mut files)| {
            files.sort();
            let mut material = String::with_capacity(unit.len() + 1 + files.len() * 96);
            material.push_str(&unit);
            material.push('\n');
            for (path, digest) in files {
                material.push_str(&path);
                material.push('\0');
                material.push_str(&digest);
                material.push('\n');
            }
            (unit, sha256_hex(material.as_bytes()))
        })
        .collect()
}

/// Workspace-wide source identity for build-cache keys: the unit digests,
/// which already cover every watched input.
pub fn workspace_source_digest(root: &Path) -> String {
    let digests = unit_digests(root);
    let mut material = String::new();
    for (unit, digest) in &digests {
        material.push_str(unit);
        material.push('=');
        material.push_str(digest);
        material.push('\n');
    }
    sha256_hex(material.as_bytes())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnitDecision {
    pub unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub scope: BuildScope,
    pub reason: String,
}

/// One dirty unit and what owning it costs. The supervisor performs exactly
/// one Cargo invocation per distinct target named here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnitSchedule {
    pub decisions: Vec<UnitDecision>,
    pub unchanged: Vec<String>,
    pub units_total: usize,
    pub scope: BuildScope,
    pub kernel_rebuild: bool,
    pub module_targets: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_target: Option<String>,
    pub reason: String,
    /// Current digest per unit, so the supervisor can record exactly the
    /// units whose build succeeded without re-walking the tree.
    pub digests: BTreeMap<String, String>,
}

impl UnitSchedule {
    /// Every Cargo target the schedule asks for, modules first: a module
    /// artifact can be rebuilt while the current host keeps serving, and a
    /// host restart should pick up every artifact that is current.
    pub fn build_targets(&self) -> Vec<String> {
        let mut targets = self.module_targets.clone();
        if let Some(host) = &self.host_target {
            targets.push(host.clone());
        }
        targets
    }

    pub fn dirty_units(&self) -> Vec<String> {
        self.decisions.iter().map(|d| d.unit.clone()).collect()
    }
}

/// Compare the tree against the last successful per-unit digests.
pub fn unit_schedule(root: &Path, last_success: &BTreeMap<String, String>) -> UnitSchedule {
    let digests = unit_digests(root);
    let mut names: BTreeSet<String> = digests.keys().cloned().collect();
    names.extend(last_success.keys().cloned());

    let mut decisions = Vec::new();
    let mut unchanged = Vec::new();
    for unit in names {
        let current = digests.get(&unit);
        let previous = last_success.get(&unit);
        if current == previous {
            unchanged.push(unit);
            continue;
        }
        if current.is_none() {
            decisions.push(UnitDecision {
                unit,
                target: None,
                scope: BuildScope::None,
                reason: "unit disappeared: its files were removed, so there is nothing to build"
                    .into(),
            });
            continue;
        }
        if unit == UNIT_KERNEL {
            decisions.push(UnitDecision {
                unit,
                target: Some("kelson-demo".into()),
                scope: BuildScope::Host,
                reason:
                    "kernel-owned unit content changed: rebuild the host and restart it under supervision"
                        .into(),
            });
            continue;
        }
        if let Some(name) = unit.strip_prefix(MODULE_UNIT_PREFIX) {
            match module_package(root, name) {
                Some(package) => decisions.push(UnitDecision {
                    unit,
                    target: Some(package),
                    scope: BuildScope::Modules,
                    reason: "module unit content changed: rebuild this package only; activation stays explicit".into(),
                }),
                None => decisions.push(UnitDecision {
                    unit,
                    target: Some("kelson-demo".into()),
                    scope: BuildScope::Host,
                    reason: "module unit changed but its manifest no longer names a package: rebuild the host to fail honestly".into(),
                }),
            }
            continue;
        }
        decisions.push(UnitDecision {
            unit,
            target: None,
            scope: BuildScope::None,
            reason: "data-only unit content changed: the running host absorbs it on its next poll"
                .into(),
        });
    }

    let kernel_rebuild = decisions.iter().any(|d| d.scope == BuildScope::Host);
    let host_target = decisions
        .iter()
        .find(|d| d.scope == BuildScope::Host)
        .and_then(|d| d.target.clone());
    let module_targets: Vec<String> = decisions
        .iter()
        .filter(|d| d.scope == BuildScope::Modules)
        .filter_map(|d| d.target.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let scope = if kernel_rebuild {
        BuildScope::Host
    } else if !module_targets.is_empty() {
        BuildScope::Modules
    } else {
        BuildScope::None
    };
    let reason = if decisions.is_empty() {
        "every watched unit matches the last successful build: no Cargo invocation".to_string()
    } else {
        let mut parts = Vec::new();
        if kernel_rebuild {
            parts.push("host rebuild + controlled restart");
        }
        if !module_targets.is_empty() {
            parts.push("module package rebuild");
        }
        let data_only = decisions
            .iter()
            .filter(|d| d.scope == BuildScope::None)
            .count();
        if data_only > 0 {
            parts.push("data-only changes absorbed in the running host");
        }
        format!(
            "{} of {} unit(s) changed since the last successful build: {}",
            decisions.len(),
            unchanged.len() + decisions.len(),
            parts.join(", ")
        )
    };

    UnitSchedule {
        decisions,
        unchanged,
        units_total: digests.len(),
        scope,
        kernel_rebuild,
        module_targets,
        host_target,
        reason,
        digests,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-devloop-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    fn module(root: &Path, name: &str) {
        write(
            root,
            &format!("examples/app-{name}/Cargo.toml"),
            &format!("[package]\nname = \"kelson-mod-{name}\"\nversion = \"0.1.0\"\n"),
        );
        write(
            root,
            &format!("examples/app-{name}/src/lib.rs"),
            "pub fn boot() {}\n",
        );
    }

    #[test]
    fn sha256_hex_matches_the_published_empty_digest() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn classify_maps_the_contract_classes() {
        let root = fixture_root("classify");
        module(&root, "billing");
        write(&root, "config/dev.toml", "[app]\n");
        write(&root, "routes/api.toml", "[[route]]\n");
        write(
            &root,
            "examples/eghil-host-demo/src/lib.rs",
            "fn boot() {}\n",
        );
        write(&root, "target/debug/out.o", "obj\n");
        write(&root, "docs/note.md", "# note\n");

        let source = classify(&root, "examples/app-billing/src/refund.rs");
        assert_eq!(source.class, ChangeClass::ModuleSource);
        assert_eq!(source.package.as_deref(), Some("kelson-mod-billing"));
        assert_eq!(
            unit_of(&source).as_deref(),
            Some("module:billing"),
            "module files group under their directory, not their crate name"
        );

        assert_eq!(
            classify(&root, "config/dev.toml").class,
            ChangeClass::Config
        );
        assert!(classify(&root, "config/dev.toml").class.data_only());
        assert_eq!(classify(&root, "routes/api.toml").class, ChangeClass::Route);
        assert_eq!(
            classify(&root, "examples/eghil-host-demo/src/lib.rs").class,
            ChangeClass::Kernel
        );
        // The members landed in the §3.4 groups, so kernel ownership is stated
        // by those prefixes. Asserting the reason is the point: every `.rs`
        // reaches ChangeClass::Kernel somehow, and a path that arrives there by
        // the conservative fallback is a path no rule covers.
        for landed in ["platform/eghil-core/src/lib.rs", "framework/eghil/src/lib.rs"] {
            let change = classify(&root, landed);
            assert_eq!(change.class, ChangeClass::Kernel, "{landed}");
            assert!(
                change.reason.contains("kernel-owned"),
                "{landed} should reach the kernel by rule, not by fallback: {}",
                change.reason
            );
        }
        assert_eq!(
            classify(&root, "platform/eghil-contract/src/lib.rs").class,
            ChangeClass::SdkContract
        );
        assert_eq!(
            classify(&root, "target/debug/out.o").class,
            ChangeClass::Ignored
        );
        assert_eq!(classify(&root, "docs/note.md").class, ChangeClass::Ignored);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_fingerprinter_ignores_generated_outputs_and_detects_real_edits() {
        let root = fixture_root("fp");
        write(&root, "examples/app-billing/src/lib.rs", "v1\n");
        write(&root, "examples/app-billing/artifact/guest.wasm", "bytes\n");
        write(&root, "target/debug/out.o", "obj\n");
        write(&root, "storage/framework/dev.json", "{}\n");
        write(&root, "config/dev.toml", "[app]\n");
        let before = snapshot_tree(&root);
        assert!(before.contains_key("examples/app-billing/src/lib.rs"));
        assert!(before.contains_key("config/dev.toml"));
        assert!(
            !before.keys().any(|p| p.contains("/artifact/")
                || p.starts_with("target/")
                || p.starts_with("storage/")),
            "generated outputs never trigger a rebuild: {:?}",
            before.keys().collect::<Vec<_>>()
        );

        write(&root, "examples/app-billing/src/lib.rs", "v2\n");
        let after = snapshot_tree(&root);
        assert_eq!(
            changed_between(&before, &after),
            vec!["examples/app-billing/src/lib.rs".to_string()],
            "one edit, one changed path"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn unit_digests_are_content_addressed_and_a_revert_restores_them() {
        let root = fixture_root("units-revert");
        module(&root, "billing");
        module(&root, "catalog");
        write(&root, "config/dev.toml", "[app]\nname = \"v1\"\n");
        write(
            &root,
            "examples/eghil-host-demo/src/lib.rs",
            "fn boot() {}\n",
        );

        let before = unit_digests(&root);
        assert_eq!(
            before.keys().cloned().collect::<Vec<_>>(),
            vec![
                "config".to_string(),
                "kernel".to_string(),
                "module:billing".to_string(),
                "module:catalog".to_string()
            ]
        );

        write(&root, "config/dev.toml", "[app]\nname = \"v2\"\n");
        let edited = unit_digests(&root);
        assert_ne!(edited["config"], before["config"]);
        assert_eq!(edited["module:billing"], before["module:billing"]);
        assert_eq!(edited["module:catalog"], before["module:catalog"]);
        assert_eq!(edited["kernel"], before["kernel"]);

        write(&root, "config/dev.toml", "[app]\nname = \"v1\"\n");
        assert_eq!(
            unit_digests(&root),
            before,
            "reverting the bytes restores every unit digest exactly"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn one_module_edit_schedules_only_that_package() {
        let root = fixture_root("units-module");
        module(&root, "billing");
        module(&root, "catalog");
        write(&root, "config/dev.toml", "[app]\n");
        let baseline = unit_digests(&root);

        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn boot() { }\n",
        );
        let schedule = unit_schedule(&root, &baseline);
        assert_eq!(schedule.scope, BuildScope::Modules);
        assert!(!schedule.kernel_rebuild);
        assert_eq!(
            schedule.module_targets,
            vec!["kelson-mod-billing".to_string()]
        );
        assert_eq!(
            schedule.build_targets(),
            vec!["kelson-mod-billing".to_string()]
        );
        assert_eq!(schedule.decisions.len(), 1, "{:?}", schedule.decisions);
        assert_eq!(schedule.decisions[0].unit, "module:billing");
        assert_eq!(schedule.units_total, 3);
        assert!(schedule.unchanged.contains(&"module:catalog".to_string()));
        assert!(schedule.reason.contains("1 of 3 unit(s) changed"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_kernel_edit_schedules_a_host_rebuild() {
        let root = fixture_root("units-kernel");
        module(&root, "billing");
        let baseline = unit_digests(&root);
        write(&root, "platform/eghil-core/src/lib.rs", "fn core() {}\n");
        let schedule = unit_schedule(&root, &baseline);
        assert_eq!(schedule.scope, BuildScope::Host);
        assert!(schedule.kernel_rebuild);
        assert_eq!(schedule.host_target.as_deref(), Some("kelson-demo"));
        assert!(schedule.module_targets.is_empty());
        assert_eq!(schedule.decisions.len(), 1);
        assert_eq!(schedule.decisions[0].unit, UNIT_KERNEL);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_data_only_edit_schedules_no_cargo() {
        let root = fixture_root("units-data");
        module(&root, "billing");
        write(&root, "config/dev.toml", "[app]\n");
        let baseline = unit_digests(&root);
        write(&root, "config/dev.toml", "[app]\nname = \"dev\"\n");
        write(&root, "routes/api.toml", "[[route]]\n");
        let schedule = unit_schedule(&root, &baseline);
        assert_eq!(schedule.scope, BuildScope::None);
        assert!(!schedule.kernel_rebuild);
        assert_eq!(schedule.build_targets(), Vec::<String>::new());
        assert_eq!(schedule.decisions.len(), 2);
        assert!(schedule
            .decisions
            .iter()
            .all(|d| d.scope == BuildScope::None));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_unchanged_tree_skips_cargo_entirely() {
        let root = fixture_root("units-quiet");
        module(&root, "billing");
        write(&root, "config/dev.toml", "[app]\n");
        let baseline = unit_digests(&root);
        let schedule = unit_schedule(&root, &baseline);
        assert_eq!(schedule.scope, BuildScope::None);
        assert!(schedule.decisions.is_empty());
        assert!(schedule.reason.contains("every watched unit matches"));
        assert_eq!(schedule.unchanged.len(), schedule.units_total);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_first_run_with_no_cache_treats_every_unit_as_changed() {
        let root = fixture_root("units-cold");
        module(&root, "billing");
        write(&root, "config/dev.toml", "[app]\n");
        let schedule = unit_schedule(&root, &BTreeMap::new());
        assert_eq!(schedule.decisions.len(), 2, "{:?}", schedule.decisions);
        assert_eq!(schedule.scope, BuildScope::Modules);
        assert_eq!(schedule.unchanged.len(), 0);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_removed_unit_is_reported_without_a_build() {
        let root = fixture_root("units-removed");
        module(&root, "billing");
        let baseline = unit_digests(&root);
        std::fs::remove_dir_all(root.join("examples/app-billing")).unwrap();
        let schedule = unit_schedule(&root, &baseline);
        assert_eq!(schedule.scope, BuildScope::None);
        assert_eq!(schedule.decisions.len(), 1);
        assert!(schedule.decisions[0].reason.contains("disappeared"));
        assert_eq!(schedule.build_targets(), Vec::<String>::new());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn tree_digest_covers_a_standalone_layout() {
        let root = fixture_root("tree");
        write(&root, "Cargo.toml", "[package]\nname = \"app\"\n");
        write(&root, "src/lib.rs", "pub fn one() {}\n");
        let before = tree_digest(&root);
        write(&root, "src/lib.rs", "pub fn two() {}\n");
        assert_ne!(tree_digest(&root), before);
        let after = tree_digest(&root);
        write(&root, "target/debug/junk", "junk\n");
        assert_eq!(
            tree_digest(&root),
            after,
            "generated build output never enters the key"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// W17: the watched roots and source extensions are the analyzer's
    /// declared inputs. A source-typed file under a watched root that the
    /// classifier would ignore is an undeclared input and fails this test —
    /// the dev loop must not have a third state where a real input is
    /// silently skipped. `target/`, `storage/` and documentation are not
    /// build inputs; generated module artifacts and editor temporaries are
    /// ignored by declared rule.
    #[test]
    fn an_undeclared_source_input_under_a_watched_root_fails_the_analyzer_tests() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("automation/eghil-analyzer sits two levels below the workspace root");
        let watched = [
            "platform",
            "framework",
            "adapters",
            "automation",
            "tooling",
            "examples",
            "config",
            "routes",
            "policies",
            "database/migrations",
        ];
        let source_extensions = [
            "rs", "toml", "wit", "json", "sql", "html", "css", "js", "ts", "yaml", "yml", "sh",
            "ps1", "wasm",
        ];
        let mut files = Vec::new();
        for dir in watched {
            collect_files(&root.join(dir), root, &mut files);
        }
        let mut ignored = Vec::new();
        for rel in &files {
            let has_source_extension = Path::new(rel)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    source_extensions.contains(&extension.to_ascii_lowercase().as_str())
                });
            if !has_source_extension {
                continue;
            }
            let change = classify(root, rel);
            if change.class != ChangeClass::Ignored {
                continue;
            }
            if matches!(
                change.reason.as_str(),
                "generated module artifact" | "editor temporary file"
            ) {
                continue;
            }
            ignored.push(format!("{rel} ({})", change.reason));
        }
        assert!(
            ignored.is_empty(),
            "source files under watched roots that the analyzer would ignore: {ignored:#?}"
        );

        for rel in [
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "deny.toml",
            "deps-policy.toml",
            "justfile",
            "packages.toml",
            "flags.json",
        ] {
            if root.join(rel).exists() {
                assert_ne!(
                    classify(root, rel).class,
                    ChangeClass::Ignored,
                    "{rel} is a declared input"
                );
            }
        }
    }

    fn collect_files(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if matches!(
                    name.as_str(),
                    "target" | "storage" | ".git" | "node_modules"
                ) {
                    continue;
                }
                collect_files(&path, root, out);
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}
