//! SDK-006: the codemod/upgrade proof.
//!
//! The fixture in `conformance/upgrade-fixture` is a project on the previous
//! minor (`kelson = "=0.0.9"`). This instrument copies it out of the tree and
//! drives the real engine over the copy:
//!
//! 1. `kelson upgrade --dry-run` plans the move to the fused package's
//!    version and must not touch a byte — the fixture is snapshotted before
//!    and compared after;
//! 2. `kelson upgrade --apply --no-verify` rewrites the one-line dependency
//!    and the `kelson.toml` framework line, and its report says `applied`;
//! 3. `cargo test` builds the upgraded project against the fused package, so
//!    a green report over an unbuildable project cannot pass this lane;
//! 4. `kelson fix --apply` is codemod-only: with no pending adaptations in
//!    the live registry the honest outcome is a byte-free `no-op`, and the
//!    pin and profile are compared byte-for-byte;
//! 5. a second copy carries a stale wasm guest (built against 0.0.9): the
//!    same apply must refuse it with `KSN_BOOT-WASM-STALE`, roll back, and
//!    restore every file byte-exact.
//!
//! The committed fixture is never mutated; all runs live under `target/`.
//! The report `conformance/codemod-run.md` is written from these verdicts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::install_verify::{
    copy_tree, display_rel, read_package_version, resolve_binary, run_capture, summary_line,
};

const PLAN_FILE: &str = "kelson-upgrade-plan.json";
const REPORT_FILE: &str = "kelson-upgrade-report.json";
/// The fixture's committed pin; an edit to the fixture must revisit this lane.
const FIXTURE_FROM: &str = "0.0.9";
const PROJECT_FILES: &[&str] = &["Cargo.toml", "kelson.toml", "module.toml", "src/lib.rs"];
const FAULT_FILES: &[&str] = &[
    "Cargo.toml",
    "kelson.toml",
    "module.toml",
    "src/lib.rs",
    "packages.toml",
    "plugins/guest.wasm",
    "plugins/guest.toml",
    "plugins/Cargo.toml",
];

#[derive(Debug)]
struct Options {
    kelson: Option<PathBuf>,
    package: PathBuf,
    fixture: PathBuf,
    version: Option<String>,
    out: PathBuf,
    report: PathBuf,
    target_dir: PathBuf,
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let opts = match parse(args, root) {
        Ok(Some(opts)) => opts,
        Ok(None) => {
            println!("usage: cargo xtask upgrade-fixture [--kelson <binary>] [--package <fused Cargo.toml>] [--fixture <dir>] [--version X.Y.Z] [--out <dir>] [--report <file>] [--target-dir <dir>]");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            println!("upgrade-fixture [!!]: {message}");
            println!("usage: cargo xtask upgrade-fixture [--kelson <binary>] [--package <fused Cargo.toml>] [--fixture <dir>] [--version X.Y.Z] [--out <dir>] [--report <file>] [--target-dir <dir>]");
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
        println!("upgrade-fixture: {line}");
    }
    if let Err(e) = written {
        println!("upgrade-fixture [!!]: {e}");
        return ExitCode::FAILURE;
    }
    println!("upgrade-fixture: report -> {}", opts.report.display());
    if ok {
        println!(
            "XTASK-UPGRADE-FIXTURE: build=ok report={}",
            opts.report.display()
        );
        ExitCode::SUCCESS
    } else {
        println!(
            "XTASK-UPGRADE-FIXTURE: build=failed report={}",
            opts.report.display()
        );
        ExitCode::FAILURE
    }
}

fn parse(args: &[String], root: &Path) -> Result<Option<Options>, String> {
    let mut opts = Options {
        kelson: None,
        package: root.join("target/fuse/kelson/Cargo.toml"),
        fixture: root.join("conformance/upgrade-fixture"),
        version: None,
        out: root.join("target/w23/upgrade-run"),
        report: root.join("conformance/codemod-run.md"),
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
            "--fixture" => opts.fixture = PathBuf::from(value(&mut i)?),
            "--version" => opts.version = Some(value(&mut i)?),
            "--out" => opts.out = PathBuf::from(value(&mut i)?),
            "--report" => opts.report = PathBuf::from(value(&mut i)?),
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
        println!("upgrade-fixture: staging the fused package with `cargo xtask fuse`");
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

    if opts.out.exists() {
        std::fs::remove_dir_all(&opts.out)
            .map_err(|e| format!("cannot clear {}: {e}", opts.out.display()))?;
    }
    std::fs::create_dir_all(&opts.out)
        .map_err(|e| format!("cannot create {}: {e}", opts.out.display()))?;
    let project = opts.out.join("project");
    let fault = opts.out.join("fault-project");
    copy_tree(&opts.fixture, &project)?;

    run_steps(
        opts,
        root,
        log,
        &version,
        &package_dir,
        &kelson,
        &project,
        &fault,
    )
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
    fault: &Path,
) -> Result<(), String> {
    let package_arg = package_dir
        .to_str()
        .ok_or("the fused package path is not UTF-8")?
        .to_string();

    log.section("Run");
    log.lines.push(format!("- version: {version}"));
    log.lines.push(format!(
        "- fused package: {}",
        display_rel(root, &opts.package)
    ));
    log.lines
        .push(format!("- binary: {}", display_rel(root, &kelson)));
    log.lines.push(format!(
        "- fixture: {} (copied out of the tree; never mutated)",
        display_rel(root, &opts.fixture)
    ));
    log.lines
        .push(format!("- project: {}", display_rel(root, project)));
    log.lines.push(format!(
        "- shared target dir: {}",
        display_rel(root, &opts.target_dir)
    ));

    log.section("Plan (dry run, read-only)");
    let before = snapshot(project, PROJECT_FILES)?;
    run_capture(
        kelson,
        &[
            "upgrade",
            "--dry-run",
            "--to",
            version,
            "--deps-root",
            &package_arg,
        ],
        project,
    )
    .map_err(|e| {
        log.fail("kelson upgrade --dry-run", &e);
        e
    })?;
    let plan = read_json(&project.join(PLAN_FILE))?;
    expect_str(&plan, "change", "minor")?;
    expect_str(&plan, "from.version", FIXTURE_FROM)?;
    expect_str(&plan, "to.resolved", version)?;
    expect_bool(&plan, "up_to_date", false)?;
    expect_bool(&plan, "manifest.changed", true)?;
    expect_bool(&plan, "profile.changed", true)?;
    let codemods = array_len(&plan, "codemods")?;
    snapshot_matches(project, &before)?;
    log.pass(
        "kelson upgrade --dry-run",
        &format!(
            "{FIXTURE_FROM} -> {version} planned as a minor move; {codemods} codemod(s) in the \
             live registry; no project byte changed"
        ),
    );

    log.section("Apply");
    run_capture(
        kelson,
        &[
            "upgrade",
            "--apply",
            "--to",
            version,
            "--deps-root",
            &package_arg,
            "--no-verify",
        ],
        project,
    )
    .map_err(|e| {
        log.fail("kelson upgrade --apply", &e);
        e
    })?;
    let report = read_json(&project.join(REPORT_FILE))?;
    expect_str(&report, "outcome", "applied")?;
    expect_str(&report, "from", FIXTURE_FROM)?;
    expect_str(&report, "to", version)?;
    expect_bool(&report, "build_verified", false)?;
    if report
        .get("failure")
        .map_or(false, |value| !value.is_null())
    {
        log.fail(
            "kelson upgrade --apply",
            "an applied report carries a failure",
        );
        return Err("the applied report carries a failure".into());
    }
    let backup = report
        .get("backup")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let steps = array_len(&report, "steps")?;
    let manifest_text = std::fs::read_to_string(project.join("Cargo.toml"))
        .map_err(|e| format!("cannot read the upgraded Cargo.toml: {e}"))?;
    // The rewritten DEPENDENCY LINE is the claim; the fixture's own comments
    // mention 0.0.9 on purpose, so a whole-file search would trip on them.
    let dep_line = manifest_text
        .lines()
        .find(|line| line.trim_start().starts_with("kelson "))
        .unwrap_or_default()
        .trim()
        .to_string();
    if !dep_line.contains("path = \"") || dep_line.contains(FIXTURE_FROM) {
        log.fail(
            "dependency rewritten",
            &format!("the kelson dependency line reads {dep_line:?}"),
        );
        return Err("the upgraded manifest is not path-pinned at the fused package".into());
    }
    let profile_text = std::fs::read_to_string(project.join("kelson.toml"))
        .map_err(|e| format!("cannot read the upgraded kelson.toml: {e}"))?;
    if !profile_text.contains(&format!("framework = \"{version}\"")) {
        log.fail(
            "profile rewritten",
            &format!("kelson.toml does not record framework = {version}"),
        );
        return Err("kelson.toml does not record the upgraded framework version".into());
    }
    log.pass(
        "kelson upgrade --apply",
        &format!(
            "outcome=applied; {steps} step(s); dependency rewritten to {dep_line}; \
             kelson.toml framework = {version} (backup {backup})"
        ),
    );

    log.section("Build");
    let test_output = run_cargo_test(project, &opts.target_dir)?;
    log.pass(
        "cargo test",
        &format!(
            "green in the upgraded project against the fused package ({})",
            summary_line(&test_output)
        ),
    );

    log.section("Codemod-only fix (no-op)");
    let pinned = snapshot(project, &["Cargo.toml", "kelson.toml"])?;
    run_capture(
        kelson,
        &[
            "fix",
            "--apply",
            "--to",
            version,
            "--deps-root",
            &package_arg,
            "--no-verify",
        ],
        project,
    )
    .map_err(|e| {
        log.fail("kelson fix --apply", &e);
        e
    })?;
    let fix_report = read_json(&project.join(REPORT_FILE))?;
    expect_str(&fix_report, "outcome", "no-op")?;
    let fix_plan = read_json(&project.join(PLAN_FILE))?;
    expect_bool(&fix_plan, "up_to_date", true)?;
    expect_bool(&fix_plan, "manifest.changed", false)?;
    expect_bool(&fix_plan, "profile.changed", false)?;
    if array_len(&fix_plan, "codemods")? != 0 {
        log.fail(
            "kelson fix --apply",
            "the fix plan carries codemods after the upgrade",
        );
        return Err("the fix plan is not a no-op".into());
    }
    snapshot_matches(project, &pinned)?;
    log.pass(
        "kelson fix --apply",
        "outcome=no-op; the pin and the profile line are byte-exact; the live registry holds \
         no adaptation at this version, and the lane says so instead of inventing one",
    );

    log.section("Fault: a stale wasm guest");
    copy_tree(&opts.fixture, fault)?;
    write_stale_guest(fault)?;
    let fault_before = snapshot(fault, FAULT_FILES)?;
    let error = run_capture(
        kelson,
        &[
            "upgrade",
            "--apply",
            "--to",
            version,
            "--deps-root",
            &package_arg,
            "--no-verify",
        ],
        fault,
    )
    .expect_err("a stale guest must refuse activation");
    let fault_plan = read_json(&fault.join(PLAN_FILE))?;
    let wasm = fault_plan
        .get("wasm")
        .and_then(serde_json::Value::as_array)
        .ok_or("the fault plan lists no wasm guests")?;
    if wasm.len() != 1
        || !wasm[0]
            .get("needs_recompile")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    {
        log.fail(
            "stale guest planned",
            "the plan did not mark the 0.0.9 guest for recompilation",
        );
        return Err("the stale guest was not planned for recompilation".into());
    }
    let fault_report = read_json(&fault.join(REPORT_FILE))?;
    expect_str(&fault_report, "outcome", "rolled-back")?;
    let failure = fault_report
        .get("failure")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if !failure.contains("KSN_BOOT-WASM-STALE") {
        log.fail(
            "stale guest refused",
            &format!("the rollback report does not name KSN_BOOT-WASM-STALE: {failure:?}"),
        );
        return Err("the rollback report does not name KSN_BOOT-WASM-STALE".into());
    }
    snapshot_matches(fault, &fault_before)?;
    log.pass(
        "stale guest rollback",
        &format!(
            "KSN_BOOT-WASM-STALE refused activation; outcome=rolled-back; every project file \
             restored byte-exact ({})",
            first_line(&error)
        ),
    );

    Ok(())
}

/// The stale guest: a prebuilt wasm plugin built against the fixture's own
/// 0.0.9 pin. The upgrade target cannot activate it without a rebuild.
fn write_stale_guest(root: &Path) -> Result<(), String> {
    let files: &[(&str, &str)] = &[
        (
            "packages.toml",
            "[[wasm]]\nname = \"guest\"\nversion = \"0.1.0\"\n\
             path = \"plugins/guest.wasm\"\nmanifest = \"plugins/guest.toml\"\n",
        ),
        ("plugins/guest.wasm", "wasm-bytes"),
        (
            "plugins/guest.toml",
            "[module]\nname = \"guest\"\napi = 1\nversion = \"0.1.0\"\n\
             maturity = \"L0\"\nplane = \"tenant\"\ndescription = \"SDK-006 stale guest\"\n\n\
             [capabilities]\nguest_read = { profile = \"READ\" }\n\n\
             [dependencies]\ncontracts = []\n\n\
             [[routes]]\nmethod = \"GET\"\npath = \"/api/v1/guest/read\"\n\
             operation = \"guest_read\"\ncapability = \"guest_read\"\n",
        ),
        (
            "plugins/Cargo.toml",
            "[package]\nname = \"guest\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nkelson = { version = \"=0.0.9\" }\n",
        ),
    ];
    for (rel, content) in files {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::write(&path, content)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}

fn snapshot(root: &Path, files: &[&str]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut out = BTreeMap::new();
    for rel in files {
        let bytes = std::fs::read(root.join(rel))
            .map_err(|e| format!("cannot read {rel} in {}: {e}", root.display()))?;
        out.insert((*rel).to_string(), bytes);
    }
    Ok(out)
}

fn snapshot_matches(root: &Path, snap: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    for (rel, bytes) in snap {
        let now = std::fs::read(root.join(rel))
            .map_err(|e| format!("cannot re-read {rel} in {}: {e}", root.display()))?;
        if &now != bytes {
            return Err(format!(
                "{rel} changed when the run promised it would not ({})",
                root.display()
            ));
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("{} is not JSON: {e}", path.display()))
}

fn get<'a>(doc: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    path.split('.').try_fold(doc, |value, key| value.get(key))
}

fn expect_str(doc: &serde_json::Value, path: &str, expected: &str) -> Result<(), String> {
    let actual = get(doc, path)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if actual != expected {
        return Err(format!("{path} is {actual:?}, expected {expected:?}"));
    }
    Ok(())
}

fn expect_bool(doc: &serde_json::Value, path: &str, expected: bool) -> Result<(), String> {
    let actual = get(doc, path).and_then(serde_json::Value::as_bool);
    if actual != Some(expected) {
        return Err(format!("{path} is {actual:?}, expected {expected}"));
    }
    Ok(())
}

fn array_len(doc: &serde_json::Value, path: &str) -> Result<usize, String> {
    get(doc, path)
        .and_then(serde_json::Value::as_array)
        .map(Vec::len)
        .ok_or_else(|| format!("{path} is not an array"))
}

fn first_line(text: &str) -> &str {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .map(str::trim)
        .unwrap_or(text)
}

fn run_cargo_test(project: &Path, target_dir: &Path) -> Result<String, String> {
    let output = std::process::Command::new("cargo")
        .args(["test", "--quiet"])
        .env("CARGO_TARGET_DIR", target_dir)
        .env("CARGO_BUILD_JOBS", "2")
        .current_dir(project)
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        return Ok(format!("{stdout}{stderr}"));
    }
    let combined = format!("{stdout}{stderr}");
    let tail: Vec<&str> = combined.lines().rev().take(30).collect();
    let mut message = format!("cargo test failed ({})", output.status);
    for line in tail.iter().rev() {
        message.push('\n');
        message.push_str(line);
    }
    Err(message)
}

fn write_report(path: &Path, log: &Log, ok: bool) -> Result<(), String> {
    let mut out = String::new();
    out.push_str("# Codemod-only upgrade run (SDK-006)\n\n");
    out.push_str(
        "Generated by `cargo xtask upgrade-fixture`: every verdict below comes\n\
         from the run that produced this file. The committed fixture in\n\
         `conformance/upgrade-fixture` is copied under `target/` and driven\n\
         through the real `kelson upgrade` / `kelson fix` engine.\n",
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
         - The fixture pins `kelson = { version = \"=0.0.9\" }`, the previous\n\
           minor. 0.0.9 was never published, so no lockfile for it can exist;\n\
           the fixture ships none and the upgraded copy regenerates one from\n\
           the fused package during its build.\n\
         - `kelson upgrade` ran with `--no-verify` (contract-inventory\n\
           post-check) and the lane then ran `cargo test` itself — the stronger\n\
           check — against the fused package.\n\
         - `kelson fix` is the codemod-only surface (D-100). The live registry\n\
           carries no adaptation at this version, so the honest outcome is a\n\
           byte-free `no-op`; a fabricated codemod would prove nothing.\n\
         - The rollback lane introduces the fault the engine already knows:\n\
           a wasm guest built against 0.0.9, which the target refuses with\n\
           `KSN_BOOT-WASM-STALE`. Every project file is compared byte-exact\n\
           before and after the refused transaction.\n\
         - A clean-machine upgrade lane belongs in CI as a proposal only\n\
           (`docs/CI-WIRING-PROPOSAL.md`); this wave does not edit workflow files.\n",
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_path_resolves_nested_fields() {
        let doc: serde_json::Value =
            serde_json::from_str(r#"{"a": {"b": true, "c": "x"}, "list": [1, 2]}"#).unwrap();
        assert_eq!(
            get(&doc, "a.c").and_then(serde_json::Value::as_str),
            Some("x")
        );
        assert_eq!(array_len(&doc, "list").unwrap(), 2);
        assert!(expect_bool(&doc, "a.b", true).is_ok());
        assert!(expect_str(&doc, "a.c", "x").is_ok());
        assert!(expect_str(&doc, "a.missing", "x").is_err());
    }
}
