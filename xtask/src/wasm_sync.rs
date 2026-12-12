//! P9a.3: `cargo xtask wasm-sync` and `packages.toml` set-equality / digest gate (`MNC-P9a-3`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::json;

const GUEST_PACKAGES: &[(&str, &str, &str)] = &[
    (
        "eghil-module-marker",
        "eghil_module_marker.wasm",
        "tooling/eghil-module-marker/artifact/eghil_module_marker.wasm",
    ),
    (
        "app-appointments",
        "eghil_mod_appointments.wasm",
        "examples/app-appointments/artifact/eghil_mod_appointments.wasm",
    ),
    (
        "app-oauth2",
        "eghil_mod_oauth2.wasm",
        "examples/app-oauth2/artifact/eghil_mod_oauth2.wasm",
    ),
    (
        "app-echo",
        "eghil_mod_echo.wasm",
        "examples/app-echo/artifact/eghil_mod_echo.wasm",
    ),
    (
        "app-counter",
        "eghil_mod_counter.wasm",
        "examples/app-counter/artifact/eghil_mod_counter.wasm",
    ),
    (
        "app-orders",
        "eghil_mod_orders.wasm",
        "examples/app-orders/artifact/eghil_mod_orders.wasm",
    ),
];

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
        // Guest modules are `exclude`d from the platform workspace on purpose
        // (a module ships as an artifact the host loads, never as a library the
        // root closure links). `cargo build -p <name>` cannot name an excluded
        // package, so build each one through its own manifest, the way
        // `examples/app-orders/Cargo.toml` documents.
        for (pkg, bin_name, dst_rel) in GUEST_PACKAGES {
            let manifest = match guest_manifest(root, dst_rel) {
                Some(path) => path,
                None => {
                    eprintln!(
                        "wasm-sync: cannot locate the manifest for {pkg} ({dst_rel}); \
                         every [[wasm]] artifact must resolve to a crate under examples/ or tooling/"
                    );
                    return ExitCode::FAILURE;
                }
            };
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
                // Share the platform `target/`, so the guest reuses the already
                // compiled dependency artifacts instead of a nested rebuild.
                .args(["--target-dir"])
                .arg(root.join("target"))
                .status();
            match status {
                Ok(s) if s.success() => {}
                Ok(s) => {
                    eprintln!("wasm-sync: cargo build for {pkg} failed with {s}");
                    return ExitCode::FAILURE;
                }
                Err(e) => {
                    eprintln!("wasm-sync: failed to run cargo for {pkg}: {e}");
                    return ExitCode::FAILURE;
                }
            }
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

/// Locate the manifest that builds one guest artifact.
///
/// The artifact path (`examples/<crate>/artifact/<file>.wasm` or
/// `tooling/<crate>/artifact/...`) identifies the crate directory as the
/// grandparent of `artifact/`. Returning `None` means the [[wasm]] entry points
/// at a directory with no manifest, which is a real gap in the index rather than
/// something to skip.
fn guest_manifest(root: &Path, dst_rel: &str) -> Option<PathBuf> {
    let dst = root.join(dst_rel);
    let crate_dir = dst.parent()?.parent()?;
    let manifest = crate_dir.join("Cargo.toml");
    manifest.is_file().then_some(manifest)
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
    let mut stale: Vec<String> = Vec::new();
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
        // Freshness: set-equality alone cannot see an artifact that was rebuilt
        // for an older source. `3460110` rebuilt every guest, `4a74433` then
        // changed guest sources without re-running the sync, and the committed
        // bytes silently went stale -- a demo test dispatched through them and
        // failed with KSN_NO_EFFECT while the guest's own source-linked tests
        // passed. Compare the artifact against the newest source in its crate.
        let normalized = path.replace('\\', "/");
        if let Some(manifest) = guest_manifest(root, &normalized) {
            if let Some(crate_dir) = manifest.parent() {
                if let (Some(artifact_time), Some(newest_src)) =
                    (meta.modified().ok(), newest_source_mtime(crate_dir))
                {
                    if newest_src > artifact_time {
                        stale.push(format!(
                            "{normalized} is older than {} (re-run `cargo xtask wasm-sync`)",
                            crate_dir.display()
                        ));
                    }
                }
            }
        }
        indexed.insert(normalized);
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

    if !stale.is_empty() {
        return Err(format!(
            "stale guest artifact(s): {}",
            stale.join("; ")
        ));
    }

    Ok(indexed.into_iter().collect())
}

/// Newest modification time anywhere under `crate_dir/src`, or `None` when the
/// directory is absent or unreadable. Used only for the staleness comparison.
fn newest_source_mtime(crate_dir: &Path) -> Option<std::time::SystemTime> {
    let src = crate_dir.join("src");
    let mut newest: Option<std::time::SystemTime> = None;
    let mut stack = vec![src];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                if newest.is_none_or(|current| modified > current) {
                    newest = Some(modified);
                }
            }
        }
    }
    newest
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
