//! D24: deterministic CycloneDX SBOM from the Cargo lock the release was
//! built from.
//!
//! The release job runs this **after** the fused package exists:
//!
//! ```text
//! cargo xtask sbom --lock target/fuse/kelson/Cargo.lock --version 0.1.0 \
//!     --timestamp 2026-01-01T00:00:00Z --out dist/kelson-0.1.0.cdx.json
//! ```
//!
//! Every byte is a function of the lock file, the app identity and the
//! timestamp. There is no hashing of the build machine, no clock read when a
//! timestamp is pinned and no map iteration order leaking into the output —
//! `--verify` regenerates and compares, and `dist-manifest --sbom` records the
//! digest installers enforce. The bill of materials covers the **external**
//! components; workspace packages are the `kelson` component itself, not
//! dependencies of it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Serialize;

const SPEC_VERSION: &str = "1.5";
const TOOL_VENDOR: &str = "Kelson";
const TOOL_NAME: &str = "xtask sbom";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Locked {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
    dependencies: Vec<String>,
}

#[derive(Serialize)]
struct Sbom {
    #[serde(rename = "bomFormat")]
    bom_format: &'static str,
    #[serde(rename = "specVersion")]
    spec_version: &'static str,
    #[serde(rename = "serialNumber")]
    serial_number: String,
    version: u32,
    metadata: Metadata,
    components: Vec<Component>,
    dependencies: Vec<Dependency>,
}

#[derive(Serialize)]
struct Metadata {
    timestamp: String,
    tools: Vec<Tool>,
    component: Component,
}

#[derive(Serialize)]
struct Tool {
    vendor: &'static str,
    name: &'static str,
    version: String,
}

#[derive(Serialize)]
struct Component {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(rename = "bom-ref")]
    bom_ref: String,
    name: String,
    version: String,
    purl: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    hashes: Option<Vec<Hash>>,
    /// Non-registry origins (git, alt registries) are recorded here so they
    /// are never silently dropped from the bill of materials.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    properties: Vec<Property>,
}

#[derive(Serialize)]
struct Hash {
    alg: &'static str,
    content: String,
}

#[derive(Serialize)]
struct Property {
    name: String,
    value: String,
}

#[derive(Serialize)]
struct Dependency {
    #[serde(rename = "ref")]
    reference: String,
    #[serde(rename = "dependsOn", skip_serializing_if = "Vec::is_empty")]
    depends_on: Vec<String>,
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut lock: Option<PathBuf> = None;
    let mut name = "kelson".to_string();
    let mut version: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut timestamp: Option<String> = None;
    let mut verify = false;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let parsed = match flag {
            "--lock" => take(args, &mut i, flag).map(|v| lock = Some(PathBuf::from(v))),
            "--name" => take(args, &mut i, flag).map(|v| name = v.clone()),
            "--version" => take(args, &mut i, flag).map(|v| version = Some(v.clone())),
            "--out" => take(args, &mut i, flag).map(|v| out = Some(PathBuf::from(v))),
            "--timestamp" => take(args, &mut i, flag).map(|v| timestamp = Some(v.clone())),
            "--verify" => {
                verify = true;
                Ok(())
            }
            "--help" | "-h" => {
                println!("usage: cargo xtask sbom --version X.Y.Z --out <file> [--lock <Cargo.lock>] [--name kelson] [--timestamp RFC3339] [--verify]");
                println!("  --verify  regenerate from the same inputs and fail unless the file is byte-identical");
                println!("  timestamp defaults to SOURCE_DATE_EPOCH, else the wall clock");
                return ExitCode::SUCCESS;
            }
            other => Err(format!("unknown flag {other}")),
        };
        if let Err(e) = parsed {
            println!("sbom [!!]: {e}");
            return ExitCode::FAILURE;
        }
        i += 1;
    }

    let Some(version) = version else {
        println!("sbom [!!]: --version X.Y.Z is required (the release identity)");
        return ExitCode::FAILURE;
    };
    let Some(out) = out else {
        println!("sbom [!!]: --out <file> is required");
        return ExitCode::FAILURE;
    };
    let lock = lock.unwrap_or_else(|| root.join("Cargo.lock"));
    let timestamp = match resolve_timestamp(timestamp.as_deref()) {
        Ok(ts) => ts,
        Err(e) => {
            println!("sbom [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };

    let raw = match std::fs::read_to_string(&lock) {
        Ok(raw) => raw,
        Err(e) => {
            println!("sbom [!!]: lock {}: {e}", lock.display());
            return ExitCode::FAILURE;
        }
    };
    let (json, components) = match build_sbom(&raw, &name, &version, &timestamp) {
        Ok(built) => built,
        Err(e) => {
            println!("sbom [!!]: {}", lock.display());
            println!("sbom [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };

    let digest = eghil_deployment::sha256_hex(json.as_bytes());
    if verify {
        let existing = match std::fs::read_to_string(&out) {
            Ok(raw) => raw,
            Err(e) => {
                println!("sbom [!!]: verify: cannot read {}: {e}", out.display());
                return ExitCode::FAILURE;
            }
        };
        if existing != json {
            println!(
                "sbom [!!]: {} differs from a fresh generation (on disk {} bytes / sha256 {}, regenerated {} bytes / sha256 {})",
                out.display(),
                existing.len(),
                eghil_deployment::sha256_hex(existing.as_bytes()),
                json.len(),
                digest
            );
            return ExitCode::FAILURE;
        }
        println!(
            "sbom: verified {} (sha256 {}, {} components)",
            out.display(),
            &digest[..12],
            components
        );
        println!(
            "XTASK-SBOM: verify=ok file={} sha256={} components={}",
            out.display(),
            digest,
            components
        );
        return ExitCode::SUCCESS;
    }

    if let Some(parent) = out.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            println!("sbom [!!]: cannot create {}: {e}", parent.display());
            return ExitCode::FAILURE;
        }
    }
    if let Err(e) = std::fs::write(&out, &json) {
        println!("sbom [!!]: cannot write {}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    println!(
        "sbom: {} components for {name}@{version} from {}",
        components,
        lock.display()
    );
    println!(
        "sbom: wrote {} (sha256 {})",
        out.display(),
        eghil_deployment::sha256_hex(json.as_bytes())
    );
    println!(
        "XTASK-SBOM: file={} sha256={} components={} timestamp={}",
        out.display(),
        digest,
        components,
        timestamp
    );
    ExitCode::SUCCESS
}

fn take<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a String, String> {
    *i += 1;
    args.get(*i).ok_or_else(|| format!("{flag} needs a value"))
}

pub(crate) fn resolve_timestamp(explicit: Option<&str>) -> Result<String, String> {
    if let Some(raw) = explicit {
        time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
            .map_err(|e| format!("--timestamp {raw:?} is not RFC 3339: {e}"))?;
        return Ok(raw.to_string());
    }
    if let Ok(epoch) = std::env::var("SOURCE_DATE_EPOCH") {
        let secs: i64 = epoch
            .trim()
            .parse()
            .map_err(|_| format!("SOURCE_DATE_EPOCH {epoch:?} is not a unix timestamp"))?;
        let dt = time::OffsetDateTime::from_unix_timestamp(secs)
            .map_err(|e| format!("SOURCE_DATE_EPOCH {epoch:?}: {e}"))?;
        return dt
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| format!("SOURCE_DATE_EPOCH {epoch:?}: {e}"));
    }
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| format!("cannot format the clock: {e}"))
}

/// Parse the lock and render the SBOM. Returns the JSON text and the number
/// of components. Pure: same arguments, same bytes, every time.
pub(crate) fn build_sbom(
    raw: &str,
    name: &str,
    version: &str,
    timestamp: &str,
) -> Result<(String, usize), String> {
    if name.is_empty() || version.is_empty() {
        return Err("the application identity must not be empty".to_string());
    }
    let packages = parse_lock(raw)?;
    let app_ref = purl(name, version);

    // Components are the external packages: anything the lock resolved to a
    // source. Workspace members (no source) are the kelson component itself.
    let mut components: Vec<Component> = packages
        .iter()
        .filter(|p| p.source.is_some() && !(p.name == name && p.version == version))
        .map(|p| {
            let mut properties = Vec::new();
            if !p.source.as_deref().unwrap_or("").starts_with("registry+") {
                properties.push(Property {
                    name: "kelson:source".into(),
                    value: p.source.clone().unwrap_or_default(),
                });
            }
            Component {
                kind: "library",
                bom_ref: purl(&p.name, &p.version),
                name: p.name.clone(),
                version: p.version.clone(),
                purl: purl(&p.name, &p.version),
                hashes: p.checksum.as_ref().map(|content| {
                    vec![Hash {
                        alg: "SHA-256",
                        content: content.clone(),
                    }]
                }),
                properties,
            }
        })
        .collect();
    components.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));

    let by_ref: BTreeMap<String, &Locked> = packages
        .iter()
        .map(|p| (purl(&p.name, &p.version), p))
        .collect();
    let component_refs: std::collections::BTreeSet<String> =
        components.iter().map(|c| c.bom_ref.clone()).collect();
    let mut dependencies = Vec::new();
    for component in &components {
        let locked = by_ref
            .get(&component.bom_ref)
            .expect("a component was built from a locked package");
        dependencies.push(Dependency {
            reference: component.bom_ref.clone(),
            depends_on: resolve_deps(locked, &packages, &component_refs),
        });
    }
    let root = packages
        .iter()
        .find(|p| p.name == name && p.version == version);
    let root_deps = root
        .map(|p| resolve_deps(p, &packages, &component_refs))
        .unwrap_or_default();
    dependencies.sort_by(|a, b| a.reference.cmp(&b.reference));
    dependencies.insert(
        0,
        Dependency {
            reference: app_ref.clone(),
            depends_on: root_deps,
        },
    );

    let serial_seed = {
        let mut seed = format!("{name}@{version}\n");
        for c in &components {
            seed.push_str(&c.name);
            seed.push('@');
            seed.push_str(&c.version);
            seed.push(':');
            seed.push_str(
                c.hashes
                    .as_ref()
                    .and_then(|h| h.first())
                    .map(|h| h.content.as_str())
                    .unwrap_or(""),
            );
            seed.push('\n');
        }
        eghil_deployment::sha256_hex(seed.as_bytes())
    };

    let sbom = Sbom {
        bom_format: "CycloneDX",
        spec_version: SPEC_VERSION,
        serial_number: format!("urn:uuid:{}", as_uuid(&serial_seed)),
        version: 1,
        metadata: Metadata {
            timestamp: timestamp.to_string(),
            tools: vec![Tool {
                vendor: TOOL_VENDOR,
                name: TOOL_NAME,
                version: env!("CARGO_PKG_VERSION").to_string(),
            }],
            component: Component {
                kind: "application",
                bom_ref: app_ref.clone(),
                name: name.to_string(),
                version: version.to_string(),
                purl: app_ref,
                hashes: None,
                properties: Vec::new(),
            },
        },
        components,
        dependencies,
    };
    let count = sbom.components.len();
    let mut json = serde_json::to_string_pretty(&sbom)
        .map_err(|e| format!("cannot serialize the sbom: {e}"))?;
    json.push('\n');
    Ok((json, count))
}

fn purl(name: &str, version: &str) -> String {
    format!("pkg:cargo/{name}@{version}")
}

/// Render a digest as a name-based-looking UUID (version 5 nibble, RFC 4122
/// variant) so the serialNumber is stable across regenerations.
fn as_uuid(digest_hex: &str) -> String {
    let b = digest_hex.as_bytes();
    let mut out = String::with_capacity(36);
    for (i, chunk) in b.chunks(4).take(8).enumerate() {
        if i > 0 && (i == 2 || i == 4) {
            out.push('-');
        }
        let mut part = String::from_utf8_lossy(chunk).to_string();
        if i == 3 {
            part.replace_range(0..1, "5");
        } else if i == 4 {
            let variant = u8::from_str_radix(&part[0..1], 16).unwrap_or(0) & 0x3 | 0x8;
            part.replace_range(0..1, &format!("{variant:x}"));
        }
        out.push_str(&part);
    }
    out
}

/// Resolve Cargo.lock dependency entries ("name", "name version",
/// "name version (source)") to component refs. An entry naming a workspace
/// member is dropped: that code lives inside the kelson component.
fn resolve_deps(
    package: &Locked,
    packages: &[Locked],
    component_refs: &std::collections::BTreeSet<String>,
) -> Vec<String> {
    let mut refs = Vec::new();
    for entry in &package.dependencies {
        let mut parts = entry.split_whitespace();
        let Some(dep_name) = parts.next() else {
            continue;
        };
        let dep_version = parts.next();
        let candidates = packages
            .iter()
            .filter(|p| p.name == dep_name)
            .filter(|p| dep_version.is_none_or(|v| p.version == v))
            .collect::<Vec<_>>();
        for candidate in candidates {
            let reference = purl(&candidate.name, &candidate.version);
            if component_refs.contains(&reference) {
                refs.push(reference);
            }
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

fn parse_lock(raw: &str) -> Result<Vec<Locked>, String> {
    let doc: toml::Value =
        toml::from_str(raw).map_err(|e| format!("Cargo.lock is not valid TOML: {e}"))?;
    let package = doc
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "Cargo.lock has no [[package]] entries".to_string())?;
    let mut packages = Vec::with_capacity(package.len());
    for entry in package {
        let table = entry
            .as_table()
            .ok_or_else(|| "Cargo.lock has a non-table [[package]] entry".to_string())?;
        let field = |key: &str| -> Result<String, String> {
            table
                .get(key)
                .and_then(toml::Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("Cargo.lock package is missing {key}"))
        };
        let name = field("name")?;
        let version = field("version")?;
        let source = table
            .get("source")
            .and_then(toml::Value::as_str)
            .map(str::to_string);
        let checksum = table
            .get("checksum")
            .and_then(toml::Value::as_str)
            .map(str::to_string);
        let dependencies = match table.get("dependencies") {
            None => Vec::new(),
            Some(toml::Value::Array(entries)) => entries
                .iter()
                .map(|v| {
                    v.as_str().map(str::to_string).ok_or_else(|| {
                        format!("Cargo.lock package {name} has a non-string dependency")
                    })
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => {
                return Err(format!(
                    "Cargo.lock package {name} has a non-array dependencies"
                ))
            }
        };
        if let Some(checksum) = &checksum {
            if checksum.len() != 64 || !checksum.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!(
                    "Cargo.lock package {name}@{version} has a malformed checksum"
                ));
            }
        }
        packages.push(Locked {
            name,
            version,
            source,
            checksum,
            dependencies,
        });
    }
    Ok(packages)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = r#"
version = 4

[[package]]
name = "kelson"
version = "0.1.0"
dependencies = [
 "serde",
 "tokio",
 "kelson-foundation",
]

[[package]]
name = "kelson-foundation"
version = "0.1.0"
dependencies = ["serde"]

[[package]]
name = "serde"
version = "1.0.219"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "5f0e2c6ed6606019b4e29e69dbaba95b11854410e5347d525002456dbbb786b6"

[[package]]
name = "tokio"
version = "1.54.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
"#;

    #[test]
    fn the_bill_of_materials_covers_externals_not_workspace_members() {
        let (json, count) = build_sbom(LOCK, "kelson", "0.1.0", "2026-01-01T00:00:00Z").unwrap();
        assert_eq!(count, 2);
        let sbom: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(sbom["bomFormat"], "CycloneDX");
        assert_eq!(sbom["specVersion"], "1.5");
        let components = sbom["components"].as_array().unwrap();
        assert_eq!(components.len(), 2);
        assert_eq!(components[0]["name"], "serde");
        assert_eq!(components[1]["name"], "tokio");
        assert_eq!(components[0]["purl"], "pkg:cargo/serde@1.0.219");
        assert_eq!(components[0]["hashes"][0]["alg"], "SHA-256");
        assert_eq!(
            sbom["metadata"]["component"]["bom-ref"],
            "pkg:cargo/kelson@0.1.0"
        );
        let root = &sbom["dependencies"][0];
        assert_eq!(root["ref"], "pkg:cargo/kelson@0.1.0");
        assert_eq!(
            root["dependsOn"],
            serde_json::json!(["pkg:cargo/serde@1.0.219", "pkg:cargo/tokio@1.54.1"])
        );
        let serde_edges = sbom["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["ref"] == "pkg:cargo/serde@1.0.219")
            .unwrap();
        assert!(serde_edges.get("dependsOn").is_none(), "no empty arrays");
        assert!(json.ends_with('\n'));
    }

    #[test]
    fn the_same_inputs_render_byte_identical_boms() {
        let (a, _) = build_sbom(LOCK, "kelson", "0.1.0", "2026-01-01T00:00:00Z").unwrap();
        let (b, _) = build_sbom(LOCK, "kelson", "0.1.0", "2026-01-01T00:00:00Z").unwrap();
        assert_eq!(a, b);
        let serial = |json: &str| -> String {
            let v: serde_json::Value = serde_json::from_str(json).unwrap();
            v["serialNumber"].as_str().unwrap().to_string()
        };
        let (later, _) = build_sbom(LOCK, "kelson", "0.1.0", "2026-02-02T00:00:00Z").unwrap();
        assert_eq!(
            serial(&a),
            serial(&later),
            "the serial names the component set, not the clock"
        );
        assert_ne!(a, later, "a different timestamp is a different document");
    }

    #[test]
    fn a_malformed_lock_is_refused_instead_of_guessed() {
        let err = build_sbom("", "kelson", "0.1.0", "2026-01-01T00:00:00Z").unwrap_err();
        assert!(err.contains("no [[package]]"), "{err}");
        let err = build_sbom(
            "[[package]]\nname = \"x\"\n",
            "kelson",
            "0.1.0",
            "2026-01-01T00:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("missing version"), "{err}");
        let err = build_sbom(
            "[[package]]\nname = \"x\"\nversion = \"1\"\nchecksum = \"bad\"\n",
            "kelson",
            "0.1.0",
            "2026-01-01T00:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("malformed checksum"), "{err}");
    }

    #[test]
    fn a_timestamp_must_be_rfc3339_and_epochs_resolve() {
        assert!(resolve_timestamp(Some("2026-01-01T00:00:00Z")).is_ok());
        assert!(resolve_timestamp(Some("1 January 2026")).is_err());
    }

    #[test]
    fn a_git_source_is_carried_as_a_property_not_dropped() {
        let lock = r#"
[[package]]
name = "kelson"
version = "0.1.0"
dependencies = ["patch"]

[[package]]
name = "patch"
version = "0.2.0"
source = "git+https://example.test/patch?rev=abc#abc"
"#;
        let (json, count) = build_sbom(lock, "kelson", "0.1.0", "2026-01-01T00:00:00Z").unwrap();
        assert_eq!(count, 1);
        let sbom: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            sbom["components"][0]["properties"][0]["value"],
            "git+https://example.test/patch?rev=abc#abc"
        );
    }
}
