//! `cargo xtask docs-test` (W23, SDK-005): every adopter example compiles.
//!
//! The corpus is declared **in code** — [`CORPUS`] is the contract, not a
//! glob: a document not on the list is not silently exempt, it is simply not
//! part of the tested surface, and a document on the list that disappears is
//! a refusal. Inside a corpus document every `rust` fence must state what it
//! is:
//!
//! - ` ```rust,doc-test ` — extracted into a generated test crate that
//!   depends on the **fused `kelson` package** (the one dependency a shipped
//!   project actually names; build it first with `cargo xtask fuse`),
//!   compiled and **run**;
//! - ` ```rust,ignore ` — explicitly exempt (an illustrative fragment with
//!   surrounding context the page owns, never execution-ready code);
//! - anything else (the bare ` ```rust ` fence, or an unknown marker) is a
//!   refusal: an unclassified example is exactly the silent exemption this
//!   gate exists to prevent.
//!
//! A stale snippet fails with the compiler's own message: `--stale-proof`
//! appends one synthetic block that names an item no longer exported, proves
//! the run goes red, removes it, and reports the proof. The real corpus run
//! happens first, so the proof never contaminates it.
//!
//! The corpus covers examples written in the docs. The examples written in
//! the library itself are the other half of "every adopter example compiles",
//! so the lane also runs the rustdoc tests of the two facade packages the
//! adopter imports (`keel`, `keel-application-host`) — an ordinary rustc run,
//! not the blocked rustdoc-JSON path (ADR 0031/D-93). A `no_run` example is
//! compiled, which is what the row asks of it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The adopter documents whose examples are part of the contract.
///
/// `APP-AUTHORING.md` and `API-STABILITY.md` were the original two; they no
/// longer exist in the tree (the documentation set was rebuilt). Their
/// contract — "the adopter's own code is exercised against the real types" —
/// is carried today by the build-an-application walkthrough (the authoring
/// path), the API surface reference (the stability path) and the repository
/// README (the entry point).
pub const CORPUS: [&str; 3] = [
    "docs/01-learn/07-building-an-application.md",
    "docs/02-reference/api.md",
    "README.md",
];

/// The library examples of the same contract: the packages an adopter imports
/// by name, whose rustdoc examples are run by `cargo test --doc`.
pub const RUSTDOC_PACKAGES: [&str; 2] = ["keel", "keel-application-host"];

const CORPUS_MISSING: &str = "DOCS-TEST-CORPUS-MISSING";
const UNCLASSIFIED: &str = "DOCS-TEST-UNCLASSIFIED";
const UNCLOSED: &str = "DOCS-TEST-UNCLOSED";
const EMPTY: &str = "DOCS-TEST-EMPTY";

/// The item the `--stale-proof` snippet names: exported by no version of the
/// fused package, so the compiler must refuse it by name.
const STALE_ITEM: &str = "ThisItemWasRemovedInAPreviousMinor";

/// One fenced block a corpus document carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 1-based line number of the opening fence.
    pub line: usize,
    /// The fence's info string (`rust,doc-test`, `toml`, ...).
    pub info: String,
    /// The body between the fences (as written, no trailing de-indent).
    pub body: String,
}

/// What one fence means for the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fence {
    /// `rust,doc-test`: extract, compile, run.
    DocTest,
    /// `rust,ignore`: explicitly exempt.
    Ignored,
    /// Not Rust (or no info string): not our business.
    Other,
}

/// Classify an info string. `Err` is the refusal: a Rust fence that does not
/// say whether it is executable.
pub fn classify(info: &str) -> Result<Fence, String> {
    let trimmed = info.trim();
    if trimmed == "rust,doc-test" {
        return Ok(Fence::DocTest);
    }
    if trimmed == "rust,ignore" {
        return Ok(Fence::Ignored);
    }
    if trimmed == "rust" || trimmed.starts_with("rust,") || trimmed.starts_with("rust ") {
        return Err(format!(
            "`{trimmed}` is a Rust fence with no classification; write `rust,doc-test` \
             if it must compile/run, `rust,ignore` if it is an illustrative fragment"
        ));
    }
    Ok(Fence::Other)
}

/// Parse every fenced block in one document. An unclosed fence is a refusal
/// (the page would render the rest of the document as code).
pub fn blocks(document: &str, text: &str) -> Result<Vec<Block>, Vec<String>> {
    let mut blocks = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut cursor = 0usize;
    while cursor < lines.len() {
        let Some(fence) = lines[cursor].trim_start().strip_prefix("```") else {
            cursor += 1;
            continue;
        };
        let start = cursor + 1;
        let info = fence.trim().to_string();
        cursor += 1;
        let mut body = String::new();
        while cursor < lines.len() && !lines[cursor].trim_start().starts_with("```") {
            body.push_str(lines[cursor]);
            body.push('\n');
            cursor += 1;
        }
        if cursor >= lines.len() {
            return Err(vec![format!(
                "{UNCLOSED}: {document}:{start} opens a fence that is never closed"
            )]);
        }
        cursor += 1;
        blocks.push(Block {
            line: start,
            info,
            body,
        });
    }
    Ok(blocks)
}

/// Every refusal the declared corpus raises. Text reading only: [`run`]
/// builds the crate only when this returns empty.
pub fn violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    let mut executable = 0usize;
    for document in CORPUS {
        let path = root.join(document);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                violations.push(format!("{CORPUS_MISSING}: {document}: {e}"));
                continue;
            }
        };
        let parsed = match blocks(document, &text) {
            Ok(blocks) => blocks,
            Err(refusals) => {
                violations.extend(refusals);
                continue;
            }
        };
        if parsed.is_empty() && text.contains("```") {
            violations.push(format!(
                "{EMPTY}: {document} shows a fence the parser never saw; a corpus document \
                 is read, never skipped"
            ));
        }
        for block in &parsed {
            match classify(&block.info) {
                Ok(Fence::DocTest) => executable += 1,
                Ok(Fence::Ignored) | Ok(Fence::Other) => {}
                Err(reason) => violations.push(format!(
                    "{UNCLASSIFIED}: {document}:{}: {reason}",
                    block.line
                )),
            }
        }
    }
    if violations.is_empty() && executable == 0 {
        violations.push(
            "docs-test: the corpus declares no `rust,doc-test` block; a runner with nothing \
             to run proves nothing"
                .to_string(),
        );
    }
    violations
}

/// Extract the executable blocks, in corpus order.
pub fn executable(root: &Path) -> Vec<(String, Block)> {
    let mut out = Vec::new();
    for document in CORPUS {
        let Ok(text) = std::fs::read_to_string(root.join(document)) else {
            continue;
        };
        let Ok(parsed) = blocks(document, &text) else {
            continue;
        };
        for block in parsed {
            if classify(&block.info) == Ok(Fence::DocTest) {
                out.push((document.to_string(), block));
            }
        }
    }
    out
}

fn write_crate(root: &Path, package: &Path, stale: bool) -> Result<PathBuf, String> {
    let crate_dir = root.join("target").join("w23").join("docs-test-crate");
    let tests = crate_dir.join("tests");
    if tests.is_dir() {
        std::fs::remove_dir_all(&tests)
            .map_err(|e| format!("cannot clear {}: {e}", tests.display()))?;
    }
    std::fs::create_dir_all(&tests)
        .map_err(|e| format!("cannot create {}: {e}", tests.display()))?;
    let src = crate_dir.join("src");
    std::fs::create_dir_all(&src).map_err(|e| format!("cannot create {}: {e}", src.display()))?;
    let dir = package
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", package.display()))?;
    let dep = dir.display().to_string().replace('\\', "/");
    std::fs::write(
        crate_dir.join("Cargo.toml"),
        format!(
            "# Generated by `cargo xtask docs-test`; do not edit.\n\
             [package]\nname = \"kelson-docs-test\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             publish = false\n\n[workspace]\n\n\
             [dependencies]\nkelson = {{ path = \"{dep}\" }}\n"
        ),
    )
    .map_err(|e| format!("cannot write the generated manifest: {e}"))?;
    std::fs::write(
        crate_dir.join("src/lib.rs"),
        "//! Generated doc-test host.\n",
    )
    .map_err(|e| format!("cannot write src/lib.rs: {e}"))?;
    for (index, (document, block)) in executable(root).into_iter().enumerate() {
        let name = document
            .replace(['/', '\\', '.'], "-")
            .trim_matches('-')
            .to_string();
        let path = tests.join(format!("{name}-{index}.rs"));
        let body = format!(
            "//! Executable extract of {document}:{} (info: `{}`).\n\
             #[test]\nfn doc_block() -> Result<(), Box<dyn std::error::Error>> {{\n{body}\
             Ok(())\n}}\n",
            block.line,
            block.info,
            body = block.body,
        );
        std::fs::write(&path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    if stale {
        std::fs::write(
            tests.join("stale-proof.rs"),
            format!(
                "//! The stale-snippet proof: this item was never exported.\n\
                 #[test]\nfn a_stale_snippet_must_not_compile() {{\n\
                 let _ = kelson::{STALE_ITEM};\n}}\n"
            ),
        )
        .map_err(|e| format!("cannot write the stale proof: {e}"))?;
    }
    Ok(crate_dir)
}

/// Sum the `test result:` lines of a cargo run into `(passed, failed)`.
/// Every line counts: `cargo test --doc -p a -p b` prints one per package, and
/// reading only the first would report one crate's total as the whole run's.
pub fn tally(text: &str) -> (usize, usize) {
    let mut passed = 0usize;
    let mut failed = 0usize;
    for line in text.lines() {
        let Some(body) = line.trim().strip_prefix("test result:") else {
            continue;
        };
        let mut previous = String::new();
        for word in body.split([' ', ';', '.']).filter(|word| !word.is_empty()) {
            match word {
                "passed" => passed += previous.parse::<usize>().unwrap_or(0),
                "failed" => failed += previous.parse::<usize>().unwrap_or(0),
                _ => {}
            }
            previous = word.to_string();
        }
    }
    (passed, failed)
}

/// Run the facade packages' own rustdoc examples — the same `cargo test --doc`
/// an adopter's CI runs, over the two packages an adopter imports by name.
/// Returns `(green, the verdict line the report quotes)`.
fn rustdoc_run(root: &Path, target_dir: &Path) -> (bool, String) {
    let mut command = std::process::Command::new("cargo");
    command
        .arg("test")
        .arg("--doc")
        .arg("--target-dir")
        .arg(target_dir);
    for package in RUSTDOC_PACKAGES {
        command.arg("-p").arg(package);
    }
    match command.current_dir(root).output() {
        Ok(output) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let (passed, failed) = tally(&text);
            if output.status.success() && failed == 0 {
                (
                    true,
                    format!(
                        "green — {passed} example(s) compiled across `{}` (a `no_run` \
                         example is compiled, not run)",
                        RUSTDOC_PACKAGES.join(", ")
                    ),
                )
            } else {
                for line in text
                    .lines()
                    .rev()
                    .take(20)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                {
                    println!("docs-test: rustdoc | {line}");
                }
                (
                    false,
                    format!(
                        "RED — the rustdoc run failed ({}) with {passed} passed and \
                         {failed} failed",
                        output.status
                    ),
                )
            }
        }
        Err(e) => (false, format!("RED — cannot run cargo test --doc: {e}")),
    }
}

/// Write this run's verdict to the report path and echo where it went.
#[allow(clippy::too_many_arguments)]
fn finish(
    report: &Path,
    package: &Path,
    target_dir: &Path,
    inventory: &[(&str, (usize, usize, usize))],
    blocks: &[(String, usize, usize)],
    corpus: &str,
    rustdoc: &str,
    stale: &str,
) -> Result<(), String> {
    let text = render(
        package,
        target_dir,
        inventory,
        blocks,
        corpus,
        rustdoc,
        stale,
        &[],
    );
    write_report(report, &text)?;
    println!("docs-test: report -> {}", report.display());
    Ok(())
}

/// The report the SDK-005 register row points at. Written from this run's own
/// verdict — including a red verdict — never by hand.
fn render(
    package: &Path,
    target_dir: &Path,
    inventory: &[(&str, (usize, usize, usize))],
    blocks: &[(String, usize, usize)],
    corpus: &str,
    rustdoc: &str,
    stale: &str,
    violations: &[String],
) -> String {
    let mut out = String::from("# Adopter doc-test run (SDK-005)\n\n");
    out.push_str(
        "Produced by `cargo xtask docs-test`. Every `rust,doc-test` fence in the\n\
                  corpus is extracted into a generated crate that depends on the fused\n\
                  `kelson` package, compiled and run; `rust,ignore` is an explicit exemption\n\
                  and a bare `rust` fence is a refusal. The two facade packages an adopter\n\
                  imports are covered too, through `cargo test --doc`.\n\n",
    );
    out.push_str(if violations.is_empty() {
        "## Result: PASS\n\n"
    } else {
        "## Result: FAIL\n\n"
    });
    out.push_str(&format!(
        "- corpus run: {corpus}\n- rustdoc examples: {rustdoc}\n\
        - stale proof: {stale}\n\
        - fused package: `{}`\n- generated crate target dir: `{}`\n\n",
        package.display(),
        target_dir.display()
    ));
    out.push_str(
        "## Corpus inventory\n\n| document | blocks | executable | exempt | non-Rust |\n\
                  | --- | ---: | ---: | ---: | ---: |\n",
    );
    for (document, (total, executable, exempt)) in inventory {
        out.push_str(&format!(
            "| `{document}` | {total} | {executable} | {exempt} | {} |\n",
            total - executable - exempt
        ));
    }
    if !blocks.is_empty() {
        out.push_str("\n## Executed extracts\n\n");
        for (document, line, body_lines) in blocks {
            out.push_str(&format!("- `{document}:{line}` ({body_lines} line(s))\n"));
        }
    }
    if !violations.is_empty() {
        out.push_str("\n## Violations\n\n");
        for violation in violations {
            out.push_str(&format!("- {violation}\n"));
        }
    }
    out.push_str(
        "\n## Notes\n\n\
         - The generated crate lives at `target/w23/docs-test-crate` and is regenerated on\n\
           every run; nothing in the corpus is edited by this lane.\n\
         - A document with no fences is inventoried, not refused: silence about an example that\n\
           is not there is honest, silence about one that is (`DOCS-TEST-EMPTY`) is not.\n\
         - The rustdoc half runs `cargo test --doc -p keel -p keel-application-host` in this\n\
           workspace: the examples an adopter reads in the API docs of the crates they import.\n\
           The count is reported per run, so a facade that stops carrying examples is visible\n\
           in the report rather than silently shrinking the tested surface.\n\
         - `--stale-proof` appends one snippet naming an item the fused package never exported,\n\
           proves the compiler refuses it by name, and deletes the snippet. The real corpus run\n\
           happens first, so the proof never contaminates it.\n\
         - Running this lane in CI is a proposal only (see `docs/CI-WIRING-PROPOSAL.md`);\n\
           `.github/**` is untouched.\n",
    );
    out
}

fn write_report(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Build and run the extracted corpus. `--package <Cargo.toml>` names the
/// fused distribution package the snippets compile against (default:
/// `target/fuse/kelson/Cargo.toml`, staged by `cargo xtask fuse`).
/// `--stale-proof` additionally appends a deliberately stale snippet, proves
/// the run goes red with the compiler's message, and removes it.
pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut stale_proof = false;
    let mut package = root
        .join("target")
        .join("fuse")
        .join("kelson")
        .join("Cargo.toml");
    let mut target_dir = root.join("target");
    let mut report = root.join("conformance").join("doc-test.md");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--stale-proof" => stale_proof = true,
            "--package" => {
                i += 1;
                match args.get(i) {
                    Some(path) => package = PathBuf::from(path),
                    None => {
                        println!("docs-test [!!]: --package needs a Cargo.toml path");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--target-dir" => {
                i += 1;
                match args.get(i) {
                    Some(path) => target_dir = PathBuf::from(path),
                    None => {
                        println!("docs-test [!!]: --target-dir needs a directory path");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--report" => {
                i += 1;
                match args.get(i) {
                    Some(path) => report = PathBuf::from(path),
                    None => {
                        println!("docs-test [!!]: --report needs a file path");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--help" | "-h" => {
                println!(
                    "usage: cargo xtask docs-test [--package <fused Cargo.toml>] \
                     [--target-dir <dir>] [--report <md>] [--stale-proof]"
                );
                println!("  corpus: {}", CORPUS.join(", "));
                println!(
                    "  fence markers: `rust,doc-test` (compiled and run), `rust,ignore` \
                     (explicitly exempt); a bare `rust` fence is refused"
                );
                println!(
                    "  also runs `cargo test --doc -p {}`",
                    RUSTDOC_PACKAGES.join(" -p ")
                );
                println!("  the fused package is staged by `cargo xtask fuse`");
                return ExitCode::SUCCESS;
            }
            other => {
                println!("docs-test [!!]: unknown flag {other}");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }
    if !package.is_file() {
        println!(
            "docs-test [!!]: the fused package {} is missing; stage it with `cargo xtask fuse` \
             or pass --package <Cargo.toml>",
            package.display()
        );
        return ExitCode::FAILURE;
    }
    let violations = violations(root);
    if !violations.is_empty() {
        for violation in &violations {
            println!("docs-test [!!] {violation}");
        }
        let text = render(
            &package,
            &target_dir,
            &[],
            &[],
            "not reached: the corpus refused before extraction",
            "not reached",
            "not reached",
            &violations,
        );
        if let Err(e) = write_report(&report, &text) {
            println!("docs-test [!!]: {e}");
        }
        return ExitCode::FAILURE;
    }
    let executable = executable(root);
    let inventory = CORPUS
        .iter()
        .map(|document| {
            let counted = std::fs::read_to_string(root.join(document))
                .ok()
                .and_then(|text| blocks(document, &text).ok())
                .map(|parsed| {
                    let executable = parsed
                        .iter()
                        .filter(|block| classify(&block.info) == Ok(Fence::DocTest))
                        .count();
                    let exempt = parsed
                        .iter()
                        .filter(|block| classify(&block.info) == Ok(Fence::Ignored))
                        .count();
                    (parsed.len(), executable, exempt)
                })
                .unwrap_or((0, 0, 0));
            (*document, counted)
        })
        .collect::<Vec<_>>();
    for (document, (total, executable, exempt)) in &inventory {
        println!(
            "docs-test: {document}: {total} block(s): {executable} executable, {exempt} exempt, \
             {} non-Rust",
            total - executable - exempt
        );
    }
    println!(
        "docs-test: {} executable block(s) across {} document(s)",
        executable.len(),
        CORPUS.len()
    );
    for (document, block) in &executable {
        println!(
            "docs-test:   {document}:{} ({} line(s))",
            block.line,
            block.body.lines().count()
        );
    }

    let blocks = executable
        .iter()
        .map(|(document, block)| (document.clone(), block.line, block.body.lines().count()))
        .collect::<Vec<_>>();
    let corpus;
    let mut rustdoc = String::from("not reached: the corpus run went red first");
    let mut stale = String::from("not requested (`--stale-proof`)");

    let crate_dir = match write_crate(root, &package, false) {
        Ok(dir) => dir,
        Err(e) => {
            println!("docs-test [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    let status = std::process::Command::new("cargo")
        .arg("test")
        .arg("--manifest-path")
        .arg(crate_dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir)
        .current_dir(root)
        .status();
    match status {
        Ok(status) if status.success() => {
            corpus = format!(
                "green — {} extract(s) compiled and ran against the fused package",
                executable.len()
            );
            println!("docs-test: every executable adopter example compiles and runs");
        }
        Ok(status) => {
            corpus = format!("RED — the extracted corpus failed ({status})");
            println!("docs-test [!!]: the extracted corpus failed ({status}); the compiler's message is above");
            let _ = finish(
                &report,
                &package,
                &target_dir,
                &inventory,
                &blocks,
                &corpus,
                &rustdoc,
                &stale,
            );
            return ExitCode::FAILURE;
        }
        Err(e) => {
            println!("docs-test [!!]: cannot run cargo test: {e}");
            return ExitCode::FAILURE;
        }
    }

    println!(
        "docs-test: rustdoc — `cargo test --doc {}`",
        RUSTDOC_PACKAGES
            .iter()
            .map(|package| format!("-p {package}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let (doc_green, doc_verdict) = rustdoc_run(root, &target_dir);
    rustdoc = doc_verdict;
    println!("docs-test: rustdoc examples: {rustdoc}");

    let mut pass = doc_green;
    if stale_proof {
        let crate_dir = match write_crate(root, &package, true) {
            Ok(dir) => dir,
            Err(e) => {
                println!("docs-test [!!]: {e}");
                return ExitCode::FAILURE;
            }
        };
        let output = std::process::Command::new("cargo")
            .arg("test")
            .arg("--manifest-path")
            .arg(crate_dir.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target_dir)
            .arg("--test")
            .arg("stale-proof")
            .current_dir(root)
            .output();
        let _ = std::fs::remove_file(crate_dir.join("tests").join("stale-proof.rs"));
        let mut refused_by_name = false;
        match output {
            Ok(output) if !output.status.success() => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let named = stderr.contains(STALE_ITEM);
                stale = if named {
                    format!(
                        "green — a snippet naming `kelson::{STALE_ITEM}` is refused by the \
                         compiler by name ({})",
                        output.status
                    )
                } else {
                    format!(
                        "RED — the run failed ({}) but not on the stale item: inconclusive",
                        output.status
                    )
                };
                pass = pass && named;
                refused_by_name = named;
                println!(
                    "docs-test: stale proof — the deliberately stale snippet was refused \
                     ({}){}",
                    output.status,
                    if named {
                        " and the compiler named the missing item"
                    } else {
                        ""
                    }
                );
                if !named {
                    println!("docs-test [!!]: the run failed but not on the stale item; the proof is inconclusive");
                }
            }
            Ok(_) => {
                pass = false;
                stale = String::from(
                    "RED — the deliberately stale snippet COMPILED: the runner proves nothing",
                );
                println!(
                    "docs-test [!!]: the stale snippet COMPILED; the runner is not proving staleness"
                );
            }
            Err(e) => {
                pass = false;
                stale = format!("RED — cannot run the stale proof: {e}");
                println!("docs-test [!!]: cannot run the stale proof: {e}");
            }
        }
        if refused_by_name {
            println!("docs-test: stale proof passed — a deleted item fails the gate, then the snippet was removed");
        }
    }

    if let Err(e) = finish(
        &report,
        &package,
        &target_dir,
        &inventory,
        &blocks,
        &corpus,
        &rustdoc,
        &stale,
    ) {
        println!("docs-test [!!]: {e}");
        return ExitCode::FAILURE;
    }
    if pass {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Page\n\n```toml\nx = 1\n```\n\n```rust,doc-test\nlet x = 1;\nassert_eq!(x, 1);\n```\n\n```rust,ignore\ncontext; // illustrative only\n```\n";

    #[test]
    fn a_corpus_document_classifies_its_blocks() {
        let parsed = blocks("docs/APP-AUTHORING.md", DOC).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(classify(&parsed[0].info), Ok(Fence::Other));
        assert_eq!(classify(&parsed[1].info), Ok(Fence::DocTest));
        assert_eq!(classify(&parsed[2].info), Ok(Fence::Ignored));
        assert_eq!(parsed[1].body, "let x = 1;\nassert_eq!(x, 1);\n");
    }

    #[test]
    fn a_bare_rust_fence_is_refused() {
        let err = classify("rust").unwrap_err();
        assert!(err.contains("no classification"), "{err}");
        let err = classify("rust,no_run").unwrap_err();
        assert!(err.contains("no classification"), "{err}");
    }

    #[test]
    fn a_fence_with_no_language_is_not_a_rust_fence() {
        assert_eq!(classify(""), Ok(Fence::Other));
        assert_eq!(classify("text"), Ok(Fence::Other));
        assert_eq!(classify("bash"), Ok(Fence::Other));
    }

    #[test]
    fn an_unclosed_fence_is_refused() {
        let err = blocks("docs/APP-AUTHORING.md", "```rust,doc-test\nlet x = 1;\n").unwrap_err();
        assert!(err[0].starts_with(UNCLOSED), "{err:?}");
    }

    #[test]
    fn a_fence_the_parser_never_sees_is_refused_as_unread() {
        let root = std::env::temp_dir().join(format!("docs-test-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for document in CORPUS {
            let path = root.join(document);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "```rust,doc-test\nlet x = 1;\n```\n").unwrap();
        }
        // A fence pasted mid-sentence is not a block the parser can see: the
        // document visibly carries an example, so silence would be a lie.
        std::fs::write(
            root.join(CORPUS[0]),
            "# An example pasted mid-sentence: the fence ```rust,doc-test starts here\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert!(
            violations.iter().any(|v| v.starts_with(EMPTY)),
            "{violations:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_document_with_no_fences_is_inventoried_not_refused() {
        let root = std::env::temp_dir().join(format!("docs-test-nofence-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for document in CORPUS {
            let path = root.join(document);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "# prose only\n").unwrap();
        }
        std::fs::write(root.join(CORPUS[0]), "```rust,doc-test\nlet x = 1;\n```\n").unwrap();
        assert_eq!(violations(&root), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_corpus_document_is_refused() {
        let root = std::env::temp_dir().join(format!("docs-test-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let violations = violations(&root);
        assert_eq!(violations.len(), CORPUS.len(), "{violations:?}");
        assert!(violations.iter().all(|v| v.starts_with(CORPUS_MISSING)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_corpus_without_an_executable_block_proves_nothing() {
        let root = std::env::temp_dir().join(format!("docs-test-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for document in CORPUS {
            let path = root.join(document);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "```rust,ignore\nfragment();\n```\n").unwrap();
        }
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("declares no `rust,doc-test` block")),
            "{violations:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The freeze against the live tree (SDK-005): the declared corpus is
    /// classified, and at least one block is executable.
    #[test]
    fn the_live_corpus_is_fully_classified() {
        let root = crate::root_dir();
        let violations = violations(root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
        assert!(!executable(root).is_empty());
    }

    /// `cargo test --doc` prints one `test result:` line per package, so a
    /// tally that read the first would report one crate's total as the run's.
    #[test]
    fn tally_sums_every_test_result_line_of_the_run() {
        let green = "running 0 tests\n\
                     test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
                     running 1 test\n\
                     test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.18s\n";
        assert_eq!(tally(green), (1, 0));
        assert_eq!(
            tally("test result: FAILED. 2 passed; 3 failed; 0 ignored"),
            (2, 3)
        );
        assert_eq!(tally("Compiling keel v0.1.0\nno tests here\n"), (0, 0));
    }

    /// The rustdoc half only means something if the named packages are crates
    /// this tree actually ships: a renamed facade would make the lane run
    /// nothing while still reporting green.
    #[test]
    fn every_rustdoc_package_names_a_crate_in_this_tree() {
        let root = crate::root_dir();
        let manifests = ["framework", "platform", "adapters", "tooling"]
            .iter()
            .flat_map(|group| {
                std::fs::read_dir(root.join(group))
                    .map(|entries| entries.filter_map(Result::ok).collect::<Vec<_>>())
                    .unwrap_or_default()
            })
            .filter_map(|entry| {
                let path = entry.path().join("Cargo.toml");
                std::fs::read_to_string(&path).ok().map(|text| (path, text))
            })
            .collect::<Vec<_>>();
        for package in RUSTDOC_PACKAGES {
            let needle = format!("name = \"{package}\"");
            assert!(
                manifests.iter().any(|(_, text)| text.contains(&needle)),
                "`{package}` names no crate in this tree"
            );
        }
    }
}
