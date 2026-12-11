//! W9 step 7: register consistency + the Gate-ID collision policy.
//!
//! `cargo xtask gates` is the machine gate that keeps the canonical namespace
//! honest: every Gate ID is unique (via [`crate::gates`]), well-formed
//! (`PREFIX-NNN`), and drawn from the declared prefix set, and every
//! `exceptions.toml` `gate` reference resolves to a registered gate — which is
//! what finally gives that field a consumer.
//!
//! It also holds ADR 0023's namespace boundary. Three identifier namespaces share
//! this tree — acceptance **gates**, audit **findings** (`MNC-###`, `DG-###`), and
//! analyzer **diagnostics** (`DEP-001`, `AUTH-011`, …) — and `PREFIX-NNN` is the
//! gate namespace's shape. `dev_01..dev_07` is structurally safe: the grammar
//! cannot match snake_case. The codes that *did* collide were re-pointed in W10 —
//! `SEC-001`/`SEC-002` (RLS) to the live findings that describe them, and the
//! spec's `ARCH-001` diagnostic to `DEP-001`. What the gate now refuses is the
//! *re-collision*: a diagnostic family re-registered under a live gate prefix, or
//! a finding namespace added to [`PREFIXES`]. `conformance/README.md` keeps the
//! historical collision recorded, and a test here refuses that record's removal.

use std::path::Path;
use std::process::ExitCode;

/// The canonical namespace: every prefix a Gate ID may use. Adding a row with a
/// new prefix means adding it here *and* to `conformance/README.md`'s namespace
/// table in the same change — the gate refuses silence.
const PREFIXES: &[&str] = &[
    "ARCH", "AUTO", "DATA", "DEV", "EXT", "GEN", "GOV", "HOST", "HTTP", "OBS", "OPS", "PERF",
    "PLAN", "REL", "RES", "RUN", "SDK", "SEC", "TEN",
];

/// The analyzer's diagnostic families, per
/// `docs/rust/11-FOUNDATION-MASTER-SPEC.md` §14 (ADR 0023 decision 3). These must
/// stay disjoint from [`PREFIXES`]: `ARCH-001` naming both a gate and a diagnostic
/// is how a pool guard starts reading as the closure of the build-isolation gate.
/// `MIG`/`MOD`/`CONC`/`SCOPE`/`DELTA`/`AUTH` are already outside the set; `DEP`
/// replaced the old `ARCH` diagnostic for exactly this reason.
const DIAGNOSTICS: &[&str] = &["AUTH", "CONC", "DEP", "DELTA", "MOD", "MIG", "SCOPE"];

/// The spec whose `kelson check` sample output defines the diagnostic namespace.
const DIAGNOSTIC_SPEC: &str = "docs/rust/11-FOUNDATION-MASTER-SPEC.md";

/// `PREFIX-NNN`: 2-6 ASCII uppercase letters, a single hyphen, exactly three
/// digits. This is the whole grammar; it cannot match the legacy `dev_01`
/// snake_case codes, so the two namespaces are structurally disjoint.
fn well_formed_gate_id(id: &str) -> bool {
    let Some((prefix, digits)) = id.split_once('-') else {
        return false;
    };
    (2..=6).contains(&prefix.len())
        && prefix.bytes().all(|b| b.is_ascii_uppercase())
        && digits.len() == 3
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Maximal `[A-Za-z0-9-]` runs in a line that are exactly one gate ID. Working on
/// maximal runs is what keeps `KSAE-ARCH-002` out of the result: the run is the
/// whole hyphenated spec ID, which is not a gate ID, rather than the `ARCH-002`
/// inside it.
fn gate_shaped_tokens(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    for run in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        if well_formed_gate_id(run) {
            found.push(run.to_string());
        }
    }
    found
}

/// ADR 0023 decision 5: the diagnostic namespace is published in this spec's
/// **code blocks** (the `kelson check` sample output), so that is where the
/// boundary is policed. Prose is left alone — a paragraph that legitimately cites
/// a gate ID is the point of having the register, not a collision.
fn diagnostic_tokens(text: &str) -> Vec<String> {
    let mut inside = false;
    let mut found = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            inside = !inside;
            continue;
        }
        if inside {
            found.extend(gate_shaped_tokens(line));
        }
    }
    found
}

/// ADR 0023 decision 5: neither the analyzer's families nor the spec's published
/// diagnostics may wear a declared gate prefix. A missing spec is not an error —
/// fixture trees carry none, and the matrix's own presence belongs to the parser.
fn diagnostic_namespace_collisions(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for family in DIAGNOSTICS {
        if PREFIXES.contains(family) {
            violations.push(format!(
                "diagnostic family {family:?} is also a declared gate prefix (ADR 0023 decision 3)"
            ));
        }
    }
    let Ok(text) = std::fs::read_to_string(root.join(DIAGNOSTIC_SPEC)) else {
        return violations;
    };
    for token in diagnostic_tokens(&text) {
        let prefix = token.split('-').next().unwrap_or("");
        if PREFIXES.contains(&prefix) {
            violations.push(format!(
                "{DIAGNOSTIC_SPEC}: {token} prints a declared gate prefix as an analyzer diagnostic; the namespaces must stay disjoint (ADR 0023)"
            ));
        }
    }
    violations
}

/// Every ID-hygiene violation in the register + its exception cross-references.
pub fn check(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();

    // Structural integrity (column count, empty id, duplicate id) lives in the
    // shared parser; its errors are surfaced verbatim.
    let gates = match crate::gates::parse_matrix(root) {
        Ok(gates) => gates,
        Err(errors) => {
            violations.extend(errors);
            std::collections::BTreeMap::new()
        }
    };

    // Per-line ID shape and prefix membership, with line numbers for the log.
    if let Ok(text) = std::fs::read_to_string(root.join(crate::gates::MATRIX_FILE)) {
        for (offset, line) in text.lines().enumerate().skip(1) {
            if line.trim().is_empty() {
                continue;
            }
            let id = line.split(',').next().unwrap_or("").trim();
            if id.is_empty() {
                continue; // already reported by the parser as an empty ID
            }
            if !well_formed_gate_id(id) {
                violations.push(format!(
                    "{}:{}: Gate ID {id:?} is not `PREFIX-NNN` (2-6 uppercase letters, hyphen, three digits)",
                    crate::gates::MATRIX_FILE,
                    offset + 1
                ));
                continue;
            }
            let prefix = id.split('-').next().unwrap_or("");
            if !PREFIXES.contains(&prefix) {
                violations.push(format!(
                    "{}:{}: Gate ID {id:?} uses the undeclared prefix {prefix:?} (add it to the namespace set + README together)",
                    crate::gates::MATRIX_FILE,
                    offset + 1
                ));
            }
        }
    }

    // The `gate` field on an exception must name a real gate. An absent or
    // unparsable matrix has already been reported above; only cross-check when
    // we actually hold a register, so a missing file is not double-counted.
    if !gates.is_empty() {
        for (class, exc) in crate::exceptions::load(root) {
            if let Some(gate) = &exc.gate {
                if !gates.contains_key(gate) {
                    violations.push(format!(
                        "{}: exception for class {class:?} names gate {gate:?} that is not in the acceptance matrix",
                        crate::exceptions::EXCEPTIONS_FILE
                    ));
                }
            }
        }
    }

    violations.extend(diagnostic_namespace_collisions(root));

    match eghil_analyzer::act_authority::check(root) {
        Ok(report) => {
            for v in report.violations {
                violations.push(format!("{}:{}: [{}] {}", v.path, v.line, v.rule, v.detail));
            }
        }
        Err(err) => violations.push(format!("act-authority: {err}")),
    }

    violations
}

pub fn run(root: &Path) -> ExitCode {
    let violations = check(root);
    let gates_res = crate::gates::parse_matrix(root);
    let count = gates_res.as_ref().map(|g| g.len()).unwrap_or(0);
    for violation in &violations {
        println!("gates [!!] {violation}");
    }
    if let Ok(ref gates) = gates_res {
        let mut status_tallies: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for gate in gates.values() {
            *status_tallies.entry(gate.status.clone()).or_insert(0) += 1;
        }
        let tally_str = status_tallies
            .iter()
            .map(|(s, n)| format!("{n} {s}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!("gates: status tally: {tally_str}");
    }
    if violations.is_empty() {
        println!("gates: {count} gate(s) unique, well-formed, prefixes declared; exception gates resolve; diagnostic namespace disjoint");
        ExitCode::SUCCESS
    } else {
        println!(
            "gates: {} violation(s) over {count} gate(s)",
            violations.len()
        );
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const HEADER: &str =
        "Gate ID,Priority,Area,Acceptance criterion,Test method,Trigger,Owner role,Status,Evidence required";

    fn fixture(tag: &str, matrix_rows: &[&str], exceptions: Option<&str>) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("keel-matrix-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let conformance = dir.join("conformance");
        std::fs::create_dir_all(&conformance).unwrap();
        let mut body = String::from(HEADER);
        body.push('\n');
        for row in matrix_rows {
            body.push_str(row);
            body.push('\n');
        }
        std::fs::write(conformance.join("acceptance-matrix.csv"), body).unwrap();
        if let Some(exc) = exceptions {
            let mut f = std::fs::File::create(conformance.join("exceptions.toml")).unwrap();
            f.write_all(exc.as_bytes()).unwrap();
        }
        dir
    }

    fn row(id: &str) -> String {
        format!("{id},P0,Area,a,m,PR,Owner,NOT RUN,e")
    }

    #[test]
    fn accepts_the_shipped_register() {
        let violations = check(crate::root_dir());
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }

    #[test]
    fn refuses_unknown_prefix_and_malformed_ids() {
        let dir = fixture(
            "shape",
            &[
                &row("SEC-001"),
                &row("ZZZ-001"),
                &row("sec-002"),
                &row("SEC-1"),
            ],
            None,
        );
        let v = check(&dir);
        assert!(v.iter().any(|x| x.contains("undeclared prefix")), "{v:?}");
        assert!(v.iter().any(|x| x.contains("not `PREFIX-NNN`")), "{v:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exception_gate_must_resolve() {
        let dir = fixture(
            "exc",
            &[&row("DATA-001")],
            Some("[[exception]]\nclass = \"persistence\"\ngate = \"GHOST-999\"\nowner = \"x\"\nexpires = \"2099-01-01\"\n"),
        );
        let v = check(&dir);
        assert!(
            v.iter()
                .any(|x| x.contains("GHOST-999") && x.contains("not in the acceptance matrix")),
            "{v:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_001_resolves_in_the_shipped_tree() {
        // The shipped exception uses gate DATA-001; it must not raise.
        let exc = crate::exceptions::load(crate::root_dir());
        let persistence = exc
            .get("persistence")
            .expect("shipped exception covers persistence");
        assert_eq!(persistence.gate.as_deref(), Some("DATA-001"));
    }

    #[test]
    fn legacy_snake_scheme_can_never_enter_the_matrix() {
        // dev_01..dev_07 are Rust test-function names proving gates
        // DEV-001..DEV-007 (`fn dev_01_a_config_edit_advances_one_generation_…`),
        // not a rival code scheme. What the grammar guarantees is that a snake_case
        // proof can never be *parsed* as a Gate ID.
        for legacy in ["dev_01", "dev_07", "DEV-1", "DEV01", "DEV-ABCD"] {
            assert!(
                !well_formed_gate_id(legacy),
                "{legacy} must not be a well-formed canonical gate id"
            );
        }
        assert!(well_formed_gate_id("DEV-001"));
    }

    fn with_spec(dir: std::path::PathBuf, spec: &str) -> std::path::PathBuf {
        let docs = dir.join("docs/rust");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("11-FOUNDATION-MASTER-SPEC.md"), spec).unwrap();
        dir
    }

    #[test]
    fn refuses_a_diagnostic_wearing_a_gate_prefix() {
        // ADR 0023: the old ARCH-001 diagnostic. Re-registering one under a live
        // gate prefix must fail the gate rather than re-collide silently.
        let dir = with_spec(
            fixture("diag", &[&row("ARCH-001")], None),
            "```text\nARCH-001 controller directly accesses persistence\n```\n",
        );
        let v = check(&dir);
        assert!(
            v.iter()
                .any(|x| x.contains("ARCH-001") && x.contains("ADR 0023")),
            "{v:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_diagnostic_scan_ignores_prose_and_longer_ids() {
        // A gate ID in prose is the point of the register; a spec ID that merely
        // contains one is not a diagnostic either. Neither may raise.
        let dir = with_spec(
            fixture("diagprose", &[&row("ARCH-001")], None),
            "See DATA-001 for the acceptance row.\n\
             KSAE-ARCH-002 governs the layout.\n\
             ```text\nDEP-001 controller directly accesses persistence\n```\n",
        );
        assert_eq!(check(&dir), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diagnostic_families_and_gate_prefixes_are_disjoint() {
        for family in DIAGNOSTICS {
            assert!(
                !PREFIXES.contains(family),
                "diagnostic family {family} collides with a gate prefix"
            );
        }
        // The shipped spec publishes no gate-shaped token in a code block at all.
        let text = std::fs::read_to_string(crate::root_dir().join(DIAGNOSTIC_SPEC)).unwrap();
        for token in diagnostic_tokens(&text) {
            let prefix = token.split('-').next().unwrap_or("");
            assert!(!PREFIXES.contains(&prefix), "{token} wears a gate prefix");
        }
        assert!(
            diagnostic_tokens(&text).iter().any(|t| t == "DEP-001"),
            "the renamed diagnostic must still be published"
        );
    }

    #[test]
    fn the_namespace_repoint_stays_recorded_in_the_readme() {
        // The W10 re-point is done; the *record* of it is what stops the next
        // reader treating SEC-001/ARCH-001 as unclaimed strings. Refuse a silent
        // edit away, and refuse deleting the still-open KEEL- dangling refs.
        let readme = std::fs::read_to_string(crate::root_dir().join("conformance/README.md"))
            .unwrap_or_default();
        assert!(
            readme.contains("SEC-001")
                && readme.contains("MNC-010")
                && readme.contains("DEP-001")
                && readme.contains("ADR 0023"),
            "conformance/README.md must record the namespace re-point: the old \
             SEC-/ARCH- collision, the finding it moved to, and the ADR that decided it"
        );
        assert!(
            readme.contains("KEEL-001"),
            "the dangling KEEL- codes must stay recorded as open, not deleted"
        );
    }
}
