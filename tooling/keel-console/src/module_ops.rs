//! `kelson module …` — the operator-visible module lifecycle surface (RF16).
//!
//! Split by what the verb can reach, because the two halves live in different
//! places. `install`, `verify`, `audit`, `revoke` and `rollback` read and write
//! files the operator owns; `activate` and `disable` move serving state that
//! only the running host holds, so they call the host's existing
//! `POST /admin/modules[/activate]` edge with an operator bearer rather than
//! inventing a second control channel. The serving plane's activation handle is
//! an `Arc` inside the process (`ServingActivation` is sealed), so a CLI in
//! another process can never reach it — HTTP is the only edge that exists.
//!
//! `degrade` and `recover` stay on that HTTP edge and are not wrapped here:
//! RF16 names install, verify, activate, disable, revoke, rollback and audit.

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use clap::Subcommand;
use keel_deployment::ports::ModulePort;
use keel_integrity::signature::{TrustRoot, TRUST_ROOT_FILE};
use keel_registry::{PackageIndex, WasmModuleEntry};
use serde_json::Value;

/// Where the demo host listens by default (`config/dev.toml`).
pub const DEFAULT_HOST: &str = "http://127.0.0.1:8180";
/// Bearer the operator supplies; the control edge grants nothing anonymously.
pub const OPERATOR_TOKEN_ENV: &str = "KELSON_OPERATOR_TOKEN";

#[derive(Subcommand)]
pub enum ModuleCmd {
    /// Index a compiled WASM module so the host discovers it at boot. Runs the
    /// same gate discovery runs (`wasm_manifest`: sidecar identity, binary
    /// presence, the ADR 0034 attestation, a non-empty capability set) before
    /// a byte joins the index.
    Install {
        /// Root-relative path to the `.wasm` / `.wat` artifact.
        path: String,
        /// Root-relative path to the reviewed sidecar (`module.toml` shape).
        #[arg(long)]
        sidecar: String,
        /// Root-relative attestation statement. Defaults to `attestation.json`
        /// beside the artifact when one is there.
        #[arg(long)]
        attestation: Option<String>,
    },
    /// Check every indexed module against the gates the host would apply, and
    /// the pins boot enforces. Fail-closed: any unusable entry exits non-zero.
    Verify {
        /// Check one module by name instead of all of them.
        #[arg(long)]
        module: Option<String>,
    },
    /// Print the activation journal — what was prepared, activated, converged,
    /// rejected or epoch-raised, with epoch and generation per record.
    Audit,
    /// Add a key id to `[policy].revoked_keys` in the workspace trust root, so
    /// every artifact that key signed is refused from the next gate onward.
    Revoke {
        /// Key id as it appears in `[[key]].id`.
        key: String,
        /// Print the root that would be written; change nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Restore the module pins from a `kelson promote` checkpoint — the WASM
    /// dimension of a rollback, without touching config, migrations or jobs.
    Rollback {
        /// Checkpoint to restore (default storage/framework/promotion.checkpoint.json).
        #[arg(long)]
        checkpoint: Option<String>,
        /// Show the pins that would be written; change nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Ask a running host to publish an indexed module's bytes. The host stages,
    /// reserves against the generation it is currently serving, and publishes.
    Activate {
        /// Module name as `packages.toml` indexes it (`[[wasm]].name`).
        name: String,
        /// Generation the request is staged against. Defaults to the host's
        /// live generation, read from `/__runtime/status`.
        #[arg(long)]
        expected_generation: Option<u64>,
        /// Host base URL.
        #[arg(long)]
        url: Option<String>,
        /// Operator bearer; defaults to `KELSON_OPERATOR_TOKEN`.
        #[arg(long)]
        token: Option<String>,
    },
    /// Ask a running host to disable a tracked module through its registry
    /// transition rules.
    Disable {
        /// Module name as the registry keys it (e.g. `config`).
        name: String,
        /// Host base URL.
        #[arg(long)]
        url: Option<String>,
        /// Operator bearer; defaults to `KELSON_OPERATOR_TOKEN`.
        #[arg(long)]
        token: Option<String>,
    },
}

pub fn dispatch(what: ModuleCmd) -> anyhow::Result<ExitCode> {
    match what {
        ModuleCmd::Install {
            path,
            sidecar,
            attestation,
        } => install(
            &crate::workspace_root()?,
            &path,
            &sidecar,
            attestation.as_deref(),
        ),
        ModuleCmd::Verify { module } => verify(&crate::workspace_root()?, module.as_deref()),
        ModuleCmd::Audit => audit(&crate::workspace_root()?),
        ModuleCmd::Revoke { key, dry_run } => revoke(&crate::workspace_root()?, &key, dry_run),
        ModuleCmd::Rollback {
            checkpoint,
            dry_run,
        } => crate::rt(rollback(
            &crate::workspace_root()?,
            checkpoint.as_deref(),
            dry_run,
        )),
        ModuleCmd::Activate {
            name,
            expected_generation,
            url,
            token,
        } => {
            let token = token.or_else(crate::operator_token);
            activate(
                &name,
                expected_generation,
                url.as_deref().unwrap_or(DEFAULT_HOST),
                token.as_deref(),
            )
        }
        ModuleCmd::Disable { name, url, token } => {
            let token = token.or_else(crate::operator_token);
            disable(&name, url.as_deref().unwrap_or(DEFAULT_HOST), token.as_deref())
        }
    }
}

// ------------------------------------------------------------------ install

/// Index one module. The `wasm_manifest` call is the whole gate — sidecar
/// identity and version against the entry, binary presence, the attestation
/// rule, and a non-empty capability set — so indexing a module the host would
/// refuse is impossible from here, the same way `pkg:add` cannot index a
/// package discovery would refuse.
pub fn install(
    root: &Path,
    path: &str,
    sidecar: &str,
    attestation: Option<&str>,
) -> anyhow::Result<ExitCode> {
    let artifact = PackageIndex::resolve_path(root, path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let manifest_path =
        PackageIndex::resolve_path(root, sidecar).map_err(|e| anyhow::anyhow!("{e}"))?;
    let raw = std::fs::read_to_string(&manifest_path)
        .map_err(|e| anyhow::anyhow!("{}: {e}", manifest_path.display()))?;
    let manifest = keel_registry::ModuleManifest::from_toml(&raw)
        .map_err(|v| anyhow::anyhow!("{}: {}", manifest_path.display(), v.message))?;
    let name = manifest.name().to_string();
    let version = manifest.module.version.clone();

    let index = PackageIndex::load(root).map_err(|e| anyhow::anyhow!("{e}"))?;
    if index.contains_name(&name) {
        anyhow::bail!("module {name} is already indexed (kelson module verify / pkg:list)");
    }

    // Conventional location first (`PACKAGE_ATTESTATION_FILE` beside the
    // bytes), because a shipped bundle already puts it there.
    let declared = match attestation {
        Some(path) => Some(path.to_string()),
        None => {
            let guess = artifact
                .parent()
                .map(|dir| dir.join(keel_registry::PACKAGE_ATTESTATION_FILE));
            // Index paths are portable (`/`), not platform-native: the entry
            // outlives this machine and every other caller resolves it.
            guess
                .filter(|p| p.is_file())
                .and_then(|p| {
                    p.strip_prefix(root)
                        .ok()
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                })
        }
    };
    let entry = WasmModuleEntry {
        name: name.clone(),
        version: version.clone(),
        path: path.to_string(),
        manifest: sidecar.to_string(),
        attestation: declared,
    };
    // Discovery's own gate, before the entry joins the index.
    index
        .wasm_manifest(root, &entry)
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // A pin that refuses these bytes would refuse boot, so refuse the install
    // instead of leaving a boot-time surprise behind.
    let pins = PackageIndex::module_pins(root).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut candidate = index.clone();
    candidate.wasm.push(entry);
    candidate
        .verify_pins_against_index(&pins)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    candidate.save(root).map_err(|e| anyhow::anyhow!("{e}"))?;

    println!(
        "module {name} v{version} indexed -> {} (path={path})",
        PackageIndex::packages_path(root).display()
    );
    println!("the host discovers it at boot; `kelson module activate {name}` moves a running one");
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------------------- verify

/// Every indexed module through the gates discovery applies, plus the pins
/// boot enforces. Fail-closed like `pkg:list`: print the full picture, then
/// exit non-zero so CI can gate on it.
pub fn verify(root: &Path, only: Option<&str>) -> anyhow::Result<ExitCode> {
    let index = PackageIndex::load(root).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut broken = false;
    let mut seen = 0usize;
    for entry in &index.wasm {
        if only.is_some_and(|name| name != entry.name) {
            continue;
        }
        seen += 1;
        match index.wasm_manifest(root, entry) {
            Ok(manifest) => println!(
                "  {:<20} v{:<10} path={:<44} capabilities={} ok",
                entry.name,
                entry.version,
                entry.path,
                manifest.capabilities.len()
            ),
            Err(err) => {
                broken = true;
                println!(
                    "  {:<20} v{:<10} path={:<44} REFUSED: {err}",
                    entry.name, entry.version, entry.path
                );
            }
        }
    }
    if let Some(name) = only {
        if seen == 0 {
            anyhow::bail!("no module named {name} is indexed (kelson pkg:list)");
        }
    } else if index.wasm.is_empty() {
        println!("  (no wasm modules indexed)");
    }

    match index.verify_pinned_boot(root) {
        Ok(0) => println!("pins: none declared"),
        Ok(n) => println!("pins: {n} verified against the installed index"),
        Err(err) => {
            broken = true;
            println!("pins: REFUSED: {err}");
        }
    }
    println!(
        "modules: {seen} checked ({})",
        if broken { "NOT usable" } else { "usable" }
    );
    Ok(if broken {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

// -------------------------------------------------------------------- audit

/// The activation journal, in the order it was written. A journal that cannot
/// be read is a journal that cannot be trusted, so an unreadable one fails
/// rather than reporting a partial history.
pub fn audit(root: &Path) -> anyhow::Result<ExitCode> {
    let journal = keel_runtime_control::Journal::under(root);
    let log = journal
        .read()
        .map_err(|e| anyhow::anyhow!("{}: {e}", journal.path().display()))?;
    for record in &log.records {
        let hash = &record.hash;
        let short = &hash[..hash.len().min(16)];
        println!(
            "  {:<12} epoch={:<4} generation={:<4} hash={short}",
            format!("{:?}", record.event).to_lowercase(),
            record.epoch.value(),
            record.generation
        );
    }
    if let Some(tail) = &log.discarded_tail {
        println!(
            "  (discarded {} bytes of torn final line: never durable, never replayed)",
            tail.len()
        );
    }
    println!(
        "journal: {} records at {}",
        log.records.len(),
        journal.path().display()
    );
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------------------- revoke

/// Append a key id to `[policy].revoked_keys`. The rendered document is
/// re-parsed through `TrustRoot::from_toml` before it is written and the
/// parsed root is asked `is_revoked` after — so a write that would not
/// actually revoke the key is refused rather than reported as success.
pub fn revoke(root: &Path, key_id: &str, dry_run: bool) -> anyhow::Result<ExitCode> {
    let path = root.join(TRUST_ROOT_FILE);
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        anyhow::anyhow!("{}: {e} (no trust root, so no key to revoke)", path.display())
    })?;
    let mut doc: toml::Value = raw
        .parse()
        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let table = doc
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("{}: the document is not a table", path.display()))?;
    let policy = table
        .entry("policy".to_string())
        .or_insert_with(|| toml::Value::Table(Default::default()))
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("{}: [policy] is not a table", path.display()))?;
    let items = policy
        .entry("revoked_keys".to_string())
        .or_insert_with(|| toml::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("{}: [policy].revoked_keys is not an array", path.display()))?;
    let already = items.iter().any(|item| item.as_str() == Some(key_id));
    if !already {
        items.push(toml::Value::String(key_id.to_string()));
    }

    let rendered = toml::to_string_pretty(&doc)
        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let parsed = TrustRoot::from_toml(&rendered)
        .map_err(|e| anyhow::anyhow!("{}: refusing to write an unparseable trust root: {}", path.display(), e.message))?;
    if !parsed.is_revoked(key_id) {
        anyhow::bail!(
            "{}: {key_id} did not land in [policy].revoked_keys; refusing the write",
            path.display()
        );
    }

    if dry_run {
        println!("{rendered}");
        println!("(dry run: {key_id} would be revoked in {})", path.display());
        return Ok(ExitCode::SUCCESS);
    }
    if already {
        println!("{key_id} is already revoked in {} (nothing written)", path.display());
        return Ok(ExitCode::SUCCESS);
    }
    std::fs::write(&path, rendered).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    println!("{key_id} revoked -> {}", path.display());
    println!("a host reads the root at its next gate; `kelson module verify` shows what it refuses");
    Ok(ExitCode::SUCCESS)
}

// ----------------------------------------------------------------- rollback

/// Restore only the WASM dimension from a promotion checkpoint: the pins
/// `kelson promote` saved before it moved anything. The target is verified
/// against the installed index first — a pin naming bytes that are not
/// installed would make the next boot refuse, so it is refused here instead.
pub async fn rollback(
    root: &Path,
    checkpoint: Option<&str>,
    dry_run: bool,
) -> anyhow::Result<ExitCode> {
    let path = crate::promotion::resolve(root, checkpoint, crate::promotion::CHECKPOINT_PATH);
    let target =
        crate::promotion::load_checkpoint(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let index = PackageIndex::load(root).map_err(|e| anyhow::anyhow!("{e}"))?;
    let verified = index
        .verify_pins_against_index(&target.module_versions)
        .map_err(|e| anyhow::anyhow!("checkpoint refuses: {e}"))?;

    if dry_run {
        println!("checkpoint: {}", path.display());
        println!(
            "{}",
            serde_json::to_string_pretty(&target.module_versions)
                .map_err(|e| anyhow::anyhow!("{e}"))?
        );
        println!("(dry run: {verified} pins would be written)");
        return Ok(ExitCode::SUCCESS);
    }

    let adapter = crate::promotion::ModulePinAdapter::new(root);
    let changed = adapter
        .pin_versions(&target.module_versions)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!(
        "{changed} pin(s) written, {verified} verified against the index -> {}",
        root.join(keel_registry::MODULE_PINS_PATH).display()
    );
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------- live host (HTTP)

fn client() -> anyhow::Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(format!("kelson/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| anyhow::anyhow!("cannot build the HTTP client: {e}"))
}

fn operator_token(token: Option<&str>) -> anyhow::Result<String> {
    token
        .map(str::to_string)
        .filter(|token| !token.trim().is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no operator bearer: pass --token or set {OPERATOR_TOKEN_ENV} \
                 (module control grants nothing anonymously)"
            )
        })
}

fn envelope(response: reqwest::blocking::Response, url: &str) -> anyhow::Result<Value> {
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!("{url} answered HTTP {status}: {text}");
    }
    let body: Value = serde_json::from_str(&text)
        .map_err(|e| anyhow::anyhow!("{url}: not JSON: {e}: {text}"))?;
    Ok(body.get("data").cloned().unwrap_or(body))
}

/// The generation a host is serving now, from the open status surface.
fn live_generation(host: &str) -> anyhow::Result<u64> {
    let url = format!("{}/__runtime/status", host.trim_end_matches('/'));
    let body = envelope(
        client()?
            .get(&url)
            .send()
            .map_err(|e| anyhow::anyhow!("{url}: {e}"))?,
        &url,
    )?;
    body.get("generation")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("{url}: no generation in the status body"))
}

pub fn activate(
    name: &str,
    expected_generation: Option<u64>,
    host: &str,
    token: Option<&str>,
) -> anyhow::Result<ExitCode> {
    let token = operator_token(token)?;
    let expected = match expected_generation {
        Some(generation) => generation,
        None => live_generation(host)?,
    };
    let url = format!("{}/admin/modules/activate", host.trim_end_matches('/'));
    let body = envelope(
        client()?
            .post(&url)
            .bearer_auth(&token)
            .json(&serde_json::json!({
                "name": name,
                "expected_generation": expected,
            }))
            .send()
            .map_err(|e| anyhow::anyhow!("{url}: {e}"))?,
        &url,
    )?;
    println!(
        "{name} activated against generation {expected} -> generation {} (digest {})",
        body.get("generation").and_then(Value::as_u64).unwrap_or_default(),
        body.get("active_content_digest")
            .and_then(Value::as_str)
            .unwrap_or("?")
    );
    if let Some(next) = body.get("generation").and_then(Value::as_u64) {
        if next != expected + 1 {
            println!("warning: expected exactly {} after the publication", expected + 1);
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub fn disable(name: &str, host: &str, token: Option<&str>) -> anyhow::Result<ExitCode> {
    let token = operator_token(token)?;
    let url = format!("{}/admin/modules", host.trim_end_matches('/'));
    let body = envelope(
        client()?
            .post(&url)
            .bearer_auth(&token)
            .json(&serde_json::json!({ "name": name, "action": "disable" }))
            .send()
            .map_err(|e| anyhow::anyhow!("{url}: {e}"))?,
        &url,
    )?;
    println!(
        "{name} disabled -> state {}",
        body.get("state")
            .map(|state| state.to_string())
            .unwrap_or_else(|| "?".to_string())
    );
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-module-ops-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create application root");
        dir
    }

    /// Stage the checked-in `echo` fixture, a trust root and a signed
    /// attestation — the same shape a shipped bundle has.
    fn stage(root: &Path) -> String {
        let fixtures = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../platform/keel-wasm/fixtures"
        ));
        let dir = root.join("plugins").join("echo");
        std::fs::create_dir_all(&dir).expect("create plugin directory");
        for file in ["echo.wat", "echo.module.toml"] {
            std::fs::copy(fixtures.join(file), dir.join(file)).expect("stage fixture");
        }

        let key = keel_integrity::signature::SigningKey::from_seed(&[9u8; 32]).expect("key");
        std::fs::create_dir_all(root.join("trust")).expect("create trust dir");
        std::fs::write(
            root.join(TRUST_ROOT_FILE),
            format!(
                "[[key]]\nid = \"release-test\"\npublic_key = \"{}\"\n",
                key.public_key_hex()
            ),
        )
        .expect("write trust root");

        let artifact = dir.join("echo.wat");
        let bytes = std::fs::read(&artifact).expect("read artifact");
        let statement = keel_integrity::signature::ModuleAttestation::new(
            "echo.wat",
            &keel_integrity::signature::sha256_hex(&bytes),
            "echo",
            "0.1.0",
            &["echo".to_string()],
            None,
        );
        let attestation = dir.join(keel_registry::PACKAGE_ATTESTATION_FILE);
        let raw = statement.to_json_pretty();
        std::fs::write(&attestation, &raw).expect("write attestation");
        std::fs::write(
            keel_integrity::signature::signature_path(&attestation),
            key.sign("release-test", raw.as_bytes()).to_json_pretty(),
        )
        .expect("write signature");
        "plugins/echo/echo.wat".to_string()
    }

    #[test]
    fn installs_verifies_refuses_tampered_bytes_and_a_revoked_key() {
        let root = fresh("end-to-end");
        let artifact = stage(&root);

        install(&root, &artifact, "plugins/echo/echo.module.toml", None)
            .expect("install succeeds");
        let index = PackageIndex::load(&root).expect("index");
        assert_eq!(index.wasm.len(), 1, "exactly one module indexed");
        assert_eq!(index.wasm[0].name, "echo");
        assert_eq!(
            index.wasm[0].attestation.as_deref(),
            Some("plugins/echo/attestation.json"),
            "the conventional sibling attestation is picked up"
        );

        // A second install of the same name is refused.
        let duplicate = install(&root, &artifact, "plugins/echo/echo.module.toml", None);
        assert!(duplicate.is_err(), "duplicate install must be refused");

        assert_eq!(
            verify(&root, None).expect("verify runs"),
            ExitCode::SUCCESS,
            "a signed, untampered module verifies"
        );
        assert_eq!(
            verify(&root, Some("echo")).expect("verify runs"),
            ExitCode::SUCCESS
        );
        assert!(
            verify(&root, Some("absent")).is_err(),
            "naming a module that is not indexed is an error, not a silent pass"
        );

        // Tampering with the bytes after signing fails the same gate the host uses.
        let bytes = std::fs::read(root.join(&artifact)).expect("read artifact");
        let mut tampered = bytes.clone();
        tampered.push(b'\n');
        std::fs::write(root.join(&artifact), &tampered).expect("tamper");
        assert_eq!(
            verify(&root, None).expect("verify runs"),
            ExitCode::FAILURE,
            "diverged bytes are refused"
        );
        std::fs::write(root.join(&artifact), &bytes).expect("restore");

        // An absent journal is an empty journal, not an error.
        assert_eq!(audit(&root).expect("audit runs"), ExitCode::SUCCESS);

        // Revocation makes the same artifact refuse from the next gate on.
        assert_eq!(
            revoke(&root, "release-test", false).expect("revoke runs"),
            ExitCode::SUCCESS
        );
        let root_toml = std::fs::read_to_string(root.join(TRUST_ROOT_FILE)).expect("read root");
        assert!(
            TrustRoot::from_toml(&root_toml)
                .expect("still parses")
                .is_revoked("release-test"),
            "the written root reports the key revoked"
        );
        assert_eq!(
            verify(&root, None).expect("verify runs"),
            ExitCode::FAILURE,
            "a revoked key's artifact is refused"
        );

        // Idempotent: a second revoke writes nothing and still succeeds.
        assert_eq!(
            revoke(&root, "release-test", false).expect("revoke runs"),
            ExitCode::SUCCESS
        );
    }

    #[test]
    fn rollback_restores_the_pins_a_checkpoint_names() {
        let root = fresh("rollback");
        stage(&root);
        install(&root, "plugins/echo/echo.wat", "plugins/echo/echo.module.toml", None)
            .expect("install succeeds");

        // The live pins have moved on; the checkpoint names the older version.
        let pins_path = root.join(keel_registry::MODULE_PINS_PATH);
        std::fs::create_dir_all(pins_path.parent().expect("pins dir")).expect("create pins dir");
        std::fs::write(&pins_path, r#"{"echo":"0.2.0"}"#).expect("seed live pins");

        // A checkpoint pinning the installed version restores it.
        let checkpoint = root.join("checkpoint.json");
        std::fs::write(
            &checkpoint,
            r#"{"config_version":1,"module_versions":{"echo":"0.1.0"},"job_schema_versions":{}}"#,
        )
        .expect("write checkpoint");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        assert_eq!(
            runtime
                .block_on(rollback(&root, Some(&checkpoint.display().to_string()), false))
                .expect("rollback runs"),
            ExitCode::SUCCESS
        );
        let pins = PackageIndex::module_pins(&root).expect("read pins");
        assert_eq!(
            pins.get("echo").map(String::as_str),
            Some("0.1.0"),
            "the rollback overwrote the drifted pin with the checkpoint's version"
        );

        // A checkpoint pinning bytes that are not installed is refused before
        // anything is written, so the next boot cannot fail on a bad pin.
        let bad = root.join("bad.json");
        std::fs::write(
            &bad,
            r#"{"config_version":1,"module_versions":{"echo":"9.9.9"},"job_schema_versions":{}}"#,
        )
        .expect("write checkpoint");
        assert!(
            runtime
                .block_on(rollback(&root, Some(&bad.display().to_string()), false))
                .is_err(),
            "a pin naming an uninstalled version is refused"
        );
        assert_eq!(
            PackageIndex::module_pins(&root)
                .expect("read pins")
                .get("echo")
                .map(String::as_str),
            Some("0.1.0"),
            "the refused rollback changed nothing"
        );
    }
}
