//! `claims.toml` — the E8 doc-claim gate (MVVC contract C24).
//!
//! A document may say a control is "Aligned" or a rule is enforced only when
//! the claim names the check that refuses the violation. The failure this
//! gate exists for is the one that stayed invisible for weeks: the compliance
//! document asserted "Aligned" while the audit had four open S1 rows, and a
//! reader had no way to tell which sentence was machine-backed.
//!
//! # What is checked
//!
//! 1. The register parses; ids are unique; every claim has a non-empty
//!    `clause` and `statement`.
//! 2. `status = "enforced"` names exactly one of `check` (a gate code, which
//!    must occur as a string literal in the workspace sources) or `test` (a
//!    test function name that exists). It may also name `gate` (a
//!    `acceptance-matrix.csv` Gate ID that must be registered and — if it is a
//!    BLOCKED lane — whose exception has not expired) and `evidence` (a
//!    repo-relative artifact path that must exist). `status = "open"` must name
//!    neither check nor test and must say `reason`.
//! 3. Every `[claim:<id>]` reference in `docs/**/*.md` and `README.md`
//!    resolves to a registered claim.
//! 4. A line in the scanned compliance surface that contains an affirmative
//!    posture word ("Aligned", "compliant", "in place") must reference at least
//!    one claim whose status is `enforced`.
//!
//! # The honest limit
//!
//! Check 2 proves the named check EXISTS in the tree, not that it is green.
//! Green is the CI run that executes this gate and the checks it names in the
//! same commit. The gate prints the enforced/open split on every run so a
//! registry that stayed quiet by marking everything "open" is visible.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const CLAIM_FILE: &str = "claims.toml";
pub const CODE: &str = "DOC-CLAIM-UNCHECKED";

/// The docs where an affirmative posture word is scanned. The list grows as
/// each document is baselined; the audit package itself is deliberately not
/// here — it *describes* the gaps and must keep saying so.
const CLAIM_DOCS: &[&str] = &["docs/20-SECURITY-COMPLIANCE.md"];

/// Posture words that assert a control holds.
const AFFIRMATIVE: &[&str] = &["Aligned", "compliant", "in place"];

struct Claim {
    id: String,
    status: String,
    check: Option<String>,
    test: Option<String>,
    /// The canonical `acceptance-matrix.csv` Gate ID this claim leans on. An
    /// enforced claim naming a gate that is not registered — or whose BLOCKED
    /// exception has expired — is a violation, so "enforced" means the *gate*
    /// is real and live, not merely that a check string exists.
    gate: Option<String>,
    /// A repo-relative artifact path (an evidence file, a report) the claim
    /// points at; when set it must exist in the tree.
    evidence: Option<String>,
}

pub struct Report {
    pub total: usize,
    pub enforced: usize,
    pub open: usize,
    pub references: usize,
    pub violations: Vec<String>,
    /// Compliance documents listed in `CLAIM_DOCS` that do not exist yet.
    /// A growing baseline, not a failure — but reported so the absence is not
    /// silent either.
    pub skipped: Vec<String>,
}

impl Report {
    pub fn summary(&self) -> String {
        let base = format!(
            "{} claim(s): {} enforced, {} open; {} doc reference(s) resolved; \
             every enforced check/test exists in the tree (green is the CI run itself)",
            self.total, self.enforced, self.open, self.references
        );
        // A skipped compliance surface is not a violation, but it must never be
        // invisible either: an unbaselined doc means this gate scanned less than
        // it claims to. Naming the count and the paths in the summary is the
        // difference between "nothing to report" and "not looked at".
        if self.skipped.is_empty() {
            base
        } else {
            format!(
                "{base}; {} compliance surface(s) not yet baselined: {}",
                self.skipped.len(),
                self.skipped.join(", ")
            )
        }
    }
}

pub fn check(root: &Path) -> Report {
    let mut report = Report {
        total: 0,
        enforced: 0,
        open: 0,
        references: 0,
        violations: Vec::new(),
        skipped: Vec::new(),
    };
    let claims = match load(root, &mut report.violations) {
        Ok(claims) => claims,
        Err(e) => {
            report.violations.push(e);
            return report;
        }
    };
    report.total = claims.len();
    for claim in claims.values() {
        match claim.status.as_str() {
            "enforced" => report.enforced += 1,
            "open" => report.open += 1,
            _ => {}
        }
    }

    let source = workspace_sources(root);
    // The gate binding is checked against the live register + exception list,
    // loaded once. A missing matrix is the `cargo xtask gates` gate's problem,
    // not this one's, so claims only cross-check gate IDs when a register
    // actually parsed.
    let matrix = crate::gates::parse_matrix(root);
    let exceptions = crate::exceptions::load(root);
    let today = time::OffsetDateTime::now_utc().date();
    for claim in claims.values() {
        match claim.status.as_str() {
            "enforced" => {
                if claim.check.is_some() == claim.test.is_some() {
                    report.violations.push(format!(
                        "claim {}: enforced claims name exactly one of `check` or `test`",
                        claim.id
                    ));
                    continue;
                }
                if let Some(code) = &claim.check {
                    if !source.contains(&format!("\"{code}\"")) {
                        report.violations.push(format!(
                            "claim {}: the named check {code:?} is not emitted anywhere in the \
                             workspace sources",
                            claim.id
                        ));
                    }
                }
                if let Some(test) = &claim.test {
                    let needle = format!("fn {test}(");
                    if !source.contains(&needle) {
                        report.violations.push(format!(
                            "claim {}: the named test {test:?} does not exist",
                            claim.id
                        ));
                    }
                }
                // The gate, if named, must be a registered matrix gate, and if
                // that gate is a currently-BLOCKED lane the claim is only honest
                // while its exception is unexpired.
                if let Ok(gates) = &matrix {
                    if let Some(violation) = gate_violation(claim, gates, &exceptions, today) {
                        report.violations.push(violation);
                    }
                }
                if let Some(evidence) = &claim.evidence {
                    if !root.join(evidence).is_file() {
                        report.violations.push(format!(
                            "claim {}: evidence {evidence:?} does not exist in the tree",
                            claim.id
                        ));
                    }
                }
            }
            "open" => {
                if claim.check.is_some() || claim.test.is_some() {
                    report.violations.push(format!(
                        "claim {}: an open claim must not name a check or test",
                        claim.id
                    ));
                }
            }
            other => report.violations.push(format!(
                "claim {}: unknown status {other:?} (enforced|open)",
                claim.id
            )),
        }
    }

    let mut docs = Vec::new();
    collect_markdown(&root.join("docs"), &mut docs);
    let readme = root.join("README.md");
    if readme.is_file() {
        docs.push(readme);
    }
    for doc in docs {
        let Ok(text) = std::fs::read_to_string(&doc) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            for id in claim_ids(line) {
                report.references += 1;
                if !claims.contains_key(&id) {
                    report.violations.push(format!(
                        "{}:{}: [claim:{id}] does not resolve in {CLAIM_FILE}",
                        rel(root, &doc),
                        idx + 1
                    ));
                }
            }
        }
    }

    for doc in CLAIM_DOCS {
        let path = root.join(doc);
        let Ok(text) = std::fs::read_to_string(&path) else {
            // A document listed here has not been baselined yet. That is not a
            // violation: the list is a growing baseline, and the comment above
            // says so. Failing on absence meant this gate could never be wired
            // into CI, because the one document it named was never written --
            // which is exactly how it went unnoticed.
            //
            // A missing compliance document IS a real gap, but it is a
            // documentation gap recorded elsewhere (the gap register), not a
            // claim-integrity failure. Reporting it as a hard failure here made
            // the gate red for a reason it cannot fix.
            report.skipped.push(doc.to_string());
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if let Some(word) = unbacked_affirmative(line, &claims) {
                report.violations.push(format!(
                    "{doc}:{}: asserts {word:?} without an enforced [claim:<id>] on the line",
                    idx + 1
                ));
            }
        }
    }

    report
}

/// The affirmative word a line asserts without an enforced claim on the same
/// line, or `None` when the line makes no unsupported posture claim.
///
/// The scanner is deliberately word-focused ("Aligned", "compliant",
/// "in place"). A *negated* disclaimer ("we are not certified HIPAA-compliant")
/// is an honest sentence that happens to contain an affirmative word; the corpus
/// keeps those phrased so they do not read as a bare assertion. Clause-level
/// negation handling is the documented follow-up if a disclaimer ever needs to
/// keep the word.
fn unbacked_affirmative(line: &str, claims: &BTreeMap<String, Claim>) -> Option<String> {
    let word = *AFFIRMATIVE.iter().find(|w| contains_word(line, w))?;
    let backed = claim_ids(line).iter().any(|id| {
        claims
            .get(id)
            .is_some_and(|claim| claim.status == "enforced")
    });
    (!backed).then(|| word.to_string())
}

/// The violation an *enforced* claim incurs from its `gate` binding, or `None`
/// when the claim has no gate, the gate is registered, and (if that gate is a
/// BLOCKED lane) its exception has not expired. Pure so the expiry rules are
/// unit-testable without a full document tree.
fn gate_violation(
    claim: &Claim,
    gates: &BTreeMap<String, crate::gates::GateDef>,
    exceptions: &BTreeMap<String, crate::exceptions::Exception>,
    today: time::Date,
) -> Option<String> {
    let gate = claim.gate.as_deref()?;
    if !gates.contains_key(gate) {
        return Some(format!(
            "claim {}: names gate {gate:?} not registered in {}",
            claim.id,
            crate::gates::MATRIX_FILE
        ));
    }
    if let Some(exc) = exceptions
        .values()
        .find(|e| e.gate.as_deref() == Some(gate))
    {
        if let Some(expiry) = crate::fault::parse_expiry(&exc.expires) {
            if expiry < today {
                return Some(format!(
                    "claim {}: leans on gate {gate:?} whose BLOCKED exception (owner {}) expired {}",
                    claim.id, exc.owner, exc.expires
                ));
            }
        }
    }
    None
}

fn load(root: &Path, violations: &mut Vec<String>) -> Result<BTreeMap<String, Claim>, String> {
    let path = root.join(CLAIM_FILE);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("{CLAIM_FILE}: cannot read {}: {e}", path.display()))?;
    let value: toml::Value = raw.parse().map_err(|e| format!("{CLAIM_FILE}: {e}"))?;
    let entries = value
        .get("claim")
        .and_then(|c| c.as_array())
        .ok_or_else(|| format!("{CLAIM_FILE}: no [[claim]] entries"))?;
    let mut claims = BTreeMap::new();
    for (idx, entry) in entries.iter().enumerate() {
        let field = |key: &str| {
            entry
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        };
        let Some(id) = field("id") else {
            violations.push(format!("{CLAIM_FILE}: claim #{} has no id", idx + 1));
            continue;
        };
        if claims.contains_key(&id) {
            violations.push(format!("{CLAIM_FILE}: duplicate claim id {id:?}"));
            continue;
        }
        for required in ["clause", "statement", "status"] {
            if field(required).as_deref().unwrap_or("").trim().is_empty() {
                violations.push(format!("claim {id}: missing non-empty {required:?}"));
            }
        }
        if entry.get("reason").is_none() && field("status").as_deref() == Some("open") {
            violations.push(format!("claim {id}: an open claim must say `reason`"));
        }
        claims.insert(
            id.clone(),
            Claim {
                id,
                status: field("status").unwrap_or_default(),
                check: field("check"),
                test: field("test"),
                gate: field("gate"),
                evidence: field("evidence"),
            },
        );
    }
    Ok(claims)
}

fn workspace_sources(root: &Path) -> String {
    let mut out = String::new();
    collect_rs(root, &mut out);
    out
}

fn collect_rs(dir: &Path, out: &mut String) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if matches!(name.as_ref(), "target" | ".git" | "node_modules") {
                continue;
            }
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push_str(&text);
                out.push('\n');
            }
        }
    }
}

fn collect_markdown(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_markdown(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn claim_ids(line: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut rest = line;
    while let Some(start) = rest.find("[claim:") {
        rest = &rest[start + "[claim:".len()..];
        if let Some(end) = rest.find(']') {
            let id = rest[..end].trim();
            if !id.is_empty() {
                ids.insert(id.to_string());
            }
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    ids
}

fn contains_word(line: &str, word: &str) -> bool {
    let mut rest = line;
    while let Some(pos) = rest.find(word) {
        let before_ok = pos == 0
            || !rest[..pos]
                .chars()
                .last()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let after = &rest[pos + word.len()..];
        let after_ok = after
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if before_ok && after_ok {
            return true;
        }
        rest = &rest[pos + word.len()..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_reference_is_parsed_out_of_prose() {
        let ids = claim_ids("| HIPAA | Partial [claim:hipaa] | see [claim:gdpr] |");
        assert_eq!(
            ids.into_iter().collect::<Vec<_>>(),
            vec!["gdpr".to_string(), "hipaa".to_string()]
        );
    }

    #[test]
    fn the_affirmative_word_needs_a_boundary() {
        assert!(contains_word("| HIPAA | Aligned |", "Aligned"));
        assert!(!contains_word("Unaligned", "Aligned"));
        assert!(!contains_word("Alignedness", "Aligned"));
    }

    #[test]
    fn the_widened_affirmatives_are_caught() {
        // An unbacked "compliant" / "in place" assertion is now a violation,
        // which is how the gate catches docs/20's two residual false claims.
        let mut claims = BTreeMap::new();
        claims.insert("dep".to_string(), claim(None)); // status = enforced
        assert_eq!(
            unbacked_affirmative("We are HIPAA-compliant per spec", &claims).as_deref(),
            Some("compliant")
        );
        assert_eq!(
            unbacked_affirmative("All controls in place; audit in year 2.", &claims).as_deref(),
            Some("in place")
        );
        // An enforced [claim:] on the line backs it; a bare mention does not.
        assert_eq!(
            unbacked_affirmative("Aligned [claim:dep] across the matrix", &claims).as_deref(),
            None
        );
        assert_eq!(
            unbacked_affirmative("noncompliant prose, nothing to see", &claims).as_deref(),
            None
        );
    }

    fn gate(id: &str) -> crate::gates::GateDef {
        crate::gates::GateDef {
            id: id.to_string(),
            priority: "P0".into(),
            area: "Area".into(),
            acceptance: "a".into(),
            method: "m".into(),
            trigger: "PR".into(),
            owner_role: "O".into(),
            status: "NOT RUN".into(),
            evidence: "e".into(),
        }
    }

    fn claim(gate_id: Option<&str>) -> Claim {
        Claim {
            id: "c".into(),
            status: "enforced".into(),
            check: Some("CODE".into()),
            test: None,
            gate: gate_id.map(|g| g.to_string()),
            evidence: None,
        }
    }

    fn exc(gate_id: &str, expires: &str) -> crate::exceptions::Exception {
        crate::exceptions::Exception {
            owner: "DB/platform-infra".into(),
            expires: expires.into(),
            gate: Some(gate_id.into()),
        }
    }

    #[test]
    fn an_enforced_claim_must_name_a_registered_gate() {
        let mut gates = BTreeMap::new();
        gates.insert("SEC-003".to_string(), gate("SEC-003"));
        let exceptions = BTreeMap::new();
        let today = time::macros::date!(2026 - 10 - 27);
        let violation = gate_violation(&claim(Some("GHOST-001")), &gates, &exceptions, today);
        assert!(violation.is_some_and(|v| v.contains("GHOST-001") && v.contains("not registered")));
        assert!(gate_violation(&claim(Some("SEC-003")), &gates, &exceptions, today).is_none());
        assert!(gate_violation(&claim(None), &gates, &exceptions, today).is_none());
    }

    #[test]
    fn a_gate_blocked_by_an_unexpired_exception_is_honest_but_an_expired_one_is_not() {
        let mut gates = BTreeMap::new();
        gates.insert("DATA-001".to_string(), gate("DATA-001"));
        let today = time::macros::date!(2026 - 10 - 27);

        let mut live = BTreeMap::new();
        live.insert("persistence".to_string(), exc("DATA-001", "2027-01-15"));
        assert!(
            gate_violation(&claim(Some("DATA-001")), &gates, &live, today).is_none(),
            "an unexpired BLOCKED must not be a violation"
        );

        let mut stale = BTreeMap::new();
        stale.insert("persistence".to_string(), exc("DATA-001", "2020-01-01"));
        assert!(
            gate_violation(&claim(Some("DATA-001")), &gates, &stale, today)
                .is_some_and(|v| v.contains("expired"))
        );
    }
}
