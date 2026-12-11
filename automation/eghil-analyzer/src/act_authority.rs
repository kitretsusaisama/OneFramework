//! `ACT-AUTHORITY` static gate (ADR 0047 / P3 §3.1.3).
//!
//! Enforces a single runtime activation authority in the workspace:
//! - Only `eghil-runtime-control` may call `SnapshotCell::publish(`.
//! - No duplicate `Snapshot`, `Candidate`, or `Retired` authority types
//!   outside `eghil-runtime-data-plane` and `eghil-runtime-control`.
//! - No independent `generation: AtomicU64` counters outside the runtime crates.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActViolation {
    pub path: String,
    pub line: usize,
    pub rule: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct ActAuthorityReport {
    pub scanned_files: usize,
    pub violations: Vec<ActViolation>,
}

const SCAN_ROOTS: &[&str] = &["platform", "adapters", "examples", "tooling", "framework"];

fn is_authority_crate(rel: &str) -> bool {
    rel.starts_with("platform/eghil-runtime-data-plane/")
        || rel.starts_with("platform/eghil-runtime-control/")
        || rel.starts_with("automation/eghil-analyzer/")
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

pub fn check(root: &Path) -> Result<ActAuthorityReport, String> {
    let mut files = Vec::new();
    for sub in SCAN_ROOTS {
        collect_rs_files(&root.join(sub), &mut files);
    }

    let mut report = ActAuthorityReport::default();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if is_authority_crate(&rel) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        report.scanned_files += 1;

        for (idx, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            if trimmed.contains("SnapshotCell::publish(")
                || trimmed.contains(".publish(Arc::new(RuntimeSnapshot")
            {
                report.violations.push(ActViolation {
                    path: rel.clone(),
                    line: idx + 1,
                    rule: "ACT-AUTHORITY-PUBLISH",
                    detail: "only eghil-runtime-control::Activator may publish to SnapshotCell"
                        .to_string(),
                });
            }
            for pat in [
                "pub struct Snapshot {",
                "pub struct Candidate {",
                "pub struct Retired {",
            ] {
                if trimmed.contains(pat) {
                    report.violations.push(ActViolation {
                        path: rel.clone(),
                        line: idx + 1,
                        rule: "ACT-AUTHORITY-DUP-TYPE",
                        detail: format!("duplicate activation type `{pat}` outside runtime crates"),
                    });
                }
            }
            if trimmed.contains("generation: AtomicU64") {
                report.violations.push(ActViolation {
                    path: rel.clone(),
                    line: idx + 1,
                    rule: "ACT-AUTHORITY-COUNTER",
                    detail: "independent `generation: AtomicU64` counter outside SnapshotCell"
                        .to_string(),
                });
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn act_authority_detects_duplicate_counter_and_type() {
        let dir = std::env::temp_dir().join("eghil-act-authority-test");
        let _ = fs::remove_dir_all(&dir);
        let sample = dir.join("examples/fake");
        fs::create_dir_all(&sample).unwrap();
        fs::write(
            sample.join("bad.rs"),
            "pub struct Snapshot {}\nstruct S { generation: AtomicU64 }\n",
        )
        .unwrap();

        let report = check(&dir).expect("check");
        assert_eq!(report.violations.len(), 2);
        assert_eq!(report.violations[0].rule, "ACT-AUTHORITY-DUP-TYPE");
        assert_eq!(report.violations[1].rule, "ACT-AUTHORITY-COUNTER");
        let _ = fs::remove_dir_all(&dir);
    }
}
