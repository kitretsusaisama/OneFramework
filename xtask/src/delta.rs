//! P8.3.1 & P8.3.2: Typed Delta Graphs, Explainable Delta Planner, and Zero-Rustc Counter.
//!
//! Keeps Cargo as sole build authority (Doc2 §19): emits Cargo invocations and
//! explanations rather than replacing Cargo.
//!
//! `delta classify` is the one place the KDEF trust tiers answer a question about a
//! real change set. The classification itself lives in `crates/build` (ADR 0051
//! §Decision 1 gives that package build intelligence); xtask is its consumer, which
//! is what makes the `xtask -> build` edge in `deps-policy.toml` a fact rather than
//! a declaration.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};

use build::planner::SemanticChangeClassifier;
use eghil_composition::{plan_delta, CompileGraph, CompileNode};
use serde_json::json;

/// `cargo xtask delta classify [--expect-zero-rebuild] <path>...`
///
/// Routes each changed path through the semantic classifier and reports the tier it
/// landed in. This is a *planning* statement, not the no-rebuild proof: it says what
/// Cargo would have to do, and only `cargo xtask zero-build-trace` observes what it
/// actually did (ADR 0052 §Decision 4). The two must agree before anything is
/// recorded as measured.
///
/// `--expect-zero-rebuild` turns the report into an assertion and exits non-zero on
/// any path that needs the compiler, which is the form the acceptance lanes need.
fn classify(args: &[String]) -> ExitCode {
    let expect_zero = args.iter().any(|a| a == "--expect-zero-rebuild");
    let paths: Vec<PathBuf> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .collect();
    if paths.is_empty() {
        eprintln!("usage: cargo xtask delta classify [--expect-zero-rebuild] <path>...");
        return ExitCode::FAILURE;
    }

    let mut rows = Vec::new();
    let mut compiling = Vec::new();
    for path in &paths {
        let class = SemanticChangeClassifier::classify_path(path);
        let zero = SemanticChangeClassifier::is_zero_rebuild(class);
        if !zero {
            compiling.push(path.display().to_string());
        }
        rows.push(json!({
            "path": path.display().to_string(),
            "classification": format!("{class:?}"),
            "trust_tier": SemanticChangeClassifier::to_trust_tier(class)
                .map(|t| format!("{t:?}")),
            "zero_rebuild": zero,
        }));
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "schema_version": 1,
            "authority": "build::planner::SemanticChangeClassifier",
            "statement": "planning classification, not observed compiler invocations",
            "paths": rows,
            "zero_rebuild": compiling.is_empty(),
            "requires_compilation": compiling,
        }))
        .unwrap_or_else(|_| "{}".to_string())
    );

    if expect_zero && !compiling.is_empty() {
        eprintln!(
            "delta classify: {} of {} path(s) require the compiler: {}",
            compiling.len(),
            paths.len(),
            compiling.join(", ")
        );
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    if args.is_empty() {
        eprintln!(
            "usage: cargo xtask delta --graph <compile|domain|runtime|compatibility|deployment>"
        );
        eprintln!("       cargo xtask delta plan --from <a.json> --to <b.json>");
        eprintln!("       cargo xtask delta classify [--expect-zero-rebuild] <path>...");
        return ExitCode::FAILURE;
    }

    if args[0] == "classify" {
        return classify(&args[1..]);
    }

    if args[0] == "plan" {
        let mut from_path = None;
        let mut to_path = None;
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--from" if i + 1 < args.len() => {
                    from_path = Some(&args[i + 1]);
                    i += 2;
                }
                "--to" if i + 1 < args.len() => {
                    to_path = Some(&args[i + 1]);
                    i += 2;
                }
                other => {
                    eprintln!("delta plan: unknown argument `{other}`");
                    return ExitCode::FAILURE;
                }
            }
        }
        let (Some(from_p), Some(to_p)) = (from_path, to_path) else {
            eprintln!("usage: cargo xtask delta plan --from <a.json> --to <b.json>");
            return ExitCode::FAILURE;
        };
        let from_raw = match fs::read_to_string(from_p) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("delta plan: cannot read {from_p}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let to_raw = match fs::read_to_string(to_p) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("delta plan: cannot read {to_p}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let from_graph: CompileGraph = match serde_json::from_str(&from_raw) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("delta plan: invalid CompileGraph JSON in {from_p}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let to_graph: CompileGraph = match serde_json::from_str(&to_raw) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("delta plan: invalid CompileGraph JSON in {to_p}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let plan = plan_delta(&from_graph, &to_graph);
        println!(
            "{}",
            serde_json::to_string_pretty(&plan).unwrap_or_else(|_| "{}".to_string())
        );
        return ExitCode::SUCCESS;
    }

    let mut graph_kind = "compile";
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--graph" && i + 1 < args.len() {
            graph_kind = args[i + 1].as_str();
            i += 2;
        } else {
            eprintln!("delta: unknown argument `{}`", args[i]);
            return ExitCode::FAILURE;
        }
    }

    match graph_kind {
        "compile" => match build_workspace_compile_graph(root) {
            Ok(cg) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&cg).unwrap_or_else(|_| "{}".to_string())
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("delta --graph compile: {e}");
                ExitCode::FAILURE
            }
        },
        "domain" | "runtime" | "compatibility" | "deployment" => {
            let empty = json!({
                "schema_version": 1,
                "kind": graph_kind,
                "note": "use `cargo xtask delta plan --from <a.json> --to <b.json>` for typed diffing"
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&empty).unwrap_or_else(|_| "{}".to_string())
            );
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("delta: unknown graph kind `{other}`");
            ExitCode::FAILURE
        }
    }
}

/// Compile graph schema v2 binds every workspace package to content-addressed
/// compile inputs and its local workspace dependency edges.
const COMPILE_GRAPH_SCHEMA_VERSION: u32 = 2;

fn hash_field(hasher: &mut Sha256, label: &[u8], bytes: &[u8]) {
    hasher.update((label.len() as u64).to_be_bytes());
    hasher.update(label);
    hasher.update((bytes.len() as u64).to_be_bytes());
    hasher.update(bytes);
}

fn collect_package_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("cannot enumerate package directory {}: {e}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| format!("cannot read directory entry in {}: {e}", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("cannot inspect {}: {e}", path.display()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if file_type.is_symlink() {
            return Err(format!(
                "package contains symlink {} whose target cannot be safely fingerprinted; mark the package opaque or remove the symlink",
                path.display()
            ));
        }
        if file_type.is_dir() {
            if matches!(name.as_ref(), ".git" | "target" | "node_modules") {
                continue;
            }
            collect_package_files(&path, files)?;
        } else if file_type.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

fn collect_global_build_inputs(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut paths = BTreeSet::<PathBuf>::new();
    // Cargo and rustup search ancestor directories for configuration and
    // toolchain override files. Hash every applicable level, not just workspace
    // root, so a parent-directory config cannot silently change compiler flags.
    for ancestor in root.ancestors() {
        for relative in [
            ".cargo/config.toml",
            ".cargo/config",
            "rust-toolchain.toml",
            "rust-toolchain",
        ] {
            let candidate = ancestor.join(relative);
            if candidate.is_file() {
                paths.insert(candidate);
            }
        }
    }
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")));
    if let Some(cargo_home) = cargo_home {
        for relative in ["config.toml", "config"] {
            let candidate = cargo_home.join(relative);
            if candidate.is_file() {
                paths.insert(candidate);
            }
        }
    }

    let mut inputs = Vec::new();
    for path in paths {
        let bytes = fs::read(&path).map_err(|error| {
            format!(
                "cannot read global Cargo/toolchain input {}: {error}",
                path.display()
            )
        })?;
        let label = path
            .strip_prefix(root)
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| format!("external-config:{}", path.display()));
        inputs.push((label, bytes));
    }
    inputs.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(inputs)
}

fn toolchain_environment_inputs() -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut inputs = Vec::new();
    for (label, program, args) in [
        (
            "rustc-version",
            std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()),
            vec!["-Vv"],
        ),
        (
            "cargo-version",
            std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()),
            vec!["-V"],
        ),
    ] {
        let output = Command::new(&program)
            .args(&args)
            .output()
            .map_err(|error| {
                format!(
                    "cannot inspect {} version: {error}",
                    PathBuf::from(&program).display()
                )
            })?;
        if !output.status.success() {
            return Err(format!(
                "{} version command failed with {}",
                PathBuf::from(&program).display(),
                output.status
            ));
        }
        inputs.push((label.to_string(), output.stdout));
    }

    // Build scripts and compile-time environment macros can observe arbitrary
    // process variables. Hash the complete environment (never emit raw values)
    // so changing any input invalidates the graph. Non-Unicode variables make
    // this portable representation ambiguous and therefore fail closed.
    let mut environment = std::env::vars_os()
        .map(|(key, value)| {
            let key = key
                .into_string()
                .map_err(|_| "non-Unicode environment variable name prevents safe compile fingerprinting".to_string())?;
            let value = value
                .into_string()
                .map_err(|_| format!("environment variable `{key}` is non-Unicode; compile fingerprint cannot safely represent it"))?;
            Ok((key, value))
        })
        .collect::<Result<Vec<_>, String>>()?;
    environment.sort_by(|left, right| left.0.cmp(&right.0));
    let mut env_hasher = Sha256::new();
    for (key, value) in environment {
        hash_field(&mut env_hasher, key.as_bytes(), value.as_bytes());
    }
    inputs.push((
        "process-environment-sha256".to_string(),
        env_hasher.finalize().to_vec(),
    ));
    Ok(inputs)
}

fn package_has_build_script(package_dir: &Path, manifest: &toml::Value) -> bool {
    let build_setting = manifest
        .get("package")
        .and_then(|package| package.get("build"));
    match build_setting {
        // Cargo explicitly disables build-script execution.
        Some(toml::Value::Boolean(false)) => false,
        // A custom path is just as powerful as build.rs and can read arbitrary
        // host inputs, so it must remain opaque until input declarations exist.
        Some(toml::Value::String(_)) => true,
        Some(toml::Value::Boolean(true)) | None => package_dir.join("build.rs").exists(),
        // Invalid/unknown forms must not accidentally certify a closed graph.
        Some(_) => true,
    }
}

fn package_fingerprint(
    root: &Path,
    package_dir: &Path,
    global_inputs: &[(String, Vec<u8>)],
    manifest: &toml::Value,
) -> Result<(String, bool), String> {
    let mut files = Vec::new();
    collect_package_files(package_dir, &mut files)?;
    files.sort();

    let mut hasher = Sha256::new();
    hash_field(
        &mut hasher,
        b"compile-graph-schema",
        &COMPILE_GRAPH_SCHEMA_VERSION.to_be_bytes(),
    );
    let mut opaque = package_has_build_script(package_dir, manifest);

    for (label, bytes) in global_inputs {
        hash_field(&mut hasher, label.as_bytes(), bytes);
    }

    for path in files {
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("package file {} is outside workspace root", path.display()))?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        let bytes = fs::read(&path)
            .map_err(|e| format!("cannot read compile input {}: {e}", path.display()))?;
        hash_field(&mut hasher, relative.as_bytes(), &bytes);

        if path.extension().and_then(|v| v.to_str()) == Some("rs") {
            let source = String::from_utf8_lossy(&bytes);
            // These compile-time inputs may resolve outside the package file set
            // or depend on process environment. Until they are explicitly
            // modelled, a changed package using them forces a workspace build.
            if [
                "include!",
                "include_str!",
                "include_bytes!",
                "env!",
                "option_env!",
                "OUT_DIR",
            ]
            .iter()
            .any(|needle| source.contains(needle))
            {
                opaque = true;
            }
        }
    }

    // A package build script can run arbitrary host code and consume arbitrary
    // environment/files. Hashing build.rs is necessary, but not sufficient to
    // model its full input surface; keep it opaque until a declared-input model
    // exists.
    if manifest
        .get("package")
        .and_then(|p| p.get("links"))
        .is_some()
        || manifest
            .get("lib")
            .and_then(|lib| lib.get("proc-macro"))
            .and_then(toml::Value::as_bool)
            == Some(true)
    {
        opaque = true;
    }

    let digest = hasher.finalize();
    let digest = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    Ok((format!("sha256:{digest}"), opaque))
}

fn dependency_tables<'a>(manifest: &'a toml::Value, out: &mut Vec<&'a toml::value::Table>) {
    // This graph models the package's production compile closure. Dev-dependencies
    // belong to the separate test/bench graph: Cargo permits dev-dependency cycles
    // (e.g. mutually testing crates), which are not production artifact edges.
    // Their declarations still live in the package Cargo.toml fingerprint, and
    // the no-rebuild qualification lane observes actual rustc calls while tests run.
    for section in ["dependencies", "build-dependencies"] {
        if let Some(table) = manifest.get(section).and_then(toml::Value::as_table) {
            out.push(table);
        }
    }
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        for target in targets.values() {
            dependency_tables(target, out);
        }
    }
}

fn dependency_path_spec<'a>(
    alias: &str,
    spec: &'a toml::Value,
    workspace_dependencies: &'a toml::value::Table,
) -> Result<Option<(&'a toml::Value, bool)>, String> {
    let Some(table) = spec.as_table() else {
        return Ok(None);
    };
    if table.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
        let inherited = workspace_dependencies.get(alias).ok_or_else(|| {
            format!("dependency `{alias}` inherits workspace = true but is absent from [workspace.dependencies]")
        })?;
        return Ok(Some((inherited, true)));
    }
    if table.get("path").and_then(toml::Value::as_str).is_some() {
        return Ok(Some((spec, false)));
    }
    Ok(None)
}

/// Builds a deterministic workspace compile graph. Missing member manifests,
/// unresolved inherited dependencies and malformed workspace metadata are
/// errors; silently omitting a package would make the delta planner unsound.
pub fn build_workspace_compile_graph(root: &Path) -> Result<CompileGraph, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("cannot canonicalize workspace root {}: {e}", root.display()))?;
    let cargo_toml_path = root.join("Cargo.toml");
    let raw = fs::read_to_string(&cargo_toml_path)
        .map_err(|e| format!("failed to read {}: {e}", cargo_toml_path.display()))?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| format!("failed to parse {}: {e}", cargo_toml_path.display()))?;
    let workspace = parsed
        .get("workspace")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "missing [workspace] in root Cargo.toml".to_string())?;
    let members = workspace
        .get("members")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "missing [workspace.members] in root Cargo.toml".to_string())?;
    let workspace_dependencies = workspace
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "missing [workspace.dependencies] in root Cargo.toml".to_string())?;

    let mut global_inputs = Vec::new();
    for relative in ["Cargo.toml", "Cargo.lock"] {
        let path = root.join(relative);
        let bytes = fs::read(&path).map_err(|e| {
            format!(
                "cannot read required workspace compile input {}: {e}",
                path.display()
            )
        })?;
        global_inputs.push((relative.to_string(), bytes));
    }
    global_inputs.extend(collect_global_build_inputs(&root)?);
    global_inputs.extend(toolchain_environment_inputs()?);
    // Cargo patch/replace sources can live outside workspace.members. Until
    // their resolved source trees are independently fingerprinted, the graph
    // is opaque rather than claiming a no-op when patched code changes.
    let has_untracked_workspace_override =
        parsed.get("patch").is_some() || parsed.get("replace").is_some();

    let mut packages_by_path = HashMap::<PathBuf, String>::new();
    let mut package_data = Vec::<(String, PathBuf, toml::Value)>::new();
    for member in members {
        let rel = member
            .as_str()
            .ok_or_else(|| "workspace member path is not a string".to_string())?;
        if rel.contains('*') || rel.contains('?') {
            return Err(format!(
                "workspace member glob `{rel}` is unsupported by the explicit compile graph"
            ));
        }
        let member_dir = root.join(rel);
        let canonical_dir = member_dir
            .canonicalize()
            .map_err(|e| format!("workspace member `{rel}` is missing or unreadable: {e}"))?;
        if !canonical_dir.starts_with(&root) {
            return Err(format!(
                "workspace member `{rel}` escapes the workspace root"
            ));
        }
        let manifest_path = canonical_dir.join("Cargo.toml");
        let member_raw = fs::read_to_string(&manifest_path).map_err(|e| {
            format!(
                "cannot read workspace member manifest {}: {e}",
                manifest_path.display()
            )
        })?;
        let member_manifest: toml::Value = member_raw.parse().map_err(|e| {
            format!(
                "cannot parse workspace member manifest {}: {e}",
                manifest_path.display()
            )
        })?;
        let name = member_manifest
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("workspace member `{rel}` has no [package].name"))?
            .to_string();
        if packages_by_path
            .insert(canonical_dir.clone(), name.clone())
            .is_some()
        {
            return Err(format!("workspace contains duplicate member path `{rel}`"));
        }
        package_data.push((name, canonical_dir, member_manifest));
    }

    let mut nodes = BTreeMap::new();
    for (name, package_dir, member_manifest) in package_data {
        let relative_package = package_dir
            .strip_prefix(&root)
            .map_err(|_| format!("package {} escapes workspace root", package_dir.display()))?;
        let (src_digest, mut opaque) =
            package_fingerprint(&root, &package_dir, &global_inputs, &member_manifest)?;
        opaque |= has_untracked_workspace_override;

        let mut features = Vec::new();
        if let Some(table) = member_manifest
            .get("features")
            .and_then(toml::Value::as_table)
        {
            features.extend(table.keys().cloned());
            features.sort();
        }

        let mut dependencies = BTreeSet::new();
        let mut tables = Vec::new();
        dependency_tables(&member_manifest, &mut tables);
        for table in tables {
            for (alias, spec) in table {
                let Some((path_spec, inherited_from_workspace)) =
                    dependency_path_spec(alias, spec, workspace_dependencies)?
                else {
                    continue;
                };
                let Some(path_value) = path_spec.get("path").and_then(toml::Value::as_str) else {
                    // Inherited crates.io dependency: not a workspace package edge.
                    continue;
                };
                let dependency_base = if inherited_from_workspace {
                    &root
                } else {
                    &package_dir
                };
                let dependency_dir =
                    dependency_base
                        .join(path_value)
                        .canonicalize()
                        .map_err(|e| {
                            format!(
                                "local path dependency `{alias}` from `{}` is missing: {e}",
                                relative_package.display()
                            )
                        })?;
                if !dependency_dir.starts_with(&root) {
                    opaque = true;
                    continue;
                }
                if let Some(package_name) = packages_by_path.get(&dependency_dir) {
                    if let Some(expected_name) =
                        path_spec.get("package").and_then(toml::Value::as_str)
                    {
                        if expected_name != package_name {
                            return Err(format!(
                                "dependency alias `{alias}` expects package `{expected_name}` but path resolves to `{package_name}`"
                            ));
                        }
                    }
                    dependencies.insert(package_name.clone());
                } else {
                    // Local path dependencies outside [workspace.members] are
                    // real Cargo inputs but absent from our graph. A changed
                    // consumer must therefore take the conservative build path.
                    opaque = true;
                }
            }
        }

        nodes.insert(
            name.clone(),
            CompileNode {
                crate_name: name,
                src_digest,
                features,
                dependencies: dependencies.into_iter().collect(),
                opaque,
            },
        );
    }

    // Reject duplicate package names and dependency edges that cannot be resolved
    // to another workspace node. Cargo's own metadata remains the authority, but
    // this graph must be closed enough to reason about local reverse dependencies.
    for (key, node) in &nodes {
        if key != &node.crate_name {
            return Err(format!(
                "compile graph key `{key}` does not match package `{}`",
                node.crate_name
            ));
        }
        for dependency in &node.dependencies {
            if !nodes.contains_key(dependency) {
                return Err(format!(
                    "package `{key}` references missing workspace dependency `{dependency}`"
                ));
            }
        }
    }

    Ok(CompileGraph {
        schema_version: COMPILE_GRAPH_SCHEMA_VERSION,
        nodes,
    })
}

fn append_rustc_counter_record(log_path: &Path, crate_name: &str) -> Result<(), String> {
    let record = format!("{}\n", json!({ "crate": crate_name, "rustc": 1 }));
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .read(true)
        .open(log_path)
        .map_err(|error| {
            format!(
                "cannot open invocation ledger {}: {error}",
                log_path.display()
            )
        })?;
    // Cargo can launch many rustc wrappers concurrently. Serialize the complete
    // NDJSON record on the ledger inode so two partial writes can never interleave
    // into one malformed line. The OS releases this lock if a wrapper crashes.
    file.lock().map_err(|error| {
        format!(
            "cannot lock invocation ledger {}: {error}",
            log_path.display()
        )
    })?;
    file.write_all(record.as_bytes())
        .and_then(|_| file.sync_data())
        .map_err(|error| {
            format!(
                "cannot durably record compiler invocation in {}: {error}",
                log_path.display()
            )
        })?;
    Ok(())
}

/// `RUSTC_WRAPPER` mode (`cargo xtask rustc-counter <rustc> [args...]`) or `--summary <ndjson>`.
pub fn run_rustc_counter(args: &[String]) -> ExitCode {
    if args.len() >= 2 && args[0] == "--summary" {
        let raw = match fs::read_to_string(&args[1]) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("rustc-counter: cannot read {}: {e}", args[1]);
                return ExitCode::FAILURE;
            }
        };
        let mut count = 0usize;
        for (index, line) in raw.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let record: serde_json::Value = match serde_json::from_str(line) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!(
                        "rustc-counter: malformed ledger record at line {}: {error}",
                        index + 1
                    );
                    return ExitCode::FAILURE;
                }
            };
            if record
                .get("crate")
                .and_then(serde_json::Value::as_str)
                .is_none()
                || record.get("rustc").and_then(serde_json::Value::as_u64) != Some(1)
            {
                eprintln!("rustc-counter: invalid ledger record at line {}", index + 1);
                return ExitCode::FAILURE;
            }
            count = count.saturating_add(1);
        }
        println!("{}", json!({ "rustc_invocations": count }));
        return ExitCode::SUCCESS;
    }

    if args.is_empty() {
        eprintln!("usage: RUSTC_WRAPPER='cargo xtask rustc-counter' cargo ...");
        eprintln!("       cargo xtask rustc-counter --summary <ndjson>");
        return ExitCode::FAILURE;
    }

    let real_rustc = &args[0];
    let rustc_args = &args[1..];
    // The log is per lane, not per machine. It used to be one fixed temp path
    // appended to by every run, so a second lane reported the first lane's
    // compilers - which is exactly backwards for a counter whose whole job is to
    // say "zero". `EGHIL_RUSTC_COUNTER_LOG` lets the caller pin the file and
    // truncate it before the lane starts.
    let log_path = std::env::var_os("EGHIL_RUSTC_COUNTER_LOG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("keel-rustc-counter.ndjson"));
    let crate_name = rustc_args
        .windows(2)
        .find(|w| w[0] == "--crate-name")
        .map(|w| w[1].as_str())
        .unwrap_or("unknown");
    if let Err(error) = append_rustc_counter_record(&log_path, crate_name) {
        eprintln!("rustc-counter: {error}");
        return ExitCode::FAILURE;
    }
    // The ledger file is owned and closed by append_rustc_counter_record;
    // returning from that helper releases its OS file lock before rustc starts.
    match Command::new(real_rustc).args(rustc_args).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        // ExitCode is an 8-bit process result. Preserve failure rather than
        // truncating an arbitrary child status (e.g. 256) into a false zero.
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("rustc-counter: failed to execute {real_rustc}: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_composition::DeltaAction;

    #[test]
    fn concurrent_rustc_wrapper_records_remain_complete_and_distinct() {
        let log = std::env::temp_dir().join(format!(
            "kelson-rustc-counter-{}.ndjson",
            std::process::id()
        ));
        let _ = fs::remove_file(&log);
        let workers: Vec<_> = (0..64usize)
            .map(|index| {
                let log = log.clone();
                std::thread::spawn(move || {
                    append_rustc_counter_record(&log, &format!("crate-{index}"))
                        .expect("ledger record append must be atomic");
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("wrapper worker");
        }
        let raw = fs::read_to_string(&log).expect("read ledger");
        let rows: Vec<serde_json::Value> = raw
            .lines()
            .map(|line| serde_json::from_str(line).expect("every line is complete JSON"))
            .collect();
        assert_eq!(rows.len(), 64);
        let names: BTreeSet<_> = rows
            .iter()
            .map(|row| row["crate"].as_str().expect("crate name"))
            .collect();
        assert_eq!(names.len(), 64);
        assert!(rows.iter().all(|row| row["rustc"] == 1));
        let _ = fs::remove_file(log);
    }

    #[test]
    fn custom_build_script_paths_are_opaque_unless_cargo_disables_build_scripts() {
        let root = std::env::temp_dir().join(format!("kelson-build-script-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let custom: toml::Value =
            "[package]\nname = \"fixture\"\nbuild = \"tools/build-entry.rs\"\n"
                .parse()
                .unwrap();
        assert!(package_has_build_script(&root, &custom));
        let disabled: toml::Value = "[package]\nname = \"fixture\"\nbuild = false\n"
            .parse()
            .unwrap();
        assert!(!package_has_build_script(&root, &disabled));
        let default: toml::Value = "[package]\nname = \"fixture\"\n".parse().unwrap();
        assert!(!package_has_build_script(&root, &default));
        fs::write(root.join("build.rs"), "fn main() {}\n").unwrap();
        assert!(package_has_build_script(&root, &default));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn workspace_compile_graph_builds_nonempty() {
        let root = crate::root_dir();
        let cg = build_workspace_compile_graph(root).expect("compile graph must build");
        assert!(cg.nodes.contains_key("kernel"));
        assert_eq!(cg.schema_version, COMPILE_GRAPH_SCHEMA_VERSION);
    }

    #[test]
    fn workspace_graph_uses_content_fingerprints_and_local_dependency_edges() {
        let root = crate::root_dir();
        let graph = build_workspace_compile_graph(root).expect("compile graph must build");
        let runtime = graph.nodes.get("runtime").expect("runtime package");
        assert!(runtime.src_digest.starts_with("sha256:"));
        assert!(runtime
            .dependencies
            .iter()
            .any(|dependency| dependency == "kernel"));
        assert!(!runtime.src_digest.starts_with("crate:"));
    }

    #[test]
    fn workspace_compile_graph_fails_closed_on_missing_member_manifest() {
        let temp = std::env::temp_dir().join(format!("kelson-delta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(temp.join("member")).unwrap();
        fs::write(
            temp.join("Cargo.toml"),
            "[workspace]\nmembers = [\"member\"]\n[workspace.dependencies]\n",
        )
        .unwrap();
        fs::write(temp.join("Cargo.lock"), "version = 3\n").unwrap();
        let error = build_workspace_compile_graph(&temp).unwrap_err();
        assert!(error.contains("member"));
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn empty_delta_is_noop_and_opaque_node_rebuilds_conservatively() {
        let root = crate::root_dir();
        let mut cg = build_workspace_compile_graph(root).expect("compile graph must build");
        // Mark all nodes non-opaque for the pure no-op baseline check.
        for node in cg.nodes.values_mut() {
            node.opaque = false;
        }
        let noop = plan_delta(&cg, &cg);
        assert!(noop.cargo_invocations.is_empty());
        assert!(noop.steps.iter().all(|s| s.action == DeltaAction::NoOp));

        let opaque_graph = CompileGraph {
            schema_version: COMPILE_GRAPH_SCHEMA_VERSION,
            nodes: BTreeMap::from([(
                "opaque-macro".to_string(),
                CompileNode {
                    crate_name: "opaque-macro".to_string(),
                    src_digest: "v2".to_string(),
                    features: Vec::new(),
                    dependencies: Vec::new(),
                    opaque: true,
                },
            )]),
        };
        let mut base = opaque_graph.clone();
        base.nodes.get_mut("opaque-macro").unwrap().src_digest = "v1".to_string();

        let plan = plan_delta(&base, &opaque_graph);
        assert!(plan.steps.iter().any(|s| {
            s.target == "opaque-macro" && s.action == DeltaAction::CargoBuildFullClosure
        }));
    }
}
