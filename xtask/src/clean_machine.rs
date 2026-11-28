//! SDK-004: the clean-machine build proof.
//!
//! A distribution is only real if a machine that has never seen this checkout
//! can generate a project from the fused package and build it. This
//! instrument stages exactly that:
//!
//! 1. requires the fused `kelson` package (staging it with `xtask fuse` when
//!    it is absent) and the `kelson` binary built from it;
//! 2. runs `kelson new clean-machine --with-starter --standalone
//!    --deps-root <fused package>` from a fresh temporary directory *outside*
//!    this workspace, so the binary uses its embedded consumer templates;
//! 3. checks the one-door invariant on the generated manifest: its own
//!    `[workspace]` table and exactly one dependency, path-pinned at the
//!    fused package and nothing else;
//! 4. runs `cargo test` in the project, then runs it again with `--offline`:
//!    the second run proves the project resolves entirely from the fused
//!    package and the registry cache, not from this checkout;
//! 5. reads `cargo metadata` and refuses any package that is not
//!    the project itself, the fused package, or a registry crate — a path
//!    dependency escaping the project is a leak, not a convenience;
//! 6. runs `kelson up --dry-run --no-docker` in the project.
//!
//! The run writes `conformance/clean-machine.md` from its own verdicts.
//! The crates.io-only machine (no checkout at all, `kelson = "0.1.0"`) stays
//! blocked on SDK-007 publication and is reported as blocked, never faked.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::install_verify::{
    display_rel, read_package_version, resolve_binary, run_capture, summary_line,
};

#[derive(Debug)]
struct Options {
    kelson: Option<PathBuf>,
    package: PathBuf,
    version: Option<String>,
    out: PathBuf,
    report: PathBuf,
    project_name: String,
    target_dir: PathBuf,
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let opts = match parse(args, root) {
        Ok(Some(opts)) => opts,
        Ok(None) => {
            println!("usage: cargo xtask sdk-clean-machine [--kelson <binary>] [--package <fused Cargo.toml>] [--version X.Y.Z] [--out <dir>] [--report <file>] [--name <project>] [--target-dir <dir>]");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            println!("sdk-clean-machine [!!]: {message}");
            println!("usage: cargo xtask sdk-clean-machine [--kelson <binary>] [--package <fused Cargo.toml>] [--version X.Y.Z] [--out <dir>] [--report <file>] [--name <project>] [--target-dir <dir>]");
            return ExitCode::FAILURE;
        }
    };

    let mut log = Log::default();
    let outcome = execute(&opts, root, &mut log);
    let ok = outcome.is_ok();
    if let Err(message) = &outcome {
        log.lines.push(format!("- FAIL run: {message}"));
    }
    let written = write_report(&opts.report, &log, ok);
    for line in &log.lines {
        println!("sdk-clean-machine: {line}");
    }
    if let Err(e) = written {
        println!("sdk-clean-machine [!!]: {e}");
        return ExitCode::FAILURE;
    }
    println!("sdk-clean-machine: report -> {}", opts.report.display());
    if ok {
        println!(
            "XTASK-CLEAN-MACHINE: build=ok report={}",
            opts.report.display()
        );
        ExitCode::SUCCESS
    } else {
        println!(
            "XTASK-CLEAN-MACHINE: build=failed report={}",
            opts.report.display()
        );
        ExitCode::FAILURE
    }
}

fn parse(args: &[String], root: &Path) -> Result<Option<Options>, String> {
    let mut opts = Options {
        kelson: None,
        package: root.join("target/fuse/kelson/Cargo.toml"),
        version: None,
        out: root.join("target/w23/clean-machine"),
        report: root.join("conformance/clean-machine.md"),
        project_name: "clean-machine".to_string(),
        target_dir: root.join("target"),
    };
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag {
            "--kelson" => opts.kelson = Some(PathBuf::from(value(&mut i)?)),
            "--package" => opts.package = PathBuf::from(value(&mut i)?),
            "--version" => opts.version = Some(value(&mut i)?),
            "--out" => opts.out = PathBuf::from(value(&mut i)?),
            "--report" => opts.report = PathBuf::from(value(&mut i)?),
            "--name" => opts.project_name = value(&mut i)?,
            "--target-dir" => opts.target_dir = PathBuf::from(value(&mut i)?),
            "--help" | "-h" => return Ok(None),
            other => return Err(format!("unknown flag {other}")),
        }
        i += 1;
    }
    Ok(Some(opts))
}

#[derive(Default)]
struct Log {
    lines: Vec<String>,
}

impl Log {
    fn section(&mut self, title: &str) {
        self.lines.push(String::new());
        self.lines.push(format!("## {title}"));
    }

    fn pass(&mut self, name: &str, detail: &str) {
        self.lines.push(format!("- PASS {name}: {detail}"));
    }

    fn fail(&mut self, name: &str, detail: &str) {
        self.lines.push(format!("- FAIL {name}: {detail}"));
    }
}

fn execute(opts: &Options, root: &Path, log: &mut Log) -> Result<(), String> {
    if !opts.package.exists() {
        println!("sdk-clean-machine: staging the fused package with `cargo xtask fuse`");
        let code = crate::fuse::run(&[], root);
        if code != ExitCode::SUCCESS {
            return Err(format!(
                "the fused package {} is missing and `cargo xtask fuse` failed",
                opts.package.display()
            ));
        }
    }
    let package_dir = opts
        .package
        .parent()
        .ok_or_else(|| format!("{} has no parent", opts.package.display()))?
        .to_path_buf();
    let package_version = read_package_version(&opts.package)?;
    let version = match &opts.version {
        Some(v) if v != &package_version => {
            return Err(format!(
                "--version {v} disagrees with the fused package version {package_version}"
            ));
        }
        Some(v) => v.clone(),
        None => package_version,
    };
    let kelson = resolve_binary(opts.kelson.as_deref(), root)?;
    let binary_version = run_capture(&kelson, &["--version"], root)?;
    if !binary_version.contains(&version) {
        return Err(format!(
            "{} reports {binary_version:?}, expected version {version}",
            kelson.display()
        ));
    }

    std::fs::create_dir_all(&opts.out)
        .map_err(|e| format!("cannot create {}: {e}", opts.out.display()))?;
    let target_dir = opts.target_dir.clone();
    let temp_root = std::env::temp_dir().join(format!(
        "kelson-clean-machine-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&temp_root)
        .map_err(|e| format!("cannot create {}: {e}", temp_root.display()))?;
    let project = temp_root.join(&opts.project_name);

    let result = run_steps(
        opts,
        root,
        log,
        &version,
        &package_dir,
        &kelson,
        &project,
        &target_dir,
    );
    if let Err(e) = std::fs::remove_dir_all(&temp_root) {
        println!(
            "sdk-clean-machine: could not remove {}: {e}",
            temp_root.display()
        );
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run_steps(
    opts: &Options,
    root: &Path,
    log: &mut Log,
    version: &str,
    package_dir: &Path,
    kelson: &Path,
    project: &Path,
    target_dir: &Path,
) -> Result<(), String> {
    log.section("Run");
    log.lines.push(format!("- version: {version}"));
    log.lines.push(format!(
        "- fused package: {}",
        display_rel(root, &opts.package)
    ));
    log.lines
        .push(format!("- binary: {}", display_rel(root, &kelson)));
    log.lines.push(format!(
        "- project: a fresh temporary directory outside this workspace ({})",
        opts.project_name
    ));
    log.lines.push(format!(
        "- shared target dir: {}",
        display_rel(root, target_dir)
    ));

    log.section("Generate");
    let new_output = run_capture(
        kelson,
        &[
            "new",
            &opts.project_name,
            "--with-starter",
            "--standalone",
            "--deps-root",
            package_dir
                .to_str()
                .ok_or("the fused package path is not UTF-8")?,
            "--description",
            "SDK-004 clean-machine proof",
        ],
        project.parent().expect("the project has a parent"),
    )
    .map_err(|e| {
        log.fail("kelson new", &e);
        e
    })?;
    log.pass(
        "kelson new",
        &format!(
            "`kelson new {} --with-starter --standalone --deps-root <fused>` ({})",
            opts.project_name,
            new_output.lines().count()
        ),
    );

    let manifest_path = project.join("Cargo.toml");
    let manifest_text = std::fs::read_to_string(&manifest_path).map_err(|e| {
        format!(
            "`kelson new` did not write {}: {e}",
            manifest_path.display()
        )
    })?;
    let manifest: toml::Value = manifest_text
        .parse()
        .map_err(|e| format!("the generated manifest does not parse: {e}"))?;
    if manifest.get("workspace").is_none() {
        log.fail(
            "standalone layout",
            "the generated project carries no [workspace] table",
        );
        return Err("standalone project has no [workspace] table".into());
    }
    let deps = manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .ok_or("the generated manifest has no [dependencies]")?;
    if deps.len() != 1 || !deps.contains_key("kelson") {
        log.fail(
            "one door",
            &format!(
                "the generated manifest carries {} dependencies ({:?}), expected exactly kelson",
                deps.len(),
                deps.keys().collect::<Vec<_>>()
            ),
        );
        return Err("the generated project does not carry exactly one kelson dependency".into());
    }
    let dep_path = deps["kelson"]
        .get("path")
        .and_then(toml::Value::as_str)
        .ok_or("the generated kelson dependency is not path-pinned")?;
    let expected = std::fs::canonicalize(package_dir)
        .map_err(|e| format!("cannot canonicalize {}: {e}", package_dir.display()))?;
    let actual = std::fs::canonicalize(dep_path)
        .map_err(|e| format!("the generated dependency path {dep_path:?}: {e}"))?;
    if actual != expected {
        log.fail(
            "one door",
            &format!(
                "the dependency points at {}, not the fused package {}",
                actual.display(),
                expected.display()
            ),
        );
        return Err("the generated dependency does not point at the fused package".into());
    }
    log.pass(
        "one door",
        "own [workspace] table; exactly one dependency; path-pinned at the fused package",
    );

    log.section("Build");
    let test_output = run_cargo(
        &[
            "test",
            "--target-dir",
            target_dir.to_str().ok_or("target dir is not UTF-8")?,
        ],
        project,
    )
    .map_err(|e| {
        log.fail("cargo test", &e);
        e
    })?;
    log.pass(
        "cargo test",
        &format!(
            "green inside the generated project ({})",
            summary_line(&test_output)
        ),
    );
    let offline_output = run_cargo(
        &[
            "test",
            "--offline",
            "--target-dir",
            target_dir.to_str().ok_or("target dir is not UTF-8")?,
        ],
        project,
    )
    .map_err(|e| {
        log.fail("cargo test --offline", &e);
        e
    })?;
    log.pass(
        "cargo test --offline",
        &format!(
            "green once primed — nothing new was fetched ({})",
            summary_line(&offline_output)
        ),
    );

    log.section("Dependency graph (cargo metadata)");
    // Not `--offline`: cargo metadata resolves the graph for EVERY platform, and
    // a host-only build never downloads the wasm-only crates that resolution
    // names (js-sys). The offline claim belongs to `cargo test --offline`
    // above, which proves what the project actually builds. The claim here is
    // that no path dependency escapes the project.
    let metadata_raw = run_cargo_stdout(&["metadata", "--format-version", "1"], project)?;
    let metadata: serde_json::Value = serde_json::from_slice(&metadata_raw)
        .map_err(|e| format!("cargo metadata is not JSON: {e}"))?;
    let packages = metadata
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .ok_or("cargo metadata lists no packages")?;
    let project_manifest = std::fs::canonicalize(&manifest_path)
        .map_err(|e| format!("cannot canonicalize {}: {e}", manifest_path.display()))?;
    let fused_manifest = std::fs::canonicalize(opts.package.clone())
        .map_err(|e| format!("cannot canonicalize {}: {e}", opts.package.display()))?;
    let mut registry = 0usize;
    let mut path_packages: Vec<String> = Vec::new();
    for package in packages {
        let name = package
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("?");
        let manifest_field = package
            .get("manifest_path")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("cargo metadata package {name} has no manifest path"))?;
        let manifest_abs = std::fs::canonicalize(manifest_field)
            .map_err(|e| format!("cannot canonicalize {manifest_field}: {e}"))?;
        match package.get("source").and_then(serde_json::Value::as_str) {
            None => {
                if manifest_abs == project_manifest || manifest_abs == fused_manifest {
                    path_packages.push(name.to_string());
                } else {
                    log.fail(
                        "no path above the project",
                        &format!(
                            "package {name} resolves from a path outside the project and the fused package: {}",
                            manifest_abs.display()
                        ),
                    );
                    return Err(format!(
                        "path dependency leak: {name} at {}",
                        manifest_abs.display()
                    ));
                }
            }
            Some(source) if source.starts_with("registry+") => registry += 1,
            Some(source) => {
                log.fail(
                    "registry only",
                    &format!("package {name} resolves from non-registry source {source}"),
                );
                return Err(format!("non-registry external source: {name} <- {source}"));
            }
        }
    }
    let root_package = packages
        .iter()
        .find(|package| {
            package
                .get("manifest_path")
                .and_then(serde_json::Value::as_str)
                .map(|path| {
                    std::fs::canonicalize(path)
                        .map(|abs| abs == project_manifest)
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        })
        .ok_or("cargo metadata does not contain the generated project")?;
    let direct: Vec<&serde_json::Value> = root_package
        .get("dependencies")
        .and_then(serde_json::Value::as_array)
        .map(|deps| {
            deps.iter()
                .filter(|dep| dep.get("kind").map_or(true, serde_json::Value::is_null))
                .collect()
        })
        .unwrap_or_default();
    if direct.len() != 1
        || direct[0].get("name").and_then(serde_json::Value::as_str) != Some("kelson")
    {
        log.fail(
            "direct dependencies",
            &format!("the project resolves {} direct dependencies", direct.len()),
        );
        return Err("the project does not resolve exactly one direct dependency".into());
    }
    log.pass(
        "no path above the project",
        &format!(
            "{} registry package(s); path packages: {}; exactly one direct dependency (kelson)",
            registry,
            path_packages.join(", ")
        ),
    );

    log.section("Plan");
    let up_output =
        run_capture(kelson, &["up", "--dry-run", "--no-docker"], project).map_err(|e| {
            log.fail("kelson up --dry-run", &e);
            e
        })?;
    let plan_lines: Vec<&str> = up_output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(8)
        .collect();
    log.pass(
        "kelson up --dry-run --no-docker",
        &format!("printed a plan ({} lines)", up_output.lines().count()),
    );
    log.section("Dry-run plan");
    for line in plan_lines {
        log.lines.push(format!("    {line}"));
    }

    Ok(())
}

fn run_cargo(args: &[&str], cwd: &Path) -> Result<String, String> {
    let output = std::process::Command::new("cargo")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        return Ok(format!("{stdout}{stderr}"));
    }
    let combined = format!("{stdout}{stderr}");
    let tail: Vec<&str> = combined.lines().rev().take(30).collect();
    let mut message = format!("cargo {} failed ({})", args.join(" "), output.status);
    for line in tail.iter().rev() {
        message.push('\n');
        message.push_str(line);
    }
    Err(message)
}

fn run_cargo_stdout(args: &[&str], cwd: &Path) -> Result<Vec<u8>, String> {
    let output = std::process::Command::new("cargo")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo {} failed ({}): {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

fn write_report(path: &Path, log: &Log, ok: bool) -> Result<(), String> {
    let mut out = String::new();
    out.push_str("# Clean-machine build (SDK-004)\n\n");
    out.push_str(
        "Generated by `cargo xtask sdk-clean-machine`: every verdict below comes\n\
         from the run that produced this file. The project is generated and built\n\
         in a fresh temporary directory outside this workspace, from the fused\n\
         package, using the binary's embedded consumer templates.\n",
    );
    out.push_str(&format!(
        "\nResult: **{}**\n",
        if ok { "PASS" } else { "FAIL" }
    ));
    for line in &log.lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(
        "\n## Notes\n\n\
         - The fused package stands in for the published crate: it is built from\n\
         the distribution sources, carries the `kelson` package name and is the\n\
         only non-registry dependency the generated project has.\n\
         - The true crates.io-only machine (`kelson = \"0.1.0\"`, empty Cargo\n\
         home, no checkout on disk) is blocked on SDK-007 publication. This run\n\
         does not claim it: the first build may use the local registry cache, and\n\
         the second run proves it is offline once primed.\n\
         - Every W23 lane shares this workspace's `target` directory (pass\n\
         `--target-dir <cold dir>` for a genuinely cold build): one fused build\n\
         serves them all, and the run records which directory it used.\n\
         - The graph check runs `cargo metadata` WITHOUT `--offline`: resolution\n\
         covers every platform, and a host-only build never downloads the\n\
         wasm-only crates a full resolution names. The offline claim is the\n\
         `cargo test --offline` step; this step claims no path leak.\n\
         - A clean-machine lane belongs in CI as a proposal only\n\
         (`docs/CI-WIRING-PROPOSAL.md`); this wave does not edit workflow files.\n",
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}
