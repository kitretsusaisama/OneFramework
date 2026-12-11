//! W9 step 4: gate-definition versioning.
//!
//! `conformance/acceptance-matrix.csv` is the single source of truth for what a
//! gate *is* — its criterion, method, trigger and owner. Digesting each row
//! binds every evidence record and every enforced claim to the *exact* gate
//! definition that produced it: edit any cell and the digest moves, which
//! invalidates prior evidence the same way a stale key forces a cache miss in
//! `eghil_deployment::cache` ("the record no longer hashes to the key"). We
//! deliberately do not mint a second `.toml` copy of the definitions — two
//! sources of truth drift, and the CSV already carries the columns.

use std::collections::BTreeMap;
use std::path::Path;

pub const MATRIX_FILE: &str = "conformance/acceptance-matrix.csv";

/// Minimum canonical columns (9 baseline, or 11 with Owner-Task & Evidence-ID per P1.2.7).
const MIN_COLUMNS: usize = 9;

/// One gate row of the acceptance matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateDef {
    pub id: String,
    pub priority: String,
    pub area: String,
    pub acceptance: String,
    pub method: String,
    pub trigger: String,
    pub owner_role: String,
    pub status: String,
    pub evidence: String,
}

impl GateDef {
    /// The canonical field join the digest is taken over: every column in file
    /// order, joined by a unit separator that cannot appear in a CSV cell.
    fn canonical(&self) -> String {
        [
            self.id.as_str(),
            self.priority.as_str(),
            self.area.as_str(),
            self.acceptance.as_str(),
            self.method.as_str(),
            self.trigger.as_str(),
            self.owner_role.as_str(),
            self.status.as_str(),
            self.evidence.as_str(),
        ]
        .join("\u{1}")
    }

    /// SHA-256 of the definition; changes the instant any column changes.
    pub fn digest(&self) -> String {
        eghil_deployment::sha256_hex(self.canonical().as_bytes())
    }
}

/// Parse the matrix into `Gate ID -> GateDef`, or return every structural
/// violation (a row without nine columns, an empty Gate ID, a duplicate ID).
/// A malformed row is recorded and skipped, never panicked over, so one bad
/// line cannot hide the rest of the register from the reader.
pub fn parse_matrix(root: &Path) -> Result<BTreeMap<String, GateDef>, Vec<String>> {
    let mut violations = Vec::new();
    let text = match std::fs::read_to_string(root.join(MATRIX_FILE)) {
        Ok(text) => text,
        Err(error) => {
            return Err(vec![format!("{MATRIX_FILE}: cannot read: {error}")]);
        }
    };
    let mut lines = text.lines();
    match lines.next() {
        Some(header) if header.split(',').count() >= MIN_COLUMNS => {}
        Some(header) => violations.push(format!(
            "{MATRIX_FILE}:1: the header must have at least {MIN_COLUMNS} columns, found {}",
            header.split(',').count()
        )),
        None => violations.push(format!("{MATRIX_FILE}: the register is empty")),
    }
    let mut gates: BTreeMap<String, GateDef> = BTreeMap::new();
    for (offset, line) in lines.enumerate() {
        let lineno = offset + 2; // 1-based, after the header
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(',').map(|c| c.trim()).collect();
        if cols.len() < MIN_COLUMNS {
            violations.push(format!(
                "{MATRIX_FILE}:{lineno}: expected at least {MIN_COLUMNS} columns, found {}",
                cols.len()
            ));
            continue;
        }
        if cols[7] == "NOT RUN" && cols.len() >= 10 && cols[9].is_empty() {
            violations.push(format!(
                "{MATRIX_FILE}:{lineno}: NOT RUN gate {:?} must declare Owner-Task (P1.2.7)",
                cols[0]
            ));
            continue;
        }
        if cols[0].is_empty() {
            violations.push(format!("{MATRIX_FILE}:{lineno}: empty Gate ID"));
            continue;
        }
        if gates.contains_key(cols[0]) {
            violations.push(format!(
                "{MATRIX_FILE}:{lineno}: duplicate Gate ID {:?}",
                cols[0]
            ));
            continue;
        }
        gates.insert(
            cols[0].to_string(),
            GateDef {
                id: cols[0].to_string(),
                priority: cols[1].to_string(),
                area: cols[2].to_string(),
                acceptance: cols[3].to_string(),
                method: cols[4].to_string(),
                trigger: cols[5].to_string(),
                owner_role: cols[6].to_string(),
                status: cols[7].to_string(),
                evidence: cols[8].to_string(),
            },
        );
    }
    if violations.is_empty() {
        Ok(gates)
    } else {
        Err(violations)
    }
}

/// Convenience: the digest of one gate, or `None` when it is not registered.
pub fn gate_digest(gates: &BTreeMap<String, GateDef>, id: &str) -> Option<String> {
    gates.get(id).map(GateDef::digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str =
        "Gate ID,Priority,Area,Acceptance criterion,Test method,Trigger,Owner role,Status,Evidence required";

    fn fixture(tag: &str, rows: &[&str]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("eghil-gates-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(MATRIX_FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut body = String::from(HEADER);
        body.push('\n');
        for row in rows {
            body.push_str(row);
            body.push('\n');
        }
        std::fs::write(&path, body).unwrap();
        dir
    }

    fn row(id: &str) -> String {
        format!("{id},P0,Area,acceptance,method,PR,Owner role,NOT RUN,evidence")
    }

    #[test]
    fn parses_the_shipped_register_into_unique_gates() {
        let gates = crate::root_dir();
        let parsed = parse_matrix(gates).expect("the shipped matrix must parse clean");
        assert_eq!(parsed.len(), 69, "the register ships 53 + 16 = 69 gates");
        assert!(parsed.contains_key("DATA-001"));
        assert!(parsed.contains_key("SEC-003"));
    }

    #[test]
    fn the_digest_is_stable_and_flips_on_any_cell() {
        let dir = fixture("digest", &[&row("SEC-001")]);
        let one = parse_matrix(&dir).unwrap();
        let two = parse_matrix(&dir).unwrap();
        assert_eq!(
            one["SEC-001"].digest(),
            two["SEC-001"].digest(),
            "same bytes, same digest"
        );
        // Editing one cell of one gate flips only that gate's digest.
        let edited = "SEC-001,P0,Area,acceptance,method,PR,Owner role,PASS,evidence".to_string();
        let other = row("ARCH-001");
        let dir2 = fixture("flip", &[&edited, &other]);
        let g2 = parse_matrix(&dir2).unwrap();
        assert_ne!(
            one["SEC-001"].digest(),
            g2["SEC-001"].digest(),
            "a single cell change must move the digest"
        );
        assert_eq!(one["SEC-001"].digest().len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn a_malformed_row_is_a_violation_not_a_panic() {
        let short = "SEC-002,P0,Area,only four columns";
        let dir = fixture("short", &[short, &row("SEC-003")]);
        let violations = parse_matrix(&dir).unwrap_err();
        assert_eq!(violations.len(), 1, "one bad row is reported");
        assert!(violations[0].contains(":2:"), "the row number is named");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_and_empty_ids_are_refused() {
        let dir = fixture("dup", &[&row("SEC-001"), &row("SEC-001")]);
        let v = parse_matrix(&dir).unwrap_err();
        assert!(v.iter().any(|x| x.contains("duplicate Gate ID")));
        let _ = std::fs::remove_dir_all(&dir);

        let dir = fixture("empty", &[" ,P0,Area,a,m,PR,O,NOT RUN,e"]);
        let v = parse_matrix(&dir).unwrap_err();
        assert!(v.iter().any(|x| x.contains("empty Gate ID")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
