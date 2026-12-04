//! P9a.3: `cargo xtask wasm-sync` and `packages.toml` set-equality / digest gate (`MNC-P9a-3`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::json;

const GUEST_PACKAGES: &[(&str, &str, &str)] = &[
    (
        "keel-module-marker",
        "keel_module_marker.wasm",
        "tooling/keel-module-marker/artifact/keel_module_marker.wasm",
    ),
    (
        "app-appointments",
        "keel_mod_appointments.wasm",
        "examples/app-appointments/artifact/kelson_mod_appointments.wasm",
    ),
    (
        "app-oauth2",
        "keel_mod_oauth2.wasm",
        "examples/app-oauth2/artifact/kelson_mod_oauth2.wasm",
    ),
    (
        "app-echo",
        "keel_mod_echo.wasm",
        "examples/app-echo/artifact/kelson_mod_echo.wasm",
    ),
    (
        "app-counter",
        "keel_mod_counter.wasm",
        "examples/app-counter/artifact/kelson_mod_counter.wasm",
    ),
    (
        "app-orders",
        "kelson_mod_orders.wasm",
        "examples/app-orders/artifact/kelson_mod_orders.wasm",
    ),
];

/// The guest packages are `[workspace].exclude` members, and `-p` in a single
/// `cargo build` cannot reach them. Build each with its own manifest instead.
/// Build one guest. The guests are `[workspace].exclude` members, so `-p` from
/// the root cannot reach them and `--manifest-path` refuses ("current package
/// believes it's in a workspace when it's not"): the guest inherits the root
/// manifest's workspace and then is not a member. `--target-dir` pins the output
/// to the root `target/` the copy step below reads.
fn build_guest(root: &Path, pkg: &str) -> Result<(), String> {
    let manifest = guest_manifest(root, pkg);
    let status = Command::new("cargo")
        .current_dir(root)
        .args([
            "build",
            "--release",
            "--target",
            "wasm32-wasip1",
            "--manifest-path",
        ])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(root.join("target"))
        .status()
        .map_err(|e| format!("failed to run cargo for {pkg}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo build for {pkg} failed with {status}"))
    }
}

fn guest_manifest(root: &Path, pkg: &str) -> std::path::PathBuf {
    let base = if pkg == "keel-module-marker" {
        root.join("tooling")
    } else {
        root.join("examples")
    };
    base.join(pkg).join("Cargo.toml")
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    if args.iter().any(|a| a == "--check") {
        match verify_set_equality(root) {
            Ok(indexed) => {
                println!(
                    "{}",
                    json!({
                        "status": "ok",
                        "wasm_entries": indexed.len(),
                        "paths": indexed,
                    })
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("wasm-sync --check: {e}");
                ExitCode::FAILURE
            }
        }
    } else {
        for (pkg, _, _) in GUEST_PACKAGES {
            if let Err(e) = build_guest(root, pkg) {
                eprintln!("wasm-sync: {e}");
                return ExitCode::FAILURE;
            }
        }
        for (_, bin_name, dst_rel) in GUEST_PACKAGES {
            let src = root
                .join("target")
                .join("wasm32-wasip1")
                .join("release")
                .join(bin_name);
            let dst = root.join(dst_rel);
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Err(e) = fs::copy(&src, &dst) {
                eprintln!(
                    "wasm-sync: failed to copy {} -> {}: {e}",
                    src.display(),
                    dst.display()
                );
                return ExitCode::FAILURE;
            }
        }
        match verify_set_equality(root) {
            Ok(indexed) => {
                println!(
                    "{}",
                    json!({ "status": "synced", "wasm_entries": indexed.len() })
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("wasm-sync: post-sync check failed: {e}");
                ExitCode::FAILURE
            }
        }
    }
}

/// Verifies exact set-equality between `[[wasm]]` paths in `packages.toml` and `.wasm` files under
/// `examples/*/artifact` and `tooling/*/artifact`.
pub fn verify_set_equality(root: &Path) -> Result<Vec<String>, String> {
    let packages_path = root.join("packages.toml");
    let raw = fs::read_to_string(&packages_path)
        .map_err(|e| format!("failed to read {}: {e}", packages_path.display()))?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| format!("failed to parse {}: {e}", packages_path.display()))?;
    let wasm_arr = parsed
        .get("wasm")
        .and_then(|w| w.as_array())
        .ok_or_else(|| "missing [[wasm]] entries in packages.toml".to_string())?;

    let mut indexed = BTreeSet::new();
    for entry in wasm_arr {
        let path = entry
            .get("path")
            .and_then(|p| p.as_str())
            .ok_or_else(|| "[[wasm]] entry missing `path`".to_string())?;
        let full = root.join(path);
        let meta = fs::metadata(&full)
            .map_err(|e| format!("indexed artifact missing at {}: {e}", full.display()))?;
        if meta.len() == 0 {
            return Err(format!("indexed artifact is empty: {}", full.display()));
        }
        indexed.insert(path.replace('\\', "/"));
    }

    let mut on_disk = BTreeSet::new();
    for parent in ["examples", "tooling"] {
        collect_artifact_wasms(root, &root.join(parent), &mut on_disk)?;
    }

    if indexed != on_disk {
        let missing_from_index: Vec<_> = on_disk.difference(&indexed).cloned().collect();
        let missing_from_disk: Vec<_> = indexed.difference(&on_disk).cloned().collect();
        return Err(format!(
            "set-equality mismatch between packages.toml [[wasm]] and artifact/*.wasm (unindexed: {missing_from_index:?}, missing on disk: {missing_from_disk:?})"
        ));
    }

    Ok(indexed.into_iter().collect())
}

fn collect_artifact_wasms(
    root: &Path,
    base: &Path,
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(base) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let artifact_dir: PathBuf = entry.path().join("artifact");
        if !artifact_dir.is_dir() {
            continue;
        }
        let files = fs::read_dir(&artifact_dir)
            .map_err(|e| format!("failed to read {}: {e}", artifact_dir.display()))?;
        for file in files.flatten() {
            let p = file.path();
            if p.extension().and_then(|e| e.to_str()) == Some("wasm") {
                let rel = p
                    .strip_prefix(root)
                    .map_err(|e| format!("strip_prefix failed: {e}"))?
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_toml_wasm_entries_match_disk_artifacts_set_equality() {
        let root = crate::root_dir();
        let indexed = verify_set_equality(root).expect("packages.toml must match disk artifacts");
        assert_eq!(indexed.len(), 6);
    }
}
