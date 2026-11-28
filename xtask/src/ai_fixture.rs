//! SDK-008: the authoring gate proof.
//!
//! `kelson ai:spec` is the authoring seam; D25 says the author proposes and
//! the gate decides. This instrument drives the real command over the corpus
//! in `conformance/ai-fixture`:
//!
//! 1. the local composer turns a requirement into an accepted spec (files
//!    written, every gate green);
//! 2. an external candidate (a JSON file — the same shape a model's answer
//!    would take) is accepted through the identical gate path;
//! 3. every malformed candidate is refused with its own finding — unknown
//!    rule (`AI-RULE-GRAMMAR`), no fields (`AI-SPEC-EMPTY`), no `fields` key
//!    (read refusal), and a module name that is a path (`AI-MODULE-NAME`,
//!    D-101) — and a refusal writes nothing at all;
//! 4. the traversal candidate proves the bypass is closed: the file the old
//!    gate would have written (`escape-form.html` via `pages/../`) does not
//!    exist, and neither does the output directory;
//! 5. `--print` writes nothing even for an accepted spec;
//! 6. the accepted spec is wired into a real scaffold — the default template's
//!    `module.toml` replaced, the page installed under `resources/views/pages/`
//!    — then `kelson check` compiles the project graph and `cargo test` builds
//!    and runs it.
//!
//! The report `conformance/ai-gate.md` is written from these verdicts.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::install_verify::{
    display_rel, read_package_version, resolve_binary, run_capture, summary_line,
};

/// The requirement the composer path uses; the fixture's valid JSON names the
/// external path. Both are part of the committed corpus contract.
const REQUIREMENT: &str = "register a patient with an email";
const COMPOSED_MODULE: &str = "register-a-patient";
const EXTERNAL_PAGE: &str = "patient-form.html";

#[derive(Debug)]
struct Options {
    kelson: Option<PathBuf>,
    package: PathBuf,
    fixture: PathBuf,
    out: PathBuf,
    report: PathBuf,
    target_dir: PathBuf,
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let opts = match parse(args, root) {
        Ok(Some(opts)) => opts,
        Ok(None) => {
            println!("usage: cargo xtask ai-fixture [--kelson <binary>] [--package <fused Cargo.toml>] [--fixture <dir>] [--out <dir>] [--report <file>] [--target-dir <dir>]");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            println!("ai-fixture [!!]: {message}");
            println!("usage: cargo xtask ai-fixture [--kelson <binary>] [--package <fused Cargo.toml>] [--fixture <dir>] [--out <dir>] [--report <file>] [--target-dir <dir>]");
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
        println!("ai-fixture: {line}");
    }
    if let Err(e) = written {
        println!("ai-fixture [!!]: {e}");
        return ExitCode::FAILURE;
    }
    println!("ai-fixture: report -> {}", opts.report.display());
    if ok {
        println!(
            "XTASK-AI-FIXTURE: build=ok report={}",
            opts.report.display()
        );
        ExitCode::SUCCESS
    } else {
        println!(
            "XTASK-AI-FIXTURE: build=failed report={}",
            opts.report.display()
        );
        ExitCode::FAILURE
    }
}

fn parse(args: &[String], root: &Path) -> Result<Option<Options>, String> {
    let mut opts = Options {
        kelson: None,
        package: root.join("target/fuse/kelson/Cargo.toml"),
        fixture: root.join("conformance/ai-fixture"),
        out: root.join("target/w23/ai-run"),
        report: root.join("conformance/ai-gate.md"),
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
        println!("ai-fixture: staging the fused package with `cargo xtask fuse`");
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
    let kelson = resolve_binary(opts.kelson.as_deref(), root)?;
    let binary_version = run_capture(&kelson, &["--version"], root)?;
    if !binary_version.contains(&package_version) {
        return Err(format!(
            "{} reports {binary_version:?}, expected version {package_version}",
            kelson.display()
        ));
    }

    if opts.out.exists() {
        std::fs::remove_dir_all(&opts.out)
            .map_err(|e| format!("cannot clear {}: {e}", opts.out.display()))?;
    }
    std::fs::create_dir_all(&opts.out)
        .map_err(|e| format!("cannot create {}: {e}", opts.out.display()))?;

    run_steps(opts, root, log, &package_dir, &kelson)
}

fn run_steps(
    opts: &Options,
    root: &Path,
    log: &mut Log,
    package_dir: &Path,
    kelson: &Path,
) -> Result<(), String> {
    let package_arg = package_dir
        .to_str()
        .ok_or("the fused package path is not UTF-8")?
        .to_string();
    let fixture = &opts.fixture;
    let out = &opts.out;

    log.section("Run");
    log.lines
        .push(format!("- binary: {}", display_rel(root, kelson)));
    log.lines.push(format!(
        "- fused package: {}",
        display_rel(root, &opts.package)
    ));
    log.lines
        .push(format!("- corpus: {}", display_rel(root, fixture)));
    log.lines
        .push(format!("- scratch: {}", display_rel(root, out)));
    log.lines.push(format!(
        "- shared target dir: {}",
        display_rel(root, &opts.target_dir)
    ));

    log.section("Compose (local author)");
    let composed = out.join("composed");
    let composed_out = run_capture(
        kelson,
        &[
            "ai:spec",
            REQUIREMENT,
            "--out",
            composed.to_str().ok_or("scratch path is not UTF-8")?,
        ],
        out,
    )
    .map_err(|e| {
        log.fail("kelson ai:spec (composer)", &e);
        e
    })?;
    let composed_manifest = composed.join("module.toml");
    let composed_page = composed
        .join("pages")
        .join(format!("{COMPOSED_MODULE}-form.html"));
    let manifest_text = std::fs::read_to_string(&composed_manifest)
        .map_err(|e| format!("the composer wrote no module.toml: {e}"))?;
    for needle in [
        "profile = \"COMMAND\"",
        "[[validation]]",
        "field = \"email\"",
    ] {
        if !manifest_text.contains(needle) {
            log.fail(
                "composer output",
                &format!("the accepted spec's manifest is missing {needle}"),
            );
            return Err(format!("the composed manifest is missing {needle}"));
        }
    }
    if !composed_page.exists() {
        log.fail(
            "composer output",
            "the accepted spec's page was not written",
        );
        return Err("the composed page was not written".into());
    }
    if !composed_out.contains("passed every gate") {
        log.fail("composer output", "the command did not claim the gate ran");
        return Err("the composer output does not say the spec passed every gate".into());
    }
    log.pass(
        "kelson ai:spec (composer)",
        &format!(
            "requirement accepted; module.toml + pages/{COMPOSED_MODULE}-form.html written; \
             COMMAND shape and validation rules present"
        ),
    );

    log.section("External candidate (accepted)");
    let external = out.join("external");
    let valid_json = fixture.join("valid.json");
    run_capture(
        kelson,
        &[
            "ai:spec",
            REQUIREMENT,
            "--from-json",
            valid_json.to_str().ok_or("fixture path is not UTF-8")?,
            "--out",
            external.to_str().ok_or("scratch path is not UTF-8")?,
        ],
        out,
    )
    .map_err(|e| {
        log.fail("kelson ai:spec (external)", &e);
        e
    })?;
    if !external.join("module.toml").exists()
        || !external.join("pages").join(EXTERNAL_PAGE).exists()
    {
        log.fail(
            "external candidate",
            "the accepted external spec was not written both ways",
        );
        return Err("the external candidate's files were not written".into());
    }
    log.pass(
        "kelson ai:spec --from-json",
        &format!(
            "an external candidate goes through the identical gate path; module.toml + \
             pages/{EXTERNAL_PAGE} written"
        ),
    );

    log.section("Refusals (nothing written)");
    let refusals: &[(&str, &str)] = &[
        ("bad-rule.json", "AI-RULE-GRAMMAR"),
        ("bad-empty.json", "AI-SPEC-EMPTY"),
        ("bad-nofields.json", "declares no fields"),
    ];
    for (file, needle) in refusals {
        let dir = out.join(format!("refused-{}", file.trim_end_matches(".json")));
        let error = run_capture(
            kelson,
            &[
                "ai:spec",
                REQUIREMENT,
                "--from-json",
                fixture
                    .join(file)
                    .to_str()
                    .ok_or("fixture path is not UTF-8")?,
                "--out",
                dir.to_str().ok_or("scratch path is not UTF-8")?,
            ],
            out,
        )
        .expect_err("a malformed candidate must be refused");
        if !error.contains(needle) {
            log.fail(
                file,
                &format!("the refusal does not name {needle}: {error}"),
            );
            return Err(format!("{file} was refused without naming {needle}"));
        }
        if dir.exists() {
            log.fail(file, "a refused candidate wrote its output directory");
            return Err(format!("{file} was refused but wrote {}", dir.display()));
        }
        log.pass(
            file,
            &format!("refused naming {needle}; no output directory was created"),
        );
    }

    log.section("Traversal candidate (D-101)");
    let traversal = out.join("traversal");
    let traversal_error = run_capture(
        kelson,
        &[
            "ai:spec",
            REQUIREMENT,
            "--from-json",
            fixture
                .join("bad-module.json")
                .to_str()
                .ok_or("fixture path is not UTF-8")?,
            "--out",
            traversal.to_str().ok_or("scratch path is not UTF-8")?,
        ],
        out,
    )
    .expect_err("a module name that is a path must be refused");
    if !traversal_error.contains("AI-MODULE-NAME") {
        log.fail(
            "traversal candidate",
            &format!("the refusal does not name AI-MODULE-NAME: {traversal_error}"),
        );
        return Err("the traversal candidate was not refused by AI-MODULE-NAME".into());
    }
    let escaped = traversal.join("escape-form.html");
    if traversal.exists() || escaped.exists() {
        log.fail(
            "traversal candidate",
            &format!(
                "the refused spec wrote {} (module `../escape` escaped `pages/`)",
                escaped.display()
            ),
        );
        return Err("the traversal candidate wrote a file".into());
    }
    log.pass(
        "traversal candidate",
        "module `../escape` refused by AI-MODULE-NAME; the output directory and the \
         `pages/../escape-form.html` target do not exist",
    );

    log.section("Print mode (writes nothing)");
    let printed = out.join("printed");
    let printed_out = run_capture(
        kelson,
        &[
            "ai:spec",
            REQUIREMENT,
            "--print",
            "--out",
            printed.to_str().ok_or("scratch path is not UTF-8")?,
        ],
        out,
    )
    .map_err(|e| {
        log.fail("kelson ai:spec --print", &e);
        e
    })?;
    if printed.exists() {
        log.fail(
            "kelson ai:spec --print",
            "print mode wrote its --out directory",
        );
        return Err("print mode wrote files".into());
    }
    if !printed_out.contains("# module.toml") {
        log.fail(
            "kelson ai:spec --print",
            "print mode did not print the manifest",
        );
        return Err("print mode did not print the manifest".into());
    }
    log.pass(
        "kelson ai:spec --print",
        "the accepted spec was printed, not written: no directory exists at the --out path",
    );

    log.section("Wire into a real project");
    // A non-starter scaffold on purpose. The starter's own test asserts the
    // starter's manifest (`operations.len() == ALL_OPS.len()` over
    // `include_str!("../module.toml")`), so installing a different contract
    // over it fails a test that was written about the file being replaced —
    // the replacement is the point of the step, not a defect to prove. The
    // default template carries a handler test that does not read the manifest,
    // so `cargo test` here says something about the wired project.
    let scaffold_out = run_capture(
        kelson,
        &[
            "new",
            "ai-fixture",
            "--standalone",
            "--deps-root",
            &package_arg,
            "--description",
            "SDK-008 authoring-gate proof",
        ],
        out,
    )
    .map_err(|e| {
        log.fail("kelson new", &e);
        e
    })?;
    let project = out.join("ai-fixture");
    std::fs::copy(external.join("module.toml"), project.join("module.toml"))
        .map_err(|e| format!("cannot install the accepted manifest: {e}"))?;
    let views = project.join("resources").join("views").join("pages");
    std::fs::create_dir_all(&views)
        .map_err(|e| format!("cannot create {}: {e}", views.display()))?;
    std::fs::copy(
        external.join("pages").join(EXTERNAL_PAGE),
        views.join(EXTERNAL_PAGE),
    )
    .map_err(|e| format!("cannot install the accepted page: {e}"))?;
    let check_out = run_capture(kelson, &["check"], &project).map_err(|e| {
        log.fail("kelson check", &e);
        e
    })?;
    log.pass(
        "kelson check",
        &format!(
            "the accepted spec compiles into the scaffolded project's graph and its page lints \
             under resources/views ({})",
            first_line(&check_out)
        ),
    );
    let test_output = run_cargo_test(&project, &opts.target_dir)?;
    log.pass(
        "cargo test",
        &format!(
            "the wired project builds and tests it green ({})",
            summary_line(&test_output)
        ),
    );
    log.lines.push(format!(
        "- scaffold: {} ({} lines of output)",
        display_rel(root, &project),
        scaffold_out.lines().count()
    ));

    Ok(())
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
    out.push_str("# Authoring gate run (SDK-008)\n\n");
    out.push_str(
        "Generated by `cargo xtask ai-fixture`: every verdict below comes from\n\
         the run that produced this file. The corpus in `conformance/ai-fixture`\n\
         is driven through the real `kelson ai:spec` command.\n",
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
         - D25's rule is the lane's shape: the author proposes, the gate\n\
           decides. Both the local composer and the external JSON candidate go\n\
           through the same gate — rule grammar, the real manifest parser, the\n\
           declared input shape, the real graph compile, and the view lint.\n\
         - A refusal writes nothing: every refused lane asserts its output\n\
           directory does not exist, including the `--from-json` read refusal for a\n\
           candidate with no `fields`.\n\
         - D-101 closes the identifier bypass: the command derives the page\n\
           filename from the module name, so `../escape` is refused by\n\
           `AI-MODULE-NAME` and the file the old gate would have written at\n\
           `pages/../escape-form.html` never exists.\n\
         - The wiring step replaces the scaffold's `module.toml` with the\n\
           accepted spec and installs its page under `resources/views/pages/`,\n\
           then `kelson check` compiles the project graph and `cargo test`\n\
           builds it. The spec is contracts, not handlers: wiring the operation\n\
           to a handler stays the operator's reviewed step.\n\
         - The wiring targets the default template, not the starter: the\n\
           starter's own test asserts the starter's manifest\n\
           (`operations.len() == ALL_OPS.len()` over its `module.toml`), so\n\
           replacing that contract would fail a test written about the file the\n\
           step is replacing — the project's handler test still runs, and the\n\
           manifest-level proof belongs to `kelson check`.\n\
         - The wiring lane is what found the G07 defect (D-102): `kelson check`\n\
           refused every standalone project because the member matrix needs a\n\
           `[workspace].members` array and a one-dependency project has none. The\n\
           command now prints `[skip]` for that layout — a fact about the project,\n\
           not a violation — and still runs the graph, middleware, module-pin and\n\
           view gates; a manifest that does not parse stays a refusal.\n\
         - The same lane then found the config gap (D-103): `kelson new` shipped\n\
           no `config/dev.toml`, and the view gate resolves its roots through\n\
           that file, so `kelson check` refused the scaffold at\n\
           `MVVC-LINT-ROOT-READ`. A standalone project now writes the config\n\
           beside its compose file and `.env` — the fix is in the scaffold, so\n\
           the fail-closed config read and the gate itself stay exactly as they\n\
           were, and the lint really lints the wired page.\n\
         - An ai gate lane belongs in CI as a proposal only\n\
           (`docs/CI-WIRING-PROPOSAL.md`); this wave does not edit workflow files.\n",
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}
