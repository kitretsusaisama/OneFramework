//! `cargo xtask graph-coverage` — build-graph reality & orphan crate auditor (CX-0.5).
//!
//! Enumerate every `Cargo.toml` on disk, classify each as:
//! - **in-graph**: part of the active workspace build closure (resolved in `Cargo.lock` or active workspace member).
//! - **excluded-by-design**: named under a category in `workspace.exclude`.
//! - **orphan**: reachable by neither — on disk, buildable by nobody.
//!
//! Two failure conditions, and ADR 0052 §1 added the second:
//! 1. an orphan is cited by any file under `conformance/`, `docs/`, `specs/`, `Xplanner.md`;
//! 2. any orphan exists at all. A crate nobody can compile may not stand as evidence,
//!    and silently not compiling it is not the same as deciding not to.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrateClassification {
    InGraph,
    ExcludedByDesign,
    Orphan,
}

#[derive(Debug, Clone)]
pub struct CrateInfo {
    pub name: String,
    pub rel_path: String,
    pub classification: CrateClassification,
}

pub fn collect_cargo_tomls(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            // Share the exclusion list with `collect_rs_files` so every gate
            // agrees on what is not source. Without `.claude` here, this gate
            // counted 162 "orphaned" packages that were really copies of the
            // repository inside agent worktrees.
            if crate::WALK_EXCLUDED_DIRS.contains(&name.as_str()) {
                continue;
            }
            collect_cargo_tomls(&path, root, out);
        } else if name == "Cargo.toml" && path != root.join("Cargo.toml") {
            out.push(path);
        }
    }
}

pub fn scan_workspace_crates(root: &Path) -> Result<Vec<CrateInfo>, String> {
    let root_toml_raw = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("cannot read root Cargo.toml: {e}"))?;
    let root_toml: toml::Value = root_toml_raw
        .parse()
        .map_err(|e| format!("root Cargo.toml parse error: {e}"))?;

    let members: BTreeSet<String> = root_toml
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim_matches('/').replace('\\', "/")))
                .collect()
        })
        .unwrap_or_default();

    let excludes: BTreeSet<String> = root_toml
        .get("workspace")
        .and_then(|w| w.get("exclude"))
        .and_then(|e| e.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim_matches('/').replace('\\', "/")))
                .collect()
        })
        .unwrap_or_default();

    // Read Cargo.lock local packages (packages with no external source)
    let mut lock_local_packages: BTreeSet<String> = BTreeSet::new();
    if let Ok(lock_raw) = std::fs::read_to_string(root.join("Cargo.lock")) {
        if let Ok(lock_val) = lock_raw.parse::<toml::Value>() {
            if let Some(packages) = lock_val.get("package").and_then(|p| p.as_array()) {
                for pkg in packages {
                    if pkg.get("source").is_none() {
                        if let Some(name) = pkg.get("name").and_then(|n| n.as_str()) {
                            lock_local_packages.insert(name.to_string());
                        }
                    }
                }
            }
        }
    }

    let mut toml_paths = Vec::new();
    collect_cargo_tomls(root, root, &mut toml_paths);
    toml_paths.sort();

    let mut result = Vec::new();

    for path in toml_paths {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = raw.parse::<toml::Value>() else {
            continue;
        };

        let Some(name) = val
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
        else {
            continue;
        };

        let parent_dir = path.parent().unwrap_or(&path);
        let rel_path = parent_dir
            .strip_prefix(root)
            .unwrap_or(parent_dir)
            .to_string_lossy()
            .replace('\\', "/");

        // ADR 0052 §1: the only thing that forgives a crate leaving the graph is a
        // declaration in `workspace.exclude`. This used to carry a hardcoded list of
        // prefixes (`conformance/fixtures`, `tooling/eghil-templates`, four stale
        // `examples/*` names) that forgave crates the root manifest said nothing
        // about - which is how 63 packages came to be on disk, citable, and built by
        // nobody. The categorised exclude list in Cargo.toml is now the single
        // record, so an undocumented placement is a finding instead of a default.
        let is_excluded_by_design = excludes
            .iter()
            .any(|ex| rel_path == *ex || rel_path.starts_with(&format!("{ex}/")));

        let is_in_graph = members.contains(&rel_path) || lock_local_packages.contains(name);

        let classification = if is_in_graph {
            CrateClassification::InGraph
        } else if is_excluded_by_design {
            CrateClassification::ExcludedByDesign
        } else {
            CrateClassification::Orphan
        };

        result.push(CrateInfo {
            name: name.to_string(),
            rel_path,
            classification,
        });
    }

    Ok(result)
}

fn collect_audit_markdowns(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(name.as_str(), "target" | ".git" | "node_modules") {
                continue;
            }
            collect_audit_markdowns(&path, root, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
}

pub fn run(root: &Path) -> ExitCode {
    let crates = match scan_workspace_crates(root) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("graph-coverage [ERROR]: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut in_graph_count = 0;
    let mut excluded_count = 0;
    let mut orphan_crates = Vec::new();

    for c in &crates {
        match c.classification {
            CrateClassification::InGraph => in_graph_count += 1,
            CrateClassification::ExcludedByDesign => excluded_count += 1,
            CrateClassification::Orphan => orphan_crates.push(c.clone()),
        }
    }

    println!(
        "graph-coverage: {} total crates on disk | {} in-graph | {} excluded-by-design | {} orphan(s)",
        crates.len(),
        in_graph_count,
        excluded_count,
        orphan_crates.len()
    );

    // ADR 0052 §1: an orphan is a build-graph lie, cited or not. It sits on disk,
    // Cargo refuses it ("current package believes it's in a workspace when it's
    // not"), no documented command can compile or test it, and its own gate here
    // used to call that "clean". Join the graph or declare it out under a category.
    let mut violations: Vec<String> = orphan_crates
        .iter()
        .map(|o| {
            format!(
                "{}: orphaned — neither a workspace member nor listed in `workspace.exclude`. \
                 Add it to `members` or to a categorised `exclude` entry (ADR 0052 §1)",
                o.rel_path
            )
        })
        .collect();
    if !violations.is_empty() {
        println!(
            "graph-coverage: limbo({}) — {} package(s) outside the graph by accident, not by decision",
            violations.len(),
            violations.len()
        );
    }

    // Collect audit target files: conformance/**, docs/**, specs/**, Xplanner.md
    let mut audit_files = Vec::new();
    collect_audit_markdowns(&root.join("conformance"), root, &mut audit_files);
    collect_audit_markdowns(&root.join("docs"), root, &mut audit_files);
    collect_audit_markdowns(&root.join("specs"), root, &mut audit_files);
    if root.join("Xplanner.md").exists() {
        audit_files.push(root.join("Xplanner.md"));
    }

    // `violations` already carries the limbo findings from ADR 0052 §1; the citation
    // sweep below appends to them rather than starting over.

    // Check if an orphan is cited as evidence in any ledger or matrix row
    // A citation is an explicit mention of the orphan's directory or manifest path
    // in an evidence/claim context (e.g. `platform/eghil-http` or `eghil-http/Cargo.toml`).
    for file in &audit_files {
        let rel_file = file
            .strip_prefix(root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");

        // Don't flag cx.md or root-tree-delta.md describing the defects themselves
        if rel_file == "cx.md"
            || rel_file.ends_with("root-tree-delta.md")
            || rel_file.ends_with("collapse-map.md")
        {
            continue;
        }

        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };

        for (idx, line) in text.lines().enumerate() {
            // Acknowledge explicit defect/orphan declarations: lines stating the crate is an orphan,
            // unwired, missing, or blocked are reporting reality, not citing an active build-graph authority.
            let line_lower = line.to_ascii_lowercase();
            if line_lower.contains("orphan")
                || line_lower.contains("unwired")
                || line_lower.contains("not in build graph")
                || line_lower.contains("blocked")
            {
                continue;
            }

            // Only inspect lines asserting evidence, status, or path claims
            if !(line.contains("evidence")
                || line.contains("PASS")
                || line.contains("COMPLETE")
                || line.contains("VERIFIED")
                || line.contains("ACCEPTED")
                || line.contains("Cargo.toml"))
            {
                continue;
            }

            for orphan in &orphan_crates {
                let path_needle = &orphan.rel_path;
                let manifest_needle = format!("{}/Cargo.toml", orphan.rel_path);

                if line.contains(&manifest_needle)
                    || (line.contains(path_needle)
                        && (line.contains("PASS")
                            || line.contains("COMPLETE")
                            || line.contains("ACCEPTED")))
                {
                    violations.push(format!(
                        "{}:{}: orphan crate `{}` ({}) is cited as evidence/authority (Rule: a crate not in the build graph may not be cited in ledgers)",
                        rel_file,
                        idx + 1,
                        orphan.name,
                        orphan.rel_path
                    ));
                }
            }
        }
    }

    if violations.is_empty() {
        println!(
            "graph-coverage: clean — every package is in the graph or categorised out, \
             and no orphan is cited in a governance ledger"
        );
        ExitCode::SUCCESS
    } else {
        for v in &violations {
            println!("graph-coverage [!!] {v}");
        }
        println!(
            "graph-coverage: {} finding(s) against graph canonicality (ADR 0052 §1) \
             and orphan citation (CX-0.5)",
            violations.len()
        );
        ExitCode::FAILURE
    }
}
