//! D20 — upgrade & adaptation engine.
//!
//! The contract this module enforces is deliberately narrow and machine
//! checkable: an upgrade changes the project's single `kelson` dependency,
//! applies registry-approved codemods, and must leave the project's boot
//! contract byte-for-byte identical unless a codemod *declares* the contract
//! dimension it moves. A declared surface delta is recorded; an undeclared
//! one reverts every byte the transaction touched.
//!
//! Pipeline: plan (read-only) -> pre-gate -> byte backup -> manifest/profile
//! rewrite -> codemods -> wasm drift re-validation -> post-gate -> report.
//! Any failure restores the originals from an on-disk backup and leaves the
//! report as evidence. The report and plan files are the only files that
//! survive a rollback (they are evidence, not project state).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use keel_contracts::api_registry::{AdaptationRule, ApiEntry};
use keel_deployment::install::InstallManifest;
use keel_registry::ModuleManifest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::KELSON_DIST_VERSION;

/// Machine-readable plan written by `--dry-run` / `--apply`.
pub const PLAN_FILE: &str = "kelson-upgrade-plan.json";
/// Evidence artifact written by `--apply` (success or rollback).
pub const REPORT_FILE: &str = "kelson-upgrade-report.json";
/// Where before-images live, one directory per transaction.
pub const BACKUP_ROOT: &str = "storage/framework/upgrades";
/// Schema tag on both artifacts; a future engine refuses what it does not know.
pub const UPGRADE_SCHEMA: u32 = 1;

// ------------------------------------------------------------------- options

#[derive(Debug, Clone, Default)]
pub struct UpgradeOptions {
    /// Target framework version; defaults to the version this CLI ships.
    pub to: Option<String>,
    /// Point the `kelson` dependency at a fused package or a checkout.
    pub deps_root: Option<String>,
    /// A MAJOR jump is refused unless this is set *and* the API-stability
    /// decision document names the target version.
    pub allow_breaking: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ApplyOptions {
    /// Test hook: fail at a named step. Never set by the CLI.
    pub fault_at: Option<String>,
    pub allow_breaking: bool,
}

// -------------------------------------------------------------------- models

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencySpec {
    /// The rendered `kelson = { ... }` line as written.
    pub line: String,
    pub package: Option<String>,
    pub path: Option<String>,
    pub version: Option<String>,
    pub features: Vec<String>,
    /// Version the dependency actually resolves to (pin, or path manifest).
    pub resolved: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub file: String,
    pub line_before: Option<String>,
    pub line_after: Option<String>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedCodemod {
    pub id: String,
    pub api: String,
    pub adr: String,
    pub file: String,
    pub find: String,
    pub replace: String,
    pub dimension: Option<String>,
    pub note: Option<String>,
    /// Occurrences found at plan time.
    pub matches: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WasmGuestPlan {
    pub name: String,
    pub version: String,
    pub binary: String,
    pub sidecar: String,
    pub binary_sha256: String,
    pub sidecar_sha256: String,
    pub needs_recompile: bool,
    pub recompile_dir: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractCounts {
    pub modules: usize,
    pub routes: usize,
    pub views: usize,
    pub events: usize,
    pub capabilities: usize,
    pub migrations: usize,
    pub wasm_guests: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractSurface {
    pub graph: String,
    pub routes: String,
    pub views: String,
    pub events: String,
    pub capabilities: String,
    pub config: String,
    pub profile: String,
    pub migrations: String,
    pub packages: String,
    #[serde(default)]
    pub counts: ContractCounts,
}

impl ContractSurface {
    /// Capture the boot contract from the tree. Fails closed: a manifest that
    /// does not parse, a graph that does not compile, or a package index that
    /// does not load is a broken contract, not an empty one.
    pub fn capture(root: &Path) -> Result<Self, String> {
        let manifests = project_manifests(root)?;
        let graph =
            keel_registry::PlatformGraph::compile(manifests.clone()).map_err(|violations| {
                let lines: Vec<String> = violations
                    .iter()
                    .map(|v| format!("{}: {}", v.code, v.message))
                    .collect();
                format!("platform graph does not compile: {}", lines.join("; "))
            })?;

        let mut modules: Vec<Value> = Vec::new();
        let mut routes: Vec<Value> = Vec::new();
        let mut views: Vec<Value> = Vec::new();
        let mut events: Vec<Value> = Vec::new();
        let mut capabilities: Vec<Value> = Vec::new();
        for m in &graph.modules {
            modules.push(json!({
                "name": m.name(),
                "version": m.module.version,
                "api": m.module.api,
                "plane": format!("{:?}", m.module.plane),
                "maturity": format!("{:?}", m.module.maturity),
            }));
            for r in &m.routes {
                routes.push(json!({
                    "module": m.name(),
                    "method": r.method,
                    "path": r.path,
                    "operation": r.operation,
                    "capability": r.capability,
                    "version": r.version,
                    "name": r.name,
                    "view": r.view,
                    "view_model": r.view_model,
                    "plane": r.plane,
                    "deprecated": r.deprecated,
                    "public": r.public,
                }));
                if let Some(view) = &r.view {
                    views.push(json!({
                        "module": m.name(),
                        "view": view,
                        "view_model": r.view_model,
                    }));
                }
            }
            for e in &m.events {
                events.push(json!({ "module": m.name(), "name": e.name, "stream": e.stream }));
            }
            for (cap, spec) in &m.capabilities {
                capabilities.push(json!({
                    "module": m.name(),
                    "capability": cap,
                    "profile": format!("{:?}", spec.profile),
                    "inputs": spec.inputs,
                }));
            }
        }
        sort_values(&mut modules);
        sort_values(&mut routes);
        sort_values(&mut views);
        sort_values(&mut events);
        sort_values(&mut capabilities);

        let mut graph_input = modules.clone();
        graph_input.push(json!({ "routes": routes }));
        graph_input.push(json!({ "views": views }));
        graph_input.push(json!({ "events": events }));
        graph_input.push(json!({ "capabilities": capabilities }));

        let config = hash_files(root, &["config"], &["toml"])?;
        let profile = hash_named_files(root, &[Path::new("kelson.toml")])?;
        let migrations = migration_inventory(root)?;
        let packages = package_inventory(root)?;
        let views_files = hash_files(root, &["resources/views"], &["html", "htm"])?;

        let counts = ContractCounts {
            modules: modules.len(),
            routes: routes.len(),
            views: views.len(),
            events: events.len(),
            capabilities: capabilities.len(),
            migrations: migrations.1,
            wasm_guests: packages.2,
        };
        Ok(Self {
            graph: hash_json(&json!(graph_input)),
            routes: hash_json(&json!(routes)),
            views: hash_json(&json!([views, views_files])),
            events: hash_json(&json!(events)),
            capabilities: hash_json(&json!(capabilities)),
            config: config.0,
            profile: profile.0,
            migrations: migrations.0,
            packages: packages.0,
            counts,
        })
    }

    /// Names of the boot-contract dimensions that differ.
    pub fn diffs(&self, other: &Self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.graph != other.graph {
            out.push("graph");
        }
        if self.routes != other.routes {
            out.push("routes");
        }
        if self.views != other.views {
            out.push("views");
        }
        if self.events != other.events {
            out.push("events");
        }
        if self.capabilities != other.capabilities {
            out.push("capabilities");
        }
        if self.config != other.config {
            out.push("config");
        }
        if self.profile != other.profile {
            out.push("profile");
        }
        if self.migrations != other.migrations {
            out.push("migrations");
        }
        if self.packages != other.packages {
            out.push("packages");
        }
        out
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationPlan {
    /// Version recorded in `storage/framework/release.json`, when present.
    pub release_version: Option<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradePlan {
    pub schema: u32,
    pub project: String,
    pub root: String,
    pub generated_at: String,
    pub from: DependencySpec,
    pub to: DependencySpec,
    /// `none` | `patch` | `minor` | `major` | `path` | `unknown`.
    pub change: String,
    pub requires_allow_breaking: bool,
    pub up_to_date: bool,
    pub manifest: FileChange,
    pub profile: FileChange,
    pub codemods: Vec<PlannedCodemod>,
    pub migrations: MigrationPlan,
    pub wasm: Vec<WasmGuestPlan>,
    pub contract: ContractSurface,
    pub allowed_delta: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRecord {
    pub name: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeReport {
    pub schema: u32,
    pub project: String,
    pub from: String,
    pub to: String,
    pub applied_at: String,
    /// `applied` | `no-op` | `rolled-back`.
    pub outcome: String,
    pub steps: Vec<StepRecord>,
    pub contract_before: ContractSurface,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_after: Option<ContractSurface>,
    #[serde(default)]
    pub accepted_delta: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    pub backup: String,
    pub build_verified: bool,
    pub notes: Vec<String>,
}

// ------------------------------------------------------------------ versions

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw
        .trim()
        .trim_start_matches('=')
        .split('-')
        .next()
        .unwrap_or("");
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn cmp_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    keel_deployment::install::compare_versions(
        a.trim_start_matches('='),
        b.trim_start_matches('='),
    )
    .ok()
}

fn change_class(from: Option<&str>, to: &str) -> String {
    let Some(from) = from else {
        return "unknown".into();
    };
    if from.trim_start_matches('=') == to.trim_start_matches('=') {
        return "none".into();
    }
    let (Some(a), Some(b)) = (parse_semver(from), parse_semver(to)) else {
        return "unknown".into();
    };
    if a.0 != b.0 {
        "major".into()
    } else if a.1 != b.1 {
        "minor".into()
    } else if a.2 != b.2 {
        "patch".into()
    } else {
        "none".into()
    }
}

/// Previous minor on the same major line, for the N-1 compatibility report.
pub fn previous_minor(version: &str) -> Option<String> {
    let (major, minor, _) = parse_semver(version)?;
    if minor == 0 {
        return None;
    }
    Some(format!("{major}.{}.0", minor - 1))
}

/// Two lines `kelson about` prints: what interoperates, and how upgrades gate.
pub fn compatibility_lines(current: &str) -> (String, String) {
    let n_minus_one = previous_minor(current)
        .map(|v| format!("v{v} (previous minor)"))
        .unwrap_or_else(|| "none (first minor on this major line)".to_string());
    let support = format!(
        "projects pinned v{current} and {n_minus_one} upgrade with `kelson upgrade`; \
         newer MAJOR lines require --allow-breaking"
    );
    let policy = "PATCH/MINOR auto-apply behind a contract-regression gate; \
                  MAJOR needs --allow-breaking + a docs/API-STABILITY.md decision"
        .to_string();
    (support, policy)
}

// --------------------------------------------------------------- dependency

/// Read the project's one `kelson` dependency. Absent is a hard error: the
/// upgrade engine only ever moves projects that carry the generated shape.
pub fn read_dependency(root: &Path) -> Result<DependencySpec, String> {
    let manifest = root.join("Cargo.toml");
    let raw =
        std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| format!("{}: {e}", manifest.display()))?;
    let table = parsed
        .get("dependencies")
        .and_then(|d| d.get("kelson"))
        .ok_or_else(|| {
            format!(
                "{} has no [dependencies].kelson — this is not a generated kelson project \
                 (run `kelson upgrade` in the project root)",
                manifest.display()
            )
        })?;
    let line_index = find_dep_line_index(&raw)?;
    let line = raw
        .lines()
        .nth(line_index)
        .unwrap_or_default()
        .trim()
        .to_string();
    let mut spec = DependencySpec {
        line,
        package: None,
        path: None,
        version: None,
        features: Vec::new(),
        resolved: None,
    };
    match table {
        toml::Value::String(version) => {
            spec.version = Some(version.trim_start_matches('=').to_string());
        }
        toml::Value::Table(t) => {
            spec.package = t
                .get("package")
                .and_then(|p| p.as_str())
                .map(str::to_string);
            spec.version = t
                .get("version")
                .and_then(|v| v.as_str())
                .map(|v| v.trim_start_matches('=').to_string());
            spec.path = t.get("path").and_then(|p| p.as_str()).map(str::to_string);
            spec.features = t
                .get("features")
                .and_then(|f| f.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|f| f.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
        }
        _ => {
            return Err(format!(
                "{} [dependencies].kelson is neither a version string nor a table",
                manifest.display()
            ))
        }
    }
    if let Some(path) = &spec.path {
        let dir = resolve_relative(root, path);
        spec.resolved = read_package_version(&dir)?;
    } else {
        spec.resolved = spec.version.clone();
    }
    Ok(spec)
}

fn read_package_version(dir: &Path) -> Result<Option<String>, String> {
    let manifest = dir.join("Cargo.toml");
    let raw =
        std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| format!("{}: {e}", manifest.display()))?;
    Ok(parsed
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .map(str::to_string))
}

fn resolve_relative(root: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

fn find_dep_line_index(raw: &str) -> Result<usize, String> {
    let mut table = String::new();
    for (index, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            table = trimmed.to_string();
            continue;
        }
        if table == "[dependencies]" {
            if let Some(rest) = trimmed.strip_prefix("kelson") {
                if rest.trim_start().starts_with('=') {
                    if !trimmed.contains('{') || !trimmed.ends_with('}') {
                        return Err(
                            "the `kelson` dependency must be a one-line inline table for the \
                             upgrader to rewrite it safely"
                                .into(),
                        );
                    }
                    return Ok(index);
                }
            }
        }
    }
    Err("[dependencies] has no single-line `kelson = ...` entry".into())
}

fn render_dep_line(
    package: Option<&str>,
    path: Option<&str>,
    version: Option<&str>,
    features: &[String],
) -> String {
    let mut parts = Vec::new();
    if let Some(package) = package {
        parts.push(format!("package = \"{package}\""));
    }
    if let Some(path) = path {
        parts.push(format!("path = \"{}\"", crate::toml_path(Path::new(path))));
    } else if let Some(version) = version {
        let pin = if version.starts_with('=') {
            version.to_string()
        } else {
            format!("={version}")
        };
        parts.push(format!("version = \"{pin}\""));
    }
    if !features.is_empty() {
        let list = features
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("features = [{list}]"));
    }
    format!("kelson = {{ {} }}", parts.join(", "))
}

/// Rewrite exactly the `kelson` line. Every other byte is preserved.
fn rewrite_dep_line(raw: &str, new_line: &str) -> Result<String, String> {
    let index = find_dep_line_index(raw)?;
    let mut lines: Vec<&str> = raw.lines().collect();
    lines[index] = new_line;
    let mut out = lines.join("\n");
    if raw.ends_with('\n') {
        out.push('\n');
    }
    let parsed: toml::Value = out
        .parse()
        .map_err(|e| format!("rewritten manifest does not parse: {e}"))?;
    let deps = parsed
        .get("dependencies")
        .and_then(|d| d.as_table())
        .ok_or_else(|| "rewritten manifest lost [dependencies]".to_string())?;
    if deps.len() != 1 || !deps.contains_key("kelson") {
        return Err("rewritten manifest must keep exactly one dependency (`kelson`)".into());
    }
    Ok(out)
}

fn target_dependency(
    root: &Path,
    current: &DependencySpec,
    options: &UpgradeOptions,
    notes: &mut Vec<String>,
) -> Result<DependencySpec, String> {
    let to_version = options
        .to
        .as_ref()
        .map(|v| v.trim().trim_start_matches('=').to_string());
    if let Some(raw) = &options.deps_root {
        let dep = crate::classify_deps_root(raw).map_err(|e| format!("{e:#}"))?;
        let (package, path) = match dep {
            crate::KelsonDep::FusedPath(path) => (None, path),
            crate::KelsonDep::UmbrellaPath(path) => (Some("keel".to_string()), path),
            crate::KelsonDep::Version => {
                return Err("--deps-root resolved to version mode; pass a package directory".into())
            }
        };
        let resolved = read_package_version(&path)?;
        if let (Some(want), Some(got)) = (&to_version, &resolved) {
            if want != got {
                return Err(format!(
                    "--to {want} asks for a version the --deps-root package does not ship ({got})"
                ));
            }
        }
        let rendered_path = relative_dep_path(root, &path);
        let line = render_dep_line(
            package.as_deref(),
            Some(&rendered_path),
            None,
            &current.features,
        );
        return Ok(DependencySpec {
            line,
            package,
            path: Some(rendered_path),
            version: None,
            features: current.features.clone(),
            resolved: resolved.or(to_version),
        });
    }

    // No --to: the target is the framework version this CLI ships with
    // (stable lockstep). A no-op plan is detected later and reported as such.
    let resolved = to_version
        .clone()
        .unwrap_or_else(|| KELSON_DIST_VERSION.to_string());
    if current.path.is_some() {
        notes.push(format!(
            "the dependency is path-resolved; the manifest keeps its path — \
             the target version {resolved} is used for adaptation and evidence"
        ));
        let line = render_dep_line(
            current.package.as_deref(),
            current.path.as_deref(),
            None,
            &current.features,
        );
        return Ok(DependencySpec {
            line,
            package: current.package.clone(),
            path: current.path.clone(),
            version: None,
            features: current.features.clone(),
            resolved: Some(resolved),
        });
    }
    let line = render_dep_line(None, None, Some(&resolved), &current.features);
    Ok(DependencySpec {
        line,
        package: None,
        path: None,
        version: Some(resolved.clone()),
        features: current.features.clone(),
        resolved: Some(resolved),
    })
}

fn relative_dep_path(root: &Path, target: &Path) -> String {
    // Both sides canonicalize: on Windows one verbatim prefix against a plain
    // `C:\` root has no common component and would degrade to an absolute path.
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let canonical = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    let rel = crate::relative_path(&root, &canonical);
    crate::toml_path(&rel)
}

// ------------------------------------------------------------------- profile

fn rewrite_profile(root: &Path, to: &str) -> Result<FileChange, String> {
    Ok(profile_rewrite(root, to)?.0)
}

/// The profile rewrite as (change, new bytes). The plan uses the change; the
/// transaction writes the bytes — computing the rewrite twice would let the
/// preview and the apply drift apart.
fn profile_rewrite(root: &Path, to: &str) -> Result<(FileChange, Option<String>), String> {
    let path = root.join("kelson.toml");
    let file = "kelson.toml".to_string();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Ok((
            FileChange {
                file,
                line_before: None,
                line_after: None,
                changed: false,
            },
            None,
        ));
    };
    let before_line = raw
        .lines()
        .find(|l| l.trim_start().starts_with("framework"))
        .map(|l| l.trim().to_string());
    let mut lines: Vec<String> = raw.lines().map(str::to_string).collect();
    let mut in_project = false;
    let mut replaced = None;
    for (index, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_project = trimmed == "[project]";
            continue;
        }
        if in_project && trimmed.starts_with("framework") && trimmed.contains('=') {
            *line = format!("framework = \"{to}\"");
            replaced = Some(index);
            break;
        }
    }
    let changed = match replaced {
        Some(index) => before_line.as_deref() != Some(lines[index].trim()),
        None => true,
    };
    if !changed {
        return Ok((
            FileChange {
                file,
                line_before: before_line.clone(),
                line_after: before_line,
                changed: false,
            },
            None,
        ));
    }
    if replaced.is_none() {
        // Insert the key directly under `[project]`; a profile without one is
        // the pre-D19 shape and needs the pin recorded.
        let header = lines
            .iter()
            .position(|l| l.trim() == "[project]")
            .ok_or_else(|| "kelson.toml has no [project] table".to_string())?;
        lines.insert(header + 1, format!("framework = \"{to}\""));
    }
    let mut after = lines.join("\n");
    if raw.ends_with('\n') {
        after.push('\n');
    }
    after
        .parse::<toml::Value>()
        .map_err(|e| format!("rewritten kelson.toml does not parse: {e}"))?;
    let line_after = after
        .lines()
        .find(|l| l.trim_start().starts_with("framework"))
        .map(|l| l.trim().to_string());
    Ok((
        FileChange {
            file,
            line_before: before_line,
            line_after,
            changed: true,
        },
        Some(after),
    ))
}

// --------------------------------------------------------------------- plan

pub fn plan(root: &Path, options: &UpgradeOptions) -> Result<UpgradePlan, String> {
    plan_with_registry(
        root,
        options,
        &keel_contracts::api_registry::load_registry(),
    )
}

/// Write the machine-readable plan (`--dry-run`); apply writes it too.
pub fn write_plan(root: &Path, plan: &UpgradePlan) -> Result<(), String> {
    write_json(root, PLAN_FILE, plan)
}

// ---------------------------------------------------------------------- fix

/// `kelson fix` (D-100): the codemod-only surface over the same engine. The
/// registry's adaptations are planned exactly as `kelson upgrade` plans them,
/// but the dependency pin and the profile's framework line are held still —
/// a fix run can only rewrite what a codemod addresses.
pub fn fix_plan(root: &Path, options: &UpgradeOptions) -> Result<UpgradePlan, String> {
    fix_plan_with_registry(root, options, &keel_contracts::api_registry::load_registry())
}

pub fn fix_plan_with_registry(
    root: &Path,
    options: &UpgradeOptions,
    registry: &[ApiEntry],
) -> Result<UpgradePlan, String> {
    let mut plan = plan_with_registry(root, options, registry)?;
    plan.manifest.changed = false;
    plan.profile.changed = false;
    plan.requires_allow_breaking = false;
    plan.allowed_delta = plan
        .codemods
        .iter()
        .filter_map(|codemod| codemod.dimension.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    plan.up_to_date = plan.codemods.is_empty();
    plan.notes.push(
        "kelson fix: codemods only — the dependency pin and the kelson.toml framework line \
         are not moved; `kelson upgrade --apply` owns the version move"
            .into(),
    );
    Ok(plan)
}

/// The report currently on disk, if any (used to surface failure evidence).
pub fn read_report(root: &Path) -> Option<UpgradeReport> {
    let raw = std::fs::read_to_string(root.join(REPORT_FILE)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn plan_with_registry(
    root: &Path,
    options: &UpgradeOptions,
    registry: &[ApiEntry],
) -> Result<UpgradePlan, String> {
    let current = read_dependency(root)?;
    let mut notes = Vec::new();
    let target = target_dependency(root, &current, options, &mut notes)?;
    let to_version = target
        .resolved
        .clone()
        .ok_or_else(|| "target dependency has no resolvable version".to_string())?;

    let manifest_changed = target.line.trim() != current.line.trim();
    let manifest = FileChange {
        file: "Cargo.toml".into(),
        line_before: Some(current.line.clone()),
        line_after: Some(target.line.clone()),
        changed: manifest_changed,
    };
    let profile = rewrite_profile(root, &to_version)?;
    let codemods = plan_codemods(root, &current, &to_version, registry)?;
    let class = change_class(current.resolved.as_deref(), &to_version);
    let requires_allow_breaking = class == "major";
    let migrations = migration_plan(root)?;
    let wasm = plan_wasm(root, &to_version)?;
    let mut allowed_delta: BTreeSet<String> = codemods
        .iter()
        .filter_map(|c| c.dimension.clone())
        .collect();
    if profile.changed {
        allowed_delta.insert("profile".into());
    }
    if profile.changed {
        notes.push(
            "kelson.toml [project].framework follows the dependency; the profile hash delta \
             is declared by the engine"
                .into(),
        );
    }
    let up_to_date = !manifest.changed
        && !profile.changed
        && codemods.is_empty()
        && current.resolved.as_deref() == Some(to_version.as_str());
    if up_to_date {
        notes.push("already at the target with no pending adaptations".into());
    }
    if class == "major" {
        notes.push(if options.allow_breaking {
            "MAJOR jump acknowledged by --allow-breaking; apply also requires a \
             docs/API-STABILITY.md decision naming the target"
                .into()
        } else {
            "--to crosses a MAJOR version: apply requires --allow-breaking and a \
             docs/API-STABILITY.md decision naming the target"
                .into()
        });
    }
    let project = project_name(root)?;
    Ok(UpgradePlan {
        schema: UPGRADE_SCHEMA,
        project,
        root: root.display().to_string(),
        generated_at: rfc3339_now(),
        from: current,
        to: target,
        change: class,
        requires_allow_breaking,
        up_to_date,
        manifest,
        profile,
        codemods,
        migrations,
        wasm,
        contract: ContractSurface::capture(root)?,
        allowed_delta: allowed_delta.into_iter().collect(),
        notes,
    })
}

fn project_name(root: &Path) -> Result<String, String> {
    let profile = root.join("kelson.toml");
    if let Ok(raw) = std::fs::read_to_string(&profile) {
        if let Ok(value) = raw.parse::<toml::Value>() {
            if let Some(name) = value
                .get("project")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
            {
                return Ok(name.to_string());
            }
        }
    }
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    if let Ok(value) = manifest.parse::<toml::Value>() {
        if let Some(name) = value
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
        {
            return Ok(name.to_string());
        }
    }
    Ok(root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".into()))
}

// ------------------------------------------------------------------ codemods

fn plan_codemods(
    root: &Path,
    current: &DependencySpec,
    to_version: &str,
    registry: &[ApiEntry],
) -> Result<Vec<PlannedCodemod>, String> {
    let mut out = Vec::new();
    let mut codemods = BTreeSet::new();
    for entry in registry {
        for rule in &entry.adaptations {
            if !codemod_fires(entry, rule, current.resolved.as_deref(), to_version) {
                continue;
            }
            if !codemods.insert(rule.id.clone()) {
                return Err(format!(
                    "adaptation {} appears under more than one API entry",
                    rule.id
                ));
            }
            for file in rule_targets(root, rule)? {
                let text = std::fs::read_to_string(root.join(&file))
                    .map_err(|e| format!("{file}: {e}"))?;
                let matches = text.matches(&rule.find).count();
                if matches == 0 {
                    continue;
                }
                out.push(PlannedCodemod {
                    id: rule.id.clone(),
                    api: entry.id.clone(),
                    adr: rule.adr.clone(),
                    file,
                    find: rule.find.clone(),
                    replace: rule.replace.clone(),
                    dimension: rule.dimension.clone(),
                    note: rule.note.clone(),
                    matches,
                });
            }
        }
    }
    out.sort_by(|a, b| (a.id.as_str(), a.file.as_str()).cmp(&(b.id.as_str(), b.file.as_str())));
    Ok(out)
}

fn codemod_fires(entry: &ApiEntry, rule: &AdaptationRule, from: Option<&str>, to: &str) -> bool {
    let since = rule
        .since
        .as_deref()
        .or(entry.deprecated.as_deref())
        .unwrap_or("0.0.0");
    let Some(to_cmp) = cmp_versions(to, since) else {
        return false;
    };
    if to_cmp == std::cmp::Ordering::Less {
        return false;
    }
    let Some(from) = from else {
        return true; // unknown current version: the codemod is idempotent
    };
    match cmp_versions(from, since) {
        Some(std::cmp::Ordering::Less) => true,
        Some(_) => false,
        None => true,
    }
}

fn rule_targets(root: &Path, rule: &AdaptationRule) -> Result<Vec<String>, String> {
    if rule.file == "*" {
        let mut files = Vec::new();
        walk_project_sources(root, root, &mut files)?;
        return Ok(files);
    }
    let path = Path::new(&rule.file);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!(
            "adaptation {} targets {:?}, which escapes the project root",
            rule.id, rule.file
        ));
    }
    let absolute = root.join(path);
    if !absolute.exists() {
        return Ok(Vec::new());
    }
    Ok(vec![rule.file.clone()])
}

fn walk_project_sources(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    const SKIP_DIRS: &[&str] = &["target", ".git", "storage", "node_modules", ".qoder"];
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut children: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    children.sort();
    for child in children {
        let name = child
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if child.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk_project_sources(root, &child, out)?;
            continue;
        }
        let relative = child
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        if relative == PLAN_FILE || relative == REPORT_FILE {
            continue;
        }
        let extension = child
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if matches!(extension, "rs" | "toml" | "js" | "ts" | "html") {
            out.push(relative);
        }
    }
    Ok(())
}

fn apply_codemods(root: &Path, codemods: &[PlannedCodemod], tx: &mut FileTx) -> Result<(), String> {
    for codemod in codemods {
        let path = root.join(&codemod.file);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", codemod.file))?;
        let count = text.matches(&codemod.find).count();
        if count == 0 {
            return Err(format!(
                "codemod {} expected {} match(es) in {} but found none — the tree changed \
                 after the plan was written",
                codemod.id, codemod.matches, codemod.file
            ));
        }
        let rewritten = text.replace(&codemod.find, &codemod.replace);
        tx.write(&codemod.file, rewritten.as_bytes())?;
    }
    Ok(())
}

// --------------------------------------------------------------- migrations

fn migration_plan(root: &Path) -> Result<MigrationPlan, String> {
    let release = keel_deployment::read_manifest(root)
        .map_err(|e| format!("release manifest: {}", e.public_message))?;
    let current = keel_deployment::shipped_migrations(root)
        .map_err(|e| format!("migrations: {}", e.public_message))?;
    let mut plan = MigrationPlan {
        release_version: release.as_ref().map(|m| m.version.clone()),
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
        notes: Vec::new(),
    };
    match &release {
        Some(manifest) => {
            let drift = keel_deployment::migration_drift(&manifest.migrations, &current);
            plan.added = drift.added;
            plan.removed = drift.removed;
            plan.changed = drift.changed;
            if !plan.removed.is_empty() || !plan.changed.is_empty() {
                plan.notes.push(
                    "removed/changed migrations are contract-phase changes: a live upgrade \
                     refuses them until the previous release no longer runs"
                        .into(),
                );
            }
            if !plan.added.is_empty() {
                plan.notes.push(
                    "added migrations are expand-phase changes: deploy them before the code \
                     that requires them (post-migrate stage)"
                        .into(),
                );
            }
        }
        None => plan.notes.push(
            "no release manifest — run `kelson build` to record the migration set this \
             project ships"
                .into(),
        ),
    }
    Ok(plan)
}

// --------------------------------------------------------------------- wasm

fn plan_wasm(root: &Path, to_version: &str) -> Result<Vec<WasmGuestPlan>, String> {
    let index =
        keel_registry::PackageIndex::load(root).map_err(|e| format!("package index: {e}"))?;
    let mut out = Vec::new();
    for entry in &index.wasm {
        index.wasm_manifest(root, entry)?;
        let binary = keel_registry::PackageIndex::resolve_path(root, &entry.path)
            .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?;
        let sidecar = keel_registry::PackageIndex::resolve_path(root, &entry.manifest)
            .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?;
        let binary_bytes = std::fs::read(&binary)
            .map_err(|e| format!("wasm plugin {}: {}: {e}", entry.name, binary.display()))?;
        let sidecar_bytes = std::fs::read(&sidecar)
            .map_err(|e| format!("wasm plugin {}: {}: {e}", entry.name, sidecar.display()))?;
        let (needs_recompile, recompile_dir, note) =
            guest_recompile_status(&binary, &entry.name, to_version)?;
        out.push(WasmGuestPlan {
            name: entry.name.clone(),
            version: entry.version.clone(),
            binary: entry.path.clone(),
            sidecar: entry.manifest.clone(),
            binary_sha256: keel_deployment::sha256_hex(&binary_bytes),
            sidecar_sha256: keel_deployment::sha256_hex(&sidecar_bytes),
            needs_recompile,
            recompile_dir,
            note,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// A guest built from source carries a `Cargo.toml` whose `kelson` dependency
/// pins the framework it was compiled against. When that pin differs from the
/// upgrade target the guest must be rebuilt before activation; a prebuilt
/// guest with no manifest is opaque, which the plan states honestly.
fn guest_recompile_status(
    binary: &Path,
    name: &str,
    to_version: &str,
) -> Result<(bool, Option<String>, Option<String>), String> {
    let mut candidates = Vec::new();
    if let Some(parent) = binary.parent() {
        candidates.push(parent.to_path_buf());
    }
    let mut found_manifest = None;
    for dir in &candidates {
        if dir.join("Cargo.toml").exists() {
            found_manifest = Some(dir.clone());
            break;
        }
    }
    let Some(dir) = found_manifest else {
        return Ok((
            false,
            None,
            Some(format!(
                "guest {name} ships prebuilt; no Cargo.toml beside it — ABI bytes are \
                 re-verified at activation"
            )),
        ));
    };
    let raw = std::fs::read_to_string(dir.join("Cargo.toml"))
        .map_err(|e| format!("{}: {e}", dir.join("Cargo.toml").display()))?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| format!("{}: {e}", dir.join("Cargo.toml").display()))?;
    let dep = parsed
        .get("dependencies")
        .and_then(|d| d.get("kelson"))
        .and_then(|d| d.as_table());
    let pinned = dep
        .and_then(|d| d.get("version"))
        .and_then(|v| v.as_str())
        .map(|v| v.trim_start_matches('=').to_string());
    let path_dep = dep
        .and_then(|d| d.get("path"))
        .and_then(|p| p.as_str())
        .map(|p| resolve_relative(&dir, p));
    let resolved = match (pinned, path_dep) {
        (Some(version), _) => Some(version),
        (None, Some(path)) => read_package_version(&path)?,
        _ => None,
    };
    let dir_display = dir.display().to_string();
    match resolved {
        Some(version) if version != to_version => Ok((
            true,
            Some(dir_display.clone()),
            Some(format!(
                "guest {name} is built against kelson {version}; rebuild with \
                 `cargo build --release --target wasm32-wasip1` in {dir_display:?} \
                 before activation"
            )),
        )),
        Some(_) => Ok((false, Some(dir_display), None)),
        None => Ok((
            false,
            Some(dir_display),
            Some(format!(
                "guest {name} has a Cargo.toml but no resolvable kelson dependency — \
                 recompile status cannot be proven"
            )),
        )),
    }
}

fn verify_wasm(root: &Path, planned: &[WasmGuestPlan], to_version: &str) -> Result<(), String> {
    let current = plan_wasm(root, to_version)?;
    if current.len() != planned.len() {
        return Err(format!(
            "KSN_BOOT-WASM-STALE: the package index changed during the upgrade \
             ({} guests planned, {} now)",
            planned.len(),
            current.len()
        ));
    }
    for (before, after) in planned.iter().zip(&current) {
        if before.name != after.name
            || before.binary_sha256 != after.binary_sha256
            || before.sidecar_sha256 != after.sidecar_sha256
        {
            return Err(format!(
                "KSN_BOOT-WASM-STALE: guest {} bytes drifted during the upgrade — \
                 refusing activation (never a half-upgraded guest)",
                before.name
            ));
        }
        if before.needs_recompile {
            return Err(format!(
                "KSN_BOOT-WASM-STALE: guest {} needs recompilation against {to_version} \
                 before activation: {}",
                before.name,
                before
                    .note
                    .clone()
                    .unwrap_or_else(|| "rebuild the guest".into())
            ));
        }
    }
    Ok(())
}

// -------------------------------------------------------------------- apply

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupEntry {
    path: String,
    existed: bool,
    sha256: String,
}

struct FileTx {
    root: PathBuf,
    dir: PathBuf,
    originals: BTreeMap<String, Option<Vec<u8>>>,
}

impl FileTx {
    fn begin(root: &Path, files: &[String]) -> Result<Self, String> {
        let stamp = time::OffsetDateTime::now_utc()
            .unix_timestamp_nanos()
            .to_string();
        let dir = root
            .join(BACKUP_ROOT)
            .join(format!("{stamp}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("files"))
            .map_err(|e| format!("backup dir {}: {e}", dir.display()))?;
        let mut originals = BTreeMap::new();
        let mut index = Vec::new();
        for rel in files {
            let path = root.join(rel);
            let bytes = std::fs::read(&path).ok();
            let sha = bytes
                .as_ref()
                .map(|b| keel_deployment::sha256_hex(b))
                .unwrap_or_else(|| "absent".into());
            if let Some(bytes) = &bytes {
                let dest = dir.join("files").join(rel);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("backup dir {}: {e}", parent.display()))?;
                }
                std::fs::write(&dest, bytes)
                    .map_err(|e| format!("backup {}: {e}", dest.display()))?;
            }
            index.push(BackupEntry {
                path: rel.clone(),
                existed: bytes.is_some(),
                sha256: sha,
            });
            originals.insert(rel.clone(), bytes);
        }
        let raw = serde_json::to_string_pretty(&json!({
            "schema": UPGRADE_SCHEMA,
            "files": index,
        }))
        .map_err(|e| e.to_string())?;
        let tmp = dir.join("backup.json.tmp");
        std::fs::write(&tmp, raw).map_err(|e| format!("backup index: {e}"))?;
        std::fs::rename(&tmp, dir.join("backup.json")).map_err(|e| format!("backup index: {e}"))?;
        Ok(Self {
            root: root.to_path_buf(),
            dir,
            originals,
        })
    }

    fn write(&mut self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn restore(&self) -> Result<usize, String> {
        let mut restored = 0;
        for (rel, original) in &self.originals {
            let path = self.root.join(rel);
            match original {
                Some(bytes) => {
                    std::fs::write(&path, bytes)
                        .map_err(|e| format!("restore {}: {e}", path.display()))?;
                    let read = std::fs::read(&path)
                        .map_err(|e| format!("verify restore {}: {e}", path.display()))?;
                    if &read != bytes {
                        return Err(format!(
                            "restore {} did not reproduce the original bytes",
                            path.display()
                        ));
                    }
                }
                None => {
                    if path.exists() {
                        std::fs::remove_file(&path)
                            .map_err(|e| format!("remove {}: {e}", path.display()))?;
                    }
                }
            }
            restored += 1;
        }
        Ok(restored)
    }

    fn backup_relative(&self) -> String {
        self.dir
            .strip_prefix(&self.root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| self.dir.display().to_string())
    }
}

/// Restore a project from a backup directory persisted by an earlier apply.
/// Used by `--live` when promotion fails after the source tree moved.
pub fn restore_backup(root: &Path, backup_dir: &Path) -> Result<usize, String> {
    let raw = std::fs::read_to_string(backup_dir.join("backup.json"))
        .map_err(|e| format!("{}: {e}", backup_dir.display()))?;
    let value: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let files = value
        .get("files")
        .and_then(|f| f.as_array())
        .ok_or_else(|| "backup index has no files array".to_string())?;
    let mut restored = 0;
    for entry in files {
        let rel = entry
            .get("path")
            .and_then(|p| p.as_str())
            .ok_or_else(|| "backup entry without a path".to_string())?;
        let existed = entry
            .get("existed")
            .and_then(|e| e.as_bool())
            .unwrap_or(false);
        let path = root.join(rel);
        if existed {
            let copy = backup_dir.join("files").join(rel);
            let bytes =
                std::fs::read(&copy).map_err(|e| format!("read backup {}: {e}", copy.display()))?;
            let expected = entry
                .get("sha256")
                .and_then(|s| s.as_str())
                .unwrap_or_default();
            if keel_deployment::sha256_hex(&bytes) != expected {
                return Err(format!("backup copy of {rel} is corrupt (sha256 mismatch)"));
            }
            std::fs::write(&path, &bytes)
                .map_err(|e| format!("restore {}: {e}", path.display()))?;
        } else if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
        }
        restored += 1;
    }
    Ok(restored)
}

pub trait BuildVerifier {
    fn verify(&self, root: &Path) -> Result<(), String>;
    fn label(&self) -> &'static str;
}

pub struct ContractOnly;

impl BuildVerifier for ContractOnly {
    fn verify(&self, _root: &Path) -> Result<(), String> {
        Ok(())
    }

    fn label(&self) -> &'static str {
        "contract-only (--no-verify)"
    }
}

pub struct CargoCheck;

impl BuildVerifier for CargoCheck {
    fn verify(&self, root: &Path) -> Result<(), String> {
        let output = Command::new("cargo")
            .args(["check", "--all-targets", "--quiet"])
            .current_dir(root)
            .output()
            .map_err(|e| format!("cargo check: {e}"))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr
            .lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        Err(format!("cargo check failed:\n{tail}"))
    }

    fn label(&self) -> &'static str {
        "cargo check --all-targets"
    }
}

pub fn verifier(no_verify: bool) -> Box<dyn BuildVerifier> {
    if no_verify {
        Box::new(ContractOnly)
    } else {
        Box::new(CargoCheck)
    }
}

struct ApplyFailure {
    step: String,
    reason: String,
}

impl ApplyFailure {
    fn new(step: &str, reason: impl Into<String>) -> Self {
        Self {
            step: step.to_string(),
            reason: reason.into(),
        }
    }
}

pub fn apply(
    root: &Path,
    plan: &UpgradePlan,
    options: &ApplyOptions,
    verifier: &dyn BuildVerifier,
) -> Result<UpgradeReport, String> {
    write_json(root, PLAN_FILE, plan)?;

    // Idempotence: an up-to-date plan touches no byte, so it takes no backup
    // and reports `no-op` instead of pretending to have applied something.
    if plan.up_to_date {
        let report = UpgradeReport {
            schema: UPGRADE_SCHEMA,
            project: plan.project.clone(),
            from: plan.from.resolved.clone().unwrap_or_default(),
            to: plan.to.resolved.clone().unwrap_or_default(),
            applied_at: rfc3339_now(),
            outcome: "no-op".into(),
            steps: vec![step_ok("no-op")],
            contract_before: plan.contract.clone(),
            contract_after: Some(plan.contract.clone()),
            accepted_delta: Vec::new(),
            failure: None,
            backup: String::new(),
            build_verified: false,
            notes: plan.notes.clone(),
        };
        write_json(root, REPORT_FILE, &report)?;
        return Ok(report);
    }

    let fault = |step: &str| -> Result<(), ApplyFailure> {
        if options.fault_at.as_deref() == Some(step) {
            Err(ApplyFailure::new(step, "injected fault"))
        } else {
            Ok(())
        }
    };

    if plan.requires_allow_breaking {
        if !options.allow_breaking {
            return Err(format!(
                "{} → {} crosses a MAJOR version: pass --allow-breaking and record the \
                 decision in docs/API-STABILITY.md",
                plan.from.resolved.as_deref().unwrap_or("?"),
                plan.to.resolved.as_deref().unwrap_or("?")
            ));
        }
        breaking_decision(root, plan.to.resolved.as_deref().unwrap_or(""))?;
    }

    fault("pre-gate").map_err(fail_message)?;
    let before = ContractSurface::capture(root).map_err(|e| format!("pre-gate: {e}"))?;
    verifier
        .verify(root)
        .map_err(|e| format!("pre-gate build verification: {e}"))?;

    let touched = touched_files(plan);
    fault("backup").map_err(fail_message)?;
    let mut tx = FileTx::begin(root, &touched)?;
    let backup = tx.backup_relative();

    let outcome = run_steps(root, plan, verifier, &mut tx, &before, &fault);
    let mut steps = outcome
        .as_ref()
        .map(|(steps, _, _)| steps.clone())
        .unwrap_or_default();
    match outcome {
        Ok((_, after, accepted)) => {
            steps.push(step_ok("report"));
            let report = UpgradeReport {
                schema: UPGRADE_SCHEMA,
                project: plan.project.clone(),
                from: plan.from.resolved.clone().unwrap_or_default(),
                to: plan.to.resolved.clone().unwrap_or_default(),
                applied_at: rfc3339_now(),
                outcome: "applied".into(),
                steps,
                contract_before: before,
                contract_after: Some(after),
                accepted_delta: accepted,
                failure: None,
                backup,
                build_verified: verifier.label() != "contract-only (--no-verify)",
                notes: plan.notes.clone(),
            };
            write_json(root, REPORT_FILE, &report)?;
            Ok(report)
        }
        Err(failure) => {
            let restored = tx
                .restore()
                .map_err(|e| format!("{}; additionally the restore failed: {e}", failure.reason))?;
            steps.push(StepRecord {
                name: failure.step.clone(),
                status: "failed".into(),
                detail: Some(failure.reason.clone()),
            });
            steps.push(step_ok("restore"));
            let report = UpgradeReport {
                schema: UPGRADE_SCHEMA,
                project: plan.project.clone(),
                from: plan.from.resolved.clone().unwrap_or_default(),
                to: plan.to.resolved.clone().unwrap_or_default(),
                applied_at: rfc3339_now(),
                outcome: "rolled-back".into(),
                steps,
                contract_before: before,
                contract_after: None,
                accepted_delta: Vec::new(),
                failure: Some(failure.reason.clone()),
                backup: backup.clone(),
                build_verified: false,
                notes: plan.notes.clone(),
            };
            write_json(root, REPORT_FILE, &report)?;
            Err(format!(
                "upgrade failed at {}: {}; {restored} file(s) restored byte-exact from {backup}",
                failure.step, failure.reason
            ))
        }
    }
}

fn run_steps(
    root: &Path,
    plan: &UpgradePlan,
    verifier: &dyn BuildVerifier,
    tx: &mut FileTx,
    before: &ContractSurface,
    fault: &dyn Fn(&str) -> Result<(), ApplyFailure>,
) -> Result<(Vec<StepRecord>, ContractSurface, Vec<String>), ApplyFailure> {
    let mut steps = vec![step_ok("pre-gate")];

    if plan.manifest.changed {
        fault("manifest")?;
        let raw = std::fs::read_to_string(root.join("Cargo.toml"))
            .map_err(|e| ApplyFailure::new("manifest", e.to_string()))?;
        let expected = plan
            .manifest
            .line_before
            .as_deref()
            .ok_or_else(|| ApplyFailure::new("manifest", "plan has no before line"))?;
        let current_line = raw
            .lines()
            .nth(find_dep_line_index(&raw).map_err(|e| ApplyFailure::new("manifest", e))?)
            .unwrap_or_default()
            .trim();
        if current_line != expected.trim() {
            return Err(ApplyFailure::new(
                "manifest",
                "the dependency line changed after the plan was written; re-run the plan",
            ));
        }
        let new_line = plan
            .manifest
            .line_after
            .as_deref()
            .ok_or_else(|| ApplyFailure::new("manifest", "plan has no after line"))?;
        let rewritten =
            rewrite_dep_line(&raw, new_line).map_err(|e| ApplyFailure::new("manifest", e))?;
        tx.write("Cargo.toml", rewritten.as_bytes())
            .map_err(|e| ApplyFailure::new("manifest", e))?;
        steps.push(step_ok("manifest"));
    }

    if plan.profile.changed {
        fault("profile")?;
        let raw = std::fs::read_to_string(root.join("kelson.toml"))
            .map_err(|e| ApplyFailure::new("profile", e.to_string()))?;
        if let Some(before_line) = &plan.profile.line_before {
            let current = raw
                .lines()
                .find(|l| l.trim_start().starts_with("framework"))
                .map(|l| l.trim().to_string());
            if current.as_ref() != Some(before_line) {
                return Err(ApplyFailure::new(
                    "profile",
                    "kelson.toml changed after the plan was written; re-run the plan",
                ));
            }
        }
        let to = plan.to.resolved.clone().unwrap_or_default();
        let (change, content) =
            profile_rewrite(root, &to).map_err(|e| ApplyFailure::new("profile", e))?;
        let Some(updated) = content else {
            return Err(ApplyFailure::new(
                "profile",
                "kelson.toml did not need the planned rewrite",
            ));
        };
        tx.write("kelson.toml", updated.as_bytes())
            .map_err(|e| ApplyFailure::new("profile", e))?;
        if !change.changed {
            return Err(ApplyFailure::new(
                "profile",
                "kelson.toml did not need the planned rewrite",
            ));
        }
        steps.push(step_ok("profile"));
    }

    for codemod in &plan.codemods {
        let step = format!("codemod:{}:{}", codemod.id, codemod.file);
        fault(&step)?;
        apply_codemods(root, std::slice::from_ref(codemod), tx)
            .map_err(|e| ApplyFailure::new(&step, e))?;
        steps.push(step_ok(&step));
    }

    fault("wasm")?;
    let to = plan.to.resolved.clone().unwrap_or_default();
    verify_wasm(root, &plan.wasm, &to).map_err(|e| ApplyFailure::new("wasm", e))?;
    steps.push(step_ok("wasm"));

    fault("post-gate")?;
    let after = ContractSurface::capture(root).map_err(|e| ApplyFailure::new("post-gate", e))?;
    let diffs = before.diffs(&after);
    let allowed: BTreeSet<&str> = plan.allowed_delta.iter().map(String::as_str).collect();
    // `graph` aggregates routes/views/events/capabilities: it is explained
    // when every component that moved is itself declared. A bare graph move
    // (module identity) still needs its own declaration.
    let moved_components: Vec<&&str> = diffs.iter().filter(|d| **d != "graph").collect();
    let graph_explained = diffs.contains(&"graph")
        && !moved_components.is_empty()
        && moved_components.iter().all(|d| allowed.contains(**d));
    let mut accepted = Vec::new();
    let mut undeclared = Vec::new();
    for dimension in diffs {
        if allowed.contains(dimension) || (dimension == "graph" && graph_explained) {
            accepted.push(dimension.to_string());
        } else {
            undeclared.push(dimension);
        }
    }
    if !undeclared.is_empty() {
        return Err(ApplyFailure::new(
            "post-gate",
            format!(
                "the boot contract moved in undeclared dimension(s): {} — the change was \
                 reverted (declare the dimension on the codemod only when it is approved)",
                undeclared.join(", ")
            ),
        ));
    }
    verifier
        .verify(root)
        .map_err(|e| ApplyFailure::new("post-gate", format!("build verification: {e}")))?;
    steps.push(step_ok("post-gate"));
    Ok((steps, after, accepted))
}

fn touched_files(plan: &UpgradePlan) -> Vec<String> {
    let mut set = BTreeSet::new();
    if plan.manifest.changed {
        set.insert("Cargo.toml".to_string());
    }
    if plan.profile.changed {
        set.insert("kelson.toml".to_string());
    }
    for codemod in &plan.codemods {
        set.insert(codemod.file.clone());
    }
    set.into_iter().collect()
}

fn breaking_decision(root: &Path, to: &str) -> Result<(), String> {
    let path = root.join("docs/API-STABILITY.md");
    let raw = std::fs::read_to_string(&path).map_err(|_| {
        format!(
            "MAJOR upgrade to {to} needs a recorded decision: create {} with a section \
             naming {to}",
            path.display()
        )
    })?;
    if !raw.contains(to) {
        return Err(format!(
            "{} does not name the target version {to} — record the decision before \
             accepting a MAJOR upgrade",
            path.display()
        ));
    }
    Ok(())
}

fn fail_message(failure: ApplyFailure) -> String {
    format!("{}: {}", failure.step, failure.reason)
}

fn step_ok(name: &str) -> StepRecord {
    StepRecord {
        name: name.to_string(),
        status: "ok".into(),
        detail: None,
    }
}

// --------------------------------------------------------------------- live

/// Preconditions for `kelson upgrade --live`: the release pipeline owns schema
/// movement, so the upgrade may only *expand* while it runs — a removed or
/// rewritten shipped migration is a contract break that expand-contract
/// forbids — and no wasm guest may be left needing a rebuild against the new
/// ABI.
pub fn live_preflight(plan: &UpgradePlan, promotion_plan: &Path) -> Result<(), String> {
    if !promotion_plan.exists() {
        return Err(format!(
            "--live needs a promotion plan at {} — write it (release id + five-dimension \
             target) or pass --promotion-plan",
            promotion_plan.display()
        ));
    }
    if !plan.migrations.removed.is_empty() {
        return Err(format!(
            "--live refuses to drop shipped migration(s): {} — expand-contract: ship the \
             additive pair, backfill, and drop in a later release",
            plan.migrations.removed.join(", ")
        ));
    }
    if !plan.migrations.changed.is_empty() {
        return Err(format!(
            "--live refuses to rewrite shipped migration(s): {} — an applied migration is \
             immutable; ship a new pair instead",
            plan.migrations.changed.join(", ")
        ));
    }
    let stale: Vec<String> = plan
        .wasm
        .iter()
        .filter(|g| g.needs_recompile)
        .map(|g| format!("{} {}", g.name, g.version))
        .collect();
    if !stale.is_empty() {
        return Err(format!(
            "--live refuses stale wasm guest(s): {} — rebuild and re-sign them before promoting",
            stale.join(", ")
        ));
    }
    Ok(())
}

/// Append the successful promotion step to the on-disk report.
pub fn record_promotion(root: &Path, report: &mut UpgradeReport) -> Result<(), String> {
    report.steps.push(step_ok("promotion"));
    write_json(root, REPORT_FILE, report)
}

/// A failed promotion reverts the file transaction too; the report states the
/// promotion failure instead of claiming the upgrade still applied.
pub fn record_live_rollback(
    root: &Path,
    report: &mut UpgradeReport,
    reason: &str,
) -> Result<(), String> {
    report.outcome = "rolled-back".into();
    report.contract_after = None;
    report.accepted_delta.clear();
    report.failure = Some(reason.to_string());
    report.steps.push(StepRecord {
        name: "promotion".into(),
        status: "failed".into(),
        detail: Some(reason.to_string()),
    });
    report.steps.push(step_ok("restore"));
    write_json(root, REPORT_FILE, report)
}

// ------------------------------------------------------------------- update

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAdvisory {
    pub latest: String,
    pub channel: String,
    pub preview: bool,
    pub project_pin: Option<String>,
    pub relation: String,
    pub update_available: bool,
    pub cli_version: String,
    pub cli_relation: String,
    pub notes: Vec<String>,
}

pub fn update_advisory(
    root: Option<&Path>,
    manifest: &InstallManifest,
    channel: &str,
) -> Result<UpdateAdvisory, String> {
    if !matches!(channel, "stable" | "edge") {
        return Err(format!(
            "unknown channel {channel:?} (expected stable or edge)"
        ));
    }
    let mut notes = Vec::new();
    let preview = channel == "edge";
    if channel == "stable" && manifest.channel != "stable" {
        notes.push(format!(
            "the resolved manifest is on the {} channel; stable is the lockstep default",
            manifest.channel
        ));
    }
    if preview {
        notes.push(
            "edge is an opt-in preview: it may lag, break, or be withdrawn without notice".into(),
        );
    }
    let cli_version = env!("CARGO_PKG_VERSION").to_string();
    let cli_relation = relation(&cli_version, &manifest.version);
    let project_pin = match root {
        Some(root) => read_dependency(root).ok().and_then(|d| d.resolved),
        None => None,
    };
    let project_relation = project_pin
        .as_deref()
        .map(|pin| relation(pin, &manifest.version))
        .unwrap_or_else(|| "unknown".into());
    let update_available = project_relation == "newer_release";
    Ok(UpdateAdvisory {
        latest: manifest.version.clone(),
        channel: manifest.channel.clone(),
        preview,
        project_pin,
        relation: project_relation,
        update_available,
        cli_version,
        cli_relation,
        notes,
    })
}

fn relation(current: &str, latest: &str) -> String {
    match cmp_versions(current, latest) {
        Some(std::cmp::Ordering::Less) => "newer_release",
        Some(std::cmp::Ordering::Equal) => "current",
        Some(std::cmp::Ordering::Greater) => "local_ahead",
        None => "unknown",
    }
    .to_string()
}

// ------------------------------------------------------------------ helpers

fn project_manifests(root: &Path) -> Result<Vec<ModuleManifest>, String> {
    let mut manifests: Vec<ModuleManifest> = Vec::new();
    let root_manifest = root.join("module.toml");
    if root_manifest.exists() {
        let raw = std::fs::read_to_string(&root_manifest)
            .map_err(|e| format!("{}: {e}", root_manifest.display()))?;
        let manifest = ModuleManifest::from_toml(&raw)
            .map_err(|v| format!("{}: {}", root_manifest.display(), v.message))?;
        manifests.push(manifest);
    }
    let discovered = keel_registry::discover_manifests(root)?;
    for manifest in discovered {
        let duplicate = manifests.iter().any(|seen| {
            seen.name() == manifest.name()
                && serde_json::to_string(seen).ok() == serde_json::to_string(&manifest).ok()
        });
        if !duplicate {
            manifests.push(manifest);
        }
    }
    manifests.sort_by(|a, b| a.name().cmp(b.name()));
    Ok(manifests)
}

fn sort_values(values: &mut [Value]) {
    values.sort_by_key(|v| serde_json::to_string(v).unwrap_or_default());
}

fn hash_json(value: &Value) -> String {
    let raw = serde_json::to_string(value).unwrap_or_default();
    keel_deployment::sha256_hex(raw.as_bytes())
}

/// Hash `<root>/<dir>/**/*.<ext>` as `{relative-path: sha256}`; returns the
/// aggregate hash and the file count.
fn hash_files(root: &Path, dirs: &[&str], extensions: &[&str]) -> Result<(String, usize), String> {
    let mut entries = BTreeMap::new();
    for dir in dirs {
        let base = root.join(dir);
        if !base.exists() {
            continue;
        }
        let mut paths = Vec::new();
        collect_files(&base, &mut paths)?;
        paths.sort();
        for path in paths {
            let extension = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if !extensions.contains(&extension) {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            entries.insert(rel, keel_deployment::sha256_hex(&bytes));
        }
    }
    Ok((hash_json(&json!(entries)), entries.len()))
}

fn hash_named_files(root: &Path, files: &[&Path]) -> Result<(String, usize), String> {
    let mut entries = BTreeMap::new();
    for file in files {
        let path = root.join(file);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        entries.insert(
            file.to_string_lossy().replace('\\', "/"),
            keel_deployment::sha256_hex(&bytes),
        );
    }
    Ok((hash_json(&json!(entries)), entries.len()))
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn migration_inventory(root: &Path) -> Result<(String, usize), String> {
    let (pairs, pairs_count) = hash_files(root, &["database/migrations-pairs"], &["sql"])?;
    let (plain, plain_count) = hash_files(root, &["database/migrations"], &["sql"])?;
    Ok((hash_json(&json!([pairs, plain])), pairs_count + plain_count))
}

fn package_inventory(root: &Path) -> Result<(String, usize, usize), String> {
    let raw = std::fs::read(root.join("packages.toml")).unwrap_or_default();
    let index =
        keel_registry::PackageIndex::load(root).map_err(|e| format!("package index: {e}"))?;
    let mut guests = BTreeMap::new();
    for entry in &index.wasm {
        index.wasm_manifest(root, entry)?;
        let binary = keel_registry::PackageIndex::resolve_path(root, &entry.path)
            .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?;
        let sidecar = keel_registry::PackageIndex::resolve_path(root, &entry.manifest)
            .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?;
        let binary_bytes = std::fs::read(&binary)
            .map_err(|e| format!("wasm plugin {}: {}: {e}", entry.name, binary.display()))?;
        let sidecar_bytes = std::fs::read(&sidecar)
            .map_err(|e| format!("wasm plugin {}: {}: {e}", entry.name, sidecar.display()))?;
        guests.insert(
            entry.name.clone(),
            json!({
                "index_version": entry.version,
                "binary": keel_deployment::sha256_hex(&binary_bytes),
                "sidecar": keel_deployment::sha256_hex(&sidecar_bytes),
            }),
        );
    }
    let value = json!({
        "packages": keel_deployment::sha256_hex(&raw),
        "guests": guests,
    });
    Ok((hash_json(&value), 0, index.wasm.len()))
}

fn write_json<T: Serialize>(root: &Path, name: &str, value: &T) -> Result<(), String> {
    let path = root.join(name);
    let raw = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))
}

fn rfc3339_now() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// Locate the project the operator is standing in: the nearest `kelson.toml`
/// above the cwd, else the workspace root (the framework's own lockstep tree).
pub fn locate_project() -> Result<PathBuf, String> {
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    loop {
        if dir.join("kelson.toml").exists() {
            return Ok(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    crate::workspace_root().map_err(|e| format!("{e:#}"))
}

/// A framework checkout owns its versions through `[workspace.package]` — the
/// upgrade engine refuses to rewrite its own lockstep manifests.
pub fn is_framework_workspace(root: &Path) -> bool {
    !root.join("kelson.toml").exists()
        && root.join("framework/keel/Cargo.toml").exists()
        && read_dependency(root).is_err()
}

// ------------------------------------------------------------------- render

pub fn render_plan_text(plan: &UpgradePlan) -> String {
    let mut out = String::from("kelson upgrade plan (read-only)\n");
    out.push_str(&format!("  project   {}\n", plan.project));
    out.push_str(&format!(
        "  from      {} ({})\n",
        plan.from.resolved.as_deref().unwrap_or("unknown"),
        plan.from.line
    ));
    out.push_str(&format!(
        "  to        {} ({})\n",
        plan.to.resolved.as_deref().unwrap_or("unknown"),
        plan.change
    ));
    out.push_str(&format!(
        "  manifest  {} — {}\n",
        plan.manifest.file,
        if plan.manifest.changed {
            format!(
                "rewrite 1 line: {} -> {}",
                plan.manifest.line_before.as_deref().unwrap_or("?"),
                plan.manifest.line_after.as_deref().unwrap_or("?")
            )
        } else {
            "unchanged".to_string()
        }
    ));
    out.push_str(&format!(
        "  profile   {} — {}\n",
        plan.profile.file,
        if plan.profile.changed {
            plan.profile
                .line_after
                .clone()
                .unwrap_or_else(|| "rewritten".into())
        } else {
            "unchanged".to_string()
        }
    ));
    out.push_str(&format!("  codemods  {}\n", plan.codemods.len()));
    for codemod in &plan.codemods {
        out.push_str(&format!(
            "            {} {} ({} match(es){})\n",
            codemod.id,
            codemod.file,
            codemod.matches,
            codemod
                .dimension
                .as_ref()
                .map(|d| format!(", declares {d}"))
                .unwrap_or_default()
        ));
    }
    out.push_str(&format!(
        "  wasm      {} guest(s){} in the package index\n",
        plan.wasm.len(),
        if plan.wasm.iter().any(|g| g.needs_recompile) {
            " — recompilation required"
        } else {
            ""
        }
    ));
    for guest in &plan.wasm {
        if guest.needs_recompile {
            out.push_str(&format!(
                "            {} {} needs a rebuild: {}\n",
                guest.name,
                guest.version,
                guest.recompile_dir.as_deref().unwrap_or("?")
            ));
        }
    }
    out.push_str(&format!(
        "  contract  {} module(s), {} route(s), {} view(s), {} event(s), {} capability(ies)\n",
        plan.contract.counts.modules,
        plan.contract.counts.routes,
        plan.contract.counts.views,
        plan.contract.counts.events,
        plan.contract.counts.capabilities
    ));
    out.push_str(&format!(
        "  gate      contract surface {} (declared delta: {})\n",
        if plan.allowed_delta.is_empty() {
            "must stay identical"
        } else {
            "delta limited to declared dimensions"
        },
        if plan.allowed_delta.is_empty() {
            "none".to_string()
        } else {
            plan.allowed_delta.join(", ")
        }
    ));
    out.push_str(&format!(
        "  migrations added={} removed={} changed={}\n",
        plan.migrations.added.len(),
        plan.migrations.removed.len(),
        plan.migrations.changed.len()
    ));
    for note in &plan.notes {
        out.push_str(&format!("  note      {note}\n"));
    }
    if plan.up_to_date {
        out.push_str("  status    up to date — apply is a no-op\n");
    } else {
        out.push_str("  next      kelson upgrade --dry-run   # write kelson-upgrade-plan.json\n");
        out.push_str(
            "            kelson upgrade --apply     # backup -> rewrite -> gate -> report\n",
        );
    }
    out
}

pub fn render_report_text(report: &UpgradeReport) -> String {
    let mut out = format!("kelson upgrade ({})\n", report.outcome);
    out.push_str(&format!("  project   {}\n", report.project));
    out.push_str(&format!("  version   {} -> {}\n", report.from, report.to));
    out.push_str(&format!(
        "  gate      {} (build: {})\n",
        if report.accepted_delta.is_empty() {
            "contract surface unchanged"
        } else {
            "declared contract delta accepted"
        },
        if report.build_verified {
            "verified"
        } else {
            "skipped"
        }
    ));
    if !report.accepted_delta.is_empty() {
        out.push_str(&format!(
            "  delta     {}\n",
            report.accepted_delta.join(", ")
        ));
    }
    for step in &report.steps {
        out.push_str(&format!("  {:<9} {}\n", step.status, step.name));
        if let Some(detail) = &step.detail {
            out.push_str(&format!("        {detail}\n"));
        }
    }
    if let Some(failure) = &report.failure {
        out.push_str(&format!("  failure   {failure}\n"));
    }
    out.push_str(&format!("  backup    {}\n", report.backup));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const MODULE_TOML: &str = r#"[module]
name = "fixture"
api = 1
version = "0.1.0"
maturity = "L0"
plane = "tenant"
description = "upgrade fixture"

[capabilities]
ping = { profile = "READ" }

[dependencies]
contracts = []

[[routes]]
method = "GET"
path = "/api/v1/fixture/ping"
operation = "ping"
capability = "ping"
"#;

    const GUEST_TOML: &str = r#"[module]
name = "guest"
api = 1
version = "0.1.0"
maturity = "L0"
plane = "tenant"
description = "wasm guest fixture"

[capabilities]
guest_read = { profile = "READ" }

[dependencies]
contracts = []

[[routes]]
method = "GET"
path = "/api/v1/guest/read"
operation = "guest_read"
capability = "guest_read"
"#;

    const LEGACY_APP: &str = "fn legacy() {\n    route_v1();\n}\n";

    struct Fixture {
        dir: PathBuf,
    }

    impl Fixture {
        fn new(tag: &str, pin: &str, framework: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kelson-upgrade-{tag}-{}-{}",
                std::process::id(),
                time::OffsetDateTime::now_utc().unix_timestamp_nanos()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("config")).unwrap();
            fs::write(dir.join("config/dev.toml"), "").unwrap();
            fs::write(
                dir.join("Cargo.toml"),
                format!(
                    "[workspace]\n\n[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n\
                     edition = \"2021\"\n\n[dependencies]\nkelson = {{ version = \"={pin}\", \
                     features = [\"caching-tenant-ports\"] }}\n"
                ),
            )
            .unwrap();
            fs::write(
                dir.join("kelson.toml"),
                format!(
                    "[project]\nname = \"fixture\"\nplane = \"tenant\"\n\
                     template = \"api\"\nframework = \"{framework}\"\n\n\
                     [database]\ndriver = \"postgres\"\nurl-env = \"DATABASE_URL\"\nport = 5432\n"
                ),
            )
            .unwrap();
            fs::write(dir.join("module.toml"), MODULE_TOML).unwrap();
            fs::write(dir.join("app.rs"), LEGACY_APP).unwrap();
            Self { dir }
        }

        fn path(&self) -> &Path {
            &self.dir
        }

        fn write(&self, rel: &str, content: &str) {
            let path = self.dir.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, content).unwrap();
        }

        fn add_stale_wasm_guest(&self) {
            self.write(
                "packages.toml",
                "[[wasm]]\nname = \"guest\"\nversion = \"0.1.0\"\n\
                 path = \"plugins/guest.wasm\"\nmanifest = \"plugins/guest.toml\"\n",
            );
            self.write("plugins/guest.wasm", "wasm-bytes");
            self.write("plugins/guest.toml", GUEST_TOML);
            self.write(
                "plugins/Cargo.toml",
                "[package]\nname = \"guest\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                 [dependencies]\nkelson = { version = \"=0.1.0\" }\n",
            );
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        ["Cargo.toml", "kelson.toml", "module.toml", "app.rs"]
            .iter()
            .map(|rel| (rel.to_string(), fs::read(dir.join(rel)).unwrap()))
            .collect()
    }

    fn assert_snapshot(dir: &Path, snap: &BTreeMap<String, Vec<u8>>) {
        for (rel, bytes) in snap {
            assert_eq!(
                &fs::read(dir.join(rel)).unwrap(),
                bytes,
                "{rel} was not restored byte-exact"
            );
        }
    }

    fn to(version: &str) -> UpgradeOptions {
        UpgradeOptions {
            to: Some(version.to_string()),
            ..UpgradeOptions::default()
        }
    }

    fn registry_with(rule: AdaptationRule) -> Vec<ApiEntry> {
        vec![ApiEntry {
            id: "CFG-API-9001".into(),
            api: "fixture.legacy".into(),
            stability: "deprecated".into(),
            introduced: "0.1.0".into(),
            deprecated: Some("0.2.0".into()),
            replacement: Some("fixture.legacy.v2".into()),
            breaking_version: Some("1.0.0".into()),
            adaptations: vec![rule],
        }]
    }

    fn neutral_rule() -> AdaptationRule {
        AdaptationRule {
            id: "CFG-ADAPT-9001".into(),
            adr: "0014".into(),
            file: "app.rs".into(),
            find: "route_v1()".into(),
            replace: "route_v2()".into(),
            since: Some("0.2.0".into()),
            dimension: None,
            note: None,
        }
    }

    #[test]
    fn the_default_target_is_the_cli_version_and_a_current_project_is_a_no_op() {
        let fx = Fixture::new("noop", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_VERSION"));
        let plan = plan(fx.path(), &UpgradeOptions::default()).unwrap();
        assert_eq!(plan.to.resolved.as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert!(plan.up_to_date, "notes: {:?}", plan.notes);
        assert!(!plan.manifest.changed);
        assert!(!plan.profile.changed);
        assert!(
            !fx.path().join(PLAN_FILE).exists(),
            "plan() must be read-only"
        );

        let report = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "no-op");
        assert!(
            !fx.path().join(BACKUP_ROOT).exists(),
            "a no-op takes no backup"
        );
    }

    #[test]
    fn a_minor_upgrade_rewrites_the_pin_and_profile_and_leaves_every_other_byte() {
        let fx = Fixture::new("minor", "0.1.0", "0.1.0");
        let first = plan(fx.path(), &to("0.2.0")).unwrap();
        assert_eq!(first.change, "minor");
        assert!(first.manifest.changed);
        assert!(first.profile.changed);
        assert_eq!(first.allowed_delta, vec!["profile".to_string()]);

        let report = apply(fx.path(), &first, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "applied");
        assert_eq!(report.accepted_delta, vec!["profile".to_string()]);
        assert!(!report.build_verified);

        let manifest = fs::read_to_string(fx.path().join("Cargo.toml")).unwrap();
        assert!(manifest
            .contains("kelson = { version = \"=0.2.0\", features = [\"caching-tenant-ports\"] }"));
        let profile = fs::read_to_string(fx.path().join("kelson.toml")).unwrap();
        assert!(profile.contains("framework = \"0.2.0\""));
        assert_eq!(
            fs::read_to_string(fx.path().join("app.rs")).unwrap(),
            LEGACY_APP
        );

        let again = plan(fx.path(), &to("0.2.0")).unwrap();
        assert!(again.up_to_date);
        let report = apply(fx.path(), &again, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "no-op");
    }

    #[test]
    fn a_path_override_upgrade_points_the_dependency_at_the_package() {
        let fx = Fixture::new("path", "0.1.0", "0.1.0");
        let pkg = fx.path().join("vendor/kelson");
        fs::create_dir_all(pkg.join("src")).unwrap();
        fs::write(
            pkg.join("Cargo.toml"),
            "[package]\nname = \"kelson\"\nversion = \"0.2.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        fs::write(pkg.join("src/lib.rs"), "").unwrap();

        let options = UpgradeOptions {
            to: Some("0.2.0".into()),
            deps_root: Some(pkg.display().to_string()),
            allow_breaking: false,
        };
        let first = plan(fx.path(), &options).unwrap();
        assert_eq!(first.from.resolved.as_deref(), Some("0.1.0"));
        assert_eq!(first.to.resolved.as_deref(), Some("0.2.0"));
        assert_eq!(
            first.to.path.as_deref(),
            Some("vendor/kelson"),
            "the dependency is rewritten to the project-relative package"
        );
        assert!(first.to.line.contains("path = \"vendor/kelson\""));

        let report = apply(fx.path(), &first, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "applied");
        let manifest = fs::read_to_string(fx.path().join("Cargo.toml")).unwrap();
        assert!(manifest.contains("path = \"vendor/kelson\""));
        assert!(
            !manifest.contains("version = \"=0.2.0\""),
            "path mode carries no version pin"
        );

        let again = plan(fx.path(), &options).unwrap();
        assert!(again.up_to_date, "notes: {:?}", again.notes);
    }

    #[test]
    fn a_fault_at_any_step_restores_every_touched_byte() {
        let registry = registry_with(neutral_rule());
        let steps = [
            "pre-gate",
            "backup",
            "manifest",
            "profile",
            "codemod:CFG-ADAPT-9001:app.rs",
            "wasm",
            "post-gate",
        ];
        for step in steps {
            let fx = Fixture::new(
                &format!("fault-{}", step.replace(':', "-")),
                "0.1.0",
                "0.1.0",
            );
            let plan = plan_with_registry(fx.path(), &to("0.2.0"), &registry).unwrap();
            let snap = snapshot(fx.path());
            let outcome = apply(
                fx.path(),
                &plan,
                &ApplyOptions {
                    fault_at: Some(step.to_string()),
                    ..ApplyOptions::default()
                },
                &ContractOnly,
            );
            assert!(outcome.is_err(), "fault at {step} must fail the upgrade");
            assert_snapshot(fx.path(), &snap);
            match step {
                "pre-gate" | "backup" => {
                    assert!(
                        read_report(fx.path()).is_none(),
                        "{step} runs before the transaction: no rollback report"
                    );
                }
                _ => {
                    let report = read_report(fx.path()).expect("rollback report");
                    assert_eq!(report.outcome, "rolled-back", "fault at {step}");
                    assert!(report.failure.is_some());
                }
            }
        }
    }

    #[test]
    fn a_contract_neutral_codemod_applies() {
        let fx = Fixture::new("neutral", "0.1.0", "0.1.0");
        let plan =
            plan_with_registry(fx.path(), &to("0.2.0"), &registry_with(neutral_rule())).unwrap();
        assert_eq!(plan.codemods.len(), 1);
        assert_eq!(plan.codemods[0].matches, 1);
        let report = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "applied");
        assert_eq!(
            report.accepted_delta,
            vec!["profile".to_string()],
            "the codemod itself is contract-neutral; only the profile pin moved"
        );
        assert!(fs::read_to_string(fx.path().join("app.rs"))
            .unwrap()
            .contains("route_v2()"));
    }

    #[test]
    fn an_undeclared_route_codemod_reverts_every_byte() {
        let fx = Fixture::new("undeclared", "0.1.0", "0.1.0");
        let rule = AdaptationRule {
            id: "CFG-ADAPT-9002".into(),
            adr: "0014".into(),
            file: "module.toml".into(),
            find: "/api/v1/fixture/ping".into(),
            replace: "/api/v1/fixture/pong".into(),
            since: Some("0.2.0".into()),
            dimension: None,
            note: None,
        };
        let plan = plan_with_registry(fx.path(), &to("0.2.0"), &registry_with(rule)).unwrap();
        let snap = snapshot(fx.path());
        let err = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly)
            .expect_err("an undeclared route move must be reverted");
        assert!(err.contains("undeclared"), "{err}");
        assert!(err.contains("routes"), "{err}");
        assert_snapshot(fx.path(), &snap);
        let report = read_report(fx.path()).unwrap();
        assert_eq!(report.outcome, "rolled-back");
    }

    #[test]
    fn a_declared_route_codemod_is_accepted_with_its_aggregate_graph_hash() {
        let fx = Fixture::new("declared", "0.1.0", "0.1.0");
        let rule = AdaptationRule {
            id: "CFG-ADAPT-9003".into(),
            adr: "0014".into(),
            file: "module.toml".into(),
            find: "/api/v1/fixture/ping".into(),
            replace: "/api/v1/fixture/pong".into(),
            since: Some("0.2.0".into()),
            dimension: Some("routes".into()),
            note: Some("route moved".into()),
        };
        let plan = plan_with_registry(fx.path(), &to("0.2.0"), &registry_with(rule)).unwrap();
        let report = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "applied");
        assert!(report.accepted_delta.contains(&"routes".to_string()));
        assert!(
            report.accepted_delta.contains(&"graph".to_string()),
            "the graph hash is the aggregate of the declared route move"
        );
        assert!(fs::read_to_string(fx.path().join("module.toml"))
            .unwrap()
            .contains("/api/v1/fixture/pong"));
    }

    #[test]
    fn a_codemod_only_fires_inside_its_version_window() {
        let fx = Fixture::new("window", "0.1.0", "0.1.0");
        let mut rule = neutral_rule();
        rule.since = Some("0.3.0".into());
        let registry = registry_with(rule);
        let before = plan_with_registry(fx.path(), &to("0.2.0"), &registry).unwrap();
        assert!(before.codemods.is_empty());
        let at = plan_with_registry(fx.path(), &to("0.3.0"), &registry).unwrap();
        assert_eq!(at.codemods.len(), 1);
    }

    /// D-100: `kelson fix` is the codemod-only surface over the same engine.
    /// Its plan never claims the pin or the profile moves, so `apply` cannot
    /// rewrite them.
    #[test]
    fn a_fix_plan_holds_the_pin_and_profile_still_and_declares_only_codemod_dimensions() {
        let fx = Fixture::new("fix-plan", "0.1.0", "0.1.0");
        let plan = fix_plan_with_registry(
            fx.path(),
            &to("0.2.0"),
            &registry_with(neutral_rule()),
        )
        .unwrap();
        assert!(!plan.manifest.changed, "fix never moves the dependency line");
        assert!(!plan.profile.changed, "fix never moves the framework line");
        assert_eq!(plan.codemods.len(), 1);
        assert!(!plan.up_to_date);
        assert!(
            plan.allowed_delta.is_empty(),
            "a contract-neutral codemod declares no dimension"
        );
        assert!(
            plan.notes.iter().any(|n| n.contains("codemods only")),
            "the plan says what it is: {:?}",
            plan.notes
        );
    }

    #[test]
    fn a_fix_applies_the_codemod_and_leaves_the_pin_and_profile_byte_exact() {
        let fx = Fixture::new("fix-apply", "0.1.0", "0.1.0");
        let manifest_before = fs::read(fx.path().join("Cargo.toml")).unwrap();
        let profile_before = fs::read(fx.path().join("kelson.toml")).unwrap();
        let plan = fix_plan_with_registry(
            fx.path(),
            &to("0.2.0"),
            &registry_with(neutral_rule()),
        )
        .unwrap();
        let report = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "applied");
        assert!(
            report.accepted_delta.is_empty(),
            "a neutral codemod moves no contract dimension: {:?}",
            report.accepted_delta
        );
        assert!(fs::read_to_string(fx.path().join("app.rs"))
            .unwrap()
            .contains("route_v2()"));
        assert_eq!(
            fs::read(fx.path().join("Cargo.toml")).unwrap(),
            manifest_before,
            "the pin is untouched"
        );
        assert_eq!(
            fs::read(fx.path().join("kelson.toml")).unwrap(),
            profile_before,
            "the profile is untouched"
        );
        assert!(
            read_report(fx.path()).is_some(),
            "fix writes the same evidence report an upgrade does"
        );
    }

    #[test]
    fn a_fix_with_no_pending_adaptations_is_a_no_op_that_still_reports() {
        let fx = Fixture::new("fix-noop", "0.1.0", "0.1.0");
        let plan = fix_plan_with_registry(fx.path(), &to("0.2.0"), &[]).unwrap();
        assert!(plan.up_to_date);
        assert!(plan.codemods.is_empty());
        let report = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "no-op");
        assert!(!fx.path().join(BACKUP_ROOT).exists());
    }

    #[test]
    fn a_fix_of_a_declared_contract_move_is_accepted_and_reports_the_dimension() {
        let fx = Fixture::new("fix-declared", "0.1.0", "0.1.0");
        let rule = AdaptationRule {
            id: "CFG-ADAPT-9003".into(),
            adr: "0014".into(),
            file: "module.toml".into(),
            find: "/api/v1/fixture/ping".into(),
            replace: "/api/v1/fixture/pong".into(),
            since: Some("0.2.0".into()),
            dimension: Some("routes".into()),
            note: Some("route moved".into()),
        };
        let manifest_before = fs::read(fx.path().join("Cargo.toml")).unwrap();
        let plan =
            fix_plan_with_registry(fx.path(), &to("0.2.0"), &registry_with(rule)).unwrap();
        let report = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly).unwrap();
        assert_eq!(report.outcome, "applied");
        assert!(report.accepted_delta.contains(&"routes".to_string()));
        assert!(report.accepted_delta.contains(&"graph".to_string()));
        assert_eq!(
            fs::read(fx.path().join("Cargo.toml")).unwrap(),
            manifest_before,
            "the declared move does not license a pin move"
        );
    }

    #[test]
    fn an_undeclared_fix_move_rolls_back_every_byte() {
        let fx = Fixture::new("fix-undeclared", "0.1.0", "0.1.0");
        let rule = AdaptationRule {
            id: "CFG-ADAPT-9002".into(),
            adr: "0014".into(),
            file: "module.toml".into(),
            find: "/api/v1/fixture/ping".into(),
            replace: "/api/v1/fixture/pong".into(),
            since: Some("0.2.0".into()),
            dimension: None,
            note: None,
        };
        let plan =
            fix_plan_with_registry(fx.path(), &to("0.2.0"), &registry_with(rule)).unwrap();
        let snap = snapshot(fx.path());
        let err = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly)
            .expect_err("an undeclared route move must be reverted");
        assert!(err.contains("undeclared"), "{err}");
        assert!(err.contains("routes"), "{err}");
        assert_snapshot(fx.path(), &snap);
        assert_eq!(read_report(fx.path()).unwrap().outcome, "rolled-back");
    }

    #[test]
    fn a_major_jump_requires_the_breaking_decision() {
        let fx = Fixture::new("major", "0.1.0", "0.1.0");
        let plan = plan(fx.path(), &to("1.0.0")).unwrap();
        assert_eq!(plan.change, "major");
        assert!(plan.requires_allow_breaking);

        let err = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly)
            .expect_err("MAJOR without --allow-breaking is refused");
        assert!(err.contains("MAJOR"), "{err}");

        let err = apply(
            fx.path(),
            &plan,
            &ApplyOptions {
                fault_at: None,
                allow_breaking: true,
            },
            &ContractOnly,
        )
        .expect_err("MAJOR needs the API-stability decision document");
        assert!(err.contains("API-STABILITY"), "{err}");

        fx.write("docs/API-STABILITY.md", "# Decisions\n\n## 1.0.0\n");
        let report = apply(
            fx.path(),
            &plan,
            &ApplyOptions {
                fault_at: None,
                allow_breaking: true,
            },
            &ContractOnly,
        )
        .unwrap();
        assert_eq!(report.outcome, "applied");
    }

    #[test]
    fn a_stale_wasm_guest_refuses_activation_and_restores() {
        let fx = Fixture::new("wasm", "0.1.0", "0.1.0");
        fx.add_stale_wasm_guest();
        let plan = plan(fx.path(), &to("0.2.0")).unwrap();
        assert_eq!(plan.wasm.len(), 1);
        assert!(plan.wasm[0].needs_recompile);

        let snap = snapshot(fx.path());
        let err = apply(fx.path(), &plan, &ApplyOptions::default(), &ContractOnly)
            .expect_err("a stale guest must refuse activation");
        assert!(err.contains("KSN_BOOT-WASM-STALE"), "{err}");
        assert_snapshot(fx.path(), &snap);
        assert_eq!(read_report(fx.path()).unwrap().outcome, "rolled-back");
    }

    #[test]
    fn live_preflight_requires_a_plan_expand_only_schema_and_fresh_guests() {
        let fx = Fixture::new("live", "0.1.0", "0.1.0");
        let mut plan = plan(fx.path(), &to("0.2.0")).unwrap();
        let promotion = fx.path().join("storage/framework/promotion.json");

        let err = live_preflight(&plan, &promotion).expect_err("missing promotion plan");
        assert!(err.contains("promotion plan"), "{err}");

        fs::create_dir_all(promotion.parent().unwrap()).unwrap();
        fs::write(&promotion, "{}").unwrap();
        live_preflight(&plan, &promotion).expect("a clean plan passes");

        plan.migrations.removed.push("0001_old".into());
        let err = live_preflight(&plan, &promotion).expect_err("contract-phase migration");
        assert!(err.contains("expand-contract"), "{err}");
        plan.migrations.removed.clear();

        plan.migrations.changed.push("0002_edit".into());
        let err = live_preflight(&plan, &promotion).expect_err("rewritten applied migration");
        assert!(err.contains("immutable"), "{err}");
        plan.migrations.changed.clear();

        plan.wasm.push(WasmGuestPlan {
            name: "guest".into(),
            version: "0.1.0".into(),
            binary: "plugins/guest.wasm".into(),
            sidecar: "plugins/guest.toml".into(),
            binary_sha256: String::new(),
            sidecar_sha256: String::new(),
            needs_recompile: true,
            recompile_dir: Some("plugins".into()),
            note: None,
        });
        let err = live_preflight(&plan, &promotion).expect_err("stale guest");
        assert!(err.contains("wasm"), "{err}");
    }

    #[test]
    fn the_update_advisory_tracks_the_pin_and_the_channel() {
        let fx = Fixture::new("update", "0.1.0", "0.1.0");
        let manifest = InstallManifest {
            schema: 1,
            version: "0.2.0".into(),
            tag: "v0.2.0".into(),
            channel: "stable".into(),
            features: Vec::new(),
            capabilities: BTreeMap::new(),
            external_budget: None,
            sbom: None,
            assets: Vec::new(),
        };
        let stable = update_advisory(Some(fx.path()), &manifest, "stable").unwrap();
        assert!(stable.update_available);
        assert_eq!(stable.relation, "newer_release");
        assert!(!stable.preview);
        assert_eq!(stable.project_pin.as_deref(), Some("0.1.0"));

        let edge = update_advisory(Some(fx.path()), &manifest, "edge").unwrap();
        assert!(edge.preview);
        assert!(edge.notes.iter().any(|n| n.contains("preview")));

        let outside = update_advisory(None, &manifest, "stable").unwrap();
        assert!(outside.project_pin.is_none());
        assert!(!outside.update_available);

        assert!(update_advisory(Some(fx.path()), &manifest, "nightly").is_err());
    }

    #[test]
    fn the_n_minus_one_policy_is_stated_for_about() {
        assert_eq!(previous_minor("1.4.2").as_deref(), Some("1.3.0"));
        assert_eq!(previous_minor("2.0.0"), None);
        let (support, policy) = compatibility_lines("1.4.2");
        assert!(support.contains("v1.3.0"));
        assert!(policy.contains("--allow-breaking"));
        assert!(policy.contains("API-STABILITY.md"));
    }
}
