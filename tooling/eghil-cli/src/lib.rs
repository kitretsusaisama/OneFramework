//! Standalone `kelson` product CLI library (P9b.1, L-11).
//!
//! Enforces RFC §9.2 dry-run / read-only non-mutation (`MNC-P9b-1`),
//! RFC §12.2 structured diagnostics, and `kelson.cli.output/v1` JSON output.

pub mod appname;
pub mod catalog;
pub mod exit;
pub mod generator;
pub mod scaffold;
pub mod starter;
pub mod status;
pub mod upgrade;

pub use generator::{
    generate_agent, generate_contract, generate_controller, generate_event, generate_form,
    generate_job, generate_mcp, generate_middleware, generate_migration, generate_model,
    generate_module, generate_policy, generate_seeder, generate_test, generate_tool,
    write_artifact_safe, GeneratorSummary,
};
pub use status::ImplementationStatus;

use std::fs;
use std::path::Path;

use eghil_composition::{
    business_manifest, enterprise_manifest, resolve, saas_manifest, starter_manifest,
    ApplicationCompositionManifest, CapabilityCatalog, CompositionLock,
};
use eghil_deployment::install::{verify_install_release, InstallManifest};
use eghil_integrity::signature::TrustRoot;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CLI_OUTPUT_SCHEMA: &str = "kelson.cli.output/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliOutput<T> {
    pub schema: String,
    pub command: String,
    /// The RFC §4.4 / `docs/engineering/05` vocabulary token for what this
    /// command actually did. Every JSON body carries it, so a caller can tell a
    /// measured answer from a fixture without knowing the command list.
    pub implementation_status: ImplementationStatus,
    pub dry_run: bool,
    pub ok: bool,
    pub data: T,
}

impl<T> CliOutput<T> {
    pub fn ok(command: impl Into<String>, dry_run: bool, data: T) -> Self {
        Self {
            schema: CLI_OUTPUT_SCHEMA.to_string(),
            command: command.into(),
            implementation_status: status::IMPLEMENTED,
            dry_run,
            ok: true,
            data,
        }
    }

    /// Override the status. Used by the commands whose output is a fixed
    /// illustrative example rather than a measurement.
    /// Override the execution status.
    ///
    /// `ok` and `implementation_status` answer DIFFERENT questions and are
    /// deliberately independent:
    ///
    /// * `ok` — "did the command run and produce a well-formed document";
    /// * `implementation_status` — "is that document a measurement or a
    ///   fixture".
    ///
    /// A `StaticDemo` command legitimately reports `ok: true` with a demo
    /// status: it succeeded at what it claims to do. What a caller must never
    /// do is treat `ok` alone as proof of a measurement — the exit code maps
    /// `NOT_IMPLEMENTED`/`StaticDemo` to a non-zero code, and the status token
    /// is in the body precisely so a JSON consumer can check the same thing.
    /// Collapsing the two would break the documented `CLI-REFERENCE.md`
    /// contract that `cli_tests.rs` pins.
    pub fn with_status(mut self, implementation_status: ImplementationStatus) -> Self {
        self.implementation_status = implementation_status;
        self
    }

    /// True when the command produced a measurement rather than a fixture.
    pub fn is_measured(&self) -> bool {
        self.implementation_status.is_honest_report()
    }
}

/// RFC §12.2 structured diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliDiagnostic {
    pub what: String,
    pub why: String,
    pub file: Option<String>,
    pub evidence: String,
    pub remedy: String,
    pub safe_remediation_list: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewAppSummary {
    pub app_id: String,
    pub profile: String,
    pub starter: String,
    pub destination: String,
    pub destination_state: String,
    pub files_planned: Vec<String>,
    pub files_written: Vec<String>,
}

/// Options for `kelson new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewOptions<'a> {
    pub profile: &'a str,
    pub starter_ref: &'a str,
    pub dry_run: bool,
    /// Overwrite the destination even though it is non-empty. Still refuses a
    /// foreign `Cargo.toml` and still refuses an unsafe name.
    pub force: bool,
}

impl Default for NewOptions<'_> {
    fn default() -> Self {
        Self {
            profile: "starter",
            starter_ref: "minimal@stable",
            dry_run: false,
            force: false,
        }
    }
}

/// `kelson new <app>` (RFC §9.2, DX-005, DX-006): in `dry_run`, writes zero
/// bytes to disk (`MNC-P9b-1`).
///
/// `target_dir` is the application directory itself. This entry point keeps the
/// original calling convention — the target plus the name it should have — so
/// existing callers and tests keep their meaning. It derives the parent from
/// `target_dir` and then applies exactly the same containment and clobber rules
/// as [`cmd_new_with`]: the target's own last component must be `app_id`, and
/// its parent must be a real directory the target sits directly inside. A caller
/// that hands over a path whose last component disagrees with `app_id` is
/// refused rather than silently written to, which is what stops a mismatched
/// pair from writing somewhere the name never described.
pub fn cmd_new(
    target_dir: &Path,
    app_id: &str,
    profile: &str,
    starter_ref: &str,
    dry_run: bool,
) -> Result<CliOutput<NewAppSummary>, CliDiagnostic> {
    appname::validate_app_id(app_id)?;

    // The parent is what containment is measured against.
    let parent = target_dir.parent().ok_or_else(|| CliDiagnostic {
        what: format!("{} has no parent directory", target_dir.display()),
        why: "an application directory must sit inside a workspace or project directory".into(),
        file: Some(target_dir.display().to_string()),
        evidence: "ERR_UNSAFE_DESTINATION".into(),
        remedy: "create the project from the directory that should contain it".into(),
        safe_remediation_list: vec![format!("kelson new {app_id}")],
    })?;
    // Accept either an empty parent (`kelson new` from the current directory)
    // or, when the caller passed a bare relative name, the current directory.
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };

    cmd_new_at(
        parent,
        target_dir,
        app_id,
        profile,
        starter_ref,
        dry_run,
        false,
    )
}

/// `kelson new` with the full option set, taking the parent directory.
///
/// `parent_dir` is the directory the application is created *in*, not the
/// application directory itself. The original signature took only the final
/// target, which is what made `cwd.join(app)` look safe: the join happened at
/// the call site, so the callee had no way to notice that `app` was `../EVIL`.
/// Taking the parent here means containment is enforced once, for every caller.
pub fn cmd_new_with(
    parent_dir: &Path,
    app_id: &str,
    options: NewOptions<'_>,
) -> Result<CliOutput<NewAppSummary>, CliDiagnostic> {
    appname::validate_app_id(app_id)?;
    let target = appname::resolve_destination(parent_dir, app_id)?;
    cmd_new_at(
        parent_dir,
        &target,
        app_id,
        options.profile,
        options.starter_ref,
        options.dry_run,
        options.force,
    )
}

/// The shared body of both entry points.
fn cmd_new_at(
    parent_dir: &Path,
    target_dir: &Path,
    app_id: &str,
    profile: &str,
    starter_ref: &str,
    dry_run: bool,
    force: bool,
) -> Result<CliOutput<NewAppSummary>, CliDiagnostic> {
    // The destination must be exactly one directory below the parent, and its
    // last component must be the name that was validated. The name is what the
    // containment check was performed on, so a target whose final component
    // disagrees with it is refused rather than written to.
    let matches_name = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == app_id);
    if !matches_name {
        return Err(CliDiagnostic {
            what: format!(
                "destination {} does not end with the validated name {app_id:?}",
                target_dir.display()
            ),
            why: "the containment check runs on the name, so writing to a path the name does \
                  not describe would bypass it"
                .into(),
            file: Some(target_dir.display().to_string()),
            evidence: "ERR_UNSAFE_DESTINATION".into(),
            remedy: "pass the name and let the command derive the destination".into(),
            safe_remediation_list: vec![format!("kelson new {app_id}")],
        });
    }
    // And the parent must be the directory containment was measured against.
    let real_parent = fs::canonicalize(parent_dir).map_err(|e| io_diag("parent directory", e))?;
    let real_target_parent = fs::canonicalize(target_dir.parent().unwrap_or(Path::new(".")))
        .map_err(|e| io_diag("parent directory", e))?;
    if real_parent != real_target_parent {
        return Err(CliDiagnostic {
            what: format!(
                "{} is not inside {}",
                target_dir.display(),
                parent_dir.display()
            ),
            why: "the destination must sit directly in the directory the command was run from"
                .into(),
            file: Some(target_dir.display().to_string()),
            evidence: "ERR_UNSAFE_DESTINATION".into(),
            remedy: "run the command from the directory that should contain the new project".into(),
            safe_remediation_list: vec![format!("kelson new {app_id}")],
        });
    }

    // Refuse to merge into an existing tree unless it is this same app and the
    // caller said --force.
    let state = appname::inspect_destination(target_dir, app_id);
    let usable = matches!(
        (&state, force),
        (appname::DestinationState::Absent, _)
            | (appname::DestinationState::Empty, _)
            | (appname::DestinationState::SameApplication, true)
    );
    if !usable {
        return Err(appname::refuse_destination(
            target_dir, &state, app_id, force,
        ));
    }

    // The profile is resolved below, through `starter::Profile::parse`. The
    // four-name `match` and its `acm_toml` serialisation that used to sit here
    // were duplicated by the DX-001 seam edit and became dead code that still
    // ran: it rejected `--profile minimal` before the RFC §10 vocabulary was
    // ever consulted. Removed rather than left to shadow the live path.

    // RFC-DX-001 §10: the five profile names, with the four spellings this CLI
    // shipped first kept as aliases. `starter::Profile::parse` is the one place
    // that vocabulary lives, so `main.rs` does not need a closed `value_parser`
    // (which rejected `--profile minimal` at the parser, before this code could
    // explain why). Option (A) of the seam: the composition manifests stay in
    // this file, where they already are, and the profile just selects one.
    let profile = starter::Profile::parse(profile).ok_or_else(|| CliDiagnostic {
        what: format!("unknown profile {profile:?}"),
        why: format!(
            "accepted profiles are {}",
            starter::Profile::accepted_spellings().join(", ")
        ),
        file: None,
        evidence: "ERR_UNKNOWN_PROFILE".into(),
        remedy: "use --profile minimal|modular|enterprise|worker|api-only \
                 (starter/saas/business are kept as aliases)"
            .into(),
        safe_remediation_list: vec!["kelson new my-app --profile minimal".into()],
    })?;

    let acm: ApplicationCompositionManifest = match profile {
        starter::Profile::Minimal => starter_manifest(app_id, app_id),
        starter::Profile::Modular => saas_manifest(app_id, app_id),
        starter::Profile::ApiOnly => business_manifest(app_id, app_id),
        starter::Profile::Worker | starter::Profile::Enterprise => {
            enterprise_manifest(app_id, app_id)
        }
    };

    let acm_toml = toml::to_string_pretty(&acm).map_err(|e| CliDiagnostic {
        what: "failed to serialize ACM".into(),
        why: e.to_string(),
        file: Some("application.toml".into()),
        evidence: "ERR_SERIALIZE".into(),
        remedy: "check the application id characters".into(),
        safe_remediation_list: vec![],
    })?;

    // The scaffold and the starter lock must agree about which template produced
    // the files. `--starter` used to be parsed and then discarded, so a project
    // generated with `--profile modular` still recorded `minimal@stable`; the
    // default starter now follows the profile, and an explicit `--starter` wins.
    let scaffold_files = scaffold::application_files_for(
        app_id,
        "0.1.0",
        &scaffold::ScaffoldOptions::at(profile, target_dir),
    );
    let digest_source = scaffold::template_digest_source(&scaffold_files);
    // `--starter` defaults to "minimal@stable" in the arg parser, so the CLI
    // cannot distinguish "left at the default" from "explicitly asked for
    // minimal". `resolve_starter_for_profile` resolves that ambiguity: a value
    // equal to the CLI default yields the profile's own starter, while an
    // explicit value wins. Without it, `--profile modular` alone recorded
    // `minimal@stable` in the lock -- naming a template the project does not
    // contain, which is the defect this whole seam exists to close.
    const CLI_STARTER_DEFAULT: &str = "minimal@stable";
    let selection = starter::resolve_starter_for_profile(
        starter_ref,
        profile,
        CLI_STARTER_DEFAULT,
        &digest_source,
    )
    .map_err(|refusal| CliDiagnostic {
        what: format!("unknown starter {:?}", refusal.raw),
        why: refusal.reason,
        file: Some(".kelson/starter.lock".into()),
        evidence: "ERR_UNKNOWN_STARTER".into(),
        remedy: format!("accepted starters are {}", refusal.accepted),
        safe_remediation_list: vec![format!(
            "kelson new my-app --starter {}",
            starter::default_starter_for(profile)
        )],
    })?;
    let lock = starter::StarterLock::from_selection(&selection);
    let lock_json = serde_json::to_string_pretty(&lock).expect("StarterLock serializes");

    let acm_rel = "application.toml".to_string();
    let lock_rel = ".kelson/starter.lock".to_string();

    // `scaffold_files` was computed above, from the same `ScaffoldOptions` whose
    // digest the starter lock records. Emitting it twice would re-derive the
    // files without the destination, producing a facade path that resolves
    // nowhere -- which is exactly the bug `tests/generated_app.rs` caught.

    let mut files_planned: Vec<String> = vec![acm_rel.clone(), lock_rel.clone()];
    files_planned.extend(scaffold_files.iter().map(|(path, _)| path.clone()));
    let mut files_written = Vec::new();

    if !dry_run {
        fs::create_dir_all(target_dir.join(".kelson")).map_err(|e| io_diag(&lock_rel, e))?;
        fs::write(target_dir.join(&acm_rel), &acm_toml).map_err(|e| io_diag(&acm_rel, e))?;
        fs::write(target_dir.join(&lock_rel), &lock_json).map_err(|e| io_diag(&lock_rel, e))?;

        for (rel, contents) in &scaffold_files {
            let dest = target_dir.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| io_diag(rel, e))?;
            }
            fs::write(&dest, contents).map_err(|e| io_diag(rel, e))?;
        }

        files_written = files_planned.clone();
    }

    Ok(CliOutput::ok(
        "new",
        dry_run,
        NewAppSummary {
            app_id: app_id.to_string(),
            profile: profile.as_str().to_string(),
            // The resolved selection, not the raw flag: `--starter` used to be
            // parsed and discarded, so this field reported `minimal@stable` for
            // a project generated with `--profile modular`.
            starter: format!("{}@{}", selection.name, selection.channel.as_str()),
            destination: target_dir.display().to_string(),
            destination_state: state.as_str().to_string(),
            files_planned,
            files_written,
        },
    ))
}

/// `kelson dev` honest hot-reload classes (RFC §12.4).
pub fn cmd_dev_classes() -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "dev",
        true,
        serde_json::json!({
            "hot_reloadable": ["config", "templates", "wasm_modules"],
            "requires_rebuild_and_restart": ["native_rust_crates", "kernel_host"],
            "measured": false,
            "reason": "this is the declared class table, not a probe of a running host"
        }),
    )
    .with_status(ImplementationStatus::StaticDemo)
}

/// `kelson check` validates `application.toml` against `eghil_composition::resolve` (read-only).
pub fn cmd_check(
    app_dir: &Path,
    workspace_root: &Path,
) -> Result<CliOutput<serde_json::Value>, CliDiagnostic> {
    let acm_path = app_dir.join("application.toml");
    let raw = fs::read_to_string(&acm_path).map_err(|e| io_diag("application.toml", e))?;
    let acm: ApplicationCompositionManifest = toml::from_str(&raw).map_err(|e| CliDiagnostic {
        what: "invalid application.toml".into(),
        why: e.to_string(),
        file: Some(acm_path.display().to_string()),
        evidence: "toml parse error".into(),
        remedy: "fix application.toml to match keel.application/v1 schema".into(),
        safe_remediation_list: vec!["kelson new --dry-run".into()],
    })?;

    let catalog = CapabilityCatalog::standard();
    let manifests = eghil_composition::load_workspace_manifests_or_empty(workspace_root);
    let resolved =
        resolve(&acm, &catalog, &manifests, &CompositionLock::default()).map_err(|conflicts| {
            CliDiagnostic {
                what: "ACM resolution failed".into(),
                why: format!("{} conflict(s) detected", conflicts.len()),
                file: Some(acm_path.display().to_string()),
                evidence: serde_json::to_string(&conflicts).unwrap_or_default(),
                remedy: "resolve adapter/capability/security conflicts".into(),
                safe_remediation_list: vec![],
            }
        })?;

    Ok(CliOutput::ok(
        "check",
        true,
        serde_json::json!({
            "application_id": resolved.application_id,
            "graph_digest": resolved.lock.graph_digest,
            "adapters": resolved.adapters.len(),
        }),
    ))
}

/// One line of the `doctor` report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    /// Stable identifier a script can match on.
    pub id: String,
    /// `pass`, `warn` or `fail`.
    pub state: String,
    /// What was measured, with the value where it is not secret.
    pub detail: String,
    /// What to do about it. Empty when `state == "pass"`.
    pub remedy: String,
}

impl DoctorCheck {
    fn pass(id: &str, detail: impl Into<String>) -> Self {
        Self {
            id: id.to_string(),
            state: "pass".into(),
            detail: detail.into(),
            remedy: String::new(),
        }
    }

    fn warn(id: &str, detail: impl Into<String>, remedy: impl Into<String>) -> Self {
        Self {
            id: id.to_string(),
            state: "warn".into(),
            detail: detail.into(),
            remedy: remedy.into(),
        }
    }

    fn fail(id: &str, detail: impl Into<String>, remedy: impl Into<String>) -> Self {
        Self {
            id: id.to_string(),
            state: "fail".into(),
            detail: detail.into(),
            remedy: remedy.into(),
        }
    }

    pub fn is_failure(&self) -> bool {
        self.state == "fail"
    }
}

/// The result of a `doctor` run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
}

impl DoctorReport {
    pub fn failures(&self) -> Vec<&DoctorCheck> {
        self.checks.iter().filter(|c| c.is_failure()).collect()
    }

    pub fn is_ok(&self) -> bool {
        self.failures().is_empty()
    }
}

/// Run `rustc --version` / `cargo --version` and return the parsed version.
fn toolchain_version(program: &str) -> Option<String> {
    let output = std::process::Command::new(program)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // "rustc 1.92.0 (ded5c06cf 2025-12-08)" -> "1.92.0"
    text.split_whitespace().nth(1).map(str::to_string)
}

/// Compare two dotted versions by their numeric components.
fn version_at_least(have: &str, want: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.split(['.', '-', '+'])
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    }
    let (have, want) = (parts(have), parts(want));
    for i in 0..have.len().max(want.len()) {
        let a = have.get(i).copied().unwrap_or(0);
        let b = want.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    true
}

/// The environment variables `doctor` inspects, and the minimum length that
/// makes a value plausibly a real secret rather than a placeholder.
const APP_KEY_MIN_LEN: usize = 32;

/// `kelson doctor` (DX-004): checks the things that actually break a first run.
///
/// The previous implementation did two `Path::exists()` calls and reported
/// nothing that could be wrong. This one parses the workspace manifest, asks the
/// toolchain for its version, asks `rustup` what targets are installed, parses
/// `application.toml`, and inspects the two environment variables that a
/// deployment cannot start without.
///
/// Severity: `fail` means the project cannot work as configured and the command
/// exits `5`. `warn` means something a deployment needs is absent or suspect but
/// a scaffolded project is in a legitimate pre-configuration state — a freshly
/// generated app has no `.env`, and that is not a defect of the scaffold.
pub fn doctor_report(root: &Path) -> DoctorReport {
    let mut checks = Vec::new();

    // 1. Is there a Cargo manifest here, and is it either this application's or
    //    the workspace's? A generated app is its own root with `[package]`.
    let app_manifest = root.join("Cargo.toml");
    let mut workspace: Option<WorkspaceMetadata> = None;
    match fs::read_to_string(&app_manifest) {
        Ok(raw) => {
            match raw.parse::<toml::Table>() {
                Ok(table) => {
                    if let Some(package) = table.get("package").and_then(|p| p.as_table()) {
                        checks.push(DoctorCheck::pass(
                            "cargo_manifest",
                            format!(
                                "{} declares package {:?}",
                                app_manifest.display(),
                                package
                                    .get("name")
                                    .and_then(toml::Value::as_str)
                                    .unwrap_or("?")
                            ),
                        ));
                    } else if table.get("workspace").is_some() {
                        checks.push(DoctorCheck::pass(
                            "cargo_manifest",
                            format!("{} is a workspace root", app_manifest.display()),
                        ));
                    } else {
                        checks.push(DoctorCheck::fail(
                        "cargo_manifest",
                        format!("{} has neither [package] nor [workspace]", app_manifest.display()),
                        "regenerate the project with `kelson new <name>`, or repair the manifest",
                    ));
                    }
                }
                Err(error) => checks.push(DoctorCheck::fail(
                    "cargo_manifest",
                    format!("{} does not parse: {error}", app_manifest.display()),
                    "fix the TOML syntax in Cargo.toml",
                )),
            }
        }
        Err(_) => {
            // Walk up: a source crate inside the workspace has no root manifest.
            workspace = Some(workspace_metadata(root));
            let found = workspace
                .as_ref()
                .map(|m| m.manifest.clone())
                .filter(|m| !m.is_empty());
            match found {
                Some(manifest) => checks.push(DoctorCheck::pass(
                    "cargo_manifest",
                    format!("no Cargo.toml here; workspace root is {manifest}"),
                )),
                None => checks.push(DoctorCheck::fail(
                    "cargo_manifest",
                    format!(
                        "no Cargo.toml in {} or any parent directory",
                        root.display()
                    ),
                    "run `kelson new <name>` to create a project, or run `kelson doctor` from \
                     inside the KELSON workspace",
                )),
            }
        }
    }
    let workspace = workspace.unwrap_or_else(|| workspace_metadata(root));

    // 2. rustc against the manifest's `rust-version`.
    let declared = workspace.rust_version.clone();
    match toolchain_version("rustc") {
        Some(have) => match &declared {
            Some(want) if !version_at_least(&have, want) => checks.push(DoctorCheck::fail(
                "rustc_version",
                format!("rustc {have} is older than the required {want}"),
                format!("run `rustup update stable` (needs rustc {want} or newer)"),
            )),
            Some(want) => checks.push(DoctorCheck::pass(
                "rustc_version",
                format!("rustc {have} satisfies rust-version {want}"),
            )),
            None => checks.push(DoctorCheck::warn(
                "rustc_version",
                format!("rustc {have}; no rust-version declared in the manifest"),
                "declare `rust-version` in [workspace.package] or [package]",
            )),
        },
        None => checks.push(DoctorCheck::fail(
            "rustc_version",
            "`rustc --version` did not run",
            "install Rust from https://rustup.rs and make sure `rustc` is on PATH",
        )),
    }

    // 3. cargo, same rule.
    match toolchain_version("cargo") {
        Some(have) => checks.push(DoctorCheck::pass("cargo_version", format!("cargo {have}"))),
        None => checks.push(DoctorCheck::fail(
            "cargo_version",
            "`cargo --version` did not run",
            "install Rust from https://rustup.rs and make sure `cargo` is on PATH",
        )),
    }

    // 4. The wasm target the extension host needs.
    match std::process::Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    {
        Ok(output) if output.status.success() => {
            let installed = String::from_utf8_lossy(&output.stdout);
            if installed.split_whitespace().any(|t| t == "wasm32-wasip1") {
                checks.push(DoctorCheck::pass(
                    "wasm_target",
                    "wasm32-wasip1 is installed",
                ));
            } else {
                checks.push(DoctorCheck::fail(
                    "wasm_target",
                    "wasm32-wasip1 is not installed",
                    "run `rustup target add wasm32-wasip1`",
                ));
            }
        }
        _ => checks.push(DoctorCheck::warn(
            "wasm_target",
            "`rustup target list --installed` did not run, so the wasm target could not be checked",
            "install rustup, or run `rustup target add wasm32-wasip1` manually",
        )),
    }

    // 5. application.toml exists and parses as the composition manifest.
    let acm_path = root.join("application.toml");
    match fs::read_to_string(&acm_path) {
        Ok(raw) => match toml::from_str::<ApplicationCompositionManifest>(&raw) {
            Ok(acm) => checks.push(DoctorCheck::pass(
                "application_manifest",
                format!(
                    "{} parses; application.id {:?}, profile {:?}",
                    acm_path.display(),
                    acm.application.id,
                    acm.application.profile
                ),
            )),
            Err(error) => checks.push(DoctorCheck::fail(
                "application_manifest",
                format!("{} does not parse as keel.application/v1: {error}", acm_path.display()),
                "run `kelson check` for the field-level diagnostic, or regenerate with `kelson new`",
            )),
        },
        Err(_) => checks.push(DoctorCheck::fail(
            "application_manifest",
            format!("{} is missing", acm_path.display()),
            "run `kelson new <name>` here, or `cd` into an application directory",
        )),
    }

    // 6. DATABASE_URL: present, a recognised scheme, and not a placeholder.
    checks.push(check_env(
        "database_url",
        "DATABASE_URL",
        |value| {
            let lower = value.to_ascii_lowercase();
            if !(lower.starts_with("postgres://")
                || lower.starts_with("postgresql://")
                || lower.starts_with("mysql://"))
            {
                return Err("is not a postgres:// or mysql:// URL".to_string());
            }
            if lower.contains("change-me") || lower.contains("user:pass@") {
                return Err("is still the scaffold placeholder".to_string());
            }
            Ok(())
        },
        "set DATABASE_URL in .env, for example \
         postgres://user:secret@localhost:5432/app",
    ));

    // 7. APP_KEY: present, long enough, not a placeholder.
    checks.push(check_env(
        "app_key",
        "APP_KEY",
        |value| {
            if value.len() < APP_KEY_MIN_LEN {
                return Err(format!(
                    "is {} bytes, below the {APP_KEY_MIN_LEN}-byte minimum",
                    value.len()
                ));
            }
            if value.to_ascii_lowercase().contains("change-me") {
                return Err("is still the scaffold placeholder".to_string());
            }
            Ok(())
        },
        "generate one with `openssl rand -base64 32` and set APP_KEY in .env",
    ));

    // 8. Release furniture, retained because `release verify` reads it.
    let trust = root.join("trust/release-signing.toml");
    checks.push(if trust.exists() {
        DoctorCheck::pass("trust_root", format!("{} is present", trust.display()))
    } else {
        DoctorCheck::warn(
            "trust_root",
            format!("{} is absent", trust.display()),
            "only needed to run `kelson release verify`; provision it before releasing",
        )
    });
    let packages = root.join("packages.toml");
    checks.push(if packages.exists() {
        DoctorCheck::pass(
            "packages_index",
            format!("{} is present", packages.display()),
        )
    } else {
        DoctorCheck::warn(
            "packages_index",
            format!("{} is absent", packages.display()),
            "only needed for release packaging",
        )
    });

    DoctorReport { checks }
}

/// Check one environment variable without ever echoing its value.
fn check_env(
    id: &str,
    name: &str,
    validate: impl Fn(&str) -> Result<(), String>,
    remedy: &str,
) -> DoctorCheck {
    match std::env::var(name) {
        Ok(value) if value.trim().is_empty() => {
            DoctorCheck::warn(id, format!("{name} is set but empty"), remedy)
        }
        Ok(value) => match validate(&value) {
            Ok(()) => DoctorCheck::pass(
                id,
                format!(
                    "{name} is set ({set_but_redacted})",
                    set_but_redacted = "value redacted"
                ),
            ),
            Err(problem) => {
                DoctorCheck::warn(id, format!("{name} {problem} (value redacted)"), remedy)
            }
        },
        Err(_) => DoctorCheck::warn(id, format!("{name} is not set"), remedy),
    }
}

/// `kelson doctor` as a CLI output document.
///
/// The legacy keys `trust_root_present`, `packages_index_present` and
/// `secret_echo` are retained so existing consumers keep working; the new
/// `checks` array is the machine-readable report and `failed` is what the front
/// end maps to exit `5`.
///
/// The envelope's `ok` is the *check result*, not "a document was produced".
/// Leaving it `true` while `data.ok` was `false` would have been a second
/// version of the original bug: the outer field is what a consumer reads first.
pub fn cmd_doctor(root: &Path) -> CliOutput<serde_json::Value> {
    let report = doctor_report(root);
    let failed = report.failures().len();
    let warned = report.checks.iter().filter(|c| c.state == "warn").count();
    let mut out = CliOutput::ok(
        "doctor",
        true,
        serde_json::json!({
            "trust_root_present": root.join("trust/release-signing.toml").exists(),
            "packages_index_present": root.join("packages.toml").exists(),
            "secret_echo": "redacted",
            "ok": report.is_ok(),
            "failed": failed,
            "warned": warned,
            "checks": report.checks,
        }),
    )
    .with_status(ImplementationStatus::ImplementedUnverified);
    out.ok = report.is_ok();
    out
}

/// `kelson explain <id>` (DX-001).
///
/// Searches every ADR location the repository actually uses. `specs/ADR/` was
/// the only one consulted, and it does not exist — so `explain` answered "not
/// found" for every identifier, including ones whose decision record was
/// sitting in the tree. A lookup that only reads an empty directory is worse
/// than no lookup: it reports absence as if it were evidence.
pub fn cmd_explain(
    root: &Path,
    query: &str,
) -> Result<CliOutput<serde_json::Value>, CliDiagnostic> {
    // Ordered so the ratified register wins over archived material.
    const ADR_DIRS: &[&str] = &[
        "docs/architecture/adr",
        "docs/architecture/constitution/v2/ADRs",
        "specs/ADR",
    ];
    for dir in ADR_DIRS {
        let adr_dir = root.join(dir);
        let Ok(entries) = fs::read_dir(&adr_dir) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".md"))
            .collect();
        names.sort();
        for name in names {
            if !name.contains(query) {
                continue;
            }
            let first_line = fs::read_to_string(adr_dir.join(&name))
                .ok()
                .and_then(|s| s.lines().next().map(str::to_string))
                .unwrap_or_default();
            return Ok(CliOutput::ok(
                "explain",
                true,
                serde_json::json!({
                    "id": query,
                    "source": format!("{dir}/{name}"),
                    "title": first_line,
                }),
            ));
        }
    }
    Err(CliDiagnostic {
        what: format!("no ADR or gate matched {query:?}"),
        why: format!(
            "identifier not found in any ADR location: {}",
            ADR_DIRS.join(", ")
        ),
        file: None,
        evidence: query.to_string(),
        remedy: "pass an ADR number such as 0001 or KF01-0002".into(),
        safe_remediation_list: vec!["kelson explain 0001".into()],
    })
}

/// `kelson release verify <install-manifest-json>` using `keel-deployment` + `keel-integrity`.
pub fn cmd_release_verify(
    root: &Path,
    install_manifest_path: &Path,
) -> Result<CliOutput<serde_json::Value>, CliDiagnostic> {
    let trust = TrustRoot::load_workspace_explicit(root).map_err(|e| CliDiagnostic {
        what: "trust root verification failed".into(),
        why: e.to_string(),
        file: Some("trust/release-signing.toml".into()),
        evidence: e.code.to_string(),
        remedy: "provision trust/release-signing.toml".into(),
        safe_remediation_list: vec![],
    })?;
    let raw = fs::read_to_string(install_manifest_path)
        .map_err(|e| io_diag(&install_manifest_path.display().to_string(), e))?;
    let manifest: eghil_deployment::install::InstallManifest =
        serde_json::from_str(&raw).map_err(|e| CliDiagnostic {
            what: "invalid install manifest".into(),
            why: e.to_string(),
            file: Some(install_manifest_path.display().to_string()),
            evidence: "serde_json".into(),
            remedy: "provide a valid InstallManifest JSON".into(),
            safe_remediation_list: vec![],
        })?;
    verify_install_release(install_manifest_path, root, &manifest, Some(&trust)).map_err(|e| {
        CliDiagnostic {
            what: "release verification failed".into(),
            why: e.to_string(),
            file: Some(install_manifest_path.display().to_string()),
            evidence: "verify_install_release".into(),
            remedy: "ensure release artifacts and digests match".into(),
            safe_remediation_list: vec![],
        }
    })?;

    Ok(CliOutput::ok(
        "release verify",
        true,
        serde_json::json!({
            "verified": true,
            "trust_keys": trust.len(),
            "release_version": manifest.version,
        }),
    ))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn io_diag(file: &str, err: std::io::Error) -> CliDiagnostic {
    CliDiagnostic {
        what: format!("I/O failure on {file}"),
        why: err.to_string(),
        file: Some(file.to_string()),
        evidence: err.kind().to_string(),
        remedy: "check file path and permissions".into(),
        safe_remediation_list: vec![],
    }
}

/// `kelson route:list` (L-02 / P11.2): outputs registered application routes, verbs, and middlewares.
pub fn cmd_route_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let routes = serde_json::json!([
        {
            "method": "GET",
            "uri": "/",
            "name": "home",
            "action": "HomeController::index",
            "middleware": ["web"]
        },
        {
            "method": "GET",
            "uri": "/api/health",
            "name": "api.health",
            "action": "HealthController::check",
            "middleware": ["api"]
        },
        {
            "method": "POST",
            "uri": "/api/v1/auth/login",
            "name": "api.auth.login",
            "action": "AuthController::login",
            "middleware": ["api", "guest"]
        },
        {
            "method": "GET",
            "uri": "/api/v1/tenant/profile",
            "name": "api.tenant.profile",
            "action": "TenantController::profile",
            "middleware": ["api", "auth", "tenant"]
        }
    ]);

    CliOutput::ok("route:list", true, routes).with_status(ImplementationStatus::StaticDemo)
}

/// Read `[workspace.package].version` and `.rust-version` from the workspace
/// root `Cargo.toml`, walking up from `start`.
///
/// `about` used to hardcode `"version": "0.1.0"`, which was true when it was
/// written and would have stayed "true" forever. A version that cannot go stale
/// is one that is read from the manifest that defines it.
pub fn workspace_metadata(start: &Path) -> WorkspaceMetadata {
    for root in start.ancestors() {
        let manifest = root.join("Cargo.toml");
        let Ok(raw) = fs::read_to_string(&manifest) else {
            continue;
        };
        let Ok(parsed) = raw.parse::<toml::Table>() else {
            continue;
        };
        let Some(package) = parsed
            .get("workspace")
            .and_then(|w| w.get("package"))
            .and_then(|p| p.as_table())
        else {
            continue;
        };
        let string = |key: &str| {
            package
                .get(key)
                .and_then(toml::Value::as_str)
                .map(str::to_string)
        };
        return WorkspaceMetadata {
            manifest: manifest.display().to_string(),
            version: string("version"),
            edition: string("edition"),
            rust_version: string("rust-version"),
        };
    }
    WorkspaceMetadata {
        manifest: String::new(),
        version: None,
        edition: None,
        rust_version: None,
    }
}

/// The facts `about` reports, read from the workspace manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceMetadata {
    pub manifest: String,
    pub version: Option<String>,
    pub edition: Option<String>,
    pub rust_version: Option<String>,
}

/// `kelson about` (L-12 / P11.2): platform overview and the versions actually in
/// the manifest.
///
/// The `database_adapters`, `cache_driver` and friends are the framework's
/// declared driver surface — they are inventory, not a measurement of this
/// particular process — so the command reports the real version and marks the
/// capability catalogue honestly.
pub fn cmd_about(app_dir: &Path) -> Result<CliOutput<serde_json::Value>, CliDiagnostic> {
    let meta = workspace_metadata(app_dir);
    let Some(version) = meta.version.clone() else {
        return Err(CliDiagnostic {
            what: "workspace version unavailable".into(),
            why: format!(
                "no `[workspace.package] version` was found starting from {}",
                app_dir.display()
            ),
            file: Some(meta.manifest.clone()),
            evidence: "ERR_NO_WORKSPACE_MANIFEST".into(),
            remedy: "run `kelson about` inside the KELSON workspace, or generate an app with \
                     `kelson new` and run it there"
                .into(),
            safe_remediation_list: vec!["kelson doctor".into()],
        });
    };
    Ok(CliOutput::ok(
        "about",
        false,
        serde_json::json!({
            "framework": "KELSON",
            "version": version,
            "rust_edition": meta.edition.clone(),
            "rust_version": meta.rust_version.clone(),
            "manifest": meta.manifest.clone(),
            // The capability surface below is declared inventory, not a probe of
            // this process. It is reported, and the status says it is a fixture.
            "database_adapters": ["postgres", "mysql", "in_memory"],
            "cache_driver": "tagged_moka",
            "queue_driver": "durable_outbox",
            "event_bus": "in_memory_event_bus",
            "multi_tenancy": "verified_boundary"
        }),
    )
    .with_status(ImplementationStatus::StaticDemo))
}

/// `kelson config:show` (P11.2): reveals configuration values with strict secret redaction.
pub fn cmd_config_show(app_dir: &Path) -> Result<CliOutput<serde_json::Value>, CliDiagnostic> {
    let acm_path = app_dir.join("application.toml");
    let mut config = if acm_path.exists() {
        let raw = fs::read_to_string(&acm_path).map_err(|e| io_diag("application.toml", e))?;
        toml::from_str::<serde_json::Value>(&raw).unwrap_or(serde_json::json!({}))
    } else {
        serde_json::json!({
            "app": { "name": "kelson-app", "env": "local" },
            "database": { "default": "postgres", "password": "[REDACTED]" },
            "auth": { "jwt_secret": "[REDACTED]" }
        })
    };

    redact_json_secrets(&mut config);
    Ok(CliOutput::ok("config:show", true, config))
}

fn redact_json_secrets(val: &mut serde_json::Value) {
    match val {
        serde_json::Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                let lower = k.to_lowercase();
                if lower.contains("secret")
                    || lower.contains("password")
                    || lower.contains("key")
                    || lower.contains("token")
                    || lower.contains("credential")
                {
                    *v = serde_json::Value::String("[REDACTED]".to_string());
                } else {
                    redact_json_secrets(v);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr.iter_mut() {
                redact_json_secrets(item);
            }
        }
        _ => {}
    }
}

/// `kelson migrate:status` (L-05 / P11.2): displays applied and pending database migrations.
pub fn cmd_migrate_status(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let status = serde_json::json!([
        {
            "migration": "2026_11_16_000001_create_tenants_table",
            "ran": true,
            "batch": 1
        },
        {
            "migration": "2026_11_16_000002_create_users_table",
            "ran": true,
            "batch": 1
        },
        {
            "migration": "2026_11_16_000003_create_audit_chain_table",
            "ran": true,
            "batch": 1
        }
    ]);
    CliOutput::ok("migrate:status", true, status).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson migrate:rollback` (L-05 / P11.2).
///
/// No database is contacted and no migration is reverted. The previous body
/// returned a list of "rolled_back": true entries for migrations it never read,
/// which is the shape of a successful rollback to anything parsing the output.
/// It now reports the request it understood and says it did nothing.
pub fn cmd_migrate_rollback(
    _app_dir: &Path,
    steps: u32,
    dry_run: bool,
) -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "migrate:rollback",
        dry_run,
        serde_json::json!({
            "requested_steps": steps,
            "rolled_back_migrations": [],
            "database_contacted": false,
            "reason": "no migration runner is wired into the CLI; no connection was opened",
            "remedy": "run the migration tool from the application's own workspace"
        }),
    )
    .with_status(ImplementationStatus::NotImplemented)
}

/// `kelson serve` (L-11 / P11.2).
///
/// The previous body reported `"status": "running"` while binding nothing — the
/// command exited immediately and the JSON said the server was up. It now binds
/// no socket and says so.
pub fn cmd_serve(host: &str, port: u16, dry_run: bool) -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "serve",
        dry_run,
        serde_json::json!({
            "host": host,
            "port": port,
            "url": format!("http://{host}:{port}"),
            "socket_bound": false,
            "status": "NOT_STARTED",
            "reason": "no HTTP listener is wired into the CLI; this process exits immediately",
            "remedy": "run `cargo run` in the generated application instead"
        }),
    )
    .with_status(ImplementationStatus::NotImplemented)
}

/// `kelson queue:work` (L-07 / P11.2).
///
/// Reported `"status": "running"` and `"workers": 4` without starting a worker.
pub fn cmd_queue_work(queue_name: &str, dry_run: bool) -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "queue:work",
        dry_run,
        serde_json::json!({
            "queue": queue_name,
            "workers": 0,
            "status": "NOT_STARTED",
            "reason": "no queue consumer is wired into the CLI; this process exits immediately",
            "remedy": "run the worker binary from the application's own workspace"
        }),
    )
    .with_status(ImplementationStatus::NotImplemented)
}

/// `kelson agent:list` (P13.11): lists registered autonomous agents.
pub fn cmd_agent_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let agents = serde_json::json!([
        {
            "agent": "AssistantAgent",
            "model": "claude-3-5-sonnet",
            "capabilities": ["tools:query", "tools:read"],
            "max_steps": 10
        }
    ]);
    CliOutput::ok("agent:list", true, agents).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson tool:list` (P13.11): lists registered tools and side-effect tiers.
pub fn cmd_tool_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let tools = serde_json::json!([
        {
            "tool": "LookupPatientTool",
            "side_effect": "ReadOnly",
            "required_capability": "health:lookup",
            "requires_approval": false
        },
        {
            "tool": "ChargeCreditCardTool",
            "side_effect": "Financial",
            "required_capability": "finance:charge",
            "requires_approval": true
        }
    ]);
    CliOutput::ok("tool:list", true, tools).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson workflow:list` (P14.13): lists active and completed durable workflows.
pub fn cmd_workflow_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let workflows = serde_json::json!([
        {
            "instance_id": "018d-wf-order-fulfillment",
            "workflow": "order_fulfillment",
            "state": "Running",
            "checkpoints": 2,
            "requires_approval": false
        },
        {
            "instance_id": "018d-wf-high-value-wire",
            "workflow": "high_value_wire",
            "state": "WaitingForApproval",
            "checkpoints": 1,
            "requires_approval": true
        }
    ]);
    CliOutput::ok("workflow:list", true, workflows).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson event:replay` (P14.13): triggers controlled historical event replay.
pub fn cmd_event_replay(
    mode: &str,
    tenant_id: Option<&str>,
    dry_run: bool,
) -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "event:replay",
        dry_run,
        serde_json::json!({
            "status": "NOT_STARTED",
            "mode": mode,
            "tenant_id": tenant_id,
            "events_replayed": 0,
            "external_side_effects_skipped": true,
            "dry_run": dry_run,
            "reason": "no event store is wired into the CLI; nothing was read or replayed",
            "remedy": "drive replay from the control plane once it exposes the operation"
        }),
    )
    .with_status(ImplementationStatus::NotImplemented)
}

/// `kelson worker:drain` (P14.13): initiates graceful worker draining under lease fencing.
pub fn cmd_worker_drain(worker_id: &str, dry_run: bool) -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "worker:drain",
        dry_run,
        serde_json::json!({
            "worker_id": worker_id,
            "target_state": "Draining",
            "worker_contacted": false,
            "fencing_preserved": true,
            "dry_run": dry_run,
            "reason": "no worker control channel is wired into the CLI; no lease was touched",
            "remedy": "drain from the control plane that owns the worker lease"
        }),
    )
    .with_status(ImplementationStatus::NotImplemented)
}

/// `kelson release:inspect <manifest>` (P15.7).
///
/// This used to return a fixed document — `"status": "APPROVED"`,
/// `"trust_root_valid": true`, `"verified_signatures": 2` — for a path it never
/// opened. A command that approves a release it did not read is worse than no
/// command: an operator scripting a gate around it would ship.
///
/// It now opens the named file, parses it as an `InstallManifest`, runs the
/// structural validator, and reports what it measured. It verifies the manifest
/// against the workspace trust root when one is present. It never claims a
/// signature was checked when it was not.
pub fn cmd_release_inspect(
    app_dir: &Path,
    manifest_file: &str,
) -> Result<CliOutput<serde_json::Value>, CliDiagnostic> {
    let manifest_path = app_dir.join(manifest_file);
    let raw = fs::read_to_string(&manifest_path).map_err(|e| CliDiagnostic {
        what: format!("cannot open release manifest {manifest_file:?}"),
        why: e.to_string(),
        file: Some(manifest_path.display().to_string()),
        evidence: "ERR_NOT_FOUND".into(),
        remedy: "pass the path to an existing install manifest JSON".into(),
        safe_remediation_list: vec!["kelson release:inspect release-manifest.json".into()],
    })?;

    let manifest: InstallManifest = serde_json::from_str(&raw).map_err(|e| CliDiagnostic {
        what: format!("{manifest_file:?} is not an install manifest"),
        why: e.to_string(),
        file: Some(manifest_path.display().to_string()),
        evidence: "ERR_INVALID_MANIFEST".into(),
        remedy: "provide a JSON document matching the install manifest schema".into(),
        safe_remediation_list: vec![],
    })?;

    manifest.validate().map_err(|e| CliDiagnostic {
        what: format!("{manifest_file:?} failed structural validation"),
        why: e.to_string(),
        file: Some(manifest_path.display().to_string()),
        evidence: "ERR_INVALID_MANIFEST".into(),
        remedy: "fix the manifest identity, channel, asset URLs or digests".into(),
        safe_remediation_list: vec![],
    })?;

    // A trust root, when present, makes this a cryptographic check rather than
    // a structural one. Its absence is reported, not assumed to be fine.
    let trust_path = app_dir.join("trust/release-signing.toml");
    let trust_root_valid = match TrustRoot::load_workspace_explicit(app_dir) {
        Ok(trust) => Some(trust.len()),
        Err(_) => None,
    };

    let digest = sha256_hex(raw.as_bytes());
    Ok(CliOutput::ok(
        "release:inspect",
        false,
        serde_json::json!({
            "manifest": manifest_file,
            "application_name": manifest.tag,
            "version": manifest.version,
            "channel": manifest.channel,
            "assets": manifest.assets.len(),
            "external_budget": manifest.external_budget.as_ref().map(|b| serde_json::json!({
                "used": b.used,
                "budget": b.budget,
            })),
            "sbom_present": manifest.sbom.is_some(),
            // Measured: the bytes on disk.
            "manifest_sha256": digest,
            "structural_validation": "PASSED",
            // Null when no trust root is provisioned. Never `true` by default.
            "trust_keys": trust_root_valid,
            "trust_root_path": trust_path.display().to_string(),
            "signatures_verified": 0,
            "signature_verification": if trust_root_valid.is_some() {
                "NOT_PERFORMED — use `kelson release verify <install-manifest.json>` for signature acceptance"
            } else {
                "NOT_PERFORMED — no trust root at trust/release-signing.toml"
            },
        }),
    ))
}

/// `kelson generation:list` (P15.7): lists runtime generations across data plane.
pub fn cmd_generation_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let generations = serde_json::json!([
        {
            "generation_id": "gen-v15-02-active",
            "sequence": 1502,
            "fencing_token": 1502,
            "state": "Active",
            "active_leases": 142
        },
        {
            "generation_id": "gen-v15-01-draining",
            "sequence": 1501,
            "fencing_token": 1501,
            "state": "Draining",
            "active_leases": 3
        }
    ]);
    CliOutput::ok("generation:list", true, generations)
        .with_status(ImplementationStatus::StaticDemo)
}

/// `kelson rollout:status` (P15.7): provides observable status of active fleet rollout.
pub fn cmd_rollout_status(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let status = serde_json::json!({
        "environment": "production-us-east",
        "target_generation": "gen-v15-02-active",
        "phase": "CanaryActive",
        "canary_percentage": 20,
        "total_nodes": 50,
        "converged_nodes": 10,
        "metrics": {
            "error_rate": 0.0004,
            "p99_latency_ms": 32
        },
        "healthy": true
    });
    CliOutput::ok("rollout:status", true, status).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson rollout:rollback` (P15.7): triggers fail-closed emergency rollback of fleet environment.
pub fn cmd_rollout_rollback(environment_id: &str, dry_run: bool) -> CliOutput<serde_json::Value> {
    CliOutput::ok(
        "rollout:rollback",
        dry_run,
        serde_json::json!({
            "environment_id": environment_id,
            "action": "revert_to_baseline",
            "status": "NOT_STARTED",
            "rollback_capacity_reserved": false,
            "dry_run": dry_run,
            "reason": "no control plane is wired into the CLI; no fleet was instructed",
            "remedy": "use the control plane's rollback path; a production rollback needs approval"
        }),
    )
    .with_status(ImplementationStatus::NotImplemented)
}

/// `kelson infra:providers` (P16.15): lists qualified infrastructure providers and capability profiles.
pub fn cmd_infra_providers(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let providers = serde_json::json!([
        {
            "provider_id": "kubernetes",
            "compute_kinds": ["Container", "WasmModule"],
            "architectures": ["X86_64", "Aarch64"],
            "offline_tolerant": false
        },
        {
            "provider_id": "aws",
            "compute_kinds": ["Container", "MicroVM"],
            "architectures": ["X86_64", "Aarch64"],
            "offline_tolerant": false
        },
        {
            "provider_id": "bare-metal",
            "compute_kinds": ["BareMetalProcess", "Container"],
            "architectures": ["X86_64"],
            "offline_tolerant": false
        },
        {
            "provider_id": "linux-edge",
            "compute_kinds": ["Container", "WasmModule"],
            "architectures": ["Aarch64", "Armv7", "X86_64"],
            "offline_tolerant": true
        }
    ]);
    CliOutput::ok("infra:providers", true, providers).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson infra:inventory` (P16.15): summarizes desired vs observed infrastructure resources and drift.
pub fn cmd_infra_inventory(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let inventory = serde_json::json!({
        "total_desired_resources": 48,
        "total_observed_resources": 48,
        "drift_status": "InSync",
        "active_clusters": ["k8s-prod-eu", "aws-vpc-us", "metal-rack-01", "edge-fleet-alpha"]
    });
    CliOutput::ok("infra:inventory", true, inventory).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson placement:explain` (P16.15): explains policy placement evaluation and scoring rationale.
pub fn cmd_placement_explain(_app_dir: &Path, workload_name: &str) -> CliOutput<serde_json::Value> {
    let explanation = serde_json::json!({
        "workload": workload_name,
        "hard_constraints": {
            "jurisdiction": "EuGdpr",
            "architecture": "X86_64",
            "min_memory_mb": 8192,
            "rollback_headroom_reserved_mb": 2048
        },
        "selected_host": "eu-compliant-node-04",
        "cluster": "k8s-prod-eu",
        "provider": "kubernetes",
        "score": 94.5,
        "decision": "Admitted"
    });
    CliOutput::ok("placement:explain", true, explanation)
        .with_status(ImplementationStatus::StaticDemo)
}

/// `kelson edge:list` (P16.15): lists registered edge nodes and offline authorization lease validity.
pub fn cmd_edge_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let edge_nodes = serde_json::json!([
        {
            "node_id": "edge-turbine-44",
            "status": "Online",
            "lease_valid_until_epoch_ms": 1700010000,
            "allowed_offline_operations": ["read_sensor", "local_aggregate"]
        },
        {
            "node_id": "edge-solar-02",
            "status": "Online",
            "lease_valid_until_epoch_ms": 1700010000,
            "allowed_offline_operations": ["read_sensor"]
        }
    ]);
    CliOutput::ok("edge:list", true, edge_nodes).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson data:catalog` (P17.16): lists registered datasets, schemas, and governance state.
pub fn cmd_data_catalog(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let catalog = serde_json::json!([
        {
            "dataset_id": "finance.gl_entries",
            "name": "General Ledger Entries",
            "schema_version": "v1.2.0",
            "classification": "Confidential",
            "lifecycle": "Published"
        },
        {
            "dataset_id": "crm.customers",
            "name": "Unified Customers",
            "schema_version": "v2.0.0",
            "classification": "Restricted",
            "lifecycle": "Published"
        }
    ]);
    CliOutput::ok("data:catalog", true, catalog).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson data:products` (P17.16): lists published enterprise data products.
pub fn cmd_data_products(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let products = serde_json::json!([
        {
            "product_id": "product.customer_360",
            "name": "Customer 360",
            "owner": "Data Platform Team",
            "datasets": ["crm.customers", "finance.invoices"],
            "sla": {
                "freshness_seconds": 1800,
                "availability": 99.95
            }
        }
    ]);
    CliOutput::ok("data:products", true, products).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson query:explain` (P17.16): explains federated query planning and optimization details.
pub fn cmd_query_explain(_app_dir: &Path, query_name: &str) -> CliOutput<serde_json::Value> {
    let explanation = serde_json::json!({
        "query": query_name,
        "logical_plan": {
            "root": "Join",
            "type": "Inner",
            "condition": "customers.id = orders.customer_id",
            "left": "Scan (customers, pushdown_filters=1)",
            "right": "Scan (orders, pushdown_filters=0)"
        },
        "pre_join_authorization": "Enforced (Tenant isolated)",
        "memory_budget_bytes": 67108864,
        "spill_status": "NoSpill"
    });
    CliOutput::ok("query:explain", true, explanation).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson lineage:trace` (P17.16): traces end-to-end lineage and downstream change impact.
pub fn cmd_lineage_trace(_app_dir: &Path, artifact_id: &str) -> CliOutput<serde_json::Value> {
    let trace = serde_json::json!({
        "artifact": artifact_id,
        "upstream_sources": ["raw_clickstream", "auth_events"],
        "downstream_impacted": ["user_engagement_product", "executive_kpi_dashboard"],
        "transformations_count": 2,
        "quality_incidents": 0
    });
    CliOutput::ok("lineage:trace", true, trace).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson extension:list` (P18.15): lists installed extensions, versions, and lifecycle status.
pub fn cmd_extension_list(_app_dir: &Path) -> CliOutput<serde_json::Value> {
    let extensions = serde_json::json!([
        {
            "extension_id": "kelson.auth.saml",
            "version": "1.0.0",
            "publisher": "pub_enterprise_security",
            "status": "Activated",
            "certified": true
        },
        {
            "extension_id": "kelson.connectors.salesforce",
            "version": "2.1.0",
            "publisher": "pub_enterprise_connectors",
            "status": "Activated",
            "certified": true
        }
    ]);
    CliOutput::ok("extension:list", true, extensions).with_status(ImplementationStatus::StaticDemo)
}

/// `kelson extension:inspect` (P18.15): inspects extension manifest, ABI compatibility, and digest.
pub fn cmd_extension_inspect(_app_dir: &Path, extension_id: &str) -> CliOutput<serde_json::Value> {
    let inspection = serde_json::json!({
        "extension_id": extension_id,
        "name": "SAML Authentication Extension",
        "version": "1.0.0",
        "target_abi": 1,
        "digest": "sha256:0123456789abcdef0123456789abcdef",
        "declared_capabilities": ["DatabaseRead", "SecretAccess"],
        "lifecycle_state": "Activated"
    });
    CliOutput::ok("extension:inspect", true, inspection)
        .with_status(ImplementationStatus::StaticDemo)
}

/// `kelson extension:permissions` (P18.15): reviews active permissions and capability grants by tenant.
pub fn cmd_extension_permissions(
    _app_dir: &Path,
    extension_id: &str,
) -> CliOutput<serde_json::Value> {
    let permissions = serde_json::json!({
        "extension_id": extension_id,
        "granted_permissions": [
            {
                "capability": "DatabaseRead",
                "scope": "TenantScoped",
                "status": "Granted"
            }
        ],
        "denied_capabilities": ["DatabaseWrite", "FilesystemWrite"],
        "mediator_enforcement": "FailClosed"
    });
    CliOutput::ok("extension:permissions", true, permissions)
        .with_status(ImplementationStatus::StaticDemo)
}
