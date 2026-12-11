//! D24: a reproducible in-toto v1 / SLSA v1 provenance statement for a fused
//! release.
//!
//! The statement's subjects are the install manifest, the CycloneDX SBOM and
//! every archive in the build matrix. It is generated **last**, after
//! `dist-manifest --sbom` has made the manifest the root of the evidence
//! chain, so there is no cycle: the manifest names the SBOM by digest, and
//! this statement names both. Installers can therefore check
//! manifest -> SBOM -> archives, and, when asked to require provenance,
//! statement -> every subject.
//!
//! ```text
//! cargo xtask provenance --manifest dist/install-manifest.json \
//!     --sbom dist/kelson-0.1.0.cdx.json --dist dist \
//!     --timestamp 2026-01-01T00:00:00Z \
//!     --out dist/kelson-0.1.0.intoto.json
//! ```
//!
//! Every digest is re-derived from the bytes on disk, not trusted from the
//! manifest. `--verify` extracts the timestamp, builder and source from the
//! statement, regenerates from the same inputs and fails unless every byte
//! matches — a rewritten subject digest cannot pass.
//!
//! ADR 0034 adds the detached signature: `--sign-key <pkcs8.der> --key-id <id>`
//! writes detached `{"alg":"ed25519",...}` envelopes at `<out>.sig` and
//! `install-manifest.json.sig`, and
//! `--verify --trust <file>` checks that envelope against a
//! `trust/release-signing.toml`-shaped trust root in addition to the
//! byte-identical regeneration.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use eghil_deployment::install::{
    asset_file_name, parse_install_manifest, INSTALL_MANIFEST_FILE, SUPPORTED_TARGETS,
};
use eghil_deployment::sha256_hex;
use eghil_integrity::signature::{signature_path, SignatureEnvelope, SigningKey, TrustRoot};
use serde_json::{json, Value};

use crate::sbom::resolve_timestamp;

const STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";
const PREDICATE_TYPE: &str = "https://slsa.dev/provenance/v1";
const BUILD_TYPE: &str = "https://kelson.dev/buildtypes/fused-release/v1";
const DEFAULT_BUILDER: &str =
    "https://github.com/kitretsusaisama/kelson/.github/workflows/keel-publish.yml";
const DEFAULT_SOURCE: &str = "https://github.com/kitretsusaisama/kelson";

#[derive(Debug)]
struct Evidence {
    statement: String,
    subjects: usize,
    version: String,
}

pub fn run(args: &[String], _root: &Path) -> ExitCode {
    let mut manifest: Option<PathBuf> = None;
    let mut sbom: Option<PathBuf> = None;
    let mut dist: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut timestamp: Option<String> = None;
    let mut builder: Option<String> = None;
    let mut source: Option<String> = None;
    let mut sign_key: Option<PathBuf> = None;
    let mut key_id: Option<String> = None;
    let mut trust: Option<PathBuf> = None;
    let mut verify = false;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let parsed = match flag {
            "--manifest" => take(args, &mut i, flag).map(|v| manifest = Some(PathBuf::from(v))),
            "--sbom" => take(args, &mut i, flag).map(|v| sbom = Some(PathBuf::from(v))),
            "--dist" => take(args, &mut i, flag).map(|v| dist = Some(PathBuf::from(v))),
            "--out" => take(args, &mut i, flag).map(|v| out = Some(PathBuf::from(v))),
            "--timestamp" => take(args, &mut i, flag).map(|v| timestamp = Some(v.clone())),
            "--builder" => take(args, &mut i, flag).map(|v| builder = Some(v.clone())),
            "--source-uri" => take(args, &mut i, flag).map(|v| source = Some(v.clone())),
            "--sign-key" => take(args, &mut i, flag).map(|v| sign_key = Some(PathBuf::from(v))),
            "--key-id" => take(args, &mut i, flag).map(|v| key_id = Some(v.clone())),
            "--trust" => take(args, &mut i, flag).map(|v| trust = Some(PathBuf::from(v))),
            "--verify" => {
                verify = true;
                Ok(())
            }
            "--help" | "-h" => {
                println!("usage: cargo xtask provenance --manifest <install-manifest.json> --out <file> [--dist <dir>] [--sbom <file>] [--timestamp RFC3339] [--builder <uri>] [--source-uri <uri>] [--verify [--trust <file>]] [--sign-key <pkcs8.der> [--key-id <id>]]");
                println!("  --dist        directory holding the archives and evidence (default: the manifest's directory)");
                println!("  --sbom        the SBOM file; defaults to the one the manifest names, and must reproduce the manifest's digest");
                println!("  --verify      regenerate from the statement's own timestamp, builder and source; fail unless byte-identical");
                println!("  --trust       with --verify: also check <out>.sig against this trust root (trust/release-signing.toml format)");
                println!("  --sign-key    sign the statement and exact install-manifest bytes; writes <out>.sig and install-manifest.json.sig");
                println!("  --key-id      the trust-root id the signature claims (required with --sign-key)");
                return ExitCode::SUCCESS;
            }
            other => Err(format!("unknown flag {other}")),
        };
        if let Err(e) = parsed {
            println!("provenance [!!]: {e}");
            return ExitCode::FAILURE;
        }
        i += 1;
    }

    if sign_key.is_some() != key_id.is_some() {
        println!("provenance [!!]: --sign-key and --key-id must be given together");
        return ExitCode::FAILURE;
    }
    let signing = match (sign_key, key_id) {
        (Some(key_path), Some(id)) => Some((key_path, id)),
        _ => None,
    };
    if verify && signing.is_some() {
        println!("provenance [!!]: --sign-key signs a fresh statement and cannot be combined with --verify");
        return ExitCode::FAILURE;
    }
    if trust.is_some() && !verify {
        println!("provenance [!!]: --trust checks the detached signature, which --verify must read; add --verify");
        return ExitCode::FAILURE;
    }

    let Some(manifest_path) = manifest else {
        println!("provenance [!!]: --manifest <install-manifest.json> is required");
        return ExitCode::FAILURE;
    };
    let Some(out) = out else {
        println!("provenance [!!]: --out <file> is required");
        return ExitCode::FAILURE;
    };
    let dist = dist.unwrap_or_else(|| default_dist(&manifest_path));
    if same_file(&out, &manifest_path) || sbom.as_deref().is_some_and(|p| same_file(&out, p)) {
        println!("provenance [!!]: --out must not overwrite the manifest or the SBOM");
        return ExitCode::FAILURE;
    }

    if verify {
        let evidence = match verify_statement(
            &out,
            &manifest_path,
            &dist,
            sbom.as_deref(),
            timestamp.as_deref(),
            builder.as_deref(),
            source.as_deref(),
        ) {
            Ok(evidence) => evidence,
            Err(e) => {
                println!("provenance [!!]: {e}");
                return ExitCode::FAILURE;
            }
        };
        let digest = sha256_hex(evidence.statement.as_bytes());
        if let Some(trust_path) = trust.as_deref() {
            let key = match verify_signature(&out, trust_path) {
                Ok(key) => key,
                Err(e) => {
                    println!("provenance [!!]: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let manifest_key = match verify_signature(&manifest_path, trust_path) {
                Ok(key) => key,
                Err(error) => {
                    println!("provenance [!!]: install manifest signature rejected: {error}");
                    return ExitCode::FAILURE;
                }
            };
            println!(
                "provenance: signatures verified against {} (provenance key {key}, manifest key {manifest_key})",
                trust_path.display()
            );
            println!(
                "XTASK-PROVENANCE: signature=ok file={} key_id={key}",
                signature_path(&out).display()
            );
        }
        println!(
            "provenance: verified {} ({} subjects, sha256 {})",
            out.display(),
            evidence.subjects,
            &digest[..12]
        );
        println!(
            "XTASK-PROVENANCE: verify=ok file={} sha256={} subjects={} version={}",
            out.display(),
            digest,
            evidence.subjects,
            evidence.version
        );
        return ExitCode::SUCCESS;
    }

    let timestamp = match resolve_timestamp(timestamp.as_deref()) {
        Ok(timestamp) => timestamp,
        Err(e) => {
            println!("provenance [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    let builder = builder.unwrap_or_else(|| DEFAULT_BUILDER.to_string());
    let source = source.unwrap_or_else(|| DEFAULT_SOURCE.to_string());
    let evidence = match build_statement(
        &manifest_path,
        &dist,
        sbom.as_deref(),
        &builder,
        &source,
        &timestamp,
    ) {
        Ok(evidence) => evidence,
        Err(e) => {
            println!("provenance [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    let digest = sha256_hex(evidence.statement.as_bytes());
    if let Some(parent) = out.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            println!("provenance [!!]: cannot create {}: {e}", parent.display());
            return ExitCode::FAILURE;
        }
    }
    if let Err(e) = std::fs::write(&out, &evidence.statement) {
        println!("provenance [!!]: cannot write {}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    if let Some((key_path, key_id)) = &signing {
        match sign_statement(&out, &evidence.statement, key_path, key_id) {
            Ok(sig_path) => {
                println!(
                    "provenance: signed with key {key_id}; wrote {}",
                    sig_path.display()
                );
                println!(
                    "XTASK-PROVENANCE: signature=ok file={} key_id={key_id}",
                    sig_path.display()
                );
                match sign_detached_file(&manifest_path, key_path, key_id) {
                    Ok(manifest_sig) => println!(
                        "XTASK-RELEASE-MANIFEST: signature=ok file={} key_id={key_id}",
                        manifest_sig.display()
                    ),
                    Err(error) => {
                        println!("provenance [!!]: cannot sign install manifest: {error}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            Err(e) => {
                println!("provenance [!!]: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    println!(
        "provenance: {} subjects for kelson {} (manifest, SBOM, {} archives)",
        evidence.subjects,
        evidence.version,
        evidence.subjects - 2
    );
    println!(
        "provenance: wrote {} (sha256 {})",
        out.display(),
        &digest[..12]
    );
    println!(
        "XTASK-PROVENANCE: file={} sha256={} subjects={} version={} timestamp={}",
        out.display(),
        digest,
        evidence.subjects,
        evidence.version,
        timestamp
    );
    ExitCode::SUCCESS
}

fn take<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a String, String> {
    *i += 1;
    args.get(*i).ok_or_else(|| format!("{flag} needs a value"))
}

fn default_dist(manifest: &Path) -> PathBuf {
    match manifest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Sign the freshly written statement into its detached envelope. The key is
/// read as PKCS#8 DER and never leaves this process.
fn sign_statement(
    out: &Path,
    statement: &str,
    key_path: &Path,
    key_id: &str,
) -> Result<PathBuf, String> {
    let der = std::fs::read(key_path)
        .map_err(|e| format!("sign: cannot read signing key {}: {e}", key_path.display()))?;
    let key = SigningKey::from_pkcs8_der(&der).map_err(|e| format!("sign: {e}"))?;
    let envelope = key.sign(key_id, statement.as_bytes());
    let sig_path = signature_path(out);
    std::fs::write(&sig_path, envelope.to_json_pretty())
        .map_err(|e| format!("sign: cannot write {}: {e}", sig_path.display()))?;
    Ok(sig_path)
}

/// Sign the exact bytes of the installer manifest. The signature is detached
/// so the schema-1 shell consumers remain line-compatible. Strict installers
/// require this sidecar and the pinned `release` role.
fn sign_detached_file(file_path: &Path, key_path: &Path, key_id: &str) -> Result<PathBuf, String> {
    let bytes = std::fs::read(file_path)
        .map_err(|e| format!("sign: cannot read {}: {e}", file_path.display()))?;
    let der = std::fs::read(key_path)
        .map_err(|e| format!("sign: cannot read signing key {}: {e}", key_path.display()))?;
    let key = SigningKey::from_pkcs8_der(&der).map_err(|e| format!("sign: {e}"))?;
    let envelope = key.sign(key_id, &bytes);
    let sig_path = signature_path(file_path);
    std::fs::write(&sig_path, envelope.to_json_pretty())
        .map_err(|e| format!("sign: cannot write {}: {e}", sig_path.display()))?;
    Ok(sig_path)
}

/// Check `<out>.sig` against the trust root; returns the key id that signed.
fn verify_signature(out: &Path, trust_path: &Path) -> Result<String, String> {
    let trust = TrustRoot::load(trust_path).map_err(|e| format!("verify: {e}"))?;
    let statement =
        std::fs::read(out).map_err(|e| format!("verify: cannot read {}: {e}", out.display()))?;
    let sig_path = signature_path(out);
    let raw = std::fs::read_to_string(&sig_path).map_err(|e| {
        format!(
            "verify: cannot read the detached signature {}: {e}",
            sig_path.display()
        )
    })?;
    let envelope = SignatureEnvelope::parse(&raw).map_err(|e| format!("verify: {e}"))?;
    if !trust.is_authorized_for_role("release", &envelope.key_id) {
        return Err(format!(
            "verify: key {:?} is not assigned to release role",
            envelope.key_id
        ));
    }
    envelope
        .verify(&trust, &statement)
        .map_err(|e| format!("verify: the statement signature is not valid: {e}"))?;
    Ok(envelope.key_id)
}

/// Build the statement from the release bytes. Pure with respect to its
/// arguments: the same manifest, dist and metadata render the same bytes.
fn build_statement(
    manifest_path: &Path,
    dist: &Path,
    sbom_path: Option<&Path>,
    builder: &str,
    source_uri: &str,
    timestamp: &str,
) -> Result<Evidence, String> {
    let timestamp = resolve_timestamp(Some(timestamp))?;
    validate_uri("--builder", builder)?;
    validate_uri("--source-uri", source_uri)?;

    let manifest_name = path_file_name(manifest_path)?;
    if manifest_name != INSTALL_MANIFEST_FILE {
        return Err(format!(
            "manifest file {manifest_name:?} must be named {INSTALL_MANIFEST_FILE}"
        ));
    }
    let manifest_bytes = std::fs::read(manifest_path)
        .map_err(|e| format!("cannot read manifest {}: {e}", manifest_path.display()))?;
    let manifest_sha = sha256_hex(&manifest_bytes);
    let manifest_raw = String::from_utf8(manifest_bytes)
        .map_err(|e| format!("manifest {} is not UTF-8: {e}", manifest_path.display()))?;
    let manifest = parse_install_manifest(&manifest_raw)
        .map_err(|e| format!("manifest {}: {e}", manifest_path.display()))?;

    let evidence = manifest.sbom.as_ref().ok_or_else(|| {
        format!(
            "manifest {} carries no SBOM evidence; regenerate it with \
             `xtask dist-manifest --sbom <file>` before attesting",
            manifest_path.display()
        )
    })?;
    validate_release_name("sbom", &evidence.file)?;
    let sbom_path = match sbom_path {
        Some(path) => {
            let name = path_file_name(path)?;
            if name != evidence.file {
                return Err(format!(
                    "--sbom names {name:?}, but the manifest records {:?}",
                    evidence.file
                ));
            }
            path.to_path_buf()
        }
        None => dist.join(&evidence.file),
    };
    let sbom_bytes = std::fs::read(&sbom_path)
        .map_err(|e| format!("cannot read SBOM {}: {e}", sbom_path.display()))?;
    let sbom_sha = sha256_hex(&sbom_bytes);
    if sbom_sha != evidence.sha256 {
        return Err(format!(
            "SBOM {} hashes to {sbom_sha}, but the manifest records {} — refusing to attest \
             evidence the release does not match",
            sbom_path.display(),
            evidence.sha256
        ));
    }

    if manifest.assets.len() != SUPPORTED_TARGETS.len() {
        return Err(format!(
            "manifest lists {} assets; the release matrix has {} targets",
            manifest.assets.len(),
            SUPPORTED_TARGETS.len()
        ));
    }
    let mut by_target: BTreeMap<&str, ()> = BTreeMap::new();
    let mut archive_subjects: Vec<(String, String)> = Vec::new();
    let mut archive_names = BTreeSet::new();
    for asset in &manifest.assets {
        let target = SUPPORTED_TARGETS
            .iter()
            .find(|target| target.triple == asset.target)
            .ok_or_else(|| {
                format!(
                    "manifest lists unsupported target {:?} (matrix and manifest disagree)",
                    asset.target
                )
            })?;
        if by_target.insert(asset.target.as_str(), ()).is_some() {
            return Err(format!("manifest lists target {:?} twice", asset.target));
        }
        if asset.kind != target.kind {
            return Err(format!(
                "manifest target {:?} has archive kind {:?}, expected {:?}",
                asset.target, asset.kind, target.kind
            ));
        }
        let expected = asset_file_name(&manifest.version, target.triple, target.kind);
        let url_name = asset.url.rsplit('/').next().unwrap_or("");
        if url_name != expected {
            return Err(format!(
                "manifest URL for {:?} names {url_name:?}, expected {expected:?}",
                asset.target
            ));
        }
        let path = dist.join(&expected);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("cannot read archive {}: {e}", path.display()))?;
        if bytes.len() as u64 != asset.size {
            return Err(format!(
                "archive {} is {} bytes, but the manifest records {}",
                path.display(),
                bytes.len(),
                asset.size
            ));
        }
        let digest = sha256_hex(&bytes);
        if digest != asset.sha256 {
            return Err(format!(
                "archive {} hashes to {digest}, but the manifest records {}",
                path.display(),
                asset.sha256
            ));
        }
        archive_names.insert(expected.clone());
        archive_subjects.push((expected, digest));
    }
    for target in SUPPORTED_TARGETS {
        if !by_target.contains_key(target.triple) {
            return Err(format!(
                "manifest has no archive for supported target {:?}",
                target.triple
            ));
        }
    }
    if let Ok(entries) = std::fs::read_dir(dist) {
        let prefix = format!("kelson-{}-", manifest.version);
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && !archive_names.contains(&name) {
                return Err(format!(
                    "{} is not an archive the manifest lists (matrix and manifest disagree)",
                    entry.path().display()
                ));
            }
        }
    }
    archive_subjects.sort_by(|a, b| a.0.cmp(&b.0));

    let mut subjects: Vec<(String, String)> = Vec::with_capacity(2 + archive_subjects.len());
    let mut seen_names = BTreeSet::new();
    for (label, name, digest) in [
        ("manifest", INSTALL_MANIFEST_FILE, &manifest_sha),
        ("sbom", evidence.file.as_str(), &sbom_sha),
    ] {
        if !seen_names.insert(name.to_string()) {
            return Err(format!("{label} subject name {name:?} is used twice"));
        }
        subjects.push((name.to_string(), digest.clone()));
    }
    for (name, digest) in archive_subjects {
        if !seen_names.insert(name.clone()) {
            return Err(format!("archive subject name {name:?} is used twice"));
        }
        subjects.push((name, digest));
    }

    let version = manifest.version.clone();
    let targets: Vec<&str> = SUPPORTED_TARGETS.iter().map(|t| t.triple).collect();
    let mut external = serde_json::Map::new();
    external.insert("version".into(), Value::String(version.clone()));
    external.insert("tag".into(), Value::String(manifest.tag.clone()));
    external.insert("channel".into(), Value::String(manifest.channel.clone()));
    external.insert("source".into(), Value::String(source_uri.to_string()));
    external.insert("targets".into(), json!(targets));
    external.insert("features".into(), json!(manifest.features));
    external.insert("capabilities".into(), json!(manifest.capabilities));
    if let Some(budget) = &manifest.external_budget {
        external.insert(
            "externalBudget".into(),
            json!({"used": budget.used, "budget": budget.budget}),
        );
    }

    let predicate = json!({
        "buildDefinition": {
            "buildType": BUILD_TYPE,
            "externalParameters": Value::Object(external),
            "internalParameters": {
                "installManifest": {
                    "file": INSTALL_MANIFEST_FILE,
                    "sha256": manifest_sha,
                },
                "sbom": {
                    "file": evidence.file,
                    "sha256": sbom_sha,
                }
            },
            "resolvedDependencies": [
                {
                    "name": INSTALL_MANIFEST_FILE,
                    "uri": format!("file:{INSTALL_MANIFEST_FILE}"),
                    "digest": {"sha256": manifest_sha}
                },
                {
                    "name": evidence.file,
                    "uri": format!("file:{}", evidence.file),
                    "digest": {"sha256": sbom_sha}
                }
            ]
        },
        "runDetails": {
            "builder": {
                "id": builder,
                "version": {"xtask": env!("CARGO_PKG_VERSION")}
            },
            "metadata": {
                "invocationId": format!("kelson-{version}-{}", &manifest_sha[..16]),
                "startedOn": timestamp,
                "finishedOn": timestamp
            },
            "byproducts": [
                {
                    "name": evidence.file,
                    "contentType": "application/vnd.cyclonedx+json",
                    "digest": {"sha256": sbom_sha}
                }
            ]
        }
    });

    let statement = render_statement(&subjects, &predicate)?;
    Ok(Evidence {
        statement,
        subjects: subjects.len(),
        version,
    })
}

/// The one-line form of each subject is deliberate: an installer can check
/// the exact `name -> digest` pair with a fixed-string `grep`, without a JSON
/// parser and without accepting a digest that merely appears somewhere else
/// in the statement.
fn render_statement(subjects: &[(String, String)], predicate: &Value) -> Result<String, String> {
    let predicate = serde_json::to_string_pretty(predicate)
        .map_err(|e| format!("cannot serialize the predicate: {e}"))?;
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"_type\": {},\n", json_string(STATEMENT_TYPE)));
    out.push_str("  \"subject\": [\n");
    for (i, (name, digest)) in subjects.iter().enumerate() {
        let comma = if i + 1 == subjects.len() { "" } else { "," };
        out.push_str(&format!(
            "    {{\"name\": {}, \"digest\": {{\"sha256\": {}}}}}{comma}\n",
            json_string(name),
            json_string(digest)
        ));
    }
    out.push_str("  ],\n");
    out.push_str(&format!(
        "  \"predicateType\": {},\n",
        json_string(PREDICATE_TYPE)
    ));
    out.push_str("  \"predicate\": ");
    for (i, line) in predicate.lines().enumerate() {
        if i == 0 {
            out.push_str(line);
        } else {
            out.push_str("\n  ");
            out.push_str(line);
        }
    }
    out.push_str("\n}\n");
    Ok(out)
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("a str always serializes")
}

fn verify_statement(
    out: &Path,
    manifest_path: &Path,
    dist: &Path,
    sbom_path: Option<&Path>,
    explicit_timestamp: Option<&str>,
    explicit_builder: Option<&str>,
    explicit_source: Option<&str>,
) -> Result<Evidence, String> {
    let existing = std::fs::read_to_string(out)
        .map_err(|e| format!("verify: cannot read {}: {e}", out.display()))?;
    let doc: Value = serde_json::from_str(&existing)
        .map_err(|e| format!("verify: {} is not JSON: {e}", out.display()))?;
    if doc.get("_type").and_then(Value::as_str) != Some(STATEMENT_TYPE) {
        return Err(format!(
            "verify: {} is not an in-toto v1 statement (_type mismatch)",
            out.display()
        ));
    }
    if doc.get("predicateType").and_then(Value::as_str) != Some(PREDICATE_TYPE) {
        return Err(format!(
            "verify: {} is not SLSA provenance v1 (predicateType mismatch)",
            out.display()
        ));
    }
    let subjects = doc
        .get("subject")
        .and_then(Value::as_array)
        .filter(|subjects| !subjects.is_empty())
        .ok_or_else(|| format!("verify: {} lists no subjects", out.display()))?;
    let timestamp = document_str(doc.pointer("/predicate/runDetails/metadata/startedOn"))?;
    let builder = document_str(doc.pointer("/predicate/runDetails/builder/id"))?;
    let source = document_str(doc.pointer("/predicate/buildDefinition/externalParameters/source"))?;
    if let Some(explicit) = explicit_timestamp {
        let explicit = resolve_timestamp(Some(explicit))?;
        if explicit != timestamp {
            return Err(format!(
                "verify: --timestamp {explicit} disagrees with the statement's {timestamp}"
            ));
        }
    }
    if let Some(explicit) = explicit_builder {
        if explicit != builder {
            return Err(format!(
                "verify: --builder {explicit:?} disagrees with the statement's {builder:?}"
            ));
        }
    }
    if let Some(explicit) = explicit_source {
        if explicit != source {
            return Err(format!(
                "verify: --source-uri {explicit:?} disagrees with the statement's {source:?}"
            ));
        }
    }

    let rebuilt = build_statement(manifest_path, dist, sbom_path, builder, source, timestamp)?;
    if rebuilt.statement != existing {
        return Err(format!(
            "verify: {} differs from a fresh generation (on disk {} bytes / sha256 {}, \
             regenerated {} bytes / sha256 {}); a subject, digest or the evidence chain changed",
            out.display(),
            existing.len(),
            sha256_hex(existing.as_bytes()),
            rebuilt.statement.len(),
            sha256_hex(rebuilt.statement.as_bytes())
        ));
    }
    if rebuilt.subjects != subjects.len() {
        return Err(format!(
            "verify: {} lists {} subjects, regenerated {}",
            out.display(),
            subjects.len(),
            rebuilt.subjects
        ));
    }
    Ok(rebuilt)
}

fn document_str(value: Option<&Value>) -> Result<&str, String> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "verify: the statement is missing a metadata field".to_string())
}

fn validate_uri(label: &str, uri: &str) -> Result<(), String> {
    if (uri.starts_with("https://") || uri.starts_with("http://"))
        && !uri.chars().any(char::is_whitespace)
    {
        return Ok(());
    }
    Err(format!(
        "{label} {uri:?} must be an http(s) URI without whitespace"
    ))
}

fn validate_release_name(label: &str, name: &str) -> Result<(), String> {
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
    if plain {
        Ok(())
    } else {
        Err(format!(
            "{label} file {name:?} must be a plain release file name \
             (letters, digits, '.', '-', '_', '+')"
        ))
    }
}

fn path_file_name(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{} has no UTF-8 file name", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_deployment::install::{
        generate_install_manifest, write_install_manifest, ManifestInputs,
    };

    struct Fixture {
        dir: PathBuf,
        dist: PathBuf,
        manifest: PathBuf,
        sbom_name: String,
        sbom_bytes: Vec<u8>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn scratch(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-provenance-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture(label: &str, with_sbom: bool) -> Fixture {
        let dir = scratch(label);
        let dist = dir.join("dist");
        std::fs::create_dir_all(&dist).unwrap();
        for target in SUPPORTED_TARGETS {
            std::fs::write(
                dist.join(asset_file_name("0.1.0", target.triple, target.kind)),
                format!("archive bytes for {}", target.triple),
            )
            .unwrap();
        }
        let sbom_name = "kelson-0.1.0.cdx.json".to_string();
        let sbom_bytes = br#"{"bomFormat":"CycloneDX","specVersion":"1.5"}"#.to_vec();
        if with_sbom {
            std::fs::write(dist.join(&sbom_name), &sbom_bytes).unwrap();
        }
        let manifest = generate_install_manifest(
            &dist,
            &ManifestInputs {
                version: "0.1.0".into(),
                tag: "kelson/platform-v0.1.0".into(),
                channel: "stable".into(),
                base_url: "https://example.test/download".into(),
                features: vec!["web-core".into()],
                capabilities: BTreeMap::new(),
                external_budget: Some(eghil_deployment::install::ExternalBudget {
                    used: 25,
                    budget: 26,
                }),
                sbom: with_sbom.then(|| sbom_name.clone()),
            },
        )
        .unwrap();
        let manifest_path = dist.join(INSTALL_MANIFEST_FILE);
        write_install_manifest(&manifest_path, &manifest).unwrap();
        Fixture {
            dir,
            dist,
            manifest: manifest_path,
            sbom_name,
            sbom_bytes,
        }
    }

    fn build(fixture: &Fixture) -> Evidence {
        build_statement(
            &fixture.manifest,
            &fixture.dist,
            None,
            DEFAULT_BUILDER,
            DEFAULT_SOURCE,
            "2026-01-01T00:00:00Z",
        )
        .unwrap()
    }

    #[test]
    fn the_statement_attests_every_release_artifact_by_its_own_digest() {
        let fixture = fixture("subjects", true);
        let evidence = build(&fixture);
        assert_eq!(evidence.subjects, 2 + SUPPORTED_TARGETS.len());
        let doc: Value = serde_json::from_str(&evidence.statement).unwrap();
        assert_eq!(doc["_type"], STATEMENT_TYPE);
        assert_eq!(doc["predicateType"], PREDICATE_TYPE);
        assert_eq!(
            doc["predicate"]["buildDefinition"]["externalParameters"]["version"],
            "0.1.0"
        );
        assert_eq!(
            doc["predicate"]["runDetails"]["builder"]["id"],
            DEFAULT_BUILDER
        );
        assert_eq!(
            doc["predicate"]["runDetails"]["metadata"]["startedOn"],
            "2026-01-01T00:00:00Z"
        );
        assert_eq!(
            doc["predicate"]["buildDefinition"]["internalParameters"]["sbom"]["sha256"],
            sha256_hex(&fixture.sbom_bytes)
        );

        let subjects = doc["subject"].as_array().unwrap();
        assert_eq!(subjects.len(), evidence.subjects);
        for subject in subjects {
            let name = subject["name"].as_str().unwrap();
            let digest = subject["digest"]["sha256"].as_str().unwrap();
            let path = if name == INSTALL_MANIFEST_FILE {
                fixture.manifest.clone()
            } else {
                fixture.dist.join(name)
            };
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(digest, sha256_hex(&bytes), "subject {name}");
        }

        let manifest_line = format!(
            r#"{{"name": "{INSTALL_MANIFEST_FILE}", "digest": {{"sha256": "{}"}}}}"#,
            sha256_hex(&std::fs::read(&fixture.manifest).unwrap())
        );
        assert!(
            evidence
                .statement
                .lines()
                .any(|line| line.trim_start().starts_with(&manifest_line)),
            "each subject is one greppable name+digest line"
        );
        assert!(evidence.statement.ends_with('\n'));
    }

    #[test]
    fn verification_is_byte_identical_and_refuses_a_rewritten_subject() {
        let fixture = fixture("verify", true);
        let evidence = build(&fixture);
        let out = fixture.dir.join("kelson-0.1.0.intoto.json");
        std::fs::write(&out, &evidence.statement).unwrap();
        verify_statement(
            &out,
            &fixture.manifest,
            &fixture.dist,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let tampered =
            evidence
                .statement
                .replacen(&sha256_hex(&fixture.sbom_bytes), &"0".repeat(64), 1);
        std::fs::write(&out, &tampered).unwrap();
        let err = verify_statement(
            &out,
            &fixture.manifest,
            &fixture.dist,
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(err.contains("differs from a fresh generation"), "{err}");
    }

    #[test]
    fn bytes_that_no_longer_match_the_evidence_chain_are_refused() {
        let fixture = fixture("tamper", true);
        let good_sbom = fixture.sbom_bytes.clone();
        std::fs::write(fixture.dist.join(&fixture.sbom_name), b"tampered").unwrap();
        let err = build_statement(
            &fixture.manifest,
            &fixture.dist,
            None,
            DEFAULT_BUILDER,
            DEFAULT_SOURCE,
            "2026-01-01T00:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("manifest records"), "{err}");

        std::fs::write(fixture.dist.join(&fixture.sbom_name), &good_sbom).unwrap();
        let archive = fixture.dist.join(asset_file_name(
            "0.1.0",
            SUPPORTED_TARGETS[0].triple,
            SUPPORTED_TARGETS[0].kind,
        ));
        std::fs::write(&archive, b"tampered archive bytes!!").unwrap();
        let err = build_statement(
            &fixture.manifest,
            &fixture.dist,
            None,
            DEFAULT_BUILDER,
            DEFAULT_SOURCE,
            "2026-01-01T00:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("manifest records"), "{err}");
    }

    #[test]
    fn a_release_without_sbom_evidence_cannot_be_attested() {
        let fixture = fixture("no-evidence", false);
        let err = build_statement(
            &fixture.manifest,
            &fixture.dist,
            None,
            DEFAULT_BUILDER,
            DEFAULT_SOURCE,
            "2026-01-01T00:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("no SBOM evidence"), "{err}");
    }

    #[test]
    fn an_archive_the_manifest_does_not_list_is_refused() {
        let fixture = fixture("extra", true);
        std::fs::write(
            fixture
                .dist
                .join("kelson-0.1.0-x86_64-unknown-illumos.tar.gz"),
            b"unlisted",
        )
        .unwrap();
        let err = build_statement(
            &fixture.manifest,
            &fixture.dist,
            None,
            DEFAULT_BUILDER,
            DEFAULT_SOURCE,
            "2026-01-01T00:00:00Z",
        )
        .unwrap_err();
        assert!(err.contains("not an archive the manifest lists"), "{err}");
    }

    /// A PKCS#8 v1 PrivateKeyInfo wrapping a raw Ed25519 seed: exactly the
    /// document `--sign-key` reads.
    fn pkcs8_der(seed: &[u8; 32]) -> Vec<u8> {
        let mut der = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ];
        der.extend_from_slice(seed);
        der
    }

    #[test]
    fn a_signed_statement_verifies_against_its_trust_root_and_a_forgery_does_not() {
        let fixture = fixture("signed", true);
        let evidence = build(&fixture);
        let out = fixture.dir.join("kelson-0.1.0.intoto.json");
        std::fs::write(&out, &evidence.statement).unwrap();

        let seed = [7u8; 32];
        let key_path = fixture.dir.join("release-signing.der");
        std::fs::write(&key_path, pkcs8_der(&seed)).unwrap();
        let sig_path = sign_statement(&out, &evidence.statement, &key_path, "release-test")
            .expect("the PKCS#8 document signs");
        assert_eq!(sig_path, signature_path(&out));

        let key = SigningKey::from_seed(&seed).unwrap();
        let trust_path = fixture.dir.join("release-signing.toml");
        std::fs::write(
            &trust_path,
            format!(
                "[policy]\nmode = \"enforce\"\n[roles]\nrelease = [\"release-test\"]\n[[key]]\nid = \"release-test\"\npublic_key = \"{}\"\n",
                key.public_key_hex()
            ),
        )
        .unwrap();
        assert_eq!(verify_signature(&out, &trust_path).unwrap(), "release-test");

        // A statement rewritten after signing no longer matches its envelope.
        std::fs::write(&out, format!("{} ", evidence.statement)).unwrap();
        let err = verify_signature(&out, &trust_path).unwrap_err();
        assert!(err.contains("signature is not valid"), "{err}");

        // Another key claiming the same id is refused, not mistaken for ours.
        std::fs::write(&out, &evidence.statement).unwrap();
        let stranger = SigningKey::from_seed(&[9u8; 32]).unwrap();
        std::fs::write(
            &trust_path,
            format!(
                "[policy]\nmode = \"enforce\"\n[roles]\nrelease = [\"release-test\"]\n[[key]]\nid = \"release-test\"\npublic_key = \"{}\"\n",
                stranger.public_key_hex()
            ),
        )
        .unwrap();
        let err = verify_signature(&out, &trust_path).unwrap_err();
        assert!(err.contains("signature is not valid"), "{err}");

        // A file that is not a PKCS#8 document never produces a signature.
        std::fs::remove_file(&sig_path).unwrap();
        let bogus = fixture.dir.join("bogus.der");
        std::fs::write(&bogus, b"not a key").unwrap();
        let err = sign_statement(&out, &evidence.statement, &bogus, "release-test").unwrap_err();
        assert!(err.contains("not a PKCS#8"), "{err}");
        assert!(
            !sig_path.exists(),
            "a refused key never leaves a signature behind"
        );
    }
}
