//! D18: generate `install-manifest.json` for a release.
//!
//! The release job has already built one archive per supported target; this
//! command hashes them, derives the capability notes from the fused package's
//! own `[package.metadata.kelson]` block, and fails closed on any mismatch
//! between the tag, the fused version and the build matrix.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use eghil_deployment::install::{
    generate_install_manifest, write_install_manifest, ExternalBudget, ManifestInputs,
    INSTALL_MANIFEST_FILE,
};

#[derive(Debug)]
struct FusedMeta {
    version: String,
    features: Vec<String>,
    capabilities: BTreeMap<String, Vec<String>>,
    external_budget: Option<ExternalBudget>,
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut version: Option<String> = None;
    let mut dist: Option<PathBuf> = None;
    let mut base_url: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut tag: Option<String> = None;
    let mut channel = "stable".to_string();
    let mut fused: Option<PathBuf> = None;
    let mut sbom: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let parsed = match flag {
            "--version" => take(args, &mut i, flag).map(|v| version = Some(v.clone())),
            "--dist" => take(args, &mut i, flag).map(|v| dist = Some(PathBuf::from(v))),
            "--base-url" => take(args, &mut i, flag).map(|v| base_url = Some(v.clone())),
            "--out" => take(args, &mut i, flag).map(|v| out = Some(PathBuf::from(v))),
            "--tag" => take(args, &mut i, flag).map(|v| tag = Some(v.clone())),
            "--channel" => take(args, &mut i, flag).map(|v| channel = v.clone()),
            "--fused" => take(args, &mut i, flag).map(|v| fused = Some(PathBuf::from(v))),
            "--sbom" => take(args, &mut i, flag).map(|v| sbom = Some(v.clone())),
            "--help" | "-h" => {
                println!("usage: cargo xtask dist-manifest --dist <dir> --base-url <url> [--version X.Y.Z] [--tag kelson/platform-vX.Y.Z] [--channel stable] [--out <file>] [--fused <Cargo.toml>] [--sbom <file>]");
                println!("  --sbom  file name (inside --dist) of the CycloneDX SBOM; its digest is derived from the bytes and recorded in the manifest");
                return ExitCode::SUCCESS;
            }
            other => Err(format!("unknown flag {other}")),
        };
        if let Err(e) = parsed {
            println!("dist-manifest [!!]: {e}");
            return ExitCode::FAILURE;
        }
        i += 1;
    }

    let Some(dist) = dist else {
        println!("dist-manifest [!!]: --dist <dir> is required (the downloaded build matrix)");
        return ExitCode::FAILURE;
    };
    let Some(base_url) = base_url else {
        println!("dist-manifest [!!]: --base-url <url> is required (the release download root)");
        return ExitCode::FAILURE;
    };
    let fused_path = fused.unwrap_or_else(|| root.join("target/fuse/kelson/Cargo.toml"));

    let meta = match read_fused(&fused_path) {
        Ok(meta) => meta,
        Err(e) => {
            println!("dist-manifest [!!]: {e}");
            println!("dist-manifest: run `cargo xtask fuse` (or pass --fused <Cargo.toml>)");
            return ExitCode::FAILURE;
        }
    };
    let version = match version {
        Some(v) if v != meta.version => {
            println!(
                "dist-manifest [!!]: --version {v} disagrees with the fused package version {}",
                meta.version
            );
            return ExitCode::FAILURE;
        }
        Some(v) => v,
        None => meta.version.clone(),
    };
    let tag = tag.unwrap_or_else(|| format!("kelson/platform-v{version}"));
    if !tag.ends_with(&version) {
        println!("dist-manifest [!!]: --tag {tag} does not end with version {version}");
        return ExitCode::FAILURE;
    }
    let out = out.unwrap_or_else(|| dist.join(INSTALL_MANIFEST_FILE));

    let inputs = ManifestInputs {
        version: version.clone(),
        tag: tag.clone(),
        channel,
        base_url,
        features: meta.features.clone(),
        capabilities: meta.capabilities.clone(),
        external_budget: meta.external_budget.clone(),
        sbom,
    };
    let manifest = match generate_install_manifest(&dist, &inputs) {
        Ok(m) => m,
        Err(e) => {
            println!("dist-manifest [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = write_install_manifest(&out, &manifest) {
        println!("dist-manifest [!!]: {e}");
        return ExitCode::FAILURE;
    }

    println!(
        "dist-manifest: {} assets for {version} (tag {tag}, channel {})",
        manifest.assets.len(),
        manifest.channel
    );
    for asset in &manifest.assets {
        println!(
            "dist-manifest:   {:<32} {:<7} {:>10} bytes  {}",
            asset.target,
            asset.kind.extension(),
            asset.size,
            &asset.sha256[..12]
        );
    }
    println!(
        "dist-manifest: capabilities: {}",
        if manifest.features.is_empty() {
            "none".to_string()
        } else {
            manifest.features.join(", ")
        }
    );
    println!("dist-manifest: wrote {}", out.display());
    println!(
        "XTASK-DIST: version={} tag={} assets={} out={}",
        manifest.version,
        manifest.tag,
        manifest.assets.len(),
        out.display()
    );
    ExitCode::SUCCESS
}

fn take<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a String, String> {
    *i += 1;
    args.get(*i).ok_or_else(|| format!("{flag} needs a value"))
}

fn read_fused(path: &Path) -> Result<FusedMeta, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("fused manifest {}: {e}", path.display()))?;
    let doc: toml::Value = toml::from_str(&raw)
        .map_err(|e| format!("fused manifest {} is not TOML: {e}", path.display()))?;
    let package = doc
        .get("package")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("fused manifest {} has no [package]", path.display()))?;
    let name = package
        .get("name")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| "fused manifest has no package name".to_string())?;
    if name != "kelson" {
        return Err(format!(
            "fused manifest names package {name:?}, expected \"kelson\""
        ));
    }
    let version = package
        .get("version")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| "fused manifest has no version".to_string())?
        .to_string();
    let features = doc
        .get("features")
        .and_then(toml::Value::as_table)
        .map(|t| {
            t.keys()
                .filter(|k| k.as_str() != "default")
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let metadata = package
        .get("metadata")
        .and_then(toml::Value::as_table)
        .and_then(|m| m.get("kelson"))
        .and_then(toml::Value::as_table)
        .ok_or_else(|| {
            "fused manifest has no [package.metadata.kelson] capability block".to_string()
        })?;
    let mut capabilities = BTreeMap::new();
    if let Some(table) = metadata.get("capabilities").and_then(toml::Value::as_table) {
        for (gate, deps) in table {
            let deps = deps
                .as_array()
                .ok_or_else(|| format!("capability {gate} must be an array"))?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| format!("capability {gate} has a non-string entry"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            capabilities.insert(gate.clone(), deps);
        }
    }
    let external_budget = match (
        metadata
            .get("external-used")
            .and_then(toml::Value::as_integer),
        metadata
            .get("external-budget")
            .and_then(toml::Value::as_integer),
    ) {
        (Some(used), Some(budget)) => Some(ExternalBudget {
            used: used as u64,
            budget: budget as u64,
        }),
        _ => None,
    };
    Ok(FusedMeta {
        version,
        features,
        capabilities,
        external_budget,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_deployment::install::{asset_file_name, SUPPORTED_TARGETS};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xtask-dist-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const FUSED: &str = r#"
[package]
name = "kelson"
version = "0.1.0"

[features]
default = ["web-core"]
web-core = []
mysql = ["dep:sqlx"]
ai = []

[package.metadata.kelson]
external-budget = 26
external-used = 25

[package.metadata.kelson.capabilities]
"wasm-component-model" = ["wasmtime"]
"caching-tenant-ports" = []
"#;

    #[test]
    fn reads_the_capability_model_the_fused_manifest_declares() {
        let dir = scratch("meta");
        let path = dir.join("Cargo.toml");
        std::fs::write(&path, FUSED).unwrap();
        let meta = read_fused(&path).unwrap();
        assert_eq!(meta.version, "0.1.0");
        assert_eq!(meta.features, ["ai", "mysql", "web-core"]);
        assert_eq!(
            meta.capabilities.get("wasm-component-model").unwrap(),
            &vec!["wasmtime".to_string()]
        );
        assert_eq!(
            meta.external_budget,
            Some(ExternalBudget {
                used: 25,
                budget: 26
            })
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_a_manifest_that_is_not_the_fused_package() {
        let dir = scratch("meta-bad");
        let path = dir.join("Cargo.toml");
        std::fs::write(
            &path,
            "[package]\nname = \"kelson-mysql\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let err = read_fused(&path).unwrap_err();
        assert!(err.contains("expected \"kelson\""), "{err}");
        std::fs::write(
            &path,
            "[package]\nname = \"kelson\"\nversion = \"0.1.0\"\n\n[features]\ndefault = []\n",
        )
        .unwrap();
        let err = read_fused(&path).unwrap_err();
        assert!(err.contains("metadata.kelson"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn end_to_end_generates_a_manifest_the_installers_can_read() {
        let dir = scratch("e2e");
        let dist = dir.join("dist");
        std::fs::create_dir_all(&dist).unwrap();
        for target in SUPPORTED_TARGETS {
            std::fs::write(
                dist.join(asset_file_name("9.9.9", target.triple, target.kind)),
                b"fixture archive",
            )
            .unwrap();
        }
        let fused = dir.join("Cargo.toml");
        std::fs::write(&fused, FUSED).unwrap();
        let out = dist.join(INSTALL_MANIFEST_FILE);

        let meta = read_fused(&fused).unwrap();
        let manifest = generate_install_manifest(
            &dist,
            &ManifestInputs {
                version: "9.9.9".into(),
                tag: "kelson/platform-v9.9.9".into(),
                channel: "stable".into(),
                base_url: "https://example.test/download".into(),
                features: meta.features,
                capabilities: meta.capabilities,
                external_budget: meta.external_budget,
                sbom: None,
            },
        )
        .unwrap();
        write_install_manifest(&out, &manifest).unwrap();
        let raw = std::fs::read_to_string(&out).unwrap();
        assert!(raw.contains("\"sbom\": null"));
        assert!(raw.contains("\"version\": \"9.9.9\""));
        assert_eq!(
            raw.lines()
                .filter(|l| l.trim_start().starts_with("{\"target\""))
                .count(),
            SUPPORTED_TARGETS.len()
        );
        assert!(raw.contains("\"external_budget\": {\"used\": 25, \"budget\": 26}"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
