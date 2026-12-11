//! SDK-007: the consumer-side install proof.
//!
//! The release job signs a statement; this instrument proves the other half:
//! a consumer can fetch a release-like directory over HTTP, refuse tampered
//! bytes, refuse a statement without its signature, and only then install and
//! run the binary.
//!
//! What a run does, in order:
//!
//! 1. stages a release-like directory under `target/w23/release-like/`: the
//!    real host archive (built from the given `kelson` binary), clearly
//!    labelled placeholder archives for the six targets this host cannot
//!    build, a deterministic CycloneDX SBOM from the lock, and the
//!    `install-manifest.json` that hashes all of them;
//! 2. signs an in-toto v1 / SLSA v1 statement with a fixture Ed25519 key and
//!    demands the detached signature verify against its trust root;
//! 3. verifies the whole chain locally through `verify_install_release`;
//! 4. proves two refusal cases: a tampered archive is a digest mismatch and
//!    a missing `.sig` fails the provenance subject — neither is ever a pass;
//! 5. starts a one-shot loopback HTTP server over the release-like directory
//!    and downloads the manifest, every archive, the SBOM, the statement and
//!    its signature through the same URL-and-digest path a consumer uses,
//!    verifying each byte before keeping it;
//! 6. extracts the downloaded host archive, runs the installed `kelson
//!    --version` and `kelson new --standalone`, and checks the generated
//!    project carries exactly one `kelson` dependency.
//!
//! The run writes `conformance/verification-log.md` from its own verdicts:
//! no line in that report is hand-written. The six placeholder archives are
//! named as placeholders in the report — this instrument proves the manifest
//! and provenance path for every matrix entry, not cross-platform builds.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use eghil_deployment::install::{
    asset_file_name, generate_install_manifest, parse_install_manifest, verify_install_release,
    write_install_manifest, ArchiveKind, ManifestInputs, INSTALL_MANIFEST_FILE, SUPPORTED_TARGETS,
};
use eghil_deployment::sha256_hex;
use eghil_integrity::signature::{signature_path, SignatureEnvelope, SigningKey, TrustRoot};

use crate::sbom::build_sbom;

const KEY_ID: &str = "release-test";
const DEFAULT_TIMESTAMP: &str = "2026-01-01T00:00:00Z";

#[derive(Debug)]
struct Options {
    kelson: Option<PathBuf>,
    package: PathBuf,
    lock: Option<PathBuf>,
    version: Option<String>,
    out: PathBuf,
    report: PathBuf,
    timestamp: String,
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let opts = match parse(args, root) {
        Ok(Some(opts)) => opts,
        Ok(None) => {
            println!("usage: cargo xtask install-verify [--kelson <binary>] [--package <fused Cargo.toml>] [--version X.Y.Z] [--lock <Cargo.lock>] [--out <dir>] [--report <file>] [--timestamp RFC3339]");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            println!("install-verify [!!]: {message}");
            println!("usage: cargo xtask install-verify [--kelson <binary>] [--package <fused Cargo.toml>] [--version X.Y.Z] [--lock <Cargo.lock>] [--out <dir>] [--report <file>] [--timestamp RFC3339]");
            return ExitCode::FAILURE;
        }
    };

    let mut journal = Journal::default();
    let outcome = execute(&opts, root, &mut journal);
    let ok = outcome.is_ok();
    if let Err(message) = &outcome {
        journal.lines.push(format!("- FAIL run: {message}"));
    }
    let written = write_report(&opts.report, &journal, ok);
    for line in &journal.lines {
        println!("install-verify: {line}");
    }
    match written {
        Ok(()) => println!("install-verify: report -> {}", opts.report.display()),
        Err(e) => {
            println!("install-verify [!!]: {e}");
            return ExitCode::FAILURE;
        }
    }
    if ok {
        println!(
            "XTASK-INSTALL-VERIFY: verify=ok report={}",
            opts.report.display()
        );
        ExitCode::SUCCESS
    } else {
        println!(
            "XTASK-INSTALL-VERIFY: verify=failed report={}",
            opts.report.display()
        );
        ExitCode::FAILURE
    }
}

fn parse(args: &[String], root: &Path) -> Result<Option<Options>, String> {
    let mut opts = Options {
        kelson: None,
        package: root.join("target/fuse/kelson/Cargo.toml"),
        lock: None,
        version: None,
        out: root.join("target/w23/release-like"),
        report: root.join("conformance/verification-log.md"),
        timestamp: DEFAULT_TIMESTAMP.to_string(),
    };
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag {
            "--kelson" => opts.kelson = Some(PathBuf::from(value(&mut i)?)),
            "--package" => opts.package = PathBuf::from(value(&mut i)?),
            "--lock" => opts.lock = Some(PathBuf::from(value(&mut i)?)),
            "--version" => opts.version = Some(value(&mut i)?),
            "--out" => opts.out = PathBuf::from(value(&mut i)?),
            "--report" => opts.report = PathBuf::from(value(&mut i)?),
            "--timestamp" => opts.timestamp = value(&mut i)?,
            "--help" | "-h" => return Ok(None),
            other => return Err(format!("unknown flag {other}")),
        }
        i += 1;
    }
    Ok(Some(opts))
}

#[derive(Default)]
struct Journal {
    lines: Vec<String>,
}

impl Journal {
    fn section(&mut self, title: &str) {
        self.lines.push(String::new());
        self.lines.push(format!("## {title}"));
    }

    fn note(&mut self, line: String) {
        self.lines.push(line);
    }
}

fn execute(opts: &Options, root: &Path, journal: &mut Journal) -> Result<(), String> {
    let (host_triple, host_kind) = host_target().ok_or_else(|| {
        format!(
            "this host ({}/{}) is not in the install matrix",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;

    let package_dir = opts
        .package
        .parent()
        .ok_or_else(|| format!("{} has no parent", opts.package.display()))?
        .to_path_buf();
    let package_version = read_package_version(&opts.package)?;
    let version = match &opts.version {
        Some(v) if v != &package_version => {
            return Err(format!(
                "--version {v} disagrees with the fused package version {package_version}"
            ));
        }
        Some(v) => v.clone(),
        None => package_version,
    };
    let kelson = resolve_binary(opts.kelson.as_deref(), root)?;

    if opts.out.exists() {
        std::fs::remove_dir_all(&opts.out).map_err(|e| {
            format!(
                "cannot clear the release-like dir {}: {e}",
                opts.out.display()
            )
        })?;
    }
    let dist = opts.out.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| format!("cannot create {}: {e}", dist.display()))?;

    // Bind before the manifest is generated: the base URL is the server's
    // real address, so every URL a consumer follows was resolved for real.
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("cannot bind the release server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("release server address: {e}"))?
        .port();
    let base_url = format!("http://127.0.0.1:{port}/download");

    journal.section("Run");
    journal.note(format!("- version: {version}"));
    journal.note(format!(
        "- host target: {host_triple} ({})",
        host_kind.extension()
    ));
    journal.note(format!(
        "- fused package: {}",
        display_rel(root, &opts.package)
    ));
    journal.note(format!("- binary: {}", display_rel(root, &kelson)));
    journal.note(format!("- base URL: {base_url}"));
    journal.note(format!("- fixture signing key: {KEY_ID}"));
    journal.note("- timestamp: ".to_string() + &opts.timestamp);

    journal.section("Staging");
    let (host_archive_name, _) = step(
        journal,
        "host archive",
        stage_host_archive(&kelson, &dist, &version, host_triple, host_kind),
    )?;
    step(
        journal,
        "placeholder archives",
        stage_placeholders(&dist, &version, host_triple),
    )?;

    let lock = opts
        .lock
        .clone()
        .or_else(|| {
            let fused = package_dir.join("Cargo.lock");
            fused.exists().then_some(fused)
        })
        .unwrap_or_else(|| root.join("Cargo.lock"));
    let sbom_name = format!("kelson-{version}.cdx.json");
    step(
        journal,
        "sbom",
        stage_sbom(&lock, &dist, &version, &sbom_name, &opts.timestamp),
    )?;

    let manifest = generate_install_manifest(
        &dist,
        &ManifestInputs {
            version: version.clone(),
            tag: format!("kelson/platform-v{version}"),
            channel: "stable".into(),
            base_url: base_url.clone(),
            features: vec!["ai".into(), "web-core".into()],
            capabilities: std::collections::BTreeMap::new(),
            external_budget: None,
            sbom: Some(sbom_name.clone()),
        },
    )
    .map_err(|e| e.to_string())?;
    let manifest_path = dist.join(INSTALL_MANIFEST_FILE);
    step(
        journal,
        "install manifest",
        write_install_manifest(&manifest_path, &manifest)
            .map(|_| format!("{} assets, sbom {sbom_name}", manifest.assets.len()))
            .map_err(|e| e.to_string()),
    )?;

    let keys_dir = opts.out.join("keys");
    let (key_path, trust_path) =
        step(journal, "signing fixture", write_signing_fixture(&keys_dir))?;
    let trust = TrustRoot::load(&trust_path).map_err(|e| format!("trust root: {e}"))?;

    let statement_name = format!("kelson-{version}.intoto.json");
    let statement_path = dist.join(&statement_name);
    step(
        journal,
        "provenance sign",
        provenance(&[
            "--manifest".into(),
            manifest_path.display().to_string(),
            "--dist".into(),
            dist.display().to_string(),
            "--out".into(),
            statement_path.display().to_string(),
            "--timestamp".into(),
            opts.timestamp.clone(),
            "--sign-key".into(),
            key_path.display().to_string(),
            "--key-id".into(),
            KEY_ID.into(),
        ])
        .map(|_| {
            format!(
                "{statement_name} + {}",
                signature_path(&statement_path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            )
        }),
    )?;
    step(
        journal,
        "provenance verify",
        provenance(&[
            "--manifest".into(),
            manifest_path.display().to_string(),
            "--dist".into(),
            dist.display().to_string(),
            "--out".into(),
            statement_path.display().to_string(),
            "--verify".into(),
            "--trust".into(),
            trust_path.display().to_string(),
        ])
        .map(|_| "byte-identical regeneration and signature against the trust root".to_string()),
    )?;

    let evidence = verify_install_release(&dist, &manifest_path, &manifest, Some(&trust))
        .map_err(|e| e.to_string())?;
    journal.section("Subjects (`verify_install_release`, signature required)");
    for subject in &evidence.subjects {
        journal.note(format!(
            "- {:?} {}: {:?}",
            subject.kind.label(),
            subject.name,
            subject.status
        ));
    }
    if !evidence.signature_checked || !evidence.provenance_verified || !evidence.is_complete(true) {
        return Err(format!(
            "the local chain is incomplete ({} mismatches, {} missing, signature_checked = {})",
            evidence.mismatches(),
            evidence.missing(),
            evidence.signature_checked
        ));
    }
    journal.note(format!(
        "- verdict: verified ({} subjects, {} archive(s), signature checked)",
        evidence.subjects.len(),
        manifest.assets.len()
    ));

    journal.section("Refusals");
    step(
        journal,
        "tampered archive",
        tampered_archive_refused(&dist, &manifest, &trust, &host_archive_name),
    )?;
    step(
        journal,
        "missing signature",
        missing_signature_refused(&dist, &manifest, &trust, &statement_name),
    )?;

    journal.section("Download (loopback release server)");
    let server =
        ReleaseServer::start(listener, dist.clone()).map_err(|e| format!("release server: {e}"))?;
    let downloaded = download_release(port, &base_url, &opts.out, journal)?;
    journal.note(format!(
        "- served {} request(s) from {}",
        server.served(),
        display_rel(root, &dist)
    ));

    journal.section("Install");
    let install_dir = opts.out.join("install");
    std::fs::create_dir_all(&install_dir)
        .map_err(|e| format!("cannot create {}: {e}", install_dir.display()))?;
    extract_archive(&downloaded.join(&host_archive_name), &install_dir)?;
    let installed = install_dir.join(host_kind.binary());
    if !installed.exists() {
        return Err(format!(
            "the archive did not contain {} (found a different layout)",
            host_kind.binary()
        ));
    }
    let version_output = run_capture(&installed, &["--version"], &install_dir)?;
    if !version_output.contains(&version) {
        return Err(format!(
            "installed `kelson --version` did not report {version}: {version_output}"
        ));
    }
    journal.note(format!(
        "- `kelson --version` -> {}",
        version_output.lines().next().unwrap_or("").trim()
    ));

    let smoke_dir = opts.out.join("smoke");
    if smoke_dir.exists() {
        std::fs::remove_dir_all(&smoke_dir)
            .map_err(|e| format!("cannot clear {}: {e}", smoke_dir.display()))?;
    }
    std::fs::create_dir_all(&smoke_dir)
        .map_err(|e| format!("cannot create {}: {e}", smoke_dir.display()))?;
    let new_output = run_capture(
        &installed,
        &[
            "new",
            "smoke",
            "--standalone",
            "--deps-root",
            package_dir
                .to_str()
                .ok_or("the fused package path is not UTF-8")?,
            "--description",
            "SDK-007 install smoke",
        ],
        &smoke_dir,
    )?;
    let generated = smoke_dir.join("smoke/Cargo.toml");
    let manifest_text = std::fs::read_to_string(&generated)
        .map_err(|e| format!("`kelson new` did not write {}: {e}", generated.display()))?;
    let parsed: toml::Value = manifest_text
        .parse()
        .map_err(|e| format!("the generated manifest does not parse: {e}"))?;
    let deps = parsed
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .ok_or("the generated manifest has no [dependencies]")?;
    let dep = deps
        .get("kelson")
        .ok_or("the generated manifest carries no kelson dependency")?;
    if deps.len() != 1 {
        return Err(format!(
            "the generated manifest carries {} dependencies; the one-door contract allows 1",
            deps.len()
        ));
    }
    let dep_path = dep
        .get("path")
        .and_then(toml::Value::as_str)
        .ok_or("the generated kelson dependency is not path-pinned")?;
    let expected = std::fs::canonicalize(&package_dir)
        .map_err(|e| format!("cannot canonicalize {}: {e}", package_dir.display()))?;
    let actual = std::fs::canonicalize(dep_path)
        .map_err(|e| format!("the generated dependency path {dep_path:?}: {e}"))?;
    if actual != expected {
        return Err(format!(
            "the generated dependency points at {}, not {}",
            actual.display(),
            expected.display()
        ));
    }
    if !new_output.contains("smoke") {
        return Err("`kelson new` printed no project listing".to_string());
    }
    journal.note(format!(
        "- `kelson new smoke --standalone --deps-root {}` wrote {} (one dependency, path-pinned)",
        display_rel(root, &package_dir),
        display_rel(root, &generated)
    ));

    Ok(())
}

trait Detail {
    fn detail(&self) -> String;
}

impl Detail for String {
    fn detail(&self) -> String {
        self.clone()
    }
}

impl Detail for (String, u64) {
    fn detail(&self) -> String {
        format!("{} ({} bytes)", self.0, self.1)
    }
}

impl Detail for (PathBuf, PathBuf) {
    fn detail(&self) -> String {
        format!("key {} + trust {}", self.0.display(), self.1.display())
    }
}

fn step<T: Detail>(
    journal: &mut Journal,
    name: &str,
    result: Result<T, String>,
) -> Result<T, String> {
    match result {
        Ok(value) => {
            journal
                .lines
                .push(format!("- PASS {name}: {}", value.detail()));
            Ok(value)
        }
        Err(message) => {
            journal.lines.push(format!("- FAIL {name}: {message}"));
            Err(format!("{name}: {message}"))
        }
    }
}

fn host_target() -> Option<(&'static str, ArchiveKind)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some(("x86_64-pc-windows-msvc", ArchiveKind::Zip)),
        ("linux", "x86_64") => Some(("x86_64-unknown-linux-gnu", ArchiveKind::TarGz)),
        ("linux", "aarch64") => Some(("aarch64-unknown-linux-gnu", ArchiveKind::TarGz)),
        ("macos", "x86_64") => Some(("x86_64-apple-darwin", ArchiveKind::TarGz)),
        ("macos", "aarch64") => Some(("aarch64-apple-darwin", ArchiveKind::TarGz)),
        _ => None,
    }
}

pub(crate) fn read_package_version(path: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("fused manifest {}: {e}", path.display()))?;
    let doc: toml::Value = raw
        .parse()
        .map_err(|e| format!("fused manifest {} is not TOML: {e}", path.display()))?;
    let package = doc
        .get("package")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("fused manifest {} has no [package]", path.display()))?;
    let name = package
        .get("name")
        .and_then(toml::Value::as_str)
        .ok_or("fused manifest has no package name")?;
    if name != "kelson" {
        return Err(format!(
            "fused manifest names package {name:?}, expected \"kelson\""
        ));
    }
    package
        .get("version")
        .and_then(toml::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "fused manifest has no version".to_string())
}

pub(crate) fn resolve_binary(explicit: Option<&Path>, root: &Path) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        if !path.exists() {
            return Err(format!("--kelson {} does not exist", path.display()));
        }
        return Ok(path.to_path_buf());
    }
    let suffix = std::env::consts::EXE_SUFFIX;
    let candidates = [
        root.join(format!("target/w23/fused-target/debug/kelson{suffix}")),
        root.join(format!("target/w23/fused-target/release/kelson{suffix}")),
        root.join(format!("target/debug/kelson{suffix}")),
        root.join(format!("target/release/kelson{suffix}")),
    ];
    candidates
        .into_iter()
        .find(|path| path.exists())
        .ok_or_else(|| {
            "no kelson binary found; pass --kelson <binary> (build the fused package: \
             `cargo build --manifest-path target/fuse/kelson/Cargo.toml --target-dir \
             target/w23/fused-target`)"
                .to_string()
        })
}

fn stage_host_archive(
    binary: &Path,
    dist: &Path,
    version: &str,
    triple: &str,
    kind: ArchiveKind,
) -> Result<(String, u64), String> {
    let name = asset_file_name(version, triple, kind);
    let member = binary
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no UTF-8 file name", binary.display()))?;
    if member != kind.binary() {
        return Err(format!(
            "binary {member:?} must be named {:?} inside a {} archive",
            kind.binary(),
            kind.extension()
        ));
    }
    let dir = binary
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", binary.display()))?;
    create_archive(&dist.join(&name), member, dir)?;
    let size = std::fs::metadata(dist.join(&name))
        .map_err(|e| format!("cannot stat {name}: {e}"))?
        .len();
    if size == 0 {
        return Err(format!("{name} is empty"));
    }
    Ok((name, size))
}

fn stage_placeholders(dist: &Path, version: &str, host_triple: &str) -> Result<String, String> {
    let mut written = 0;
    for target in SUPPORTED_TARGETS {
        if target.triple == host_triple {
            continue;
        }
        let name = asset_file_name(version, target.triple, target.kind);
        let body = format!(
            "placeholder archive for {}\nSDK-007 proves the manifest and provenance path for every\nmatrix entry. Only {host_triple} is a real build on this host.\n",
            target.triple
        );
        std::fs::write(dist.join(&name), body).map_err(|e| format!("cannot write {name}: {e}"))?;
        written += 1;
    }
    Ok(format!(
        "{written} labelled placeholder(s), host target excluded"
    ))
}

fn stage_sbom(
    lock: &Path,
    dist: &Path,
    version: &str,
    name: &str,
    timestamp: &str,
) -> Result<String, String> {
    let raw = std::fs::read_to_string(lock)
        .map_err(|e| format!("cannot read lock {}: {e}", lock.display()))?;
    let (json, components) = build_sbom(&raw, "kelson", version, timestamp)?;
    std::fs::write(dist.join(name), json).map_err(|e| format!("cannot write {name}: {e}"))?;
    Ok(format!(
        "{name} ({components} components from {})",
        lock.display()
    ))
}

/// A PKCS#8 v1 PrivateKeyInfo wrapping a raw Ed25519 seed: the document
/// `--sign-key` reads. The seed is fixed so a rerun stages identical keys.
fn pkcs8_der(seed: &[u8; 32]) -> Vec<u8> {
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    der.extend_from_slice(seed);
    der
}

fn write_signing_fixture(dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let seed = [23u8; 32];
    let key = SigningKey::from_seed(&seed).map_err(|e| e.to_string())?;
    let key_path = dir.join("release-signing.der");
    std::fs::write(&key_path, pkcs8_der(&seed))
        .map_err(|e| format!("cannot write {}: {e}", key_path.display()))?;
    let trust_path = dir.join("release-signing.toml");
    std::fs::write(
        &trust_path,
        format!(
            "# SDK-007 fixture key: not a released signing key.\n[policy]\nmode = \"enforce\"\n[roles]\nrelease = [\"{KEY_ID}\"]\n[[key]]\nid = \"{KEY_ID}\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        ),
    )
    .map_err(|e| format!("cannot write {}: {e}", trust_path.display()))?;
    Ok((key_path, trust_path))
}

fn provenance(args: &[String]) -> Result<(), String> {
    let code = crate::provenance::run(args, Path::new("."));
    if code == ExitCode::SUCCESS {
        Ok(())
    } else {
        Err("the provenance command failed (see its lines above)".to_string())
    }
}

fn tampered_archive_refused(
    dist: &Path,
    manifest: &eghil_deployment::install::InstallManifest,
    trust: &TrustRoot,
    host_archive: &str,
) -> Result<String, String> {
    let copy = dist.with_file_name("tampered");
    if copy.exists() {
        std::fs::remove_dir_all(&copy)
            .map_err(|e| format!("cannot clear {}: {e}", copy.display()))?;
    }
    copy_tree(dist, &copy)?;
    let path = copy.join(host_archive);
    let mut bytes = std::fs::read(&path).map_err(|e| format!("cannot read {host_archive}: {e}"))?;
    bytes.push(0);
    std::fs::write(&path, bytes).map_err(|e| format!("cannot tamper {host_archive}: {e}"))?;
    let manifest_path = copy.join(INSTALL_MANIFEST_FILE);
    let evidence = verify_install_release(&copy, &manifest_path, manifest, Some(trust))
        .map_err(|e| e.to_string())?;
    if evidence.is_complete(true) || evidence.mismatches() == 0 {
        return Err("a tampered archive still verified — the chain is blind".to_string());
    }
    Ok(format!(
        "{host_archive} +1 byte -> {} digest mismatch(es), is_complete(true) = false",
        evidence.mismatches()
    ))
}

fn missing_signature_refused(
    dist: &Path,
    manifest: &eghil_deployment::install::InstallManifest,
    trust: &TrustRoot,
    statement_name: &str,
) -> Result<String, String> {
    let copy = dist.with_file_name("unsigned");
    if copy.exists() {
        std::fs::remove_dir_all(&copy)
            .map_err(|e| format!("cannot clear {}: {e}", copy.display()))?;
    }
    copy_tree(dist, &copy)?;
    let statement = copy.join(statement_name);
    let sig = signature_path(&statement);
    std::fs::remove_file(&sig).map_err(|e| format!("cannot remove {}: {e}", sig.display()))?;
    let manifest_path = copy.join(INSTALL_MANIFEST_FILE);
    let evidence = verify_install_release(&copy, &manifest_path, manifest, Some(trust))
        .map_err(|e| e.to_string())?;
    if evidence.provenance_verified || evidence.is_complete(true) {
        return Err("a statement without its signature still verified".to_string());
    }
    Ok(format!(
        "{statement_name} present, {} missing -> provenance_verified = false, is_complete(true) = false",
        sig.file_name().unwrap_or_default().to_string_lossy()
    ))
}

fn download_release(
    port: u16,
    base_url: &str,
    out: &Path,
    journal: &mut Journal,
) -> Result<PathBuf, String> {
    let dir = out.join("downloaded");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;

    let manifest_bytes = http_get(port, &format!("{base_url}/{INSTALL_MANIFEST_FILE}"))?;
    std::fs::write(dir.join(INSTALL_MANIFEST_FILE), &manifest_bytes)
        .map_err(|e| format!("cannot keep the downloaded manifest: {e}"))?;
    let raw = String::from_utf8(manifest_bytes)
        .map_err(|e| format!("downloaded manifest is not UTF-8: {e}"))?;
    let manifest = parse_install_manifest(&raw).map_err(|e| e.to_string())?;
    journal.note(format!(
        "- {INSTALL_MANIFEST_FILE}: downloaded, schema {}",
        manifest.schema
    ));

    for asset in &manifest.assets {
        let path = url_path(&asset.url)?;
        let bytes = http_get(port, &path)?;
        if bytes.len() as u64 != asset.size {
            return Err(format!(
                "{}: {} bytes downloaded, the manifest records {}",
                asset.target,
                bytes.len(),
                asset.size
            ));
        }
        let digest = sha256_hex(&bytes);
        if digest != asset.sha256 {
            return Err(format!(
                "{}: downloaded bytes hash to {digest}, the manifest records {}",
                asset.target, asset.sha256
            ));
        }
        let name = asset_file_name(&manifest.version, &asset.target, asset.kind);
        std::fs::write(dir.join(&name), bytes).map_err(|e| format!("cannot keep {name}: {e}"))?;
        journal.note(format!(
            "- {} ({} bytes): digest matches {}",
            name,
            asset.size,
            &asset.sha256[..12]
        ));
    }

    let sbom = manifest
        .sbom
        .as_ref()
        .ok_or("the downloaded manifest carries no sbom evidence")?;
    let bytes = http_get(port, &format!("{base_url}/{}", sbom.file))?;
    let digest = sha256_hex(&bytes);
    if digest != sbom.sha256 {
        return Err(format!(
            "{}: downloaded bytes hash to {digest}, the manifest records {}",
            sbom.file, sbom.sha256
        ));
    }
    std::fs::write(dir.join(&sbom.file), bytes)
        .map_err(|e| format!("cannot keep {}: {e}", sbom.file))?;
    journal.note(format!(
        "- {}: digest matches {}",
        sbom.file,
        &sbom.sha256[..12]
    ));

    let statement_name = format!("kelson-{}.intoto.json", manifest.version);
    let statement = http_get(port, &format!("{base_url}/{statement_name}"))?;
    let envelope_bytes = http_get(port, &format!("{base_url}/{statement_name}.sig"))?;
    let envelope_raw = String::from_utf8(envelope_bytes)
        .map_err(|e| format!("the downloaded signature is not UTF-8: {e}"))?;
    let envelope =
        SignatureEnvelope::parse(&envelope_raw).map_err(|e| format!("signature: {e}"))?;
    let trust_path = out.join("keys/release-signing.toml");
    let trust = TrustRoot::load(&trust_path).map_err(|e| format!("trust root: {e}"))?;
    envelope
        .verify(&trust, &statement)
        .map_err(|e| format!("the downloaded statement signature is not valid: {e}"))?;
    let key_id = envelope.key_id.clone();
    std::fs::write(dir.join(&statement_name), &statement)
        .map_err(|e| format!("cannot keep {statement_name}: {e}"))?;
    std::fs::write(dir.join(format!("{statement_name}.sig")), envelope_raw)
        .map_err(|e| format!("cannot keep the signature: {e}"))?;
    journal.note(format!(
        "- {statement_name} + .sig: signature verified against key {key_id}"
    ));

    Ok(dir)
}

/// The request path of an absolute http(s) URL (`/download/<name>`).
fn url_path(url: &str) -> Result<String, String> {
    let rest = url
        .split_once("://")
        .ok_or_else(|| format!("{url:?} has no scheme"))?
        .1;
    match rest.find('/') {
        Some(index) => Ok(rest[index..].to_string()),
        None => Ok("/".to_string()),
    }
}

fn http_get(port: u16, path: &str) -> Result<Vec<u8>, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("connect to the release server: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| format!("GET {path}: {e}"))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("GET {path}: {e}"))?;
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| format!("GET {path}: no header terminator"))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    if !head.starts_with("HTTP/1.1 200") {
        let status = head.lines().next().unwrap_or("").trim().to_string();
        return Err(format!("GET {path}: {status}"));
    }
    Ok(raw[split + 4..].to_vec())
}

/// A minimal one-connection-at-a-time HTTP server over the release-like
/// directory. Only plain file names in the directory are served: the request
/// path's last segment is taken and nothing is resolved.
struct ReleaseServer {
    port: u16,
    stop: Arc<AtomicBool>,
    served: Arc<AtomicUsize>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ReleaseServer {
    fn start(listener: TcpListener, dist: PathBuf) -> std::io::Result<ReleaseServer> {
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let served = Arc::new(AtomicUsize::new(0));
        let thread_stop = Arc::clone(&stop);
        let thread_served = Arc::clone(&served);
        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if serve_one(stream, &dist).is_ok() {
                            thread_served.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(ReleaseServer {
            port,
            stop,
            served,
            handle: Some(handle),
        })
    }

    fn served(&self) -> usize {
        self.served.load(Ordering::Relaxed)
    }
}

impl Drop for ReleaseServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_one(mut stream: TcpStream, dist: &Path) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&chunk[..n]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if request.len() > 16 * 1024 {
            break;
        }
    }
    let head = String::from_utf8_lossy(&request);
    let path = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let member = path.rsplit('/').next().unwrap_or("");
    let body = if member.is_empty() || member == "." || member == ".." || member.contains('\\') {
        None
    } else {
        std::fs::read(dist.join(member)).ok()
    };
    match body {
        Some(bytes) => {
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )?;
            stream.write_all(&bytes)
        }
        None => {
            write!(
                stream,
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
        }
    }
}

fn create_archive(archive: &Path, member: &str, cwd: &Path) -> Result<(), String> {
    let output = Command::new(tar_exe())
        .args(["-a", "-c", "-f"])
        .arg(archive)
        .arg(member)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("cannot run tar: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "tar failed to create {}: {}",
            archive.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn extract_archive(archive: &Path, into: &Path) -> Result<(), String> {
    let output = Command::new(tar_exe())
        .arg("-x")
        .arg("-f")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .output()
        .map_err(|e| format!("cannot run tar: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "tar failed to extract {}: {}",
            archive.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// bsdtar (which ships as `tar.exe` on Windows) understands `-a` and zip;
/// GNU tar handles tar.gz on the Unix targets. On Windows the absolute
/// System32 path is used so a GNU tar earlier on PATH cannot shadow it.
fn tar_exe() -> PathBuf {
    #[cfg(windows)]
    {
        let candidate = PathBuf::from(r"C:\Windows\System32\tar.exe");
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from("tar")
}

pub(crate) fn run_capture(binary: &Path, args: &[&str], cwd: &Path) -> Result<String, String> {
    let output = Command::new(binary)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if !output.status.success() {
        return Err(format!(
            "{} {} failed ({}): {}{}",
            binary.display(),
            args.join(" "),
            output.status,
            stdout.trim(),
            stderr.trim()
        ));
    }
    Ok(format!("{stdout}{stderr}"))
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("cannot list {}: {e}", from.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)
                .map_err(|e| format!("cannot copy {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Totals across EVERY `cargo test` target line. The last line alone is the
/// doc-test target, which reports 0 passed even when the crate's unit tests
/// ran, so reading only it would under-claim the proof.
pub(crate) fn summary_line(output: &str) -> String {
    let results: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("test result:"))
        .collect();
    if results.is_empty() {
        return "no test result line (a build-only project)".to_string();
    }
    let mut passed = 0usize;
    let mut failed = 0usize;
    for line in &results {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        for window in tokens.windows(2) {
            // `cargo test` ends the line at the last field, so the final
            // counter carries no `;`.
            match window[1].trim_end_matches(';') {
                "passed" => passed += window[0].parse().unwrap_or(0),
                "failed" => failed += window[0].parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    format!(
        "{passed} passed; {failed} failed across {} target(s)",
        results.len()
    )
}

pub(crate) fn display_rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn write_report(path: &Path, journal: &Journal, ok: bool) -> Result<(), String> {
    let mut out = String::new();
    out.push_str("# Install verification log (SDK-007)\n\n");
    out.push_str(
        "Generated by `cargo xtask install-verify`: every verdict below comes from the\n\
         run that produced this file. The release-like directory is local and the\n\
         signing key is a fixture key, not a released one.\n",
    );
    out.push_str(&format!(
        "\nResult: **{}**\n",
        if ok { "PASS" } else { "FAIL" }
    ));
    for line in &journal.lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(
        "\n## Notes\n\n\
         - Only the host archive is a real archive. The other matrix entries are\n\
         labelled placeholders: this run proves the manifest, provenance and\n\
         verification path for every entry, not cross-platform builds.\n\
         - The `attestation-signature-verification` claim is enforced by the\n\
         chain verified here: `verify_install_release` demands the detached\n\
         signature when a trust root is supplied, and a missing or forged one\n\
         is a failed subject, never a pass.\n\
         - A real crates.io/GitHub release run is owner action (tag + upload);\n\
         the signing key used here is a fixture and must never sign a release.\n",
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_line_totals_every_test_target() {
        let output = "running 1 test\n\ntest result: ok. 1 passed; 0 failed\n";
        assert_eq!(
            summary_line(output),
            "1 passed; 0 failed across 1 target(s)"
        );
        // The doc-test target is last and reports 0: reading only it would say
        // the lane proved nothing when its unit test passed.
        let two = "test result: ok. 1 passed; 0 failed; 0 ignored\n\
                   test result: ok. 0 passed; 0 failed; 0 ignored\n";
        assert_eq!(summary_line(two), "1 passed; 0 failed across 2 target(s)");
        let red = "test result: FAILED. 1 passed; 2 failed\n";
        assert_eq!(summary_line(red), "1 passed; 2 failed across 1 target(s)");
        assert_eq!(
            summary_line("Compiling...\nFinished"),
            "no test result line (a build-only project)"
        );
    }

    #[test]
    fn the_host_target_is_in_the_install_matrix() {
        let (triple, kind) = host_target().expect("this host is a supported build target");
        let target = SUPPORTED_TARGETS
            .iter()
            .find(|target| target.triple == triple)
            .expect("the host triple is in the matrix");
        assert_eq!(target.kind, kind);
    }

    #[test]
    fn the_fixture_key_is_a_pkcs8_document_the_signer_reads() {
        let der = pkcs8_der(&[5u8; 32]);
        assert_eq!(der.len(), 48);
        let from_document = SigningKey::from_pkcs8_der(&der).unwrap();
        let from_seed = SigningKey::from_seed(&[5u8; 32]).unwrap();
        assert_eq!(from_document.public_key_hex(), from_seed.public_key_hex());
    }

    #[test]
    fn a_url_resolves_to_its_request_path() {
        assert_eq!(
            url_path("http://127.0.0.1:9/download/kelson-0.1.0-x.zip").unwrap(),
            "/download/kelson-0.1.0-x.zip"
        );
        assert_eq!(url_path("http://127.0.0.1:9").unwrap(), "/");
        assert!(url_path("kelson.zip").is_err());
    }

    #[test]
    fn the_loopback_server_serves_plain_files_and_refuses_nothing_else() {
        let dir = std::env::temp_dir().join(format!(
            "kelson-install-verify-server-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("asset.bin"), b"asset bytes").unwrap();
        std::fs::write(dir.with_file_name("outside.bin"), b"secret").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = ReleaseServer::start(listener, dir.clone()).unwrap();
        let port = server.port;

        assert_eq!(
            http_get(port, "/download/asset.bin").unwrap(),
            b"asset bytes"
        );
        let stray = std::fs::read(dir.with_file_name("outside.bin")).unwrap();
        assert_eq!(stray, b"secret");
        assert!(
            http_get(port, "/download/../outside.bin").is_err(),
            "only plain members of the release directory are served"
        );
        assert!(http_get(port, "/missing.bin").is_err());

        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(dir.with_file_name("outside.bin"));
    }

    #[test]
    fn the_report_carries_the_result_and_every_line() {
        let dir = std::env::temp_dir().join(format!(
            "kelson-install-verify-report-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let report = dir.join("report.md");
        let mut journal = Journal::default();
        journal.section("Run");
        journal.note("- PASS staging".into());
        write_report(&report, &journal, false).unwrap();
        let raw = std::fs::read_to_string(&report).unwrap();
        assert!(raw.contains("Result: **FAIL**"), "{raw}");
        assert!(raw.contains("- PASS staging"), "{raw}");
        assert!(raw.contains("attestation-signature-verification"), "{raw}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
