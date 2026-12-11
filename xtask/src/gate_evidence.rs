//! W23 step 6: evidence bundles bound to an acceptance-matrix **row**.
//!
//! `cargo xtask fault --bundle` records what a *fault lane* did, and its keys
//! are lane classes (`persistence`, `wasm`, …). Classes are not Gate IDs, so
//! before this command existed there was no way to turn "the lane's own report
//! says PASS" into "evidence exists at a commit" for a row like `SDK-004` —
//! which is exactly the precondition the register's `Status` column waits for.
//!
//! One record folds three things a reader can re-derive: the **run identity**
//! (`evidence::record`: commit, dirty flag, `Cargo.lock` digest, tool, host
//! triple, a timestamp that honours `SOURCE_DATE_EPOCH`), the **gate-definition
//! digest** (`gates::GateDef::digest` — edit any cell of the matrix row and this
//! record stops matching it) and the **report digest** (SHA-256 of the lane
//! report's own bytes). It copies the row's `Status` as written and never
//! changes it: a tool that flipped the register it also certifies would let a
//! green run redefine what "accepted" means, so the flip stays a separate,
//! approval-gated edit.
//!
//! The refusals are the mechanism, not its error path: `GATE-BUNDLE-NO-VERDICT`
//! for a report that is prose rather than a verdict its own run wrote,
//! `GATE-BUNDLE-RED` for a lane that recorded anything other than PASS, and
//! `GATE-BUNDLE-UNDECLARED` / `GATE-BUNDLE-UNKNOWN-GATE` for a row this command
//! makes no claim about. Writing is opt-in (`--apply`) because the bundle is the
//! artifact the owner approves.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

/// The rows this command can bind: wave report -> the Gate ID the report is
/// evidence *for*. Nine rows because that is what waves W21–W23 instrumented;
/// a row with no report is not listed, because there would be nothing to hash.
pub const GATE_REPORTS: [(&str, &str); 9] = [
    ("HOST-003", "conformance/abi-negotiation.md"),
    ("EXT-003", "conformance/overload-report.md"),
    ("EXT-004", "conformance/swap-drain.md"),
    ("EXT-005", "conformance/registry-refusal.md"),
    ("SDK-004", "conformance/clean-machine.md"),
    ("SDK-005", "conformance/doc-test.md"),
    ("SDK-006", "conformance/codemod-run.md"),
    ("SDK-007", "conformance/verification-log.md"),
    ("SDK-008", "conformance/ai-gate.md"),
];

/// Where records go unless `--out` says otherwise — the same directory the
/// fault lane bundles use, so one place holds every evidence record.
pub const DEFAULT_DIR: &str = "conformance/evidence";

/// The verdict a report states about itself, in the two shapes the lane reports
/// happen to use: `Result: **PASS**` and the heading form `## Result: PASS`.
/// Only the first line shaped `Result: …` is read, and only the canonical
/// vocabulary is accepted; a table header cell named `Result` or the prose
/// "Results (2026-10-31): …" is not a verdict. Absence is reported to the
/// caller as a refusal rather than assumed to mean green.
pub fn verdict(text: &str) -> Option<&'static str> {
    let line = text.lines().find(|line| {
        line.trim_start_matches('#')
            .trim_start()
            .starts_with("Result:")
    })?;
    let raw = line
        .trim_start_matches('#')
        .trim_start()
        .strip_prefix("Result:")?
        .trim()
        .trim_matches('*')
        .trim_end_matches('`')
        .to_ascii_uppercase();
    let token = raw.split([' ', '.', ',', ')']).next().unwrap_or("");
    match token {
        "PASS" | "PASSED" | "GREEN" => Some("PASS"),
        "FAIL" | "FAILED" | "RED" => Some("FAIL"),
        "NOT-RUN" | "NOTRUN" => Some("NOT-RUN"),
        "BLOCKED" => Some("BLOCKED"),
        _ => None,
    }
}

/// Build one row-bound record, or refuse with a `GATE-BUNDLE-*` reason. Pure
/// apart from reading the report: the same tree at the same commit produces the
/// same bytes for a given timestamp.
pub fn bundle(
    root: &Path,
    gates: &BTreeMap<String, crate::gates::GateDef>,
    gate: &str,
    ident: &crate::evidence::Identity,
    timestamp: &str,
) -> Result<serde_json::Value, String> {
    let report = match GATE_REPORTS.iter().find(|(id, _)| *id == gate) {
        Some((_, path)) => *path,
        None => {
            return Err(format!(
                "GATE-BUNDLE-UNKNOWN-GATE: {gate} is not a row this command binds (declared: {})",
                GATE_REPORTS
                    .iter()
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    };
    let Some(def) = gates.get(gate) else {
        return Err(format!(
            "GATE-BUNDLE-UNDECLARED: {gate} is not a row of {}",
            crate::gates::MATRIX_FILE
        ));
    };
    let bytes = match std::fs::read(root.join(report)) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Err(format!(
                "GATE-BUNDLE-REPORT-UNREADABLE: {report} cannot be read: {error}"
            ));
        }
    };
    let outcome = match verdict(&String::from_utf8_lossy(&bytes)) {
        Some(outcome) => outcome,
        None => {
            return Err(format!(
                "GATE-BUNDLE-NO-VERDICT: {report} states no `Result:` verdict — the wave report is notes, not a verdict its own run wrote, so this row has nothing to bind"
            ));
        }
    };
    if outcome != "PASS" {
        return Err(format!(
            "GATE-BUNDLE-RED: {report} records {outcome}; a lane that did not pass produces no evidence"
        ));
    }
    let digest = def.digest();
    let mut row = serde_json::Map::new();
    row.insert("gate".to_string(), serde_json::json!(gate));
    row.insert("row_status".to_string(), serde_json::json!(def.status));
    row.insert("outcome".to_string(), serde_json::json!(outcome));
    row.insert("acceptance".to_string(), serde_json::json!(def.acceptance));
    row.insert("method".to_string(), serde_json::json!(def.method));
    row.insert(
        "evidence_required".to_string(),
        serde_json::json!(def.evidence),
    );
    row.insert("report".to_string(), serde_json::json!(report));
    row.insert(
        "report_sha256".to_string(),
        serde_json::json!(eghil_deployment::sha256_hex(&bytes)),
    );
    Ok(crate::evidence::record(
        ident,
        &row,
        Some(digest.as_str()),
        timestamp,
    ))
}

#[derive(Default)]
struct Options {
    gates: Vec<String>,
    out: String,
    apply: bool,
    json: bool,
    list: bool,
    help: bool,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        out: DEFAULT_DIR.to_string(),
        ..Options::default()
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--list" => opts.list = true,
            "--apply" => opts.apply = true,
            "--json" => opts.json = true,
            "--help" | "-h" => opts.help = true,
            "--gate" => {
                i += 1;
                let Some(id) = args.get(i) else {
                    return Err("--gate needs a Gate ID (e.g. SDK-004)".into());
                };
                opts.gates.push(id.clone());
            }
            "--out" => {
                i += 1;
                let Some(dir) = args.get(i) else {
                    return Err("--out needs a directory (default {DEFAULT_DIR})".into());
                };
                opts.out = dir.clone();
            }
            other => return Err(format!("unknown flag {other}")),
        }
        i += 1;
    }
    Ok(opts)
}

fn usage() {
    println!(
        "usage: cargo xtask gate-bundle [--list] [--gate <ID>]... [--json] [--apply [--out <dir>]]"
    );
    println!("rows this command binds:");
    for (gate, report) in GATE_REPORTS {
        println!("  {gate:<8} {report}");
    }
    println!("default mode reads and reports; --apply writes <dir>/<Gate ID>.json (default {DEFAULT_DIR}).");
    println!("a row is bound only when its report states a PASS verdict, so the exit code is non-zero while any selected row refuses.");
    println!(
        "this command never edits {} — flipping a Status cell is a separate, approval-gated change.",
        crate::gates::MATRIX_FILE
    );
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let opts = match parse(args) {
        Ok(opts) => opts,
        Err(error) => {
            println!("gate-bundle [!!] {error}");
            usage();
            return ExitCode::FAILURE;
        }
    };
    if opts.help {
        usage();
        return ExitCode::SUCCESS;
    }
    if opts.list {
        println!("{:<9} {:<20} report", "row", "wave");
        for (gate, report) in GATE_REPORTS {
            println!("{gate:<9} {:<20} {report}", wave_of(gate));
        }
        return ExitCode::SUCCESS;
    }
    let gates = match crate::gates::parse_matrix(root) {
        Ok(gates) => gates,
        Err(violations) => {
            for violation in &violations {
                println!("gate-bundle [!!] {violation}");
            }
            return ExitCode::FAILURE;
        }
    };
    let selected: Vec<String> = if opts.gates.is_empty() {
        GATE_REPORTS
            .iter()
            .map(|(gate, _)| gate.to_string())
            .collect()
    } else {
        opts.gates.clone()
    };

    let ident = crate::evidence::identity(root);
    let timestamp =
        crate::sbom::resolve_timestamp(None).unwrap_or_else(|_| "unavailable".to_string());

    let mut bound: Vec<serde_json::Value> = Vec::new();
    let mut refused: Vec<(String, String)> = Vec::new();
    let mut written = 0usize;
    let mut io_failures = 0usize;
    for gate in &selected {
        match bundle(root, &gates, gate, &ident, &timestamp) {
            Ok(record) => {
                let report = record["report"].as_str().unwrap_or("?");
                let short = record["report_sha256"]
                    .as_str()
                    .map(|d| d.chars().take(12).collect::<String>())
                    .unwrap_or_default();
                let mut summary = record
                    .as_object()
                    .cloned()
                    .unwrap_or_else(serde_json::Map::new);
                if opts.apply {
                    match crate::evidence::write_bundle(&root.join(&opts.out), gate, &record) {
                        Ok(()) => {
                            written += 1;
                            println!("gate-bundle: [{gate}] BOUND {report} (report sha256 {short}) -> {}/{gate}.json", opts.out);
                            summary.insert("write".to_string(), serde_json::json!("written"));
                        }
                        Err(error) => {
                            io_failures += 1;
                            println!("gate-bundle [!!] [{gate}] {error}");
                            summary.insert("write".to_string(), serde_json::json!(error));
                        }
                    }
                } else {
                    println!("gate-bundle: [{gate}] WOULD BOUND {report} (report sha256 {short})");
                    summary.insert("write".to_string(), serde_json::json!("not applied"));
                }
                bound.push(serde_json::Value::Object(summary));
            }
            Err(reason) => {
                println!("gate-bundle [!!] {reason}");
                refused.push((gate.clone(), reason));
            }
        }
    }

    if opts.json {
        let scoreboard = serde_json::json!({
            "schema": "eghil-gate-bundle-run/1",
            "applied": opts.apply,
            "out": opts.out,
            "git_commit": ident.commit,
            "bound": bound,
            "refused": refused
                .iter()
                .map(|(gate, reason)| {
                    serde_json::json!({"gate": gate, "reason": reason})
                })
                .collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&scoreboard).unwrap_or_else(|_| "{}".to_string())
        );
    }
    let mut facts = vec![format!(
        "gate-bundle: {} of {} row(s) bindable",
        bound.len(),
        selected.len()
    )];
    if opts.apply {
        facts.push(format!("{written} record(s) written to {}/", opts.out));
    }
    if !refused.is_empty() {
        facts.push(format!(
            "{} refused ({})",
            refused.len(),
            refused
                .iter()
                .map(|(gate, _)| gate.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if io_failures > 0 {
        facts.push(format!("{io_failures} write failure(s)"));
    }
    println!("{}", facts.join("; "));
    if refused.is_empty() && io_failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Which wave a row's report belongs to — `--list` metadata only, so a reader
/// can see that the W21/W22 reports predate the generated-verdict convention.
fn wave_of(gate: &str) -> &'static str {
    match gate {
        "HOST-003" | "EXT-003" | "EXT-004" | "EXT-005" => "W21/W22 (notes)",
        _ => "W23 (generated)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident() -> crate::evidence::Identity {
        crate::evidence::Identity {
            tool: "xtask 0.0.0".into(),
            host_triple: "x86_64-test".into(),
            commit: Some("0123456789abcdef".into()),
            dirty: Some(false),
            cargo_lock: "lock".into(),
        }
    }

    fn root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("eghil-gb-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("conformance")).unwrap();
        dir
    }

    /// A one-row register plus the report that row names, so `bundle` can be
    /// driven without touching the live tree.
    fn fixture(tag: &str, status: &str, report_body: &str) -> std::path::PathBuf {
        let dir = root(tag);
        std::fs::write(
            dir.join(crate::gates::MATRIX_FILE),
            "Gate ID,Priority,Area,Acceptance criterion,Test method,Trigger,Owner role,Status,Evidence required\n\
             SDK-004,P1,Developer experience,eghil new and eghil up produce a passing test suite on a clean machine,Scripted end-to-end on a clean machine,Release candidate,Build plane owner,{status},Clean-machine install log\n"
                .replace("{status}", status),
        )
        .unwrap();
        std::fs::write(dir.join("conformance/clean-machine.md"), report_body).unwrap();
        dir
    }

    fn gates_of(dir: &Path) -> BTreeMap<String, crate::gates::GateDef> {
        crate::gates::parse_matrix(dir).expect("fixture matrix parses")
    }

    #[test]
    fn verdict_reads_both_report_shapes() {
        assert_eq!(verdict("intro\n\nResult: **PASS**\n"), Some("PASS"));
        assert_eq!(verdict("## Result: PASS\n"), Some("PASS"));
        assert_eq!(verdict("Result: **FAIL**\n"), Some("FAIL"));
        assert_eq!(verdict("Result: NOT-RUN (no service)\n"), Some("NOT-RUN"));
        assert_eq!(
            verdict("| Lane | Command | Log | Result |\n|---|---|---|---|\n"),
            None
        );
        assert_eq!(verdict("Results (2026-10-31): the lane ran\n"), None);
        assert_eq!(verdict("nothing here\n"), None);
    }

    #[test]
    fn an_unregistered_gate_id_is_refused() {
        let dir = fixture("unknown", "NOT RUN", "Result: **PASS**\n");
        let error = bundle(&dir, &gates_of(&dir), "NOPE-001", &ident(), "ts").unwrap_err();
        assert!(error.starts_with("GATE-BUNDLE-UNKNOWN-GATE"), "{error}");
    }

    #[test]
    fn a_declared_row_without_a_verdict_refuses() {
        let dir = fixture(
            "noverdict",
            "NOT RUN",
            "# Clean machine\n\nran it, looked fine\n",
        );
        let error = bundle(&dir, &gates_of(&dir), "SDK-004", &ident(), "ts").unwrap_err();
        assert!(error.starts_with("GATE-BUNDLE-NO-VERDICT"), "{error}");
    }

    #[test]
    fn a_red_lane_refuses() {
        let dir = fixture("red", "NOT RUN", "Result: **FAIL**\n");
        let error = bundle(&dir, &gates_of(&dir), "SDK-004", &ident(), "ts").unwrap_err();
        assert!(error.starts_with("GATE-BUNDLE-RED"), "{error}");
    }

    #[test]
    fn a_missing_report_refuses() {
        let dir = fixture("missing", "NOT RUN", "Result: **PASS**\n");
        std::fs::remove_file(dir.join("conformance/clean-machine.md")).unwrap();
        let error = bundle(&dir, &gates_of(&dir), "SDK-004", &ident(), "ts").unwrap_err();
        assert!(
            error.starts_with("GATE-BUNDLE-REPORT-UNREADABLE"),
            "{error}"
        );
    }

    #[test]
    fn a_row_absent_from_the_matrix_refuses() {
        let dir = fixture("undeclared", "NOT RUN", "Result: **PASS**\n");
        std::fs::write(dir.join(crate::gates::MATRIX_FILE), "Gate ID,Priority,Area,Acceptance criterion,Test method,Trigger,Owner role,Status,Evidence required\nSDK-005,P1,Documentation,x,y,Main,Docs owner,NOT RUN,z\n")
            .unwrap();
        let error = bundle(&dir, &gates_of(&dir), "SDK-004", &ident(), "ts").unwrap_err();
        assert!(error.starts_with("GATE-BUNDLE-UNDECLARED"), "{error}");
    }

    #[test]
    fn the_record_binds_report_bytes_definition_and_row_status() {
        let body = "Result: **PASS**\n";
        let dir = fixture("record", "ENFORCED", body);
        let record = bundle(
            &dir,
            &gates_of(&dir),
            "SDK-004",
            &ident(),
            "2026-10-31T00:00:00+00:00",
        )
        .expect("green lane bundles");
        assert_eq!(record["schema"], serde_json::json!("eghil-evidence/1"));
        assert_eq!(record["gate"], serde_json::json!("SDK-004"));
        assert_eq!(record["outcome"], serde_json::json!("PASS"));
        assert_eq!(record["row_status"], serde_json::json!("ENFORCED"));
        assert_eq!(
            record["report"],
            serde_json::json!("conformance/clean-machine.md")
        );
        assert_eq!(
            record["report_sha256"],
            serde_json::json!(eghil_deployment::sha256_hex(body.as_bytes()))
        );
        assert_eq!(record["git_commit"], serde_json::json!("0123456789abcdef"));
        let def = &gates_of(&dir)["SDK-004"];
        assert_eq!(record["gate_def_sha256"], serde_json::json!(def.digest()));
        assert_eq!(record["acceptance"], serde_json::json!(def.acceptance));
    }

    #[test]
    fn bundling_never_touches_the_register() {
        let dir = fixture("readonly", "NOT RUN", "Result: **PASS**\n");
        let before = std::fs::read_to_string(dir.join(crate::gates::MATRIX_FILE)).unwrap();
        let record = bundle(&dir, &gates_of(&dir), "SDK-004", &ident(), "ts").unwrap();
        assert_eq!(record["row_status"], serde_json::json!("NOT RUN"));
        assert_eq!(
            std::fs::read_to_string(dir.join(crate::gates::MATRIX_FILE)).unwrap(),
            before
        );
    }

    #[test]
    fn every_declared_row_is_a_gate_of_the_live_matrix() {
        let dir = crate::root_dir();
        let gates = gates_of(dir);
        for (gate, _) in GATE_REPORTS {
            assert!(
                gates.contains_key(gate),
                "{gate} is not a row of the register"
            );
        }
    }

    #[test]
    fn the_w23_reports_bind_and_the_w21_w22_notes_do_not() {
        let dir = crate::root_dir();
        let gates = gates_of(dir);
        let ident = crate::evidence::identity(dir);
        for (gate, report) in GATE_REPORTS {
            match bundle(dir, &gates, gate, &ident, "ts") {
                Ok(record) => {
                    assert_eq!(
                        record["report"],
                        serde_json::json!(report),
                        "{gate} bound the wrong report"
                    );
                }
                Err(reason) => {
                    assert!(
                        reason.starts_with("GATE-BUNDLE-NO-VERDICT"),
                        "{gate}: {reason}"
                    );
                }
            }
        }
    }
}
