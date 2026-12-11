//! P2.3.1 — Hermetic public-surface name-collision inventory (`NAME-DUP-PUBLIC`,
//! `NAME-BAN`, `NAME-SHADOW-DEP`).
//!
//! Syn/proc-macro-free scan of `src/**/*.rs` for `pub (struct|enum|trait|fn|type|const) <ident>`
//! paired with `Cargo.toml` dependency reachability from the `eghil` facade.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Violation codes emitted by the name-collision inventory gate (P2.3.1).
pub const CODE_DUP_PUBLIC: &str = "NAME-DUP-PUBLIC";
pub const CODE_BAN: &str = "NAME-BAN";
pub const CODE_SHADOW_DEP: &str = "NAME-SHADOW-DEP";

/// Names banned from re-appearing anywhere in the workspace (ADR-0043 / P2).
pub const BANNED_NAMES: &[&str] = &["DeltaPlan"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Struct,
    Enum,
    Trait,
    Fn,
    Type,
    Const,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PublicItem {
    pub crate_name: String,
    pub kind: ItemKind,
    pub name: String,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameViolation {
    pub code: String,
    pub name: String,
    pub crates: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowlistEntry {
    pub name: String,
    pub crates: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameInventoryReport {
    pub schema: u32,
    pub facade_crates: Vec<String>,
    pub items_scanned: usize,
    pub allowlist: Vec<AllowlistEntry>,
    pub non_allowlisted_violations: usize,
    pub violations: Vec<NameViolation>,
}

#[derive(Debug, Clone)]
struct CrateMeta {
    name: String,
    dir: PathBuf,
    deps: BTreeSet<String>,
}

fn parse_workspace_members(root: &Path) -> Result<Vec<CrateMeta>, String> {
    let manifest_path = root.join("Cargo.toml");
    let raw = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("cannot read {}: {e}", manifest_path.display()))?;
    let val: toml::Value = raw
        .parse()
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let members = val
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
        .ok_or_else(|| "root Cargo.toml missing [workspace].members".to_string())?;

    let mut crates = Vec::new();
    for m in members {
        let Some(rel) = m.as_str() else { continue };
        let dir = root.join(rel);
        let crate_toml = dir.join("Cargo.toml");
        if !crate_toml.exists() {
            continue;
        }
        let craw = std::fs::read_to_string(&crate_toml)
            .map_err(|e| format!("cannot read {}: {e}", crate_toml.display()))?;
        let cval: toml::Value = craw
            .parse()
            .map_err(|e| format!("{}: {e}", crate_toml.display()))?;
        let Some(name) = cval
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .map(str::to_string)
        else {
            continue;
        };
        let mut deps = BTreeSet::new();
        if let Some(table) = cval.get("dependencies").and_then(|d| d.as_table()) {
            for dep_key in table.keys() {
                deps.insert(dep_key.clone());
            }
        }
        crates.push(CrateMeta { name, dir, deps });
    }
    Ok(crates)
}

fn facade_reachable(crates: &[CrateMeta]) -> BTreeSet<String> {
    let by_name: BTreeMap<&str, &CrateMeta> = crates.iter().map(|c| (c.name.as_str(), c)).collect();
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    if by_name.contains_key("eghil") {
        visited.insert("eghil".to_string());
        queue.push_back("eghil".to_string());
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(meta) = by_name.get(cur.as_str()) {
            for dep in &meta.deps {
                if by_name.contains_key(dep.as_str()) && visited.insert(dep.clone()) {
                    queue.push_back(dep.clone());
                }
            }
        }
    }
    visited
}

fn transitive_deps(crate_name: &str, by_name: &BTreeMap<&str, &CrateMeta>) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    if let Some(meta) = by_name.get(crate_name) {
        for dep in &meta.deps {
            if by_name.contains_key(dep.as_str()) && visited.insert(dep.clone()) {
                queue.push_back(dep.clone());
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(meta) = by_name.get(cur.as_str()) {
            for dep in &meta.deps {
                if by_name.contains_key(dep.as_str()) && visited.insert(dep.clone()) {
                    queue.push_back(dep.clone());
                }
            }
        }
    }
    visited
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

fn extract_ident(rest: &str) -> Option<&str> {
    let trimmed = rest.trim_start();
    let end = trimmed
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(trimmed.len());
    if end == 0 {
        None
    } else {
        Some(&trimmed[..end])
    }
}

fn scan_pub_items_in_file(root: &Path, crate_name: &str, path: &Path, out: &mut Vec<PublicItem>) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let mut in_cfg_test = false;
    let mut brace_depth: i32 = 0;
    let mut test_start_depth: i32 = 0;

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("#[cfg(test)]") {
            in_cfg_test = true;
            test_start_depth = brace_depth;
        }
        let opens = line.chars().filter(|&c| c == '{').count() as i32;
        let closes = line.chars().filter(|&c| c == '}').count() as i32;

        if !in_cfg_test && !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some(after_pub) = trimmed.strip_prefix("pub ") {
                let candidates = [
                    ("struct ", ItemKind::Struct),
                    ("enum ", ItemKind::Enum),
                    ("trait ", ItemKind::Trait),
                    ("fn ", ItemKind::Fn),
                    ("type ", ItemKind::Type),
                    ("const ", ItemKind::Const),
                    ("async fn ", ItemKind::Fn),
                ];
                for (kw, kind) in candidates {
                    if let Some(rest) = after_pub.strip_prefix(kw) {
                        if let Some(ident) = extract_ident(rest) {
                            out.push(PublicItem {
                                crate_name: crate_name.to_string(),
                                kind,
                                name: ident.to_string(),
                                file: rel.clone(),
                                line: idx + 1,
                            });
                        }
                        break;
                    }
                }
            }
        }

        brace_depth += opens - closes;
        if in_cfg_test && brace_depth <= test_start_depth && closes > 0 {
            in_cfg_test = false;
        }
    }
}

fn is_allowlisted(v: &NameViolation, allowlist: &[AllowlistEntry]) -> bool {
    allowlist.iter().any(|a| {
        a.name == v.name
            && v.crates
                .iter()
                .all(|c| a.crates.is_empty() || a.crates.contains(c))
    })
}

/// Run the public-surface name-collision inventory across `root`.
pub fn run_name_inventory(
    root: &Path,
    allowlist: Vec<AllowlistEntry>,
) -> Result<NameInventoryReport, String> {
    let crates = parse_workspace_members(root)?;
    let reachable = facade_reachable(&crates);
    let by_name: BTreeMap<&str, &CrateMeta> = crates.iter().map(|c| (c.name.as_str(), c)).collect();

    let mut items = Vec::new();
    for c in &crates {
        let src_dir = c.dir.join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);
        files.sort();
        for f in files {
            scan_pub_items_in_file(root, &c.name, &f, &mut items);
        }
    }

    let mut violations = Vec::new();

    // 1. NAME-BAN: banned identifiers defined anywhere.
    for item in &items {
        if BANNED_NAMES.contains(&item.name.as_str()) {
            violations.push(NameViolation {
                code: CODE_BAN.to_string(),
                name: item.name.clone(),
                crates: vec![item.crate_name.clone()],
                detail: format!("banned identifier defined at {}:{}", item.file, item.line),
            });
        }
    }

    // 2. NAME-SHADOW-DEP: crate defines a type/trait/alias that shadows a dependency's public type/trait/alias.
    let mut type_defs_by_crate: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for item in &items {
        if item.kind != ItemKind::Fn && item.kind != ItemKind::Const {
            type_defs_by_crate
                .entry(item.crate_name.as_str())
                .or_default()
                .insert(item.name.as_str());
        }
    }
    for (crate_name, defined) in &type_defs_by_crate {
        let deps = transitive_deps(crate_name, &by_name);
        for name in defined {
            for dep in &deps {
                if let Some(dep_defs) = type_defs_by_crate.get(dep.as_str()) {
                    if dep_defs.contains(name) {
                        violations.push(NameViolation {
                            code: CODE_SHADOW_DEP.to_string(),
                            name: (*name).to_string(),
                            crates: vec![(*crate_name).to_string(), dep.clone()],
                            detail: format!(
                                "{crate_name} defines `{name}` while depending on {dep} which also defines `{name}`"
                            ),
                        });
                    }
                }
            }
        }
    }

    // 3. NAME-DUP-PUBLIC: same public type/trait/alias defined by >= 2 facade-reachable crates.
    let mut by_type_name: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for item in &items {
        if item.kind == ItemKind::Fn || item.kind == ItemKind::Const {
            continue;
        }
        if reachable.is_empty() || reachable.contains(&item.crate_name) {
            by_type_name
                .entry(item.name.as_str())
                .or_default()
                .insert(item.crate_name.clone());
        }
    }
    for (name, owners) in by_type_name {
        if owners.len() > 1 {
            let crates_vec: Vec<String> = owners.into_iter().collect();
            let v = NameViolation {
                code: CODE_DUP_PUBLIC.to_string(),
                name: name.to_string(),
                crates: crates_vec.clone(),
                detail: format!(
                    "`{name}` is publicly defined in {} facade-reachable crates: {}",
                    crates_vec.len(),
                    crates_vec.join(", ")
                ),
            };
            if !is_allowlisted(&v, &allowlist) {
                violations.push(v);
            }
        }
    }

    let non_allowlisted = violations.len();
    Ok(NameInventoryReport {
        schema: 1,
        facade_crates: reachable.into_iter().collect(),
        items_scanned: items.len(),
        allowlist,
        non_allowlisted_violations: non_allowlisted,
        violations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("eghil_name_inv_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_crate(root: &Path, rel: &str, name: &str, deps: &[&str], lib_rs: &str) {
        let cdir = root.join(rel);
        std::fs::create_dir_all(cdir.join("src")).unwrap();
        let dep_lines: String = deps
            .iter()
            .map(|d| format!("{d} = {{ path = \"../{d}\" }}\n"))
            .collect();
        std::fs::write(
            cdir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{dep_lines}"
            ),
        )
        .unwrap();
        std::fs::write(cdir.join("src/lib.rs"), lib_rs).unwrap();
    }

    #[test]
    fn t2_6_duplicate_public_type_triggers_name_dup_public() {
        let root = temp_workspace("t2_6");
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\", \"eghil\"]\n",
        )
        .unwrap();
        write_crate(&root, "a", "a", &[], "pub struct PolicyEngine;\n");
        write_crate(&root, "b", "b", &[], "pub struct PolicyEngine;\n");
        write_crate(&root, "eghil", "eghil", &["a", "b"], "");

        let report = run_name_inventory(&root, vec![]).unwrap();
        assert!(report
            .violations
            .iter()
            .any(|v| v.code == CODE_DUP_PUBLIC && v.name == "PolicyEngine"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn t2_7_allowlist_roundtrip_suppresses_known_entry() {
        let root = temp_workspace("t2_7");
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\", \"eghil\"]\n",
        )
        .unwrap();
        write_crate(&root, "a", "a", &[], "pub struct SharedName;\n");
        write_crate(&root, "b", "b", &[], "pub struct SharedName;\n");
        write_crate(&root, "eghil", "eghil", &["a", "b"], "");

        let allow = vec![AllowlistEntry {
            name: "SharedName".to_string(),
            crates: vec!["a".to_string(), "b".to_string()],
            reason: "fixture test".to_string(),
        }];
        let json = serde_json::to_string(&allow).unwrap();
        let back: Vec<AllowlistEntry> = serde_json::from_str(&json).unwrap();
        let report = run_name_inventory(&root, back).unwrap();
        assert_eq!(report.non_allowlisted_violations, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn t2_8_shadow_dep_triggers_name_shadow_dep() {
        let root = temp_workspace("t2_8");
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\", \"eghil\"]\n",
        )
        .unwrap();
        write_crate(&root, "a", "a", &[], "pub struct Secret(Vec<u8>);\n");
        write_crate(&root, "b", "b", &["a"], "pub struct Secret(String);\n");
        write_crate(&root, "eghil", "eghil", &["b"], "");

        let report = run_name_inventory(&root, vec![]).unwrap();
        assert!(report
            .violations
            .iter()
            .any(|v| v.code == CODE_SHADOW_DEP && v.name == "Secret"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
