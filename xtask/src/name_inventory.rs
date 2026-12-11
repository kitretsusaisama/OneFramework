//! P2.3.1 — `cargo xtask name-inventory [--check|--write-baseline [path]]`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use eghil_analyzer::name_inventory::{run_name_inventory, AllowlistEntry, NameInventoryReport};

const DEFAULT_BASELINE: &str = "conformance/name-inventory.json";

fn load_allowlist(path: &Path) -> Result<Vec<AllowlistEntry>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let report: NameInventoryReport =
        serde_json::from_str(&raw).map_err(|e| format!("cannot parse {}: {e}", path.display()))?;
    Ok(report.allowlist)
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut write_baseline = false;
    let mut baseline_path: PathBuf = root.join(DEFAULT_BASELINE);

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--write-baseline" => {
                write_baseline = true;
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with("--") {
                        baseline_path = root.join(next);
                        i += 1;
                    }
                }
            }
            "--check" => {}
            other => {
                eprintln!("name-inventory: unknown flag {other:?}");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let allowlist = match load_allowlist(&baseline_path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("name-inventory: {e}");
            return ExitCode::FAILURE;
        }
    };

    let report = match run_name_inventory(root, allowlist) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("name-inventory: {e}");
            return ExitCode::FAILURE;
        }
    };

    if write_baseline {
        if let Some(parent) = baseline_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(&report) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&baseline_path, format!("{json}\n")) {
                    eprintln!("name-inventory: write failed: {e}");
                    return ExitCode::FAILURE;
                }
                println!(
                    "name-inventory: wrote {} (items={}, allowlisted={}, violations={})",
                    baseline_path.display(),
                    report.items_scanned,
                    report.allowlist.len(),
                    report.non_allowlisted_violations
                );
            }
            Err(e) => {
                eprintln!("name-inventory: serialize failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    for v in &report.violations {
        eprintln!("[{}] {}: {}", v.code, v.name, v.detail);
    }

    if report.non_allowlisted_violations > 0 {
        eprintln!(
            "name-inventory: FAILED ({} non-allowlisted violation(s))",
            report.non_allowlisted_violations
        );
        return ExitCode::FAILURE;
    }

    println!(
        "name-inventory: OK (facade_crates={}, items={}, allowlisted={}, violations=0)",
        report.facade_crates.len(),
        report.items_scanned,
        report.allowlist.len()
    );
    ExitCode::SUCCESS
}
