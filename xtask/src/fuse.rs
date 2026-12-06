//! `cargo xtask fuse` — the one-crate packaging machine (W8 / D17).
//!
//! Publishes Kelson as EXACTLY ONE crates.io package: `kelson`, the entire
//! framework surface plus the `kelson` CLI binary, mechanically flattened out
//! of the workspace. The workspace keeps its multi-crate shape for development;
//! fusion is a packaging artifact only.
//!
//! - closure roots are `keel` (the umbrella) and `kelson-console`
//!   (the CLI); every member transitively reachable from them is fused, gated
//!   (`publish = false`) members included — they no longer need to exist on
//!   crates.io, which kills the first-publish bootstrap gap entirely.
//! - each member directory is copied verbatim under `src/members/<mod>/` so
//!   `include_str!` asset paths and submodule layout keep resolving; the crate
//!   root file (`lib.rs`, or the console's `main.rs`) becomes `mod.rs`.
//! - sources are rewritten: `keel_x::` -> `crate::keel_x::`, `crate::` ->
//!   `crate::<own>::`; inside `macro_rules!` bodies `$crate::item` is
//!   retargeted at the member module so exported macros stay hygienic for
//!   downstream users of the single `kelson` crate (`$crate::mac!()` calls
//!   stay at the crate root where macro_export keeps them).
//! - `#[macro_export]` macros are hoisted: a macro exported by any member
//!   lives at the FUSED crate root (`crate::fields!`), not at its module
//!   path, so `keel_x::mac!` and `crate::mac!` both lose the module
//!   segment. Two members exporting the same name would collide at that one
//!   root, which fusion cannot rename for you: that is a fatal gate.
//! - build-time assets are vendored: `sqlx::migrate!` resolves against the
//!   crate manifest and `include_str!/include_bytes!` against the including
//!   file, and fusion moves both bases. Any literal that escaped its member
//!   directory is copied into `assets/<workspace-relative path>` and the
//!   literal is rewritten to match; the gate then proves every asset literal
//!   in the package resolves to a file the package actually ships.
//! - manifests merge: external dependencies union their feature sets, member
//!   features are prefixed with the short module name, cross-crate feature
//!   requests land in the fused `default`, dev-dependencies are dropped (the
//!   fused package is not a test host; tests run in the workspace).
//!
//! Determinism: no timestamps, no absolute paths. `--check` re-fuses into a
//! temp dir and byte-compares against `--out` — CI uses it as the drift gate.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const ROOT_UMBRELLA: &str = "keel";
const ROOT_CONSOLE: &str = "keel-console";
/// Members that must never enter the fused closure, even if reachable.
const NEVER_FUSE: &[&str] = &["keel-xtask", "keel-arch-validation", "keel-module-marker"];
/// Gated members that are host binaries, not framework surface: fused only if
/// something in the closure links them (nothing does today; belt and braces).
const EXCLUDED_BINS: &[&str] = &["keel-host-demo", "keel-host-worker"];

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut out: Option<PathBuf> = None;
    let mut check = false;
    let mut syntax = false;
    let mut version_override: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                match args.get(i) {
                    Some(p) => out = Some(PathBuf::from(p)),
                    None => return fail("fuse [!!]: --out needs a path"),
                }
            }
            "--check" => check = true,
            "--syntax" => syntax = true,
            "--version" => {
                i += 1;
                match args.get(i) {
                    Some(v) => version_override = Some(v.clone()),
                    None => return fail("fuse [!!]: --version needs a value"),
                }
            }
            other => {
                println!("fuse [!!]: unknown flag {other}");
                println!(
                    "usage: cargo xtask fuse [--out <dir>] [--check] [--syntax] [--version X.Y.Z]"
                );
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let default_stage = root.join("target/fuse/kelson");
    let committed = out.clone().unwrap_or_else(|| default_stage.clone());
    let stage_dir = if check {
        std::env::temp_dir().join(format!("kelson-fuse-check-{}", std::process::id()))
    } else {
        committed.clone()
    };
    let _ = std::fs::remove_dir_all(&stage_dir);

    let ws = match load_ws(root) {
        Ok(ws) => ws,
        Err(e) => return fail(&format!("fuse [!!]: {e}")),
    };
    let version = version_override.unwrap_or(ws.version.clone());

    match build_package(&ws, &version, &stage_dir, root) {
        Ok(report) => print!("{}", report.summary()),
        Err(e) => {
            println!("fuse [!!]: {e}");
            println!(
                "fuse: staging kept at {} for inspection",
                stage_dir.display()
            );
            return ExitCode::FAILURE;
        }
    }

    if syntax {
        match syntax_gate(&stage_dir, &ws.edition) {
            Ok(failures) if failures.is_empty() => {
                println!("fuse --syntax: every staged source parses (rustfmt grammar check)");
            }
            Ok(failures) => {
                for f in failures.iter().take(20) {
                    println!("fuse --syntax [!!]: {f}");
                }
                println!(
                    "fuse --syntax [!!]: {} parse error line(s) — the rewrite produced unparseable Rust",
                    failures.len()
                );
                return ExitCode::FAILURE;
            }
            Err(e) => return fail(&format!("fuse [!!]: {e}")),
        }
    }

    if check {
        match compare_trees(&committed, &stage_dir) {
            Ok(()) => {
                println!("fuse --check: staging matches a fresh fuse (deterministic)");
                let _ = std::fs::remove_dir_all(&stage_dir);
                ExitCode::SUCCESS
            }
            Err(diff) => {
                println!("fuse --check [!!]: drift from staging:\n{diff}");
                let _ = std::fs::remove_dir_all(&stage_dir);
                ExitCode::FAILURE
            }
        }
    } else {
        println!(
            "XTASK-FUSE: version={version} out={} crates={}",
            stage_dir.display(),
            count_members(&stage_dir)
        );
        println!(
            "fuse: next — cargo check --manifest-path {}/Cargo.toml",
            stage_dir.display()
        );
        ExitCode::SUCCESS
    }
}

fn fail(msg: &str) -> ExitCode {
    println!("{msg}");
    ExitCode::FAILURE
}

fn count_members(stage: &Path) -> usize {
    match std::fs::read_dir(stage.join("src/members")) {
        Ok(rd) => rd.flatten().count(),
        Err(_) => 0,
    }
}

// ---------------------------------------------------------------- model

struct Member {
    dir: PathBuf,
    /// Rust module name in the fused crate (`-` -> `_`).
    mod_name: String,
    publishable: bool,
    /// `[dependencies]` only; dev-dependencies are dropped by fusion.
    deps: Vec<DepUse>,
    features: BTreeMap<String, Vec<String>>,
    root_file: Option<String>,
}

struct DepUse {
    /// Dependency key as written in the manifest (a rename keeps key != package).
    key: String,
    package: String,
    workspace: bool,
    optional: bool,
    features: Vec<String>,
    inline: Option<toml::Table>,
}

struct Ws {
    /// workspace root (`platform/keel-platform`): the base asset paths are
    /// measured against, and the package root they are re-based onto.
    root: PathBuf,
    version: String,
    edition: String,
    rust_version: String,
    license: String,
    repository: String,
    members: BTreeMap<String, Member>,
    workspace_dependencies: toml::Table,
}

fn load_ws(root: &Path) -> Result<Ws, String> {
    let raw = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("workspace Cargo.toml: {e}"))?;
    let v: toml::Value = raw
        .parse()
        .map_err(|e| format!("workspace toml parse: {e}"))?;
    let ws = v.get("workspace").ok_or("no [workspace]")?;
    let pkg = ws.get("package").ok_or("no [workspace.package]")?;
    let gs = |k: &str, d: &str| pkg.get(k).and_then(|x| x.as_str()).unwrap_or(d).to_string();
    let mut workspace_dependencies = toml::Table::new();
    if let Some(t) = ws.get("dependencies").and_then(|d| d.as_table()) {
        workspace_dependencies = t.clone();
    }
    let mut member_paths = keel_analyzer::parse_members(&raw)?;
    if !member_paths.iter().any(|p| p == "framework/keel") {
        for group in [
            "platform",
            "adapters",
            "framework",
            "tooling",
            "examples",
            "automation",
        ] {
            if let Ok(entries) = std::fs::read_dir(root.join(group)) {
                for entry in entries.flatten() {
                    let rel = format!("{group}/{}", entry.file_name().to_string_lossy());
                    if entry.path().join("Cargo.toml").is_file() && !member_paths.contains(&rel) {
                        member_paths.push(rel);
                    }
                }
            }
        }
    }

    let mut members = BTreeMap::new();
    for mp in member_paths {
        let dir = root.join(&mp);
        let manifest_path = dir.join("Cargo.toml");
        let mraw = std::fs::read_to_string(&manifest_path)
            .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
        let mv: toml::Value = mraw
            .parse()
            .map_err(|e| format!("{mp}: manifest parse: {e}"))?;
        let package = mv
            .get("package")
            .ok_or_else(|| format!("{mp}: no [package]"))?;
        let name = package
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| format!("{mp}: no name"))?
            .to_string();
        let publishable = match package.get("publish") {
            None => true,
            Some(toml::Value::Boolean(b)) => *b,
            Some(toml::Value::Array(_)) => true,
            Some(_) => false,
        };
        let root_file = ["src/lib.rs", "src/main.rs"]
            .iter()
            .find(|f| dir.join(f).is_file())
            .map(|f| f.to_string());
        let mut deps = Vec::new();
        let mut dep_tables = Vec::new();
        if let Some(dt) = mv.get("dependencies").and_then(|d| d.as_table()) {
            dep_tables.push(dt);
        }
        if let Some(targets) = mv.get("target").and_then(|t| t.as_table()) {
            for (_, target_val) in targets {
                if let Some(dt) = target_val.get("dependencies").and_then(|d| d.as_table()) {
                    dep_tables.push(dt);
                }
            }
        }
        for dt in dep_tables {
            for (key, spec) in dt {
                let (package, workspace, optional, features, inline) = match spec {
                    toml::Value::String(s) => {
                        let mut t = toml::Table::new();
                        t.insert("version".into(), toml::Value::String(s.clone()));
                        (key.clone(), false, false, vec![], Some(t))
                    }
                    toml::Value::Table(t) => {
                        let workspace = t
                            .get("workspace")
                            .and_then(|w| w.as_bool())
                            .unwrap_or(false);
                        // A workspace-inherited dependency names its package in
                        // the ROOT table, not here: W11 renames packages while
                        // the keys the allow-list and the `kelson-` prefix
                        // detection are keyed on stay `kelson-*`, so
                        // `[workspace.dependencies]`'s `package` field is the
                        // only place the real name appears. Without it the
                        // member's key would be mistaken for its package and a
                        // renamed member would look like an external crate.
                        let package = match t.get("package").and_then(|p| p.as_str()) {
                            Some(p) => p.to_string(),
                            None if workspace => workspace_dependencies
                                .get(key.as_str())
                                .and_then(|e| e.get("package"))
                                .and_then(|p| p.as_str())
                                .unwrap_or(key.as_str())
                                .to_string(),
                            None => key.clone(),
                        };
                        let optional = t.get("optional").and_then(|o| o.as_bool()).unwrap_or(false);
                        (
                            package,
                            workspace,
                            optional,
                            str_vec(t.get("features")),
                            Some(t.clone()),
                        )
                    }
                    _ => return Err(format!("{mp}: bad dependency entry {key}")),
                };
                deps.push(DepUse {
                    key: key.clone(),
                    package,
                    workspace,
                    optional,
                    features,
                    inline,
                });
            }
        }
        let mut features = BTreeMap::new();
        if let Some(ft) = mv.get("features").and_then(|f| f.as_table()) {
            for (k, val) in ft {
                features.insert(k.clone(), str_vec(Some(val)));
            }
        }
        // The fused module is named after the crate that source imports: the
        // `[lib] name` when the manifest pins one (after W16 the names are
        // `keel_*`, matching the packages' `keel-*`), and the package
        // name otherwise. Deriving it from the package alone would emit
        // `pub mod keel_core;` while every `use keel_foundation::` in the tree
        // names the lib.
        let mod_name = mv
            .get("lib")
            .and_then(|l| l.get("name"))
            .and_then(|n| n.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| name.replace('-', "_"));
        members.insert(
            name.clone(),
            Member {
                mod_name,
                dir,
                publishable,
                deps,
                features,
                root_file,
            },
        );
    }
    Ok(Ws {
        root: root.to_path_buf(),
        version: gs("version", "0.0.0"),
        edition: gs("edition", "2021"),
        rust_version: gs("rust-version", "1.89"),
        license: gs("license", "MIT OR Apache-2.0"),
        repository: gs("repository", ""),
        members,
        workspace_dependencies,
    })
}

fn str_vec(val: Option<&toml::Value>) -> Vec<String> {
    val.and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- closure

fn fusion_closure(ws: &Ws) -> Result<(Vec<String>, Vec<String>), String> {
    let mut included: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for r in [ROOT_UMBRELLA, ROOT_CONSOLE] {
        if !ws.members.contains_key(r) {
            return Err(format!("fusion root {r} is not a workspace member"));
        }
        queue.push_back(r.to_string());
    }
    while let Some(name) = queue.pop_front() {
        if included.contains(&name)
            || NEVER_FUSE.contains(&name.as_str())
            || EXCLUDED_BINS.contains(&name.as_str())
        {
            continue;
        }
        let m = ws
            .members
            .get(&name)
            .ok_or_else(|| format!("dependency {name} is not a workspace member"))?;
        if m.root_file.is_none() {
            return Err(format!(
                "{name}: reached the fusion closure but has no crate root file"
            ));
        }
        included.insert(name.clone());
        for d in &m.deps {
            if ws.members.contains_key(&d.package) && !included.contains(&d.package) {
                queue.push_back(d.package.clone());
            }
        }
    }
    let mut names: Vec<String> = included.iter().cloned().collect();
    names.sort();
    let mut order = Vec::new();
    let mut visited: BTreeMap<String, u8> = BTreeMap::new();
    for name in &names {
        topo_visit(
            name,
            ws,
            &included,
            &mut visited,
            &mut order,
            &mut Vec::new(),
        )?;
    }
    let gated: Vec<String> = order
        .iter()
        .filter(|n| !ws.members[n.as_str()].publishable)
        .cloned()
        .collect();
    Ok((order, gated))
}

fn topo_visit(
    name: &str,
    ws: &Ws,
    set: &BTreeSet<String>,
    visited: &mut BTreeMap<String, u8>,
    order: &mut Vec<String>,
    stack: &mut Vec<String>,
) -> Result<(), String> {
    match visited.get(name) {
        Some(1) => return Ok(()),
        Some(_) => return Err(format!("fusion dependency cycle through {name}")),
        None => {}
    }
    let m = &ws.members[name];
    visited.insert(name.to_string(), 0);
    stack.push(name.to_string());
    for d in &m.deps {
        if set.contains(&d.package) {
            topo_visit(&d.package, ws, set, visited, order, stack)?;
        }
    }
    stack.pop();
    visited.insert(name.to_string(), 1);
    order.push(name.to_string());
    Ok(())
}

// ---------------------------------------------------------------- report

struct FuseReport {
    fused: Vec<String>,
    gated: Vec<String>,
    external_deps: usize,
    features: usize,
    notes: Vec<String>,
}

impl FuseReport {
    fn summary(&self) -> String {
        let mut s = format!(
            "fuse: {} crate(s) fused into the single `kelson` package\n",
            self.fused.len()
        );
        s.push_str(&format!("fuse: order {}\n", self.fused.join(", ")));
        if !self.gated.is_empty() {
            s.push_str(&format!(
                "fuse: gated members included as internal modules (not published separately): {}\n",
                self.gated.join(", ")
            ));
        }
        s.push_str(&format!(
            "fuse: {} external dependencies, {} fused features\n",
            self.external_deps, self.features
        ));
        for n in &self.notes {
            s.push_str(&format!("fuse note: {n}\n"));
        }
        s
    }
}

// ---------------------------------------------------------------- build

fn build_package(ws: &Ws, version: &str, stage: &Path, root: &Path) -> Result<FuseReport, String> {
    let (order, gated) = fusion_closure(ws)?;
    let set: BTreeSet<String> = order.iter().cloned().collect();
    let mut mod_of: BTreeMap<String, String> = BTreeMap::new();
    let mut prefix_of: BTreeMap<String, String> = BTreeMap::new();
    for n in &order {
        let m = &ws.members[n];
        mod_of.insert(n.clone(), m.mod_name.clone());
        prefix_of.insert(
            n.clone(),
            m.mod_name.trim_start_matches("keel_").to_string(),
        );
    }
    let mut internal_mods: BTreeSet<String> = BTreeSet::new();
    for n in &order {
        internal_mods.insert(mod_of[n].clone());
    }

    // ---- macro_export namespace (hoisting). `#[macro_export]` places a macro
    // at the crate root, so in the fused crate every exported macro name is
    // addressed as `crate::name` — a `crate::<member>::name` path does not
    // exist for macros. Keyed by module name, which is the path token form.
    let mut exported_of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for n in &order {
        exported_of.insert(mod_of[n].clone(), exported_macros(&ws.members[n].dir));
    }
    let mut claimed: BTreeMap<String, String> = BTreeMap::new();
    for (modn, set) in &exported_of {
        for mac in set {
            if let Some(prev) = claimed.get(mac) {
                return Err(format!(
                    "macro_export collision at the fused crate root: `{mac}!` is exported by both {prev} and {modn} — one must be renamed in the workspace"
                ));
            }
            claimed.insert(mac.clone(), modn.clone());
        }
    }

    std::fs::create_dir_all(stage.join("src/members"))
        .map_err(|e| format!("cannot create staging: {e}"))?;

    let mut notes = Vec::new();
    let mut violations: Vec<String> = Vec::new();
    let mut merged_ext: BTreeMap<String, MergedDep> = BTreeMap::new();
    let mut fused_features: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut default_needs: BTreeSet<String> = BTreeSet::new();
    // Feature requests that are REQUIRED by a member's source (not optional
    // ergonomics), e.g. keel-tenancy -> keel-caching/tenant-ports. These must be
    // on in every build, so they are unioned into `default` AND listed on every
    // member-derived feature below (a `--no-default-features` build still names
    // whatever feature the user chose, and that feature must carry them).
    let mut required_union: BTreeSet<String> = BTreeSet::new();
    // prefixed-name registry across all members, for value mapping
    let mut member_feat_prefixed: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    for name in &order {
        let m = &ws.members[name];
        let md = prefix_of[name].clone();
        let modn = mod_of[name].clone();
        let is_console = name == ROOT_CONSOLE;

        // ---- copy member tree, rename the crate root to src/mod.rs
        let dest = stage.join("src/members").join(&modn);
        copy_member(&m.dir, &dest)?;
        let root_rel = m.root_file.clone().unwrap_or("src/lib.rs".into());
        let old_root = dest.join(&root_rel);
        let new_root = dest.join("src/mod.rs");
        std::fs::rename(&old_root, &new_root)
            .map_err(|e| format!("cannot rename root file of {name}: {e}"))?;

        // ---- per-member feature map old -> prefixed
        let mut feat_map: BTreeMap<String, String> = BTreeMap::new();
        for f in m.features.keys() {
            if f == "default" {
                continue;
            }
            let pref = format!("{md}-{f}");
            if fused_features.contains_key(&pref) {
                return Err(format!("fused feature collision: {pref}"));
            }
            feat_map.insert(f.clone(), pref);
        }
        member_feat_prefixed.insert(name.clone(), feat_map.clone());

        // ---- rewrite all .rs files of this member
        let macros = Macros {
            exported: exported_of[&modn].clone(),
            by_crate: exported_of.clone(),
        };
        let mut member_internal: BTreeSet<String> = BTreeSet::new();
        for dep in &m.deps {
            if let Some(dep_mod) = mod_of.get(&dep.package) {
                member_internal.insert(dep_mod.clone());
            }
            if let Some(dep_mod) = mod_of.get(&dep.key) {
                member_internal.insert(dep_mod.clone());
            }
        }
        for im in &internal_mods {
            if im.starts_with("keel_") || im.starts_with("kelson_") {
                member_internal.insert(im.clone());
            }
        }

        let mut files = Vec::new();
        collect_rs(&dest, &mut files);
        files.sort();
        let embedded = embedded_asset_files(&dest);
        for f in files {
            if embedded.contains(&f) {
                continue;
            }
            let src = std::fs::read_to_string(&f)
                .map_err(|e| format!("cannot read {}: {e}", f.display()))?;
            let out = rewrite_source(
                &src,
                &modn,
                &member_internal,
                &feat_map,
                &macros,
                is_console && f == new_root,
            );
            if out != src {
                std::fs::write(&f, out)
                    .map_err(|e| format!("cannot write {}: {e}", f.display()))?;
            }
        }

        // ---- fusion audit (the compiler-free proof the rewrite was complete)
        violations.extend(audit_member(&dest, &member_internal, &embedded));

        // ---- merge dependencies
        for d in &m.deps {
            if set.contains(&d.package) {
                // internal: now a module; feature requests become default needs
                let dep_prefixed = member_feat_prefixed.get(&d.package);
                for fr in &d.features {
                    // An explicit `features = [...]` request is required to build
                    // the requesting crate AT ALL (e.g. keel-tenancy needs
                    // keel-caching/tenant-ports or its scoped module won't
                    // compile). Such a request must hold in EVERY build, so it is
                    // unioned unconditionally -- NOT only in `default`, or a
                    // `--no-default-features` build silently drops it.
                    if let Some(p) = dep_prefixed.and_then(|fm| fm.get(fr)) {
                        // The console's own engine requests belong to the
                        // `keel_console` feature (added separately), not to a
                        // global required union.
                        if is_console {
                            default_needs.insert(p.clone());
                        } else {
                            required_union.insert(p.clone());
                        }
                    } else if fr != "default" {
                        notes.push(format!("{name}: feature request {fr} on internal dep {} unresolved — left to default", d.package));
                    }
                }
                if d.optional {
                    notes.push(format!(
                        "{name}: optional internal dep {} became an always-compiled module (cfg gating only)",
                        d.package
                    ));
                }
                continue;
            }
            let base: Option<toml::Value> = if d.workspace {
                ws.workspace_dependencies.get(&d.key).cloned()
            } else {
                d.inline.clone().map(toml::Value::Table)
            };
            let entry = merged_ext
                .entry(d.package.clone())
                .or_insert_with(|| MergedDep {
                    local_key: if d.key != d.package {
                        Some(d.key.clone())
                    } else {
                        None
                    },
                    version: String::new(),
                    features: BTreeSet::new(),
                    optional: true,
                    default_features: None,
                });
            // A workspace (or member) entry may be the plain-string version
            // form (`aes-gcm = "0.10"`) or a table; both must carry the pin.
            let ver = match base.as_ref() {
                Some(toml::Value::String(s)) => s.clone(),
                Some(v) => v
                    .get("version")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                None => String::new(),
            };
            if entry.version.is_empty() && !ver.is_empty() {
                entry.version = ver;
            }
            if let Some(fs) = base
                .as_ref()
                .and_then(|b| b.as_table())
                .and_then(|t| t.get("features"))
            {
                entry.features.extend(str_vec(Some(fs)));
            }
            entry.features.extend(d.features.iter().cloned());
            if !d.optional {
                entry.optional = false;
            }
            if let Some(df) = base
                .as_ref()
                .and_then(|b| b.as_table())
                .and_then(|t| {
                    t.get("default-features")
                        .or_else(|| t.get("default_features"))
                })
                .and_then(|x| x.as_bool())
            {
                entry.default_features = Some(df);
            }
        }

        // ---- merge features
        for (f, vals) in &m.features {
            if f == "default" {
                continue; // handled below with the same mapper as values
            }
            let mut out_vals = Vec::new();
            for v in vals {
                map_feature_value(ws, &set, &member_feat_prefixed, name, v, &mut out_vals);
            }
            fused_features.insert(feat_map[f].clone(), out_vals);
        }
        if let Some(def) = m.features.get("default") {
            let mut out_vals = Vec::new();
            for v in def {
                map_feature_value(ws, &set, &member_feat_prefixed, name, v, &mut out_vals);
            }
            default_needs.extend(out_vals);
        }
    }

    // ---- build-time assets: vendor what escaped a member, rewrite what moved
    let asset_notes = vendor_assets(ws, &order, &mod_of, stage)?;
    notes.extend(asset_notes);

    // Internal-dep feature requests (e.g. tenancy -> caching/tenant-ports)
    // already landed in default_needs via dep tables; member defaults too.
    // `required_union` features must survive `--no-default-features`, so append
    // them to EVERY feature (any build enables at least the chosen feature) and
    // to `default`.
    if !required_union.is_empty() {
        for (fname, vals) in fused_features.iter_mut() {
            for r in &required_union {
                if r != fname && !vals.contains(r) {
                    vals.push(r.clone());
                }
            }
        }
        default_needs.extend(required_union.iter().cloned());
    }
    // Optional dep that lost optionality: strip its dep: references.
    for (fname, vals) in fused_features.iter_mut() {
        vals.retain(|v| match v.strip_prefix("dep:") {
            Some(rest) => merged_ext.get(rest).map(|m| m.optional).unwrap_or(true),
            None => true,
        });
        let _ = fname;
    }

    // ---- refuse to emit a package the compiler would only fail later
    if !violations.is_empty() {
        let shown = violations
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  ");
        let more = if violations.len() > 25 { "\n  …" } else { "" };
        return Err(format!(
            "{} unfused path(s) survived the rewrite:\n  {shown}{more}",
            violations.len()
        ));
    }

    // ---- generate lib.rs
    let mut lib = String::from(
        "//! `kelson` - the fused single-crate framework distribution.\n\
         //! Generated by `cargo xtask fuse` (W8/D17). Do not edit: the workspace\n\
         //! under platform/keel-platform is the source of truth.\n\
         #![allow(dead_code, unused_imports, unused_variables)]\n\n",
    );
    for name in &order {
        let modn = &mod_of[name];
        if *name == ROOT_CONSOLE {
            // The CLI is gated behind its own module-named feature, which carries
            // the engines. Default builds are engine-free (ADR-P0-04).
            lib.push_str(&format!(
                "#[cfg(feature = \"{modn}\")]\n#[path = \"members/{modn}/src/mod.rs\"]\npub mod {modn};\n\n"
            ));
        } else {
            lib.push_str(&format!(
                "#[path = \"members/{modn}/src/mod.rs\"]\npub mod {modn};\n\n"
            ));
        }
    }
    lib.push_str(
        "// ADR 0022 §3: the W16 identifier sweep renamed the member modules from\n\
         // `kelson_*` to `keel_*`; the old paths keep resolving for one window.\n",
    );
    for name in &order {
        let modn = &mod_of[name];
        if let Some(suffix) = modn.strip_prefix("keel_") {
            // Mirror the module gate: the console alias is only valid when the
            // console (and its engines) are enabled.
            let gate = if *name == ROOT_CONSOLE {
                format!("#[cfg(feature = \"{modn}\")]\n")
            } else {
                String::new()
            };
            lib.push_str(&format!(
                "{gate}pub use crate::{modn} as kelson_{suffix};\n"
            ));
        }
    }
    lib.push('\n');
    lib.push_str(
        "/// Ergonomy alias: the public framework surface via the umbrella module.\n\
         pub use crate::keel_framework as framework;\n\
         \n\
         // One-dependency projects name these through the framework root\n\
         // (`use kelson::serde_json;`), so their manifests stay a single line\n\
         // pinned to the versions this package was built against.\n\
         pub use serde;\n\
         pub use serde_json;\n\
         pub use time;\n\
         pub use tokio;\n\
         pub use uuid;\n\
         \n\
         /// The distribution version `kelson new` pins into generated manifests.\n\
         pub const KELSON_VERSION: &str = env!(\"CARGO_PKG_VERSION\");\n",
    );
    // Curated public surface (design 2026-12-05 §4.3): the application-facing
    // database API. The raw member modules (`kelson::adapters`, ...) remain
    // reachable, but the documented contract is this module. `DbPool` lives in
    // the engine modules, so the whole module is gated on the console feature
    // (which carries the engines); an engine-free `kelson` has no `kelson::db`.
    if order.iter().any(|n| n == "adapters") {
        lib.push_str(
            "\n/// Application-facing database handle and per-driver connect helpers.\n\
             /// The application-facing database API. The whole module is gated\n\
             /// on the console feature because `DbPool` is defined in the\n\
             /// engine modules; an engine-free `kelson` has no `kelson::db`.\n\
             #[cfg(feature = \"keel_console\")]\n\
             pub mod db {\n\
                 pub use crate::adapters::database::mysql::DbPool;\n\
                 pub use crate::adapters::database::{mysql, postgres};\n\
             }\n",
        );
    }
    std::fs::write(stage.join("src/lib.rs"), lib)
        .map_err(|e| format!("cannot write lib.rs: {e}"))?;

    // ---- bin shim (the published `kelson` binary). It only builds when the
    // console (and therefore the engines) are enabled; `default` includes them.
    std::fs::write(
        stage.join("src/bin_kelson.rs"),
        "// The `kelson` CLI: a thin shim over the fused console module.\n\
         fn main() -> std::process::ExitCode {\n    kelson::keel_console::main()\n}\n",
    )
    .map_err(|e| format!("cannot write bin shim: {e}"))?;

    // ---- manifest
    // Fail early rather than emit a package that floats on unlocked externals:
    // every merged dependency must carry the version pin its members used.
    let unpinned: Vec<&String> = merged_ext
        .iter()
        .filter(|(_, d)| d.version.is_empty())
        .map(|(k, _)| k)
        .collect();
    if !unpinned.is_empty() {
        return Err(format!(
            "external dependencies with no resolvable version pin: {}",
            unpinned
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let mut feats = fused_features;
    let mut default_vals: Vec<String> = default_needs.into_iter().collect();
    // ADR-P0-04 ("engines never in default"): the console CLI is the only
    // unconditional consumer of the DB engines, so it must not sit in the
    // library default. Move the console module behind a `cli` feature, and carry
    // both engines there (the CLI hard-depends on DbPool::Postgres|MySql). The
    // library then defaults to engine-free, but still ships an engine-free
    // `kelson::db` (the app-facing types are dialect-neutral).
    let console_mod = mod_of.get(ROOT_CONSOLE).cloned();
    let has_console = order.iter().any(|n| n == ROOT_CONSOLE);
    if has_console {
        let engines = ["adapters-mysql", "adapters-postgres"];
        default_vals.retain(|f| !engines.contains(&f.as_str()));
        let console_feat = console_mod.as_deref().map(|m| m.to_string());
        if let Some(modname) = console_feat {
            // feature name == module name, so `#[cfg(feature = "keel_console")]`
            // on the console module selects exactly this. The console is NOT in
            // `default`: the library default ships engine-free (ADR-P0-04); the
            // CLI is built explicitly (`--features keel_console`) or by the bin.
            feats.insert(
                modname,
                engines
                    .iter()
                    .map(|e| e.to_string())
                    .chain(required_union.iter().cloned())
                    .collect(),
            );
        } else {
            for e in engines {
                feats.insert(e.to_string(), vec![]);
            }
        }
    }
    default_vals.sort();
    feats.insert("default".into(), default_vals);
    // ---- distribution feature aliases (D19). `kelson new` writes these
    // stable names into generated manifests; they forward to the
    // member-derived feature names above, so an internal rename cannot
    // silently change what a project asked for.
    {
        let target = "views-live-transport";
        if !feats.contains_key(target) {
            return Err(format!(
                "distribution feature alias `realtime` has no fused target `{target}` — \
                 the views live-transport gate disappeared from the closure"
            ));
        }
        if feats
            .insert("realtime".to_string(), vec![target.to_string()])
            .is_some()
        {
            return Err(
                "distribution feature alias `realtime` collides with a member feature".into(),
            );
        }
    }
    for (f, vals) in &feats {
        for v in vals {
            let target = v.strip_prefix("dep:").unwrap_or(v);
            let base = target.split('/').next().unwrap_or(target);
            if !feats.contains_key(base) && !merged_ext.contains_key(base) {
                return Err(format!("fused feature {f} references unknown item {base}"));
            }
        }
    }
    // ---- capability gate (D17). The fused `[features]` table is this
    // packaging artifact's boot contract. A `cfg(feature = "x")` naming a
    // feature that does not exist compiles NOTHING: the gated area vanishes
    // from every build instead of refusing to boot without its capability —
    // precisely the failure mode the KSN_BOOT contracts exist to prevent, so
    // the packaging machine refuses to emit such a package.
    let (dangling, used) = feature_refs(
        &stage.join("src"),
        &embedded_asset_files(&stage.join("src")),
    );
    let mut allowed: BTreeSet<String> = feats.keys().cloned().collect();
    for (dep, d) in &merged_ext {
        // cargo gives every optional dependency an implicit feature of its name
        if d.optional {
            allowed.insert(dep.clone());
        }
    }
    let dangling: Vec<String> = dangling
        .into_iter()
        .filter(|(name, _)| !allowed.contains(name))
        .map(|(name, at)| format!("{at}: feature = \"{name}\""))
        .collect();
    if !dangling.is_empty() {
        return Err(format!(
            "{} feature reference(s) name no fused feature (the gated code would never compile):\n  {}",
            dangling.len(),
            dangling.iter().take(25).cloned().collect::<Vec<_>>().join("\n  ")
        ));
    }
    // Supply-chain budget: the fused crate is where policy v2 D-62's cap on
    // external dependencies finally means something (one artifact, one count).
    // Read the reviewed cap from deps-policy.toml (G-10), not the const
    // fallback: the fused closure is the whole framework surface, so its
    // reviewed number differs from the per-crate EXTERNAL_CAP default.
    let ext_cap = keel_analyzer::external_cap(root);
    if merged_ext.len() > ext_cap {
        return Err(format!(
            "fused package carries {} external dependencies, over the policy budget of {}",
            merged_ext.len(),
            ext_cap
        ));
    }
    // Vestigial gates are reported, not fatal (test-skip flags legitimately
    // reference code the packager does not ship).
    for f in feats.keys() {
        if f == "default" || used.contains(f) {
            continue;
        }
        let referenced_by_feature = feats.values().any(|vals| {
            vals.iter()
                .any(|v| v.strip_prefix("dep:").unwrap_or(v).split('/').next() == Some(f.as_str()))
        });
        if !referenced_by_feature {
            notes.push(format!(
                "feature {f} gates no shipped code and is not implied by another feature"
            ));
        }
    }
    let caps = capability_map(ws, &order, &prefix_of, &merged_ext);
    std::fs::write(
        stage.join("Cargo.toml"),
        render_manifest(ws, version, &merged_ext, &feats, &caps, root),
    )
    .map_err(|e| format!("cannot write Cargo.toml: {e}"))?;
    std::fs::write(
        stage.join("README.md"),
        "# kelson\n\nThe Kelson framework as one crate: fused from the keel-platform\n\
         workspace by `cargo xtask fuse`. Get the CLI from the prebuilt-binary\n\
         installer (install.sh / install.ps1) or `cargo install kelson`.\n\n\
         Generated artifact: the workspace is the source of truth and the test\n\
         host, so do not edit this package in place and do not expect its\n\
         `#[cfg(test)]` modules to run — send changes upstream.\n",
    )
    .map_err(|e| format!("cannot write README: {e}"))?;

    Ok(FuseReport {
        fused: order,
        gated,
        external_deps: merged_ext.len(),
        features: feats.len(),
        notes,
    })
}

/// Resolve a feature value's dependency name, which is the member's
/// manifest KEY, to the package it names in this workspace. W11 renames
/// packages to `keel-*` while the keys stay `kelson-*`, so a raw key must
/// never be compared against the fused set of package names.
fn resolve_dep_package<'a>(ws: &'a Ws, owner: &str, key: &str) -> Option<&'a str> {
    ws.members
        .get(owner)?
        .deps
        .iter()
        .find(|d| d.key == key)
        .map(|d| d.package.as_str())
}

/// Map one feature value from the member world into the fused world.
fn map_feature_value(
    ws: &Ws,
    set: &BTreeSet<String>,
    prefixed: &BTreeMap<String, BTreeMap<String, String>>,
    owner: &str,
    v: &str,
    out: &mut Vec<String>,
) {
    if v == "default" {
        return;
    }
    if let Some(rest) = v.strip_prefix("dep:") {
        if let Some(pkg) = resolve_dep_package(ws, owner, rest) {
            if set.contains(pkg) {
                return; // internal dep: became a module, gated by cfg only
            }
        }
        out.push(v.to_string()); // external optional dep kept as dep:
        return;
    }
    if let Some((dep, feat)) = v.split_once('/') {
        let internal_pkg = resolve_dep_package(ws, owner, dep).filter(|p| set.contains(*p));
        if let Some(pkg) = internal_pkg {
            // request against an internal dep's feature -> its prefixed name
            if let Some(p) = prefixed.get(pkg).and_then(|fm| fm.get(feat)) {
                out.push(p.clone());
            }
        } else {
            out.push(v.to_string()); // external/dep-feature kept as-is
        }
        return;
    }
    // bare name: own feature, or (legacy) optional-dep activation
    if let Some(p) = prefixed.get(owner).and_then(|fm| fm.get(v)) {
        out.push(p.clone());
        return;
    }
    if resolve_dep_package(ws, owner, v).is_some_and(|p| set.contains(p)) {
        return; // optional activation of an internal dep, now always compiled
    }
    out.push(v.to_string());
}

struct MergedDep {
    local_key: Option<String>,
    version: String,
    features: BTreeSet<String>,
    optional: bool,
    default_features: Option<bool>,
}

impl MergedDep {
    /// An entry starts as `optional: true` and is downgraded by the first
    /// non-optional user (`entry.optional = false` in the merge loop).
    fn is_optional(&self) -> bool {
        self.optional
    }
}

fn render_manifest(
    ws: &Ws,
    version: &str,
    ext: &BTreeMap<String, MergedDep>,
    feats: &BTreeMap<String, Vec<String>>,
    caps: &BTreeMap<String, Vec<String>>,
    root: &Path,
) -> String {
    let mut s = String::new();
    s.push_str("[package]\nname = \"kelson\"\n");
    s.push_str(&format!("version = \"{version}\"\n"));
    s.push_str(&format!("edition = \"{}\"\n", ws.edition));
    s.push_str(&format!("rust-version = \"{}\"\n", ws.rust_version));
    s.push_str(&format!("license = \"{}\"\n", ws.license));
    if !ws.repository.is_empty() {
        s.push_str(&format!("repository = \"{}\"\n", ws.repository));
    }
    s.push_str("description = \"Kelson: the MVVC-first Rust web framework and CLI, distributed as one fused crate\"\n");
    s.push_str("keywords = [\"kelson\", \"framework\", \"web\", \"mvc\"]\n");
    s.push_str("categories = [\"web-programming::http-server\", \"web-programming::websocket\"]\n");
    s.push_str("readme = \"README.md\"\n");
    // The staging tree lives under the repository's gitignored `target/`, so
    // cargo's git-based file list would package nothing. Naming the contents
    // explicitly makes the artifact's file list a property of this manifest,
    // not of wherever the packager happened to run.
    s.push_str("include = [\"src/**\", \"assets/**\", \"README.md\"]\n\n");
    s.push_str("# standalone: detach from any parent workspace discovery\n[workspace]\n\n");
    s.push_str("[lib]\nname = \"kelson\"\npath = \"src/lib.rs\"\n\n");
    // The CLI needs the console (and therefore the engines), which are not in
    // the library default; `required-features` keeps an engine-free `cargo check`
    // from trying to build the bin.
    s.push_str("[[bin]]\nname = \"kelson\"\npath = \"src/bin_kelson.rs\"\nrequired-features = [\"keel_console\"]\n\n");
    s.push_str("[dependencies]\n");
    for (pkg, d) in ext {
        let local = d.local_key.as_ref().unwrap_or(pkg);
        let mut parts = Vec::new();
        if d.local_key.is_some() {
            parts.push(format!("package = \"{pkg}\""));
        }
        if !d.version.is_empty() {
            parts.push(format!("version = \"{}\"", d.version));
        }
        if !d.features.is_empty() {
            let fs = d
                .features
                .iter()
                .map(|f| format!("\"{f}\""))
                .collect::<Vec<_>>()
                .join(", ");
            parts.push(format!("features = [{fs}]"));
        }
        if d.default_features == Some(false) {
            parts.push("default-features = false".to_string());
        }
        if d.is_optional() {
            parts.push("optional = true".to_string());
        }
        if parts.is_empty() {
            s.push_str(&format!("{local} = \"*\"\n"));
        } else {
            s.push_str(&format!("{local} = {{ {} }}\n", parts.join(", ")));
        }
    }
    s.push_str("\n[features]\n");
    for (f, vals) in feats {
        let vs = vals
            .iter()
            .map(|v| format!("\"{v}\""))
            .collect::<Vec<_>>()
            .join(", ");
        s.push_str(&format!("{f} = [{vs}]\n"));
    }
    // Capability declaration (D17): what the artifact needs from the host.
    // `always-external` is compiled regardless of any feature; a feature's own
    // list is what it can additionally pull in. The installer,
    // `kelson release --verify` and `kelson doctor --capabilities` read this
    // to refuse a host that cannot satisfy a feature *before* deploy.
    s.push_str("\n[package.metadata.kelson]\n");
    s.push_str(&format!(
        "external-budget = {}\n",
        keel_analyzer::external_cap(root)
    ));
    s.push_str(&format!("external-used = {}\n", ext.len()));
    let always: Vec<&String> = ext
        .iter()
        .filter(|(_, d)| !d.optional)
        .map(|(k, _)| k)
        .collect();
    let aw = always
        .iter()
        .map(|k| format!("\"{k}\""))
        .collect::<Vec<_>>()
        .join(", ");
    s.push_str(&format!("always-external = [{aw}]\n"));
    s.push_str("\n[package.metadata.kelson.capabilities]\n");
    for (f, deps) in caps {
        let ds = deps
            .iter()
            .map(|d| format!("\"{d}\""))
            .collect::<Vec<_>>()
            .join(", ");
        s.push_str(&format!("\"{f}\" = [{ds}]\n"));
    }
    s
}

// ---------------------------------------------------------------- audit

/// A path that names an internal crate without going through the fused module
/// tree: `keel_x::…` or `::keel_x::…` not preceded by `crate::`/`$crate::`,
/// found in a *code* span. Comments and strings are the rewriter's blind spot
/// by design (scaffold templates in `kelson-codegen` legitimately name
/// workspace crates that a generated project pulls in), so they are skipped
/// here for the same reason they are skipped there.
/// Returned as `(byte offset, token)`.
fn stray_internal_paths(src: &str, internal: &BTreeSet<String>) -> Vec<(usize, String)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let mut j = i;
        if skip_comment_str(src, b, &mut j) {
            i = j;
            continue;
        }
        // a candidate starts an identifier (a `:` before it is a path
        // separator, so `foo::keel_x::` is caught as confidently as
        // `keel_x::`). The needle is matched on BYTES: `i` steps one byte at
        // a time and may sit inside a multi-byte character, and an ASCII byte
        // can never be a UTF-8 continuation byte, so a hit is always a boundary.
        let boundary =
            i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'$');
        if boundary && (b[i].is_ascii_alphabetic() || b[i] == b'_') {
            let mut k = i;
            while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_') {
                k += 1;
            }
            let tok = &src[i..k];
            if internal.contains(tok) && src.get(k..k + 2) == Some("::") {
                // If preceded by an identifier (e.g. `tokio::runtime::`), `tok` is a submodule
                // of an external/other crate, not a top-level unfused crate reference.
                let is_submodule = if let Some(before_colons) = src[..i].strip_suffix("::") {
                    let mut chars = before_colons.chars().rev();
                    let has_ident = chars
                        .next()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
                    has_ident && !before_colons.ends_with("crate")
                } else {
                    false
                };
                if is_submodule {
                    i = k;
                    continue;
                }
                // the fused form is `crate::<tok>::` / `$crate::<tok>::`, and
                // the `crate` segment must itself start a path
                let ok = match src[..i].strip_suffix("crate::") {
                    None => false,
                    Some(p) => {
                        p.is_empty()
                            || p.ends_with('$')
                            || !p
                                .chars()
                                .next_back()
                                .map(|c| c.is_alphanumeric() || c == '_')
                                .unwrap_or(false)
                    }
                };
                if !ok {
                    out.push((i, tok.to_string()));
                }
            }
        }
        i += 1;
    }
    out
}

fn line_col(src: &str, byte: usize) -> (usize, usize) {
    let (mut line, mut col) = (1usize, 1usize);
    for (idx, ch) in src.char_indices() {
        if idx >= byte {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Audit every rewritten source of one staged member.
fn audit_member(dest: &Path, internal: &BTreeSet<String>, skip: &BTreeSet<PathBuf>) -> Vec<String> {
    let mut files = Vec::new();
    collect_rs(dest, &mut files);
    files.sort();
    let mut violations = Vec::new();
    for f in files {
        if skip.contains(&f) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&f) else {
            continue;
        };
        for (byte, tok) in stray_internal_paths(&src, internal) {
            let (line, col) = line_col(&src, byte);
            violations.push(format!(
                "{}:{line}:{col}: unfused path `{tok}::`",
                f.display()
            ));
        }
    }
    violations
}

/// Every `cfg`-style `feature = "name"` reference in *code* position under
/// `dir`, returned as (name, `path:line`) plus the set of names seen. Feature
/// names inside comments and string literals are deliberately not collected:
/// a scaffold template naming a workspace crate is not a build claim.
fn feature_refs(dir: &Path, skip: &BTreeSet<PathBuf>) -> (Vec<(String, String)>, BTreeSet<String>) {
    let mut refs = Vec::new();
    let mut used = BTreeSet::new();
    let mut files = Vec::new();
    collect_rs(dir, &mut files);
    files.sort();
    for f in files {
        if skip.contains(&f) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&f) else {
            continue;
        };
        let b = src.as_bytes();
        let mut i = 0usize;
        while i < b.len() {
            let mut j = i;
            if skip_comment_str(&src, b, &mut j) {
                i = j;
                continue;
            }
            if b[i] == b'f'
                && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
                && src[i..].starts_with("feature")
            {
                let mut k = i + 7;
                while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
                    k += 1;
                }
                if b.get(k) == Some(&b'=') {
                    k += 1;
                    while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
                        k += 1;
                    }
                    if b.get(k) == Some(&b'"') {
                        let s = k + 1;
                        if let Some(e) = src[s..].find('"') {
                            let name = src[s..s + e].to_string();
                            let (line, col) = line_col(&src, i);
                            used.insert(name.clone());
                            refs.push((name, format!("{}:{line}:{col}", f.display())));
                            i = s + e + 1;
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
    }
    (refs, used)
}

/// What each fused feature can pull into the build, resolved through the
/// member feature graph to *external* crates. Internal (fused) crates are not
/// capabilities — they compile either way — so they resolve through.
///
/// Emitted into the package as `[package.metadata.kelson]` so the installer,
/// `release --verify` and `kelson doctor --capabilities` can refuse a target
/// host that lacks the service a feature needs, instead of failing at runtime.
fn capability_map(
    ws: &Ws,
    order: &[String],
    prefix_of: &BTreeMap<String, String>,
    merged_ext: &BTreeMap<String, MergedDep>,
) -> BTreeMap<String, Vec<String>> {
    fn resolve(
        ws: &Ws,
        merged: &BTreeMap<String, MergedDep>,
        member: &str,
        feat: &str,
        out: &mut BTreeSet<String>,
        seen: &mut BTreeSet<(String, String)>,
    ) {
        if !seen.insert((member.to_string(), feat.to_string())) {
            return;
        }
        let Some(m) = ws.members.get(member) else {
            return;
        };
        let Some(vals) = m.features.get(feat) else {
            return;
        };
        for v in vals.clone() {
            if v == "default" {
                resolve(ws, merged, member, "default", out, seen);
                continue;
            }
            if let Some(rest) = v.strip_prefix("dep:") {
                if merged.contains_key(rest) {
                    out.insert(rest.to_string());
                }
                continue;
            }
            if let Some((a, b)) = v.split_once('/') {
                if ws.members.contains_key(a) {
                    resolve(ws, merged, a, b, out, seen);
                } else if merged.contains_key(a) {
                    out.insert(a.to_string());
                }
                continue;
            }
            // bare name: another feature of this member, or an optional dep
            if m.features.contains_key(v.as_str()) {
                resolve(ws, merged, member, &v, out, seen);
            } else if merged.contains_key(v.as_str()) {
                out.insert(v);
            }
        }
    }

    let mut caps = BTreeMap::new();
    for name in order {
        let m = &ws.members[name];
        let pref = &prefix_of[name];
        for feat in m.features.keys() {
            if feat == "default" {
                continue;
            }
            let mut out = BTreeSet::new();
            let mut seen = BTreeSet::new();
            resolve(ws, merged_ext, name, feat, &mut out, &mut seen);
            caps.insert(
                format!("{pref}-{feat}"),
                out.into_iter().collect::<Vec<_>>(),
            );
        }
    }
    caps
}

// ---------------------------------------------------------------- copy

fn copy_member(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let n = entry.file_name().to_string_lossy().to_string();
        if matches!(
            n.as_str(),
            "Cargo.toml" | "target" | "tests" | "benches" | "examples" | "node_modules"
        ) {
            continue;
        }
        let p = entry.path();
        let out = dst.join(&n);
        if p.is_dir() {
            copy_tree(&p, &out, true)?;
        } else if p.is_file() {
            std::fs::copy(&p, &out)
                .map_err(|e| format!("{} -> {}: {e}", p.display(), out.display()))?;
        }
    }
    Ok(())
}

/// Copy a directory tree into the package.
///
/// `manifests_as_templates` renames nested `Cargo.toml` files to
/// `Cargo.toml.tpl`: Cargo treats any directory that carries its own manifest
/// as a sub-package and silently drops it from `cargo package`, even under an
/// explicit `include`, which would strip the scaffold templates out of the
/// published crate. The templates are data, not packages; `vendor_assets`
/// re-points the `include_str!` literals that read them.
fn copy_tree(src: &Path, dst: &Path, manifests_as_templates: bool) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let p = entry.path();
        let name = entry.file_name();
        let out = if manifests_as_templates && name == "Cargo.toml" {
            dst.join("Cargo.toml.tpl")
        } else {
            dst.join(&name)
        };
        if p.is_dir() {
            copy_tree(&p, &out, manifests_as_templates)?;
        } else if p.is_file() {
            std::fs::copy(&p, &out)
                .map_err(|e| format!("{} -> {}: {e}", p.display(), out.display()))?;
        }
    }
    Ok(())
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// Rust sources that a member ships as *data* (`include_str!`/`include_bytes!`)
/// rather than compiles. The scaffold templates live here: a generated project
/// imports `kelson::keel_foundation`, a path that only exists in the fused
/// package, so rewriting them to `crate::keel_foundation` would emit projects
/// that cannot build anywhere. They keep their bytes; only the staged copy of
/// each literal is re-pointed by `vendor_assets` when needed.
fn embedded_asset_files(dir: &Path) -> BTreeSet<PathBuf> {
    let mut files = Vec::new();
    collect_rs(dir, &mut files);
    let mut out = BTreeSet::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Some(parent) = f.parent() else {
            continue;
        };
        for l in asset_lits(&text) {
            if manifest_anchored(l.name) {
                continue;
            }
            let resolved = normalize(&parent.join(&l.lit));
            if resolved == f || resolved.starts_with(dir.join("src")) {
                continue;
            }
            if resolved.is_file() && relpath(dir, &resolved).is_some() {
                out.insert(resolved);
            }
        }
    }
    out
}

/// The member's `#[macro_export]`ed macro names — the ones that live at the
/// crate root rather than at their defining module.
fn exported_macros(dir: &Path) -> BTreeSet<String> {
    let mut files = Vec::new();
    collect_rs(dir, &mut files);
    let mut names = BTreeSet::new();
    for f in files {
        if let Ok(c) = std::fs::read_to_string(&f) {
            for n in export_macro_names(&c) {
                names.insert(n);
            }
        }
    }
    names
}

/// Names introduced by `#[macro_export] macro_rules! name`, tolerating
/// whitespace and further attributes (`#[doc = "…"]`) between the two tokens.
/// Only code position counts: a doc comment quoting the attribute is not a
/// macro the package exports.
fn export_macro_names(src: &str) -> Vec<String> {
    const ATTR: &str = "#[macro_export]";
    let b = src.as_bytes();
    let ws = |k: &mut usize| {
        while *k < b.len() && matches!(b[*k], b' ' | b'\n' | b'\t' | b'\r') {
            *k += 1;
        }
    };
    let ident = |k: &mut usize| {
        let s = *k;
        while *k < b.len() && (b[*k].is_ascii_alphanumeric() || b[*k] == b'_') {
            *k += 1;
        }
        &src[s..*k]
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let mut j = i;
        if skip_comment_str(src, b, &mut j) {
            i = j;
            continue;
        }
        if src[i..].starts_with(ATTR) {
            let mut k = i + ATTR.len();
            loop {
                ws(&mut k);
                if b.get(k) == Some(&b'[') {
                    match src[k..].find(']') {
                        Some(e) => {
                            k += e + 1;
                            continue;
                        }
                        None => break,
                    }
                }
                break;
            }
            ws(&mut k);
            if src[k..].starts_with("macro_rules!") {
                k += "macro_rules!".len();
                ws(&mut k);
                let name = ident(&mut k);
                if !name.is_empty() {
                    out.push(name.to_string());
                }
            }
            i = k;
            continue;
        }
        i += utf8_char_len(b, i);
    }
    out
}

/// Macro-namespace facts the rewriter needs, computed from the workspace
/// sources before anything is rewritten.
#[derive(Default)]
struct Macros {
    /// this member's `#[macro_export]`ed names
    exported: BTreeSet<String>,
    /// fused member module name -> its exported names, for cross-member
    /// references such as `keel_observability::fields!`
    by_crate: BTreeMap<String, BTreeSet<String>>,
}

/// True when the byte after a name ends a macro reference: `mac!`, a `use`
/// list entry, or the end of the span. A `::` or `(` after it means the path
/// addresses an item that merely shares the name, and items stay at their
/// module.
fn macro_ref_end(next: Option<&u8>) -> bool {
    !matches!(next, Some(b':') | Some(b'(') | Some(b'<') | Some(b'='))
}

// ---------------------------------------------------------------- rewrite

/// Byte ranges of `macro_rules! NAME { ... }` bodies (brace-matched, skipping
/// comments and double-quoted strings; char literals/lifetimes are ignored).
fn macro_regions(src: &str) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let mut regions = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let mut j = i;
        if skip_comment_str(src, b, &mut j) {
            i = j;
            continue;
        }
        let ident_start = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if !ident_start && b[i..].starts_with(b"macro_rules!") {
            let mut k = i + 12;
            let eat_ws = |k: &mut usize, b: &[u8]| {
                while *k < b.len() && matches!(b[*k], b' ' | b'\n' | b'\t' | b'\r') {
                    *k += 1;
                }
            };
            eat_ws(&mut k, b);
            while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_') {
                k += 1;
            }
            eat_ws(&mut k, b);
            if k < b.len() && b[k] == b'{' {
                if let Some(end) = match_brace(src, b, k) {
                    regions.push((k, end));
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    regions
}

/// If a comment, string or char-literal token starts at `*i`, advance past it
/// and return true. This is a small Rust lexer for *span boundaries only*: it
/// handles line/block comments (block comments nest, as in Rust), normal and
/// byte strings (`b".."`) with escapes, raw strings (`r".."`, `r#".."#`,
/// `br#".."#`), and char literals — distinguishing `'a` / `'_` lifetimes from
/// `'\''` / `'\n'` char literals. Getting these wrong is not cosmetic: a
/// mis-detected string makes the rewriter copy real code verbatim, so paths
/// after it silently keep their crate-name form.
///
/// An unterminated opener returns false (advance one char) rather than
/// swallowing the rest of the file.
fn skip_comment_str(src: &str, b: &[u8], i: &mut usize) -> bool {
    let prev_ident = *i > 0 && {
        let p = b[*i - 1];
        p.is_ascii_alphanumeric() || p == b'_' || p == b'$'
    };
    if b[*i] == b'/' && *i + 1 < b.len() && b[*i + 1] == b'/' {
        *i = src[*i..].find('\n').map(|n| *i + n).unwrap_or(b.len());
        return true;
    }
    if b[*i] == b'/' && *i + 1 < b.len() && b[*i + 1] == b'*' {
        let mut depth = 1usize;
        let mut k = *i + 2;
        while k < b.len() {
            if b[k] == b'/' && k + 1 < b.len() && b[k + 1] == b'*' {
                depth += 1;
                k += 2;
                continue;
            }
            if b[k] == b'*' && k + 1 < b.len() && b[k + 1] == b'/' {
                depth -= 1;
                k += 2;
                if depth == 0 {
                    break;
                }
                continue;
            }
            k += 1;
        }
        *i = k;
        return true;
    }
    // raw strings: r"…" / r#"…"# ; raw byte strings: br"…" / br#"…"#
    if !prev_ident && (b[*i] == b'r' || (b[*i] == b'b' && b.get(*i + 1) == Some(&b'r'))) {
        let k = if b[*i] == b'b' { *i + 2 } else { *i + 1 };
        if let Some(end) = raw_string_end(b, k) {
            *i = end;
            return true;
        }
        return false;
    }
    // byte strings behave like strings for our purpose
    if !prev_ident && b[*i] == b'b' && b.get(*i + 1) == Some(&b'"') {
        if let Some(end) = string_end(b, *i + 2) {
            *i = end;
            return true;
        }
        return false;
    }
    if b[*i] == b'"' {
        if let Some(end) = string_end(b, *i + 1) {
            *i = end;
            return true;
        }
        return false;
    }
    if b[*i] == b'\'' {
        if let Some(end) = char_lit_end(b, *i) {
            *i = end;
            return true;
        }
    }
    false
}

/// Index past the closing quote of a string whose body starts at `k`.
fn string_end(b: &[u8], k: usize) -> Option<usize> {
    let mut k = k;
    while k < b.len() {
        if b[k] == b'\\' {
            k += 2;
            continue;
        }
        if b[k] == b'"' {
            return Some(k + 1);
        }
        if b[k] == b'\n' {
            return None; // Rust strings may not contain a raw newline
        }
        k += 1;
    }
    None
}

/// `k` sits just after an `r` or `br` token: `#`* then `"` opens a raw string,
/// closed by `"` plus the same number of `#`.
fn raw_string_end(b: &[u8], k: usize) -> Option<usize> {
    let mut h = 0usize;
    let mut j = k;
    while j < b.len() && b[j] == b'#' {
        h += 1;
        j += 1;
    }
    if j >= b.len() || b[j] != b'"' {
        return None;
    }
    j += 1;
    while j < b.len() {
        if b[j] == b'"' {
            let mut t = j + 1;
            let mut got = 0usize;
            while got < h && t < b.len() && b[t] == b'#' {
                t += 1;
                got += 1;
            }
            if got == h {
                return Some(t);
            }
        }
        j += 1;
    }
    None
}

/// `i` sits on a `'`: return the index past a well-formed char literal, or
/// `None` when the apostrophe opens a lifetime (`'a`, `'_`, `'static`).
fn char_lit_end(b: &[u8], i: usize) -> Option<usize> {
    let mut k = i.checked_add(1)?;
    if k >= b.len() || b[k] == b'\n' {
        return None;
    }
    if b[k] == b'\\' {
        k += 1;
        if k >= b.len() {
            return None;
        }
        match b[k] {
            b'n' | b'r' | b't' | b'0' | b'\\' | b'\'' | b'"' | b'`' => k += 1,
            b'x' => {
                k += 1;
                for _ in 0..2 {
                    if k < b.len() && b[k].is_ascii_hexdigit() {
                        k += 1;
                    } else {
                        return None;
                    }
                }
            }
            b'u' => {
                k += 1;
                if k >= b.len() || b[k] != b'{' {
                    return None;
                }
                k += 1;
                let mut n = 0usize;
                while k < b.len() && b[k] != b'}' {
                    if !b[k].is_ascii_hexdigit() || n >= 8 {
                        return None;
                    }
                    k += 1;
                    n += 1;
                }
                if n == 0 || k >= b.len() {
                    return None;
                }
                k += 1;
            }
            _ => return None,
        }
    } else {
        k += utf8_char_len(b, k);
    }
    if k < b.len() && b[k] == b'\'' {
        Some(k + 1)
    } else {
        None
    }
}

fn utf8_char_len(b: &[u8], k: usize) -> usize {
    match b[k] {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

fn match_brace(src: &str, b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        let mut j = i;
        if skip_comment_str(src, b, &mut j) {
            i = j;
            continue;
        }
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn rewrite_source(
    src: &str,
    own_mod: &str,
    internal: &BTreeSet<String>,
    feat_map: &BTreeMap<String, String>,
    macros: &Macros,
    publish_main: bool,
) -> String {
    let regions = macro_regions(src);
    let mut out = String::with_capacity(src.len() + 64);
    let mut pos = 0;
    for (s, e) in regions {
        out.push_str(&rewrite_text(
            &src[pos..s],
            own_mod,
            internal,
            feat_map,
            false,
            macros,
        ));
        out.push_str(&rewrite_text(
            &src[s..e],
            own_mod,
            internal,
            feat_map,
            true,
            macros,
        ));
        pos = e;
    }
    out.push_str(&rewrite_text(
        &src[pos..],
        own_mod,
        internal,
        feat_map,
        false,
        macros,
    ));
    if publish_main {
        out = out.replace("\nfn main(", "\npub fn main(");
        if !out.contains("pub fn main(") {
            out = out.replace("fn main(", "pub fn main(");
        }
    }
    out
}

/// Segment-level pass: split into comment/string spans and plain code spans.
/// Plain spans are rewritten; string spans are copied verbatim EXCEPT a
/// `feature = "own-feat"` literal (the quoted name is invisible to the plain
/// pass, so the fused feature prefix is applied here).
fn rewrite_text(
    seg: &str,
    own_mod: &str,
    internal: &BTreeSet<String>,
    feat_map: &BTreeMap<String, String>,
    in_macro: bool,
    macros: &Macros,
) -> String {
    let b = seg.as_bytes();
    let mut out = String::with_capacity(seg.len() + 16);
    let mut plain_start = 0usize;
    let mut i = 0usize;
    while i < b.len() {
        let mut j = i;
        if skip_comment_str(seg, b, &mut j) {
            if i > plain_start {
                out.push_str(&rewrite_plain(
                    &seg[plain_start..i],
                    own_mod,
                    internal,
                    in_macro,
                    macros,
                ));
            }
            let piece = &seg[i..j];
            if b[i] == b'"' && !feat_map.is_empty() && ends_with_feature_kw(&out) {
                let inner = piece.trim_matches('"');
                if let Some(pref) = feat_map.get(inner) {
                    out.push_str(&format!("\"{pref}\""));
                    i = j;
                    plain_start = j;
                    continue;
                }
            }
            out.push_str(piece);
            i = j;
            plain_start = j;
            continue;
        }
        i += 1;
    }
    if plain_start < seg.len() {
        out.push_str(&rewrite_plain(
            &seg[plain_start..],
            own_mod,
            internal,
            in_macro,
            macros,
        ));
    }
    out
}

/// True when the rewritten-so-far text ends in a `feature =` / `feature=`
/// predicate head, i.e. the following string literal names a cargo feature.
fn ends_with_feature_kw(s: &str) -> bool {
    let t = s.trim_end();
    t.ends_with("feature =") || t.ends_with("feature=")
}

const PH_CRATE: &str = "\u{1}CR\u{1}";
const PH_KELSON: &str = "\u{1}KS\u{1}";
const PH_DCRATE: &str = "\u{1}DC\u{1}";

fn rewrite_plain(
    seg: &str,
    own_mod: &str,
    internal: &BTreeSet<String>,
    in_macro: bool,
    macros: &Macros,
) -> String {
    if seg.is_empty() {
        return String::new();
    }
    // Work in placeholder space so rewrites cannot cascade.
    let mut s = seg.to_string();
    // 1. $crate:: -> placeholder (only meaningful inside macro bodies, but a
    //    stray outside is harmless to placeholder-ize).
    replace_all(&mut s, "$crate::", PH_DCRATE);
    // 2. crate:: (not part of a longer identifier and not the $crate:: we ate)
    replace_word_prefix(&mut s, "crate::", PH_CRATE);
    // 3. keel_x:: / ::keel_x:: -> placeholder + name
    replace_path_tokens(&mut s, internal, PH_KELSON);
    // materialize in priority order
    // 3a. absolute ::keel_x:: consumed into PH_KELSON by replace_path_tokens
    //     (it rewrites both `keel_x::` and `::keel_x::`).
    s = materialize_crate(&s, own_mod, &macros.exported);
    s = materialize_kelson(
        &s,
        if in_macro { "$crate::" } else { "crate::" },
        &macros.by_crate,
    );
    s = materialize_dcrate(&s, own_mod, &macros.exported);
    s
}

/// `crate::X` -> `crate::<own>::X`, except an `#[macro_export]`ed name, which
/// the fused crate keeps at ITS root: `crate::fields!` stays `crate::fields!`.
fn materialize_crate(s: &str, own_mod: &str, exported: &BTreeSet<String>) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if s[i..].starts_with(PH_CRATE) {
            let after = i + PH_CRATE.len();
            let mut j = after;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let hoist = exported.contains(&s[after..j]) && macro_ref_end(b.get(j));
            let target = format!("crate::{own_mod}::");
            out.push_str(if hoist { "crate::" } else { &target });
            i = after;
            continue;
        }
        let n = utf8_char_len(b, i);
        out.push_str(&s[i..i + n]);
        i += n;
    }
    out
}

/// `keel_x::X` -> `<root>keel_x::X`, hoisting an exported macro to
/// `<root>X` because `#[macro_export]` puts it at the crate root, not at the
/// module that defined it.
fn materialize_kelson(
    s: &str,
    root: &str,
    by_crate: &BTreeMap<String, BTreeSet<String>>,
) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if s[i..].starts_with(PH_KELSON) {
            let after = i + PH_KELSON.len();
            let mut j = after;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let krate = &s[after..j];
            let mut hoist = false;
            if s[j..].starts_with("::") {
                let mut k = j + 2;
                while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_') {
                    k += 1;
                }
                let name = &s[j + 2..k];
                hoist = by_crate
                    .get(krate)
                    .map(|x| x.contains(name))
                    .unwrap_or(false)
                    && macro_ref_end(b.get(k));
            }
            if hoist {
                out.push_str(root);
                i = j + 2;
            } else {
                out.push_str(root);
                out.push_str(krate);
                i = j;
            }
            continue;
        }
        let n = utf8_char_len(b, i);
        out.push_str(&s[i..i + n]);
        i += n;
    }
    out
}

fn replace_all(hay: &mut String, needle: &str, repl: &str) {
    *hay = std::mem::take(hay).replace(needle, repl);
}

/// Replace `word::` occurrences (word at an identifier boundary) with a
/// placeholder, preserving any leading `::` of absolute paths by consuming it.
fn replace_word_prefix(hay: &mut String, word_colon: &str, placeholder: &str) {
    let b = hay.as_bytes();
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    while i < b.len() {
        if hay[i..].starts_with(word_colon) {
            let boundary_ok = i == 0
                || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'$');
            if boundary_ok {
                out.push_str(placeholder);
                i += word_colon.len();
                continue;
            }
        }
        // advance one char
        let ch = hay[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    *hay = out;
}

/// Rewrite `keel_x::` and `::keel_x::` (x in `internal`) into
/// `<PH>keel_x::`; also bare `use keel_x;` / `keel_x as` handled by
/// callers of the materializer since they need context. Simplest: treat bare
/// forms here too, guarded by a preceding `use `/`use ` in the already
/// materialized prefix.
fn replace_path_tokens(hay: &mut String, internal: &BTreeSet<String>, ph: &str) {
    let b = hay.as_bytes();
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    let id = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b':';
    while i < b.len() {
        // absolute `::keel_x::` or `::adapters::` — only at a real path start
        if i + 1 < b.len()
            && b[i] == b':'
            && b[i + 1] == b':'
            && (i == 0
                || (!id(b[i - 1])
                    && !hay[..i].ends_with(PH_CRATE)
                    && !hay[..i].ends_with(PH_DCRATE)))
        {
            let start = i + 2;
            let mut j = start;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if j > start {
                let tok = &hay[start..j];
                if internal.contains(tok) && hay.get(j..j + 2) == Some("::") {
                    out.push_str(ph);
                    out.push_str(tok);
                    out.push_str("::");
                    i = j + 2;
                    continue;
                }
            }
        }
        let boundary = i == 0
            || (!id(b[i - 1]) && !hay[..i].ends_with(PH_CRATE) && !hay[..i].ends_with(PH_DCRATE));
        if boundary && (b[i].is_ascii_alphabetic() || b[i] == b'_') {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let tok = &hay[i..j];
            let followed = hay.get(j..j + 2) == Some("::");
            let follow_semi = b.get(j) == Some(&b';');
            let follow_as = hay[j..].starts_with(" as ");
            let use_form = (follow_semi || follow_as) && looks_like_use(&out);
            if internal.contains(tok) && (followed || use_form) {
                out.push_str(ph);
                out.push_str(tok);
                if followed {
                    out.push_str("::");
                    i = j + 2;
                } else {
                    i = j;
                }
                continue;
            }
        }
        let ch = hay[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    *hay = out;
}

fn looks_like_use(buf: &str) -> bool {
    let t = buf.trim_end();
    t.ends_with("use") || t.ends_with("use ")
}

/// `$crate::` -> `$crate::<own>::`, except `$crate::macname!` for an
/// `#[macro_export]`ed name, which stays at the crate root — for a downstream
/// user of the fused crate `$crate` IS `::kelson`, and its exported macros sit
/// at that root.
fn materialize_dcrate(s: &str, own_mod: &str, exported: &BTreeSet<String>) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if s[i..].starts_with(PH_DCRATE) {
            let after = i + PH_DCRATE.len();
            let mut j = after;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let hoist = exported.contains(&s[after..j]) && s[j..].starts_with('!');
            if hoist {
                out.push_str("$crate::");
            } else {
                out.push_str(&format!("$crate::{own_mod}::"));
            }
            i = after;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ---------------------------------------------------------------- assets

/// A string literal that is the first argument of a build-time asset macro.
struct AssetLit {
    /// `include_str`, `include_bytes` or `migrate`
    name: &'static str,
    /// byte range of the literal *contents* (inside the quotes)
    at: usize,
    end: usize,
    lit: String,
}

/// Macros whose first job is to read a file at build time. `migrate!` and
/// `bindgen!` anchor on the crate manifest; the other two on the source file.
const ASSET_MACROS: [&str; 4] = ["include_str", "include_bytes", "migrate", "bindgen"];

/// True for the macros whose path is resolved against `CARGO_MANIFEST_DIR`.
fn manifest_anchored(name: &str) -> bool {
    matches!(name, "migrate" | "bindgen")
}

/// Find the asset-macro literals in *code* position. The distinction matters:
/// a doc comment in `kelson-templates` quotes an `include_str!("../../…")`
/// path that is history, not a file the package must ship. `bindgen!`'s asset
/// is its `path:` value; the rest take the literal positionally.
fn asset_lits(src: &str) -> Vec<AssetLit> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let mut j = i;
        if skip_comment_str(src, b, &mut j) {
            i = j;
            continue;
        }
        let eat_ws = |k: &mut usize| {
            while *k < b.len() && matches!(b[*k], b' ' | b'\n' | b'\t' | b'\r') {
                *k += 1;
            }
        };
        let boundary = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        let hit: Option<&'static str> = if boundary {
            ASSET_MACROS.iter().find(|m| {
                src[i..].starts_with(*m)
                    && !matches!(b.get(i + m.len()), Some(c) if c.is_ascii_alphanumeric() || *c == b'_')
            }).copied()
        } else {
            None
        };
        let Some(name) = hit else {
            i += utf8_char_len(b, i);
            continue;
        };
        let mut k = i + name.len();
        eat_ws(&mut k);
        if !src[k..].starts_with('!') {
            i = k;
            continue;
        }
        k += 1;
        eat_ws(&mut k);
        if !src[k..].starts_with('(') {
            i = k;
            continue;
        }
        k += 1;
        eat_ws(&mut k);
        if name == "bindgen" {
            // `bindgen!({ world: "plugin", path: "wit" })`: the asset is the
            // `path:` value (wasmtime resolves it against the manifest, like
            // sqlx does for migrations), not a positional argument.
            let mut q = k;
            let limit = src.len().min(k + 4096);
            let mut found = None;
            while q + 4 <= limit {
                if b[q..].starts_with(b"path")
                    && (q == 0 || !(b[q - 1].is_ascii_alphanumeric() || b[q - 1] == b'_'))
                    && !matches!(b.get(q + 4), Some(c) if c.is_ascii_alphanumeric() || *c == b'_')
                {
                    let mut r = q + 4;
                    eat_ws(&mut r);
                    if b.get(r) == Some(&b':') {
                        r += 1;
                        eat_ws(&mut r);
                        if b.get(r) == Some(&b'"') {
                            if let Some(x) = src[r + 1..].find('"') {
                                found = Some((r + 1, r + 1 + x));
                                break;
                            }
                        }
                    }
                }
                q += 1;
            }
            if let Some((at, end)) = found {
                out.push(AssetLit {
                    name,
                    at,
                    end,
                    lit: src[at..end].to_string(),
                });
                i = end + 1;
            } else {
                i = k;
            }
            continue;
        }
        if b.get(k) != Some(&b'"') {
            i = k;
            continue;
        }
        let at = k + 1;
        match src[at..].find('"') {
            Some(x) => {
                let end = at + x;
                out.push(AssetLit {
                    name,
                    at,
                    end,
                    lit: src[at..end].to_string(),
                });
                i = end + 1;
            }
            // an unterminated quote is not our business here: the syntax gate
            // and the compiler both reject it, and guessing would rewrite text
            // that is not a path.
            None => i = at,
        }
    }
    out
}

/// Lexical path normalisation — no filesystem access, so a path that does not
/// exist yet can still be compared with a directory prefix.
fn normalize(p: &Path) -> PathBuf {
    let mut parts: Vec<std::path::Component<'_>> = Vec::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if matches!(parts.last(), Some(std::path::Component::Normal(_))) {
                    parts.pop();
                } else {
                    parts.push(c);
                }
            }
            other => parts.push(other),
        }
    }
    let mut out = PathBuf::new();
    for c in parts {
        out.push(c.as_os_str());
    }
    out
}

/// `to` relative to `from`, both already normalised; None when `to` is not
/// inside `from`.
fn relpath(from: &Path, to: &Path) -> Option<PathBuf> {
    match to.strip_prefix(from) {
        Ok(rest) if rest == Path::new("") => Some(PathBuf::from(".")),
        Ok(rest) => Some(rest.to_path_buf()),
        Err(_) => None,
    }
}

/// `to` expressed from `from`, climbing with `..` as needed; None when the two
/// share no root. Both must already be normalised, and the result is literal
/// form (`/` separators) because it is only ever written into source.
fn rel_literal(from: &Path, to: &Path) -> Option<String> {
    let fc: Vec<String> = from
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let tc: Vec<String> = to
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if fc.is_empty() || tc.is_empty() || fc[0] != tc[0] {
        return None;
    }
    let common = fc.iter().zip(tc.iter()).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_string(); fc.len() - common];
    parts.extend(tc[common..].iter().cloned());
    if parts.is_empty() {
        parts.push(".".to_string());
    }
    Some(parts.join("/"))
}

/// Render a path as a Rust source literal: `/` separators, which every host
/// accepts, so the generated literals are byte-stable for the determinism gate.
fn slash(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Re-base every build-time asset literal onto the fused layout, vendoring
/// what left the member directory.
///
/// Fusion moves *both* path bases. `sqlx::migrate!` and
/// `wasmtime::component::bindgen!(path: …)` resolve against the crate
/// manifest, which becomes the package root; `include_str!/include_bytes!`
/// resolve against the including file, which moved into `src/members/<mod>/`
/// but kept its neighbours, so intra-member includes need nothing. Anything
/// that climbed out of the member was reading the developer's checkout: it is
/// copied to `assets/<workspace-relative path>` so the published package
/// carries the file it embeds. Left unhandled, the SQL a hospital migration
/// runs would come from whatever directory the build machine happened to have.
fn vendor_assets(
    ws: &Ws,
    order: &[String],
    mod_of: &BTreeMap<String, String>,
    stage: &Path,
) -> Result<Vec<String>, String> {
    let mut vendored: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut escaped: BTreeSet<String> = BTreeSet::new();
    for name in order {
        let m = &ws.members[name];
        let modn = &mod_of[name];
        let dest = stage.join("src/members").join(modn);
        let mut files = Vec::new();
        collect_rs(&dest, &mut files);
        files.sort();
        for f in files {
            let text = std::fs::read_to_string(&f)
                .map_err(|e| format!("cannot read {}: {e}", f.display()))?;
            let lits = asset_lits(&text);
            if lits.is_empty() {
                continue;
            }
            let staged_dir = f
                .parent()
                .ok_or_else(|| format!("{}: no parent", f.display()))?;
            let inner = relpath(&dest, staged_dir)
                .ok_or_else(|| format!("{}: staged path left its member", f.display()))?;
            // the directory the author wrote this literal in
            let orig_dir = normalize(&m.dir.join(inner));
            let mut patches: Vec<(usize, usize, String)> = Vec::new();
            for l in &lits {
                let root_rel = m.root_file.as_deref().unwrap_or("src/lib.rs");
                let new = asset_target(
                    ws,
                    &m.dir,
                    &dest,
                    stage,
                    staged_dir,
                    &orig_dir,
                    root_rel,
                    l,
                    &mut vendored,
                    &mut escaped,
                )?;
                if new != l.lit {
                    patches.push((l.at, l.end, new));
                }
            }
            if patches.is_empty() {
                continue;
            }
            let mut edited = text;
            for (a, e, lit) in patches.into_iter().rev() {
                edited.replace_range(a..e, &lit);
            }
            std::fs::write(&f, edited).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
        }
    }
    // ---- the publishability gate: after the re-base, no asset literal may
    // resolve outside the package or to a file the package does not carry.
    let mut loose = Vec::new();
    let stage_src = stage.join("src");
    let mut files = Vec::new();
    collect_rs(&stage_src, &mut files);
    files.sort();
    for f in files {
        let text =
            std::fs::read_to_string(&f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        let dir = f
            .parent()
            .ok_or_else(|| format!("{}: no parent", f.display()))?;
        for l in asset_lits(&text) {
            let base = if manifest_anchored(l.name) {
                stage
            } else {
                dir
            };
            let resolved = normalize(&base.join(&l.lit));
            if relpath(stage, &resolved).is_none() {
                loose.push(format!(
                    "{}: `{}!(\"{}\")` escapes the package",
                    f.display(),
                    l.name,
                    l.lit
                ));
            } else if !resolved.exists() {
                loose.push(format!(
                    "{}: `{}!(\"{}\")` names no file the package ships",
                    f.display(),
                    l.name,
                    l.lit
                ));
            }
        }
    }
    if !loose.is_empty() {
        return Err(format!(
            "{} build-time asset literal(s) do not resolve inside the package:\n  {}",
            loose.len(),
            loose
                .iter()
                .take(25)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n  ")
        ));
    }
    let mut notes = Vec::new();
    if !escaped.is_empty() {
        notes.push(format!(
            "assets vendored into the package ({}): {}",
            escaped.len(),
            escaped.iter().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(notes)
}

/// Where `l`'s file must live in the package, and how the source must name it
/// once fusion has moved the anchor the path was written against.
#[allow(clippy::too_many_arguments)] // fusion context; a struct would only rename the list
fn asset_target(
    ws: &Ws,
    member_dir: &Path,
    dest: &Path,
    stage: &Path,
    staged_dir: &Path,
    orig_dir: &Path,
    root_rel: &str,
    l: &AssetLit,
    vendored: &mut BTreeMap<PathBuf, PathBuf>,
    escaped: &mut BTreeSet<String>,
) -> Result<String, String> {
    let at = format!("`{}!(\"{}\")`", l.name, l.lit);
    let base = if manifest_anchored(l.name) {
        member_dir
    } else {
        orig_dir
    };
    let resolved = normalize(&base.join(&l.lit));
    let stayed = relpath(member_dir, &resolved);

    // where the file lands inside the package. A nested manifest was copied
    // as `Cargo.toml.tpl` (see `copy_tree`), so the literal must follow it.
    let mut in_pkg = match &stayed {
        Some(inner) => dest.join(inner),
        None => {
            let from_root = relpath(&ws.root, &resolved).ok_or_else(|| {
                format!(
                    "{at}: resolves outside the workspace ({})",
                    resolved.display()
                )
            })?;
            if !resolved.exists() {
                return Err(format!(
                    "{at}: resolves to {}, which does not exist",
                    resolved.display()
                ));
            }
            let dst = stage.join("assets").join(&from_root);
            if !vendored.contains_key(&resolved) {
                if resolved.is_dir() {
                    copy_tree(&resolved, &dst, false)?;
                } else {
                    if let Some(p) = dst.parent() {
                        std::fs::create_dir_all(p)
                            .map_err(|e| format!("cannot create {}: {e}", p.display()))?;
                    }
                    std::fs::copy(&resolved, &dst)
                        .map_err(|e| format!("cannot vendor {}: {e}", resolved.display()))?;
                }
                vendored.insert(resolved.clone(), dst.clone());
                escaped.insert(slash(&from_root));
            }
            dst
        }
    };
    let mut lit = l.lit.clone();
    // The member's crate root was staged as `src/mod.rs`; a read-own-source
    // test that includes the root by the name it had in the checkout must
    // follow the rename, or the published package cannot name its own file.
    if !in_pkg.exists() {
        if let Some(inner) = &stayed {
            if slash(inner) == root_rel {
                in_pkg = dest.join("src/mod.rs");
                lit = "mod.rs".to_string();
            }
        }
    }
    if !in_pkg.exists() && in_pkg.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml") {
        let mut tpl = in_pkg.as_os_str().to_os_string();
        tpl.push(".tpl");
        let tpl = PathBuf::from(tpl);
        if tpl.exists() {
            in_pkg = tpl;
            lit.push_str(".tpl");
        }
    }
    if !in_pkg.exists() {
        return Err(format!(
            "{at}: names {}, which the member does not ship",
            in_pkg.display()
        ));
    }
    // an intra-member `include_str!` still resolves from its own file
    if stayed.is_some() && !manifest_anchored(l.name) {
        return Ok(lit);
    }
    let anchor = if manifest_anchored(l.name) {
        stage
    } else {
        staged_dir
    };
    rel_literal(anchor, &in_pkg).ok_or_else(|| format!("{at}: does not land inside the package"))
}

// ---------------------------------------------------------------- syntax gate

/// The compiler-free syntax proof: every staged source file must parse.
///
/// `cargo check` on the fused crate is the semantic gate, but it needs the
/// whole dependency tree to compile first (gigabytes). rustc's parser is not
/// reachable standalone on a stable toolchain, but rustfmt's is: it parses the
/// file to emit a diff, and reports a parse failure as `error: …`. A rewrite
/// that mangles syntax (unbalanced delimiter, a `crate::` spliced into a token)
/// therefore fails here in seconds, on any disk. Formatting diffs are not
/// failures — the fused tree is deliberately not rustfmt-normalised.
fn syntax_gate(stage: &Path, edition: &str) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    collect_rs(&stage.join("src"), &mut files);
    files.sort();
    if files.is_empty() {
        return Err(format!("syntax gate: no sources under {}", stage.display()));
    }
    let mut failures = Vec::new();
    for chunk in files.chunks(40) {
        let out = std::process::Command::new("rustfmt")
            .arg(format!("--edition={edition}"))
            .arg("--check")
            .args(chunk)
            .output()
            .map_err(|e| format!("cannot invoke rustfmt (is it installed?): {e}"))?;
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        let lines: Vec<&str> = text.lines().collect();
        let mut idx = 0usize;
        while idx < lines.len() {
            if lines[idx].starts_with("error") {
                // rustfmt names the offending file on the next `-->` line
                let loc = lines
                    .get(idx + 1..idx + 3)
                    .map(|w| {
                        w.iter()
                            .find(|l| l.trim_start().starts_with("-->"))
                            .copied()
                            .unwrap_or("")
                    })
                    .unwrap_or("");
                failures.push(format!("{} {loc}", lines[idx].trim()));
                idx += 1;
                if !loc.is_empty() {
                    idx += 1;
                }
                continue;
            }
            idx += 1;
        }
    }
    Ok(failures)
}

// ---------------------------------------------------------------- check

fn compare_trees(a: &Path, b: &Path) -> Result<(), String> {
    let mut ha = BTreeMap::new();
    let mut hb = BTreeMap::new();
    hash_tree(a, a, &mut ha)?;
    hash_tree(b, b, &mut hb)?;
    let mut diff = String::new();
    for (k, v) in &ha {
        match hb.get(k) {
            None => diff.push_str(&format!("missing in fresh fuse: {k}\n")),
            Some(w) if w != v => diff.push_str(&format!("content differs: {k}\n")),
            _ => {}
        }
    }
    for k in hb.keys() {
        if !ha.contains_key(k) {
            diff.push_str(&format!("extra in fresh fuse: {k}\n"));
        }
    }
    if diff.is_empty() {
        Ok(())
    } else {
        Err(diff)
    }
}

fn hash_tree(base: &Path, dir: &Path, out: &mut BTreeMap<String, u64>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|x| x.to_string())? {
        let e = e.map_err(|x| x.to_string())?;
        let p = e.path();
        if p.is_dir() {
            hash_tree(base, &p, out)?;
        } else if p.is_file() {
            if p.file_name().and_then(|n| n.to_str()) == Some("Cargo.lock") {
                continue; // lock is regenerated by builds, not a fuse artifact
            }
            let rel = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::fs::read(&p).map_err(|x| x.to_string())?.hash(&mut h);
            out.insert(rel, h.finish());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn internal_set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn rewrites_own_and_cross_paths() {
        let internal = internal_set(&["keel_foundation", "keel_context"]);
        let feats = BTreeMap::new();
        let macros = Macros::default();
        let src = "use keel_foundation::Thing;\nfn f() { let _ = crate::x::y(); keel_foundation::Thing::new(); }\n";
        let out = rewrite_source(src, "keel_foundation", &internal, &feats, &macros, false);
        assert!(out.contains("use crate::keel_foundation::Thing;"), "{out}");
        assert!(out.contains("crate::keel_foundation::x::y()"), "{out}");
        assert!(
            out.contains("crate::keel_foundation::Thing::new()"),
            "{out}"
        );
    }

    #[test]
    fn absolute_paths_and_bare_use_forms() {
        let internal = internal_set(&["keel_foundation"]);
        let feats = BTreeMap::new();
        let macros = Macros::default();
        let src = "::keel_foundation::Thing::new();\npub use keel_foundation;\npub use keel_foundation as core;\n";
        let out = rewrite_source(src, "keel_foundation", &internal, &feats, &macros, false);
        assert!(
            out.contains("crate::keel_foundation::Thing::new()"),
            "{out}"
        );
        assert!(out.contains("pub use crate::keel_foundation;"), "{out}");
        assert!(
            out.contains("pub use crate::keel_foundation as core;"),
            "{out}"
        );
    }

    #[test]
    fn unicode_survives_rewrite() {
        let internal = internal_set(&["keel_foundation"]);
        let feats = BTreeMap::new();
        let macros = Macros::default();
        let src = "// 中文注释 keel_foundation::X\nconst S: &str = \"crate::not_a_path keel_foundation::\";\nfn f() { keel_foundation::y(); }\n";
        let out = rewrite_source(src, "keel_foundation", &internal, &feats, &macros, false);
        assert!(
            out.starts_with("// 中文注释 keel_foundation::X"),
            "comments verbatim: {out}"
        );
        assert!(
            out.contains("\"crate::not_a_path keel_foundation::\""),
            "strings verbatim: {out}"
        );
        assert!(out.contains("crate::keel_foundation::y()"), "{out}");
    }

    #[test]
    fn macro_bodies_get_dollarcrate_hygiene() {
        let internal = internal_set(&["keel_logging"]);
        let feats = BTreeMap::new();
        let mut macros = Macros::default();
        macros.exported.insert("fields".to_string());
        let src = "#[macro_export]\nmacro_rules! tlog_info {\n    ($msg:expr) => { $crate::emit($crate::Level::Info, $crate::fields!()) };\n}\n";
        let out = rewrite_source(src, "keel_logging", &internal, &feats, &macros, false);
        assert!(out.contains("$crate::keel_logging::emit"), "{out}");
        assert!(out.contains("$crate::keel_logging::Level::Info"), "{out}");
        assert!(
            out.contains("$crate::fields!()"),
            "macro self-call stays at root: {out}"
        );
    }

    #[test]
    fn exported_macros_are_hoisted_to_the_fused_root() {
        // `#[macro_export]` lives at the crate root, so after fusion the module
        // segment must vanish — both for a cross-member call site (the console
        // logging a bench row) and for the defining member's own `use`.
        let internal = internal_set(&["keel_observability", "keel_views"]);
        let feats = BTreeMap::new();
        let mut macros = Macros::default();
        macros.exported.insert("view_schema".to_string());
        macros
            .by_crate
            .insert("keel_observability".to_string(), internal_set(&["fields"]));
        macros
            .by_crate
            .insert("keel_views".to_string(), internal_set(&["view_schema"]));
        let src = concat!(
            "keel_observability::fields!(\"i\" => 1);\n",
            "use crate::view_schema;\n",
            "let v = crate::view_schema!(\"x\");\n",
            "let t = keel_views::view_schema::Thing::new();\n",
        );
        let out = rewrite_source(src, "keel_console", &internal, &feats, &macros, false);
        assert!(
            out.contains("crate::fields!(\"i\" => 1);"),
            "cross-member hoist: {out}"
        );
        assert!(
            out.contains("use crate::view_schema;"),
            "own use hoist: {out}"
        );
        assert!(
            out.contains("crate::view_schema!(\"x\")"),
            "own call hoist: {out}"
        );
        assert!(
            out.contains("crate::keel_views::view_schema::Thing::new()"),
            "a path into a sub-path stays at the module: {out}"
        );
    }

    #[test]
    fn an_unexported_name_sharing_a_macro_name_stays_at_its_module() {
        // `fields` is exported by keel_observability; a `crate::fields()`
        // call is a function reference and must keep the module segment.
        let internal = internal_set(&[]);
        let feats = BTreeMap::new();
        let mut macros = Macros::default();
        macros.exported.insert("fields".to_string());
        let src = "fn f() { crate::fields(); crate::fields!(); }\n";
        let out = rewrite_source(src, "keel_observability", &internal, &feats, &macros, false);
        assert!(
            out.contains("crate::keel_observability::fields()"),
            "fn call not hoisted: {out}"
        );
        assert!(
            out.contains("crate::fields!()"),
            "macro call hoisted: {out}"
        );
    }

    #[test]
    fn scanner_survives_char_literals_raw_strings_and_nested_comments() {
        // Regression for the real console sources: a `'"'` char literal once
        // opened a phantom string that swallowed every path after it, and raw
        // SQL strings (`r#"…"#`) were scanned as unterminated.
        let internal = internal_set(&["keel_foundation"]);
        let feats = BTreeMap::new();
        let macros = Macros::default();
        let src = concat!(
            "fn a(c: char) { let q = '\"'; let _ = keel_foundation::x(); }\n",
            "const R: &str = r#\"unbalanced \" quote here\"#;\n",
            "fn b<'de>(v: &'de str) { keel_foundation::y(v); }\n",
            "/* outer /* nested */ keel_foundation::Z */\n",
            "fn c() { keel_foundation::z(); }\n",
        );
        let out = rewrite_source(src, "keel_other", &internal, &feats, &macros, false);
        assert!(
            out.contains("crate::keel_foundation::x()"),
            "after '\"': {out}"
        );
        assert!(
            out.contains("r#\"unbalanced \" quote here\"#"),
            "raw string verbatim: {out}"
        );
        assert!(
            out.contains("fn b<'de>(v: &'de str) { crate::keel_foundation::y(v); }"),
            "lifetime not a char literal: {out}"
        );
        assert!(
            out.contains("/* outer /* nested */ keel_foundation::Z */"),
            "{out}"
        );
        assert!(out.contains("crate::keel_foundation::z()"), "{out}");
    }

    #[test]
    fn features_are_prefixed() {
        let internal = internal_set(&[]);
        let mut feats = BTreeMap::new();
        feats.insert(
            "tenant-ports".to_string(),
            "caching-tenant-ports".to_string(),
        );
        let macros = Macros::default();
        let src = "#[cfg(feature = \"tenant-ports\")]\nmod tenant;\n#[cfg(feature = \"other\")]\nmod p;\n";
        let out = rewrite_source(src, "keel_caching", &internal, &feats, &macros, false);
        assert!(out.contains("feature = \"caching-tenant-ports\""), "{out}");
        assert!(out.contains("feature = \"other\""), "{out}");
    }

    #[test]
    fn closure_includes_gated_wasm_but_not_demo_or_xtask() {
        let root = crate::root_dir().to_path_buf();
        let ws = load_ws(&root).expect("load real workspace");
        let (order, gated) = fusion_closure(&ws).expect("closure");
        assert!(
            order.iter().any(|n| n == "keel-wasm"),
            "gated wasm module fused"
        );
        assert!(gated.iter().any(|n| n == "keel-wasm"), "reported as gated");
        assert!(
            !order.iter().any(|n| n == "keel-host-demo"),
            "demo never fused"
        );
        assert!(
            !order.iter().any(|n| n == "keel-xtask"),
            "xtask never fused"
        );
        assert!(
            !order.iter().any(|n| n == "kelson-testkit"),
            "testkit is dev-only"
        );
        let idx = |n: &str| order.iter().position(|x| x == n).unwrap();
        assert!(idx("keel-core") < idx("keel-http"));
        assert!(idx("keel-templates") < idx("keel-console"));
    }

    #[test]
    fn audit_catches_unfused_paths_and_forgives_the_fused_form() {
        let internal = internal_set(&["keel_foundation"]);
        let bad = "fn f() { keel_foundation::x(); }\n";
        assert_eq!(stray_internal_paths(bad, &internal).len(), 1);
        let abs = "fn f() { ::keel_foundation::x(); }\n";
        assert_eq!(stray_internal_paths(abs, &internal).len(), 1);
        // the forms the rewriter is supposed to produce
        for ok in [
            "fn f() { crate::keel_foundation::x(); }\n",
            "use crate::keel_foundation::Thing;\n",
            "macro m! { () => { $crate::keel_foundation::x(); }; }\n",
        ] {
            assert!(
                stray_internal_paths(ok, &internal).is_empty(),
                "false positive: {ok}"
            );
        }
        // strings and comments stay invisible to the audit, as in the rewriter
        let tmpl = "const T: &str = \"use keel_foundation::Thing;\";\n// keel_foundation::y\n";
        assert!(stray_internal_paths(tmpl, &internal).is_empty());
    }

    #[test]
    fn fuse_end_to_end_smoke() {
        let root = crate::root_dir().to_path_buf();
        let ws = load_ws(&root).unwrap();
        let stage = std::env::temp_dir().join(format!("kelson-fuse-smoke-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage);
        let report = build_package(&ws, "0.0.0-smoke", &stage, &root).expect("fuse");
        assert!(
            report.fused.len() > 25,
            "closure too small: {}",
            report.fused.len()
        );
        assert!(stage.join("Cargo.toml").is_file());
        assert!(stage.join("src/lib.rs").is_file());
        let lib = std::fs::read_to_string(stage.join("src/lib.rs")).unwrap();
        assert!(lib.contains("pub mod keel_foundation;"));
        // P7: the curated application-facing database layer is emitted (gated on
        // the console feature, which carries the engines; DbPool lives there).
        assert!(lib.contains("pub mod db {"), "kelson::db layer missing");
        assert!(lib.contains("pub use crate::adapters::database::mysql::DbPool;"));
        assert!(lib.contains("pub use crate::adapters::database::{mysql, postgres};"));
        // ADR-P0-04: the console (and its engines) live behind the console
        // feature; a default library build must not name them unconditionally.
        assert!(
            lib.contains("#[cfg(feature = \"keel_console\")]\n#[path = \"members/keel_console"),
            "console module is not feature-gated"
        );
        let manifest = std::fs::read_to_string(stage.join("Cargo.toml")).unwrap();
        let default_line = manifest
            .lines()
            .find(|l| l.starts_with("default = "))
            .unwrap_or("");
        assert!(
            !default_line.contains("adapters-postgres")
                && !default_line.contains("adapters-mysql"),
            "engines leaked into default: {default_line}"
        );
        // every module path is relative to the package (no absolute paths, no
        // escapes above the package root)
        for line in lib.lines() {
            if let Some(rest) = line.strip_prefix("#[path = \"") {
                let p = rest.trim_end_matches("\"]");
                assert!(
                    p.starts_with("members/"),
                    "path attr not package-relative: {p}"
                );
                assert!(!p.contains(".."), "path escapes package root: {p}");
            }
        }
        // template assets land intact for include_str! parity, and their
        // nested manifests are shipped as `.tpl`: a nested `Cargo.toml` makes
        // Cargo treat the directory as a sub-package and drop it from the
        // published archive even under `include = ["src/**"]`.
        assert!(stage
            .join("src/members/keel_templates/project-template/Cargo.toml.tpl")
            .is_file());
        assert!(!stage
            .join("src/members/keel_templates/project-template/Cargo.toml")
            .exists());
        let t =
            std::fs::read_to_string(stage.join("src/members/keel_templates/src/mod.rs")).unwrap();
        assert!(
            t.contains("include_str!(\"../project-template/Cargo.toml.tpl\")"),
            "template manifest literal not re-pointed at the .tpl copy"
        );
        // console root became a pub fn main module
        let c = std::fs::read_to_string(stage.join("src/members/keel_console/src/mod.rs")).unwrap();
        assert!(c.contains("pub fn main("), "console main published");
        // the fusion audit (build_package's own gate) already proved no unfused
        // `keel_x::` path survived: expect() would have failed otherwise.
        assert!(
            c.contains("crate::keel_deployment::"),
            "scanner regression: console paths unfused"
        );
        let _ = std::fs::remove_dir_all(&stage);
    }

    #[test]
    fn char_literals_and_raw_strings_do_not_eat_code() {
        // the real console pattern that broke the naive scanner: a char
        // literal containing a double quote, then a crate path
        let internal = internal_set(&["keel_deployment"]);
        let feats = BTreeMap::new();
        let macros = Macros::default();
        let src =
            "let q = rest.trim_matches(|c| c == '\"' || c == '\\'');\nkeel_deployment::go();\n";
        let out = rewrite_source(src, "keel_console", &internal, &feats, &macros, false);
        assert!(out.contains("crate::keel_deployment::go()"), "{out}");
    }

    #[test]
    fn raw_strings_are_spanned_correctly() {
        let src = "let s = r#\"a \" b\"#;\nlet t = 1;\n";
        let b = src.as_bytes();
        let i = src.find('r').unwrap();
        let mut idx = i;
        assert!(
            skip_comment_str(src, b, &mut idx),
            "raw string not detected"
        );
        assert_eq!(
            &b[idx..idx + 1],
            b";",
            "span must end just before the semicolon"
        );
        // a bare `r` that opens nothing (an identifier) is not a span
        let src2 = "let r = 1; let q = r\"x\";\n";
        let b2 = src2.as_bytes();
        let mut j = src2.find("let r").unwrap() + 4;
        assert!(
            !skip_comment_str(src2, b2, &mut j),
            "identifier `r` is not a raw string"
        );
    }

    #[test]
    fn block_comments_nest_and_lifetimes_are_not_spans() {
        let src = "/* outer /* inner */ still comment */ fn f<'a, 'de>(x: &'a str) {}";
        let b = src.as_bytes();
        let mut i = 0;
        assert!(skip_comment_str(src, b, &mut i));
        assert_eq!(&b[0..i], b"/* outer /* inner */ still comment */");
        // a lifetime apostrophe is not a span start
        let src2 = "fn g<'a>() {}";
        let b2 = src2.as_bytes();
        let mut j = src2.find('\'').unwrap();
        assert!(
            !skip_comment_str(src2, b2, &mut j),
            "lifetime must not open a span"
        );
    }

    #[test]
    fn version_pins_survive_the_plain_string_dep_form() {
        let root = crate::root_dir().to_path_buf();
        let ws = load_ws(&root).unwrap();
        let stage = std::env::temp_dir().join(format!("kelson-fuse-pins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage);
        build_package(&ws, "0.0.0-pins", &stage, &root).expect("fuse");
        let manifest = std::fs::read_to_string(stage.join("Cargo.toml")).unwrap();
        assert!(
            !manifest.contains("= \"*\""),
            "unpinned external dep in the fused manifest:\n{manifest}"
        );
        // the workspace's exact pins must be carried, not re-widened
        assert!(
            manifest.contains("axum = { version = \"=0.8.6\""),
            "{manifest}"
        );
        let _ = std::fs::remove_dir_all(&stage);
    }

    #[test]
    fn asset_literals_are_found_in_code_position_only() {
        let src = concat!(
            "//! history: `include_str!(\"../notes/old.html\")` was the layout\n",
            "const SQL: &str = include_str!(\"./seed.sql\");\n",
            "let m = sqlx::migrate!(\"../../../database/migrations\");\n",
            "let b = wasmtime::component::bindgen!({ world: \"plugin\", path: \"wit\" });\n",
            "// include_str!(\"/commented/out.sql\")\n",
            "let raw = r#\"include_str!(\"/raw/notacall\")\"#;\n",
        );
        let lits = asset_lits(src);
        let got: Vec<(&str, &str)> = lits.iter().map(|l| (l.name, l.lit.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("include_str", "./seed.sql"),
                ("migrate", "../../../database/migrations"),
                ("bindgen", "wit"),
            ],
            "doc comments, line comments and raw-string text are not call sites"
        );
    }

    #[test]
    fn path_helpers_rebase_a_literal_onto_the_package_root() {
        // relative bases keep this test host-neutral: what is under trial is
        // the `..` collapsing and the literal rendering, not the drive letter
        let root = Path::new("ws");
        let member = root.join("crates/data/mysql");
        let resolved = normalize(&member.join("../../../database/migrations"));
        assert_eq!(
            resolved,
            Path::new("ws/database/migrations"),
            "{resolved:?}"
        );
        assert!(
            relpath(&member, &resolved).is_none(),
            "the asset escaped the member"
        );
        assert_eq!(
            slash(&relpath(root, &resolved).unwrap()),
            "database/migrations",
            "vendored under assets/, named from the workspace root"
        );
        let stage = Path::new("pkg");
        let staged = stage.join("src/members/keel_mysql/src");
        assert_eq!(
            rel_literal(stage, &stage.join("assets/database/migrations")).unwrap(),
            "assets/database/migrations",
            "the anchor sqlx::migrate! uses after fusion"
        );
        assert_eq!(
            rel_literal(&staged, &stage.join("assets/database/migrations")).unwrap(),
            "../../../../assets/database/migrations",
            "the anchor include_str! uses after fusion: four levels up to the root"
        );
        assert_eq!(
            rel_literal(stage, stage).unwrap(),
            ".",
            "a path relative to itself"
        );
        assert!(
            rel_literal(Path::new("pkg/src"), Path::new("other/src")).is_none(),
            "different roots have no relative form"
        );
    }

    #[test]
    fn nested_manifests_copy_as_templates_only_for_member_trees() {
        let base = std::env::temp_dir().join(format!("kelson-copy-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("src");
        std::fs::create_dir_all(src.join("tpl/src")).unwrap();
        std::fs::write(src.join("tpl/Cargo.toml"), "[package]\nname = \"t\"\n").unwrap();
        std::fs::write(src.join("tpl/src/lib.rs"), "// x\n").unwrap();
        // member trees: a nested manifest would make the published archive
        // drop the whole directory, so it ships as template data
        let member = base.join("member-copy");
        copy_tree(&src, &member, true).unwrap();
        assert!(member.join("tpl/Cargo.toml.tpl").is_file());
        assert!(!member.join("tpl/Cargo.toml").exists());
        // vendored assets are shipped verbatim
        let vendored = base.join("vendor-copy");
        copy_tree(&src, &vendored, false).unwrap();
        assert!(vendored.join("tpl/Cargo.toml").is_file());
        assert!(!vendored.join("tpl/Cargo.toml.tpl").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_real_workspace_fuse_vendors_migrations_and_hoists_macros() {
        // D17 acceptance, without the compiler: the six `sqlx::migrate!` sites
        // escape their member, so they must be re-based onto the vendored copy
        // and nothing may still point outside the package.
        let root = crate::root_dir().to_path_buf();
        let ws = load_ws(&root).unwrap();
        let stage = std::env::temp_dir().join(format!("kelson-fuse-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage);
        build_package(&ws, "0.0.0-assets", &stage, &root).expect("fuse with assets");
        let read = |rel: &str| std::fs::read_to_string(stage.join(rel)).unwrap();
        let console = read("src/members/keel_console/src/mod.rs");
        assert!(
            console.contains("sqlx::migrate!(\"assets/database/migrations\")"),
            "console migrate! not re-based"
        );
        let mysql = if stage
            .join("src/members/adapters/src/database/mysql/mod.rs")
            .is_file()
        {
            read("src/members/adapters/src/database/mysql/mod.rs")
        } else {
            read("src/members/keel_mysql/src/mod.rs")
        };
        assert!(
            mysql.contains("sqlx::migrate!(\"assets/database/migrations-mysql\")"),
            "mysql migrate! not re-based: {}",
            mysql
                .lines()
                .filter(|l| l.contains("migrate!"))
                .collect::<Vec<_>>()
                .join(" | ")
        );
        assert!(
            stage.join("assets/database/migrations").is_dir(),
            "migrations not vendored"
        );
        assert!(
            stage.join("assets/database/migrations-mysql").is_dir(),
            "mysql migrations not vendored"
        );
        // an intra-member include keeps its literal and its file
        assert!(
            read("src/members/keel_contracts/src/api_registry.rs")
                .contains("include_str!(\"../api-registry.toml\")"),
            "intra-member include rewritten"
        );
        assert!(
            stage
                .join("src/members/keel_contracts/api-registry.toml")
                .is_file(),
            "intra-member asset not copied"
        );
        // wasmtime's bindgen reads `path:` against the manifest, like sqlx
        assert!(
            read("src/members/keel_wasm/src/mod.rs")
                .contains("path: \"src/members/keel_wasm/wit\""),
            "bindgen WIT path not re-based"
        );
        assert!(
            stage.join("src/members/keel_wasm/wit").is_dir(),
            "the WIT interface tree is not in the package"
        );
        // macro_export hoisting reached the two real call sites
        let views = read("src/members/keel_views/src/builtins.rs");
        assert!(
            views.contains("use crate::view_schema;"),
            "view_schema not hoisted: {}",
            views
                .lines()
                .filter(|l| l.contains("view_schema"))
                .take(3)
                .collect::<Vec<_>>()
                .join(" | ")
        );
        assert!(
            console.contains("crate::fields!("),
            "fields! not hoisted at the console call site"
        );
        let _ = std::fs::remove_dir_all(&stage);
    }

    #[test]
    fn adapters_database_mod_rewrites() {
        let root = crate::root_dir().to_path_buf();
        let ws = load_ws(&root).expect("ws loads");
        let (order, _) = fusion_closure(&ws).expect("closure");
        let m = &ws.members["adapters"];
        let mut member_internal: BTreeSet<String> = BTreeSet::new();
        let mut mod_of: BTreeMap<String, String> = BTreeMap::new();
        for n in &order {
            let member = &ws.members[n];
            mod_of.insert(n.clone(), member.mod_name.clone());
        }
        for dep in &m.deps {
            if let Some(dep_mod) = mod_of.get(&dep.package) {
                member_internal.insert(dep_mod.clone());
            }
            if let Some(dep_mod) = mod_of.get(&dep.key) {
                member_internal.insert(dep_mod.clone());
            }
        }
        for im in mod_of.values() {
            if im.starts_with("keel_") || im.starts_with("kelson_") {
                member_internal.insert(im.clone());
            }
        }
        println!(
            "adapters member_internal contains kernel: {}",
            member_internal.contains("kernel")
        );
        println!(
            "adapters member_internal contains keel_contracts: {}",
            member_internal.contains("keel_contracts")
        );
        println!(
            "adapters member_internal contains keel_foundation: {}",
            member_internal.contains("keel_foundation")
        );
        let src = std::fs::read_to_string(root.join("crates/adapters/src/database/mysql/mod.rs"))
            .expect("read");
        let feats = BTreeMap::new();
        let macros = Macros::default();
        let out = rewrite_source(&src, "adapters", &member_internal, &feats, &macros, false);
        for line in out.lines() {
            if line.contains("keel_contracts")
                || line.contains("keel_foundation")
                || line.contains("kernel")
            {
                println!("REWRITTEN: {line}");
            }
        }
        assert!(
            out.contains("use crate::keel_contracts::{"),
            "out was: {out}"
        );
    }
}
