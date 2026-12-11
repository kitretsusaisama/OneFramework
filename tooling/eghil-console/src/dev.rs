//! `kelson dev` — the smallest-unit rebuild supervisor (D21, implementing
//! `harness-tester/DEVELOPMENT-LOOP-CONTRACT.md`; D23 adds content-digested
//! unit scheduling).
//!
//! The promise is narrow and machine-checked above all else: a change only
//! rebuilds the artifact that owns the changed semantics, and data-only
//! changes compile nothing. Config, route, policy and flag edits are absorbed
//! by the running host's own config/route-artifact pollers; module source
//! changes build that module package; kernel-owned source is the one class
//! that rebuilds and restarts the host — reported as a controlled restart.
//!
//! The classifier, fingerprints and unit scheduler live in
//! `eghil_analyzer::devloop` so xtask's bench reads the same rules. This file
//! owns the supervisor loop and the durable unit cache in
//! `storage/framework/dev.json`; "unchanged" is always a content-digest fact,
//! never an mtime guess.
//!
//! The DEV-01..07 suite lives at the bottom of this file. It drives the same
//! generation state machine the runtime uses: stage against a generation,
//! compare-and-swap the activation, keep the retired snapshot for pinned
//! requests, and drain it only once the last pin lets go.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use crate::workspace_root;

pub use eghil_analyzer::devloop::*;

/// Durable dev-loop state: the desired/release snapshot a restart recovers
/// from. The runtime's in-memory generation is per-process; this file is the
/// content digest that must survive a restart. D23 adds the `units` object —
/// the per-unit digests of the last successful build — under the same
/// tolerant document, so a supervisor restart resumes cold only when the tree
/// really moved.
pub const DEV_STATE_FILE: &str = "storage/framework/dev.json";
pub const RESTART_SEMANTICS: &str = "listeners rebind (no socket handoff) and in-flight \
     requests are lost; generation is per-process (boot is always 1); the active content \
     digest and the durable snapshot in storage/framework/dev.json cross restarts; a \
     changed process_instance_id is how a restart is observed";

/// The developer-facing report. Every field the contract names is present:
/// change class, affected target, kernel rebuild, module artifacts, observed
/// generation, activation result and the reason for the decision. When the
/// unit scheduler ran, its decision is authoritative: a batch that touches a
/// file whose content was reverted reports no targets at all.
pub fn render_batch(
    report: &BatchReport,
    schedule: Option<&UnitSchedule>,
    generation: Option<u64>,
) -> String {
    let mut out = String::new();
    for change in &report.changes {
        out.push_str(&format!("[{}] {}\n", change.class.label(), change.path));
        out.push_str(&format!("  reason              {}\n", change.reason));
        if let Some(module) = &change.module {
            out.push_str(&format!("  module              {module}\n"));
        }
    }
    let targets = schedule
        .map(UnitSchedule::build_targets)
        .unwrap_or_else(|| report.build_targets.clone());
    let scope = schedule.map(|s| s.scope).unwrap_or(report.scope);
    let kernel_rebuild = schedule
        .map(|s| s.kernel_rebuild)
        .unwrap_or(report.kernel_rebuild);
    let target = if targets.is_empty() {
        "none".to_string()
    } else {
        targets.join(", ")
    };
    out.push_str(&format!(
        "  change class        {}\n",
        report
            .changes
            .iter()
            .map(|c| c.class.label())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out.push_str(&format!("  affected target     {target}\n"));
    out.push_str(&format!(
        "  kernel rebuilt?     {}\n",
        if kernel_rebuild { "yes" } else { "no" }
    ));
    out.push_str(&format!(
        "  module artifacts    {}\n",
        match scope {
            BuildScope::Modules => "rebuild the affected module package(s) only",
            BuildScope::Host => "not rebuilt in this layout (host rebuild)",
            BuildScope::None => "none",
        }
    ));
    if let Some(schedule) = schedule {
        out.push_str(&format!(
            "  units rebuilt       {}/{} ({} unchanged)\n",
            schedule.decisions.len(),
            schedule.units_total,
            schedule.unchanged.len()
        ));
    }
    out.push_str(&format!(
        "  generation          {}\n",
        generation
            .map(|g| format!("{g} (last observed)"))
            .unwrap_or_else(|| "unobserved (host not reachable)".into())
    ));
    let unchanged = schedule.is_some_and(|s| s.decisions.is_empty());
    out.push_str(&format!(
        "  activation result   {}\n",
        if unchanged {
            "nothing to apply: every unit matches the last successful build"
        } else {
            match scope {
                BuildScope::None => "the running host absorbs the change in place on its next poll",
                BuildScope::Modules => {
                    "the host keeps the old artifact until the explicit activate request"
                }
                BuildScope::Host => "controlled restart after the build; not a live-code reload",
            }
        }
    ));
    let reason = schedule
        .map(|s| s.reason.as_str())
        .unwrap_or(&report.reason);
    out.push_str(&format!("  reason              {reason}\n"));
    out
}

// --------------------------------------------------------------- unit cache

const UNIT_CACHE_FIELD: &str = "units";

/// Per-unit digests of the last successful build, read from the tolerant
/// `storage/framework/dev.json` document. A missing or unreadable file is an
/// empty cache (cold), never an error: refusing to start a dev loop because
/// its scratch cache was truncated would be the wrong failure.
pub fn load_unit_cache(root: &Path) -> BTreeMap<String, String> {
    let raw = match std::fs::read_to_string(root.join(DEV_STATE_FILE)) {
        Ok(raw) => raw,
        Err(_) => return BTreeMap::new(),
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return BTreeMap::new();
    };
    doc.get(UNIT_CACHE_FIELD)
        .and_then(|v| v.as_object())
        .map(|object| {
            object
                .iter()
                .filter_map(|(unit, digest)| digest.as_str().map(|d| (unit.clone(), d.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Write the unit map back under the same document, preserving every other
/// key (the recovered generation snapshot shares this file).
pub fn save_unit_cache(
    root: &Path,
    units: &BTreeMap<String, String>,
) -> anyhow::Result<std::path::PathBuf> {
    let path = root.join(DEV_STATE_FILE);
    let mut doc = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let map = doc
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("{} is not a JSON object", path.display()))?;
    map.insert(UNIT_CACHE_FIELD.to_string(), serde_json::to_value(units)?);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
    Ok(path)
}

// --------------------------------------------------------- generation state
//
// The executable specification of the dev-loop contract. The supervisor below
// delegates real activations to the host's own generation/route reloaders;
// this model is what DEV-01..07 drive, so the rules are testable without a
// wall-clock budget or a listening socket.

#[cfg(test)]
mod contract {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub const DEV_SCHEMA: u32 = 1;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct DevError {
        pub code: &'static str,
        pub detail: String,
    }

    impl DevError {
        fn new(code: &'static str, detail: impl Into<String>) -> Self {
            Self {
                code,
                detail: detail.into(),
            }
        }
    }

    impl std::fmt::Display for DevError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{}: {}", self.code, self.detail)
        }
    }

    impl std::error::Error for DevError {}

    use eghil_foundation::{AuthorizationRevision, FeatureRevision};
    use eghil_runtime_control::{Activator, Candidate, ControlEpoch, RiskLevel, ValidationReport};
    use eghil_runtime_data_plane::{
        ConfigRevision, Generation, ModulePins, RetiredGeneration, RouteRevision, RuntimeSnapshot,
    };

    pub(super) fn policy_revision(hash: &str) -> AuthorizationRevision {
        let mut acc: u64 = 1;
        for byte in hash.as_bytes() {
            acc = acc.wrapping_mul(131).wrapping_add(u64::from(*byte));
        }
        AuthorizationRevision(acc.max(1))
    }

    fn dev_journal_root(process_instance: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kelson-dev-runtime-{process_instance}"));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    /// The dev-loop's generation engine, delegating authority to
    /// [`eghil_runtime_control::Activator`] and [`eghil_runtime_data_plane::SnapshotCell`].
    pub struct DevRuntime {
        process_instance: String,
        activator: Mutex<Activator>,
    }

    impl DevRuntime {
        pub fn boot(process_instance: impl Into<String>, kernel_digest: impl Into<String>) -> Self {
            let process_instance = process_instance.into();
            let kernel_digest = kernel_digest.into();
            let first = Arc::new(RuntimeSnapshot::new(
                Generation::FIRST,
                RouteRevision {
                    manifests_hash: if kernel_digest.is_empty() {
                        "boot".to_string()
                    } else {
                        kernel_digest.clone()
                    },
                    artifact_digest: "boot".to_string(),
                },
                ConfigRevision {
                    version: 1,
                    hash: "boot".to_string(),
                },
                FeatureRevision(1),
                AuthorizationRevision(1),
                ModulePins::default(),
            ));
            let journal_root = dev_journal_root(&process_instance);
            let mut activator = Activator::boot(
                &journal_root,
                first,
                ControlEpoch::FIRST,
                process_instance.clone(),
            )
            .expect("dev runtime activator boots");
            // Readiness is a second, explicit step (G4). In the serving path the
            // host performs it after health checks; the dev runtime has no such
            // checks to run, so booting without acknowledging left every later
            // `activate` refused with "generation 1 is awaiting readiness" and
            // `kelson dev` could never stage a candidate. Acknowledge the
            // cold-boot generation here, exactly as the host would.
            if let Ok(token) = activator.readiness_token() {
                activator
                    .mark_converged(&token)
                    .expect("dev boot readiness is its own generation");
            }
            Self {
                process_instance,
                activator: Mutex::new(activator),
            }
        }

        pub fn process_instance(&self) -> &str {
            &self.process_instance
        }

        pub fn generation(&self) -> u64 {
            self.activator.lock().unwrap().generation().value()
        }

        pub fn active(&self) -> Arc<RuntimeSnapshot> {
            self.activator.lock().unwrap().pin()
        }

        pub fn retired(&self) -> Vec<RetiredGeneration> {
            self.activator.lock().unwrap().retained()
        }

        /// Stage a change against the currently serving generation. Staging is
        /// read-only: nothing a request observes moves until [`Self::activate`].
        pub fn stage(
            &self,
            _class: ChangeClass,
            apply: impl FnOnce(&mut RuntimeSnapshot),
        ) -> Candidate {
            let activator = self.activator.lock().unwrap();
            let active = activator.pin();
            let mut next = (*active).clone();
            next.generation = active.generation.next();
            apply(&mut next);
            Candidate::prepare(
                next,
                activator.epoch(),
                RiskLevel::Standard,
                ValidationReport::all_passing(),
                None,
            )
            .expect("staged dev candidate is valid")
        }

        pub fn stage_config(&self, hash: &str) -> Candidate {
            self.stage(ChangeClass::Config, |s| {
                s.config.version += 1;
                s.config.hash = hash.to_string();
            })
        }

        pub fn stage_route_table(&self, hash: &str) -> Candidate {
            self.stage(ChangeClass::Route, |s| {
                s.routes.artifact_digest = hash.to_string();
            })
        }

        pub fn stage_policy(&self, hash: &str) -> Candidate {
            self.stage(ChangeClass::Policy, |s| {
                s.policies = policy_revision(hash);
            })
        }

        pub fn stage_module(&self, module: &str, digest: &str) -> Candidate {
            self.stage(ChangeClass::ModuleSource, |s| {
                s.modules
                    .entries
                    .insert(module.to_string(), digest.to_string());
            })
        }

        /// Compare-and-swap via [`Activator::activate`].
        ///
        /// Readiness is a second, explicit step (G4), and `activate` refuses to
        /// replace a generation whose readiness was never acknowledged. The dev
        /// runtime has no health checks to run between generations — the whole
        /// point of a hot reload is that the new snapshot is live immediately —
        /// so it acknowledges each activation as soon as the swap lands.
        /// Without this a second reload in one session was refused with
        /// "a new candidate was prepared before the active generation
        /// converged", i.e. the first reload made the process un-reloadable.
        pub fn activate(&self, candidate: Candidate) -> Result<u64, DevError> {
            let mut activator = self.activator.lock().unwrap();
            let generation = activator
                .activate(&candidate)
                .map(|gen| gen.value())
                .map_err(|err| DevError::new("STALE_GENERATION", err.to_string()))?;
            if let Ok(token) = activator.readiness_token() {
                activator
                    .mark_converged(&token)
                    .map_err(|err| DevError::new("STALE_GENERATION", err.to_string()))?;
            }
            Ok(generation)
        }

        /// Pin the serving snapshot for the duration of one request.
        pub fn pin(&self) -> Arc<RuntimeSnapshot> {
            self.activator.lock().unwrap().pin()
        }

        /// Drop retired snapshots once no reader pins them anymore.
        pub fn drain(&self) -> Vec<RetiredGeneration> {
            self.activator
                .lock()
                .unwrap()
                .retained()
                .into_iter()
                .filter(|r| !r.still_pinned())
                .collect()
        }

        pub fn save_state(&self, root: &Path) -> Result<PathBuf, DevError> {
            let active = self.active();
            let state = DurableState {
                schema: DEV_SCHEMA,
                process_instance: self.process_instance.clone(),
                generation: active.generation.value(),
                active: (*active).clone(),
                saved_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or_default(),
            };
            let path = root.join(DEV_STATE_FILE);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    DevError::new("STATE_WRITE", format!("{}: {e}", parent.display()))
                })?;
            }
            let raw = serde_json::to_string_pretty(&state)
                .map_err(|e| DevError::new("STATE_WRITE", format!("serialize: {e}")))?;
            std::fs::write(&path, raw)
                .map_err(|e| DevError::new("STATE_WRITE", format!("{}: {e}", path.display())))?;
            Ok(path)
        }

        /// Boot a fresh process from the durable snapshot. The generation counter
        /// deliberately restarts at 1 (per-process); the content digest is what
        /// must match the release that was intended.
        pub fn recover(
            root: &Path,
            process_instance: impl Into<String>,
        ) -> Option<(Self, DurableState)> {
            let raw = std::fs::read_to_string(root.join(DEV_STATE_FILE)).ok()?;
            let state: DurableState = serde_json::from_str(&raw).ok()?;
            if state.schema != DEV_SCHEMA {
                return None;
            }
            let process_instance = process_instance.into();
            let mut snapshot = state.active.clone();
            snapshot.generation = Generation::FIRST;
            let journal_root = dev_journal_root(&process_instance);
            let activator = Activator::boot(
                &journal_root,
                Arc::new(snapshot),
                ControlEpoch::FIRST,
                process_instance.clone(),
            )
            .ok()?;
            Some((
                Self {
                    process_instance,
                    activator: Mutex::new(activator),
                },
                state,
            ))
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DurableState {
        pub schema: u32,
        pub process_instance: String,
        /// The generation the previous process had reached (evidence only).
        pub generation: u64,
        pub active: RuntimeSnapshot,
        pub saved_at: u64,
    }

    // --------------------------------------------------------------- validation

    pub struct ModuleCandidate<'a> {
        pub name: &'a str,
        pub digest: &'a str,
        pub api: u32,
        pub host_api: u32,
        pub required_capabilities: &'a [String],
        pub available_capabilities: &'a BTreeSet<String>,
        pub healthy: bool,
    }

    fn is_sha256_hex(text: &str) -> bool {
        text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
    }

    /// DEV-04's gates: digest shape, API compatibility, capability availability
    /// and health. Refusals are structured and never echo payload bytes.
    pub fn validate_module(candidate: &ModuleCandidate<'_>) -> Result<(), DevError> {
        if !is_sha256_hex(candidate.digest) {
            return Err(DevError::new(
                "INVALID_DIGEST",
                format!(
                    "module {} artifact digest is not a sha256 hex digest",
                    candidate.name
                ),
            ));
        }
        if candidate.api != candidate.host_api {
            return Err(DevError::new(
                "INCOMPATIBLE_API",
                format!(
                    "module {} targets API {}, host serves API {}",
                    candidate.name, candidate.api, candidate.host_api
                ),
            ));
        }
        for capability in candidate.required_capabilities {
            if !candidate.available_capabilities.contains(capability) {
                return Err(DevError::new(
                    "MISSING_CAPABILITY",
                    format!(
                        "module {} requires capability {:?}, which the host does not hold",
                        candidate.name, capability
                    ),
                ));
            }
        }
        if !candidate.healthy {
            return Err(DevError::new(
                "FAILING_HEALTH",
                format!(
                    "module {} failed its activation health check",
                    candidate.name
                ),
            ));
        }
        Ok(())
    }

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
    pub struct RouteEntry {
        pub method: String,
        pub path: String,
    }

    /// DEV-02's gate. Duplicate/conflicting method+path pairs refuse the whole
    /// table: the previous table keeps serving.
    pub fn validate_route_table(entries: &[RouteEntry]) -> Result<String, DevError> {
        let mut unique = BTreeSet::new();
        for entry in entries {
            let key = (entry.method.to_ascii_uppercase(), entry.path.clone());
            if !unique.insert(key.clone()) {
                return Err(DevError::new(
                    "ROUTE_CONFLICT",
                    format!("duplicate route {} {}", key.0, key.1),
                ));
            }
        }
        let material = unique
            .iter()
            .map(|(m, p)| format!("{m} {p}"))
            .collect::<Vec<_>>()
            .join("\n");
        Ok(eghil_deployment::sha256_hex(material.as_bytes()))
    }

    /// The policy row: a mapping that references an action the registry does not
    /// know cannot be activated.
    pub fn validate_policy(
        known_actions: &BTreeSet<String>,
        referenced: &[String],
    ) -> Result<String, DevError> {
        for action in referenced {
            if !known_actions.contains(action) {
                return Err(DevError::new(
                    "UNKNOWN_ACTION",
                    format!("policy references unknown action {:?}", action),
                ));
            }
        }
        let mut sorted = referenced.to_vec();
        sorted.sort();
        Ok(eghil_deployment::sha256_hex(sorted.join("\n").as_bytes()))
    }
}

#[cfg(test)]
pub(crate) use contract::*;

// ---------------------------------------------------------------- supervisor

#[derive(Debug, Clone)]
pub struct DevOptions {
    pub once: bool,
    pub paths: Vec<String>,
    pub json: bool,
    pub debounce_ms: u64,
    pub status_url: String,
    pub no_host: bool,
}

pub fn dev_cmd(opts: DevOptions) -> anyhow::Result<std::process::ExitCode> {
    let root = workspace_root()?;
    if opts.once {
        if opts.paths.is_empty() {
            anyhow::bail!(
                "`kelson dev --once` needs at least one `--paths` entry (for example \
                 --paths config/dev.toml) or run `kelson dev` to watch the workspace"
            );
        }
        let report = classify_batch(&root, &opts.paths);
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            print!("{}", render_batch(&report, None, None));
        }
        return Ok(std::process::ExitCode::SUCCESS);
    }
    run_supervisor(&root, &opts)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReading {
    pub process_instance: String,
    pub generation: u64,
    pub content_digest: String,
}

pub fn read_status(url: &str) -> Option<StatusReading> {
    let response = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(700))
        .build()
        .ok()?
        .get(url)
        .send()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: serde_json::Value = response.json().ok()?;
    let inner = body.get("data").unwrap_or(&body);
    Some(StatusReading {
        process_instance: inner
            .get("process_instance_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        generation: inner.get("generation").and_then(|v| v.as_u64())?,
        content_digest: inner
            .get("active_content_digest")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    })
}

fn wait_for_quiet(
    root: &Path,
    baseline: &mut BTreeMap<String, FileFingerprint>,
    pending: &mut BTreeSet<String>,
    debounce: Duration,
) -> bool {
    let poll = Duration::from_millis(150);
    loop {
        std::thread::sleep(poll);
        let now = snapshot_tree(root);
        let changed = changed_between(baseline, &now);
        if changed.is_empty() {
            if pending.is_empty() {
                return false;
            }
            return true;
        }
        pending.extend(changed);
        *baseline = now;
        std::thread::sleep(debounce);
        let after = snapshot_tree(root);
        let more = changed_between(baseline, &after);
        if more.is_empty() {
            return true;
        }
        pending.extend(more);
        *baseline = after;
    }
}

fn run_supervisor(root: &Path, opts: &DevOptions) -> anyhow::Result<std::process::ExitCode> {
    let config = crate::config_path(root);
    println!("kelson dev — smallest-unit rebuild supervisor");
    println!("  workspace   {}", root.display());
    println!("  config      {}", config.display());
    println!("  state       {DEV_STATE_FILE}");
    println!("  restart     {RESTART_SEMANTICS}");
    println!("  posture     data-only changes are absorbed in place; code changes build the");
    println!("              owning unit; kernel changes rebuild and restart the host");
    println!("              (a controlled restart, not a live-code reload)");
    println!("  debounce    {} ms", opts.debounce_ms);

    let mut host = if opts.no_host {
        None
    } else {
        Some(spawn_host(root, &config)?)
    };

    if let Some(status) = read_status(&opts.status_url) {
        println!(
            "  host        generation {} ({}…)",
            status.generation,
            status
                .process_instance
                .get(..8.min(status.process_instance.len()))
                .unwrap_or_default()
        );
    } else {
        println!(
            "  host        status unreachable at {} (observations disabled)",
            opts.status_url
        );
    }

    let mut unit_cache = load_unit_cache(root);
    if unit_cache.is_empty() {
        let seeded = unit_digests(root);
        if !seeded.is_empty() {
            save_unit_cache(root, &seeded)?;
            println!(
                "  units       {} baseline unit(s) recorded from the working tree",
                seeded.len()
            );
            unit_cache = seeded;
        }
    } else {
        println!(
            "  units       {} unit digest(s) recovered from {DEV_STATE_FILE}",
            unit_cache.len()
        );
    }
    let mut baseline = snapshot_tree(root);
    let mut pending: BTreeSet<String> = BTreeSet::new();
    let debounce = Duration::from_millis(opts.debounce_ms.max(50));

    loop {
        if let Some(child) = host.as_mut() {
            if let Some(status) = child.try_wait()? {
                println!(
                    "kelson dev: host exited with {} — supervised loop stops",
                    status
                );
                return Ok(match status.code() {
                    Some(0) | None => std::process::ExitCode::SUCCESS,
                    Some(code) => std::process::ExitCode::from(code.clamp(1, 255) as u8),
                });
            }
        }
        if !wait_for_quiet(root, &mut baseline, &mut pending, debounce) {
            continue;
        }
        let paths: Vec<String> = pending.iter().cloned().collect();
        pending.clear();
        let report = classify_batch(root, &paths);
        let schedule = unit_schedule(root, &unit_cache);
        let before = read_status(&opts.status_url).map(|s| s.generation);
        print!("{}", render_batch(&report, Some(&schedule), before));

        // Module packages first: a module artifact can be rebuilt while the
        // current host keeps serving, and a host restart afterwards starts
        // from every artifact that is current.
        let mut built: BTreeSet<String> = BTreeSet::new();
        for target in &schedule.module_targets {
            if build_module(root, target) {
                built.insert(target.clone());
            }
        }
        if let Some(host_target) = &schedule.host_target {
            if build_host(root, host_target) {
                built.insert(host_target.clone());
                if let Some(mut child) = host.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                host = Some(spawn_host(root, &config)?);
                println!(
                    "  activation result   kernel rebuilt; controlled restart issued \
                     (generation returns to 1 for the new process)"
                );
            } else {
                println!(
                    "  activation result   kernel build failed — the current process \
                     keeps serving the last known-good generation"
                );
            }
        }
        if schedule.scope == BuildScope::None && !schedule.decisions.is_empty() && before.is_some()
        {
            println!("  next                the running host swaps in place on its poller");
        }
        let waiting = record_units(root, &mut unit_cache, &schedule, &built)?;
        if waiting > 0 {
            println!(
                "  unit cache          {waiting} unit(s) stay dirty for the next batch (build failed)"
            );
        }
        if let Some(status) = read_status(&opts.status_url) {
            println!(
                "  generation          {} (observed after activation)",
                status.generation
            );
        }
    }
}

/// Record every unit whose semantics are now current, and drop disappeared
/// units so re-adding their files is a change again. Data-only units land
/// immediately: the poller owns their activation and Cargo is never involved.
/// Returns how many code-bearing units are still waiting for a successful
/// build.
fn record_units(
    root: &Path,
    cache: &mut BTreeMap<String, String>,
    schedule: &UnitSchedule,
    built_targets: &BTreeSet<String>,
) -> anyhow::Result<usize> {
    let mut waiting = 0;
    for decision in &schedule.decisions {
        let landed = match decision.scope {
            BuildScope::None => true,
            BuildScope::Modules | BuildScope::Host => decision
                .target
                .as_ref()
                .is_some_and(|target| built_targets.contains(target)),
        };
        if !landed {
            waiting += 1;
            continue;
        }
        match schedule.digests.get(&decision.unit) {
            Some(digest) => {
                cache.insert(decision.unit.clone(), digest.clone());
            }
            None => {
                cache.remove(&decision.unit);
            }
        }
    }
    save_unit_cache(root, cache)?;
    Ok(waiting)
}

fn build_module(root: &Path, target: &str) -> bool {
    println!("kelson dev: cargo build -p {target} --target wasm32-wasip1");
    match std::process::Command::new("cargo")
        .arg("build")
        .arg("--quiet")
        .arg("-p")
        .arg(target)
        .arg("--target")
        .arg("wasm32-wasip1")
        .current_dir(root)
        .status()
    {
        Ok(status) if status.success() => {
            println!(
                "  activation result   module artifact rebuilt; activate it with \
                 POST /admin/modules/activate (operator token) — the host keeps \
                 the old artifact until then"
            );
            true
        }
        Ok(status) => {
            println!(
                "  activation result   build failed ({status}) — the last known-good \
                 generation keeps serving"
            );
            false
        }
        Err(error) => {
            println!(
                "  activation result   cannot run cargo: {error} — the last \
                 known-good generation keeps serving"
            );
            false
        }
    }
}

fn build_host(root: &Path, target: &str) -> bool {
    println!("kelson dev: cargo build -p {target}");
    matches!(
        std::process::Command::new("cargo")
            .arg("build")
            .arg("--quiet")
            .arg("-p")
            .arg(target)
            .current_dir(root)
            .status(),
        Ok(status) if status.success()
    )
}

fn spawn_host(root: &Path, config: &Path) -> anyhow::Result<std::process::Child> {
    std::process::Command::new("cargo")
        .args(crate::demo_run_args())
        .current_dir(root)
        .env("KEEL_CONFIG", config)
        .spawn()
        .map_err(|e| anyhow::anyhow!("cannot spawn kelson-demo: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kelson-dev-{tag}-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn digest(tag: &str) -> String {
        eghil_deployment::sha256_hex(tag.as_bytes())
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    // DEV-01 ---------------------------------------------------------------
    #[test]
    fn dev_01_a_config_change_compiles_nothing_and_advances_one_generation() {
        let root = fixture_root("dev01");
        write(&root, "config/dev.toml", "[app]\nname = \"dev\"\n");
        let batch = classify_batch(
            &root,
            &["config/dev.toml".to_string(), "flags.json".to_string()],
        );
        assert_eq!(batch.scope, BuildScope::None, "no cargo for config/flags");
        assert!(!batch.kernel_rebuild);
        assert_eq!(batch.build_targets, Vec::<String>::new());
        assert!(batch.changes.iter().all(|c| c.class.data_only()));

        let runtime = DevRuntime::boot("proc-1", digest("kernel-v1"));
        let old_pin = runtime.pin();
        let candidate = runtime.stage_config(&digest("config-v2"));
        let generation = runtime.activate(candidate).expect("activation accepted");
        assert_eq!(generation, 2, "exactly one generation increment");
        assert_eq!(
            runtime.process_instance(),
            "proc-1",
            "process instance unchanged"
        );
        let new_pin = runtime.pin();
        assert_eq!(
            new_pin.config.hash,
            digest("config-v2"),
            "a new request sees the new value"
        );
        assert_eq!(
            old_pin.config.hash, "boot",
            "the pinned request keeps the snapshot it started with"
        );
        assert_eq!(
            runtime.retired().len(),
            1,
            "old snapshot retired, not dropped"
        );
        assert!(
            runtime.drain().is_empty(),
            "a pinned retired snapshot never drains"
        );
        drop(old_pin);
        assert_eq!(runtime.drain().len(), 1, "drained after the last pin");
        std::fs::remove_dir_all(&root).ok();
    }

    // DEV-02 ---------------------------------------------------------------
    #[test]
    fn dev_02_a_route_lands_and_a_conflicting_table_is_refused() {
        let root = fixture_root("dev02");
        write(&root, "routes/api.toml", "[[route]]\n");
        let batch = classify_batch(&root, &["routes/api.toml".to_string()]);
        assert_eq!(batch.scope, BuildScope::None);
        assert!(!batch.kernel_rebuild);
        assert_eq!(batch.changes[0].class, ChangeClass::Route);

        let loaded = vec![
            RouteEntry {
                method: "GET".into(),
                path: "/api/v1/echo/ping".into(),
            },
            RouteEntry {
                method: "POST".into(),
                path: "/api/v1/echo/ping".into(),
            },
        ];
        let runtime = DevRuntime::boot("proc-2", digest("kernel-v1"));
        let old = runtime.pin();
        let hash = validate_route_table(&loaded).expect("distinct method+path pairs coexist");
        runtime
            .activate(runtime.stage_route_table(&hash))
            .expect("route table activates");

        let mut added = loaded.clone();
        added.push(RouteEntry {
            method: "GET".into(),
            path: "/api/v1/echo/pong".into(),
        });
        let with_route = validate_route_table(&added).expect("added route is valid");
        let generation = runtime
            .activate(runtime.stage_route_table(&with_route))
            .expect("new table activates");
        assert_eq!(generation, 3);
        let pinned = runtime.pin();
        assert_eq!(
            pinned.routes.artifact_digest, with_route,
            "the route exists after activation"
        );

        let mut conflict = added.clone();
        conflict.push(RouteEntry {
            method: "get".into(),
            path: "/api/v1/echo/pong".into(),
        });
        let err = validate_route_table(&conflict).expect_err("duplicate conflicts");
        assert_eq!(err.code, "ROUTE_CONFLICT");
        assert_eq!(runtime.generation(), 3, "a refused table changes nothing");
        assert_eq!(
            runtime.active().routes.artifact_digest,
            with_route,
            "the previous route table stays active"
        );
        assert_eq!(
            old.routes.artifact_digest, "boot",
            "the in-flight request keeps the table it loaded"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_unknown_policy_action_is_refused() {
        let known: BTreeSet<String> = ["appointments.book".to_string()].into();
        let err = validate_policy(&known, &["appointments.book".into(), "billing.void".into()])
            .expect_err("unknown action");
        assert_eq!(err.code, "UNKNOWN_ACTION");
        assert!(err.detail.contains("billing.void"));

        let hash =
            validate_policy(&known, &["appointments.book".into()]).expect("known actions validate");
        let runtime = DevRuntime::boot("proc-policy", digest("kernel-v1"));
        let pinned = runtime.pin();
        assert_eq!(
            runtime
                .activate(runtime.stage_policy(&hash))
                .expect("policy generation activates"),
            2
        );
        assert_eq!(runtime.active().policies, contract::policy_revision(&hash));
        assert_eq!(
            pinned.policies,
            eghil_foundation::AuthorizationRevision(1),
            "the in-flight request keeps the policy it loaded"
        );
        assert_eq!(
            runtime.process_instance(),
            "proc-policy",
            "a policy swap never restarts the process"
        );
    }

    // DEV-03 ---------------------------------------------------------------
    #[test]
    fn dev_03_a_module_update_moves_the_module_digest_not_the_kernel() {
        let runtime = DevRuntime::boot("proc-3", digest("kernel-v1"));
        let kernel_before = runtime.active().routes.manifests_hash.clone();
        let v1 = digest("module-v1");
        runtime
            .activate(runtime.stage_module("billing", &v1))
            .expect("v1 activates");
        let old_pin = runtime.pin();
        assert_eq!(old_pin.modules.digest_of("billing"), Some(v1.as_str()));

        let v2 = digest("module-v2");
        runtime
            .activate(runtime.stage_module("billing", &v2))
            .expect("v2 activates");
        let new_pin = runtime.pin();
        assert_eq!(
            new_pin.modules.digest_of("billing"),
            Some(v2.as_str()),
            "a new request gets v2"
        );
        assert_eq!(
            old_pin.modules.digest_of("billing"),
            Some(v1.as_str()),
            "the pinned request finishes with v1"
        );
        assert_eq!(
            new_pin.routes.manifests_hash, kernel_before,
            "the kernel artifact is untouched"
        );
        let retired = runtime.retired();
        assert_eq!(retired.len(), 2, "both previous generations are retained");
        assert!(retired
            .iter()
            .any(|r| r.generation == old_pin.generation && r.still_pinned()));
        assert!(
            !runtime
                .drain()
                .iter()
                .any(|r| r.generation == old_pin.generation),
            "v1 is retained while an old pin is live"
        );
        let old_gen = old_pin.generation;
        drop(old_pin);
        let drained = runtime.drain();
        assert!(drained.iter().any(|r| r.generation == old_gen));
    }

    // DEV-04 ---------------------------------------------------------------
    #[test]
    fn dev_04_an_invalid_module_is_refused_without_moving_anything() {
        let runtime = DevRuntime::boot("proc-4", digest("kernel-v1"));
        let available: BTreeSet<String> = ["appointments.book".to_string()].into();
        let base = runtime.active();

        let bad_digest = ModuleCandidate {
            name: "billing",
            digest: "not-a-digest-with-a-secret-sk_live_123",
            api: 1,
            host_api: 1,
            required_capabilities: &[],
            available_capabilities: &available,
            healthy: true,
        };
        let err = validate_module(&bad_digest).expect_err("digest refused");
        assert_eq!(err.code, "INVALID_DIGEST");
        assert!(
            !err.detail.contains("sk_live_123"),
            "a refusal never echoes payload secrets: {err}"
        );

        let valid_digest = digest("module-v1");
        let required = vec!["appointments.cancel".to_string()];
        let missing = ModuleCandidate {
            digest: &valid_digest,
            required_capabilities: &required,
            ..bad_digest
        };
        assert_eq!(
            validate_module(&missing)
                .expect_err("capability refused")
                .code,
            "MISSING_CAPABILITY"
        );

        let incompatible = ModuleCandidate {
            digest: &valid_digest,
            api: 2,
            required_capabilities: &[],
            ..bad_digest
        };
        assert_eq!(
            validate_module(&incompatible)
                .expect_err("api refused")
                .code,
            "INCOMPATIBLE_API"
        );

        let unhealthy = ModuleCandidate {
            digest: &valid_digest,
            healthy: false,
            ..bad_digest
        };
        assert_eq!(
            validate_module(&unhealthy)
                .expect_err("health refused")
                .code,
            "FAILING_HEALTH"
        );

        assert_eq!(runtime.generation(), 1, "generation never moved");
        assert_eq!(
            runtime.active().hash(),
            base.hash(),
            "behavior is unchanged"
        );
        let _ = runtime.drain();
    }

    // DEV-05 ---------------------------------------------------------------
    #[test]
    fn dev_05_two_candidates_staged_against_one_generation_only_one_wins() {
        let runtime = DevRuntime::boot("proc-5", digest("kernel-v1"));
        let first = runtime.stage_config(&digest("config-a"));
        let second = runtime.stage_config(&digest("config-b"));
        assert_eq!(runtime.activate(first).expect("first wins"), 2);
        let err = runtime.activate(second).expect_err("second is stale");
        assert_eq!(err.code, "STALE_GENERATION");
        assert!(
            err.detail.contains("active generation 2") || err.detail.contains("now serving 2"),
            "the conflict names the serving generation: {err}"
        );
        assert_eq!(
            runtime.active().config.hash,
            digest("config-a"),
            "the loser cannot overwrite the winner"
        );

        let retried = runtime.stage_config(&digest("config-b"));
        assert_eq!(runtime.activate(retried).expect("revalidated retry"), 3);
        assert_eq!(runtime.active().config.hash, digest("config-b"));
    }

    // DEV-06 ---------------------------------------------------------------
    #[test]
    fn dev_06_the_classifier_separates_kernel_from_data_only_changes() {
        let root = fixture_root("dev06");
        write(
            &root,
            "examples/app-billing/Cargo.toml",
            "[package]\nname = \"kelson-mod-billing\"\nversion = \"0.1.0\"\n",
        );
        write(
            &root,
            "examples/app-billing/src/refund.rs",
            "pub fn refund() {}\n",
        );
        write(&root, "runtime/kelson-demo/src/lib.rs", "fn boot() {}\n");
        write(&root, "crates/foundation/core/src/lib.rs", "fn core() {}\n");
        write(&root, "config/dev.toml", "[app]\n");
        write(&root, "routes/api.toml", "[[route]]\n");
        write(&root, "database/migrations/0001_init.sql", "SELECT 1;\n");
        write(&root, "target/debug/build/output.txt", "ignored\n");
        write(&root, "storage/framework/routes.json", "{}\n");

        let kernel = classify(&root, "runtime/kelson-demo/src/lib.rs");
        assert_eq!(kernel.class, ChangeClass::Kernel);
        let core = classify(&root, "crates/foundation/core/src/lib.rs");
        assert_eq!(core.class, ChangeClass::Kernel);

        let report = classify_batch(
            &root,
            &[
                "config/dev.toml".to_string(),
                "routes/api.toml".to_string(),
                "database/migrations/0001_init.sql".to_string(),
            ],
        );
        assert_eq!(report.scope, BuildScope::None);
        assert!(!report.kernel_rebuild);

        let module = classify(&root, "examples/app-billing/src/refund.rs");
        assert_eq!(module.class, ChangeClass::ModuleSource);
        assert_eq!(module.package.as_deref(), Some("kelson-mod-billing"));
        let batch = classify_batch(&root, &["examples/app-billing/src/refund.rs".to_string()]);
        assert_eq!(batch.scope, BuildScope::Modules);
        assert_eq!(batch.build_targets, vec!["kelson-mod-billing"]);
        assert!(!batch.kernel_rebuild);

        let kernel_batch = classify_batch(&root, &["runtime/kelson-demo/src/lib.rs".to_string()]);
        assert_eq!(kernel_batch.scope, BuildScope::Host);
        assert!(kernel_batch.kernel_rebuild, "the control case must rebuild");

        let generated = classify(&root, "target/debug/build/output.txt");
        assert_eq!(generated.class, ChangeClass::Ignored);
        let storage = classify(&root, "storage/framework/routes.json");
        assert_eq!(storage.class, ChangeClass::Ignored);
        std::fs::remove_dir_all(&root).ok();
    }

    // DEV-07 ---------------------------------------------------------------
    #[test]
    fn dev_07_a_restart_recovers_the_durable_snapshot_and_resets_generation() {
        let root = fixture_root("dev07");
        let runtime = DevRuntime::boot("proc-before", digest("kernel-v1"));
        runtime
            .activate(runtime.stage_config(&digest("config-v2")))
            .expect("config lands");
        runtime
            .activate(runtime.stage_module("billing", &digest("module-v2")))
            .expect("module lands");
        let intended_config = runtime.active().config.hash.clone();
        let intended_modules = runtime.active().modules.clone();
        let path = runtime.save_state(&root).expect("state persists");
        assert!(path.ends_with(DEV_STATE_FILE.replace('/', std::path::MAIN_SEPARATOR_STR)));

        let (recovered, durable) =
            DevRuntime::recover(&root, "proc-after").expect("durable state recovered");
        assert_ne!(
            recovered.process_instance(),
            runtime.process_instance(),
            "a restart changes the process instance"
        );
        assert_eq!(recovered.generation(), 1, "generation is per-process");
        assert_eq!(
            durable.generation, 3,
            "the previous process's count is evidence"
        );
        assert_eq!(
            recovered.active().config.hash,
            intended_config,
            "the active content digest matches the intended release"
        );
        assert_eq!(recovered.active().modules, intended_modules);
        assert!(RESTART_SEMANTICS.contains("per-process"));
        assert!(RESTART_SEMANTICS.contains(DEV_STATE_FILE));
        assert!(
            RESTART_SEMANTICS.contains("in-flight requests are lost")
                && RESTART_SEMANTICS.contains("no socket handoff"),
            "the contract separates the listener request stream from state: {RESTART_SEMANTICS}"
        );
        assert!(RESTART_SEMANTICS.contains("content digest"));
        std::fs::remove_dir_all(&root).ok();
    }

    // DEV-002 / DEV-003 (last known-good and stale revisions) --------------
    #[test]
    fn a_failed_build_keeps_the_last_known_good_digest_and_a_mid_build_edit_stays_dirty() {
        let root = fixture_root("last-known-good");
        write(
            &root,
            "examples/app-billing/Cargo.toml",
            "[package]\nname = \"kelson-mod-billing\"\nversion = \"0.1.0\"\n",
        );
        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn one() {}\n",
        );

        let baseline = unit_digests(&root);
        let mut cache = baseline.clone();
        let unit = "module:billing".to_string();

        // The developer edits the module; the schedule pins the digest of the
        // tree the build is requested for.
        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn two() {}\n",
        );
        let schedule = unit_schedule(&root, &cache);
        assert_eq!(schedule.scope, BuildScope::Modules);
        let scheduled = schedule
            .digests
            .get(&unit)
            .cloned()
            .expect("the edited unit carries the scheduled digest");
        assert_ne!(scheduled, baseline[&unit]);

        // The build fails: nothing is recorded, and the durable cache still
        // names the last source that built successfully.
        let waiting = record_units(&root, &mut cache, &schedule, &BTreeSet::new()).unwrap();
        assert_eq!(waiting, 1, "the failed unit waits for a successful build");
        assert_eq!(cache, baseline, "a failed build never advances the cache");
        assert_eq!(
            load_unit_cache(&root),
            baseline,
            "a restart recovers the last successful build, not the attempted one"
        );

        // A second edit lands while the build was running. The successful
        // build records the digest it was requested for, not the newer tree.
        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn three() {}\n",
        );
        let built: BTreeSet<String> = schedule.module_targets.iter().cloned().collect();
        let waiting = record_units(&root, &mut cache, &schedule, &built).unwrap();
        assert_eq!(waiting, 0);
        assert_eq!(
            cache.get(&unit),
            Some(&scheduled),
            "the build identity is the source the build compiled"
        );

        // The mid-build edit is still dirty, so no stale revision can be
        // claimed as current on the next scan.
        let next = unit_schedule(&root, &cache);
        assert_eq!(next.scope, BuildScope::Modules);
        assert!(
            next.digests
                .get(&unit)
                .is_some_and(|digest| digest != &scheduled),
            "the newer edit must stay dirty"
        );
        assert_eq!(next.build_targets(), vec!["kelson-mod-billing".to_string()]);
        std::fs::remove_dir_all(&root).ok();
    }

    // --------------------------------------------------------- fingerprints

    #[test]
    fn the_fingerprinter_ignores_generated_outputs_and_detects_real_edits() {
        let root = fixture_root("fp");
        write(&root, "examples/app-billing/src/lib.rs", "v1\n");
        write(&root, "examples/app-billing/artifact/guest.wasm", "bytes\n");
        write(&root, "target/debug/out.o", "obj\n");
        write(&root, "storage/framework/dev.json", "{}\n");
        write(&root, "config/dev.toml", "[app]\n");
        let before = snapshot_tree(&root);
        assert!(before.contains_key("examples/app-billing/src/lib.rs"));
        assert!(before.contains_key("config/dev.toml"));
        assert!(
            !before.keys().any(|p| p.contains("/artifact/")
                || p.starts_with("target/")
                || p.starts_with("storage/")),
            "generated outputs never trigger a rebuild: {:?}",
            before.keys().collect::<Vec<_>>()
        );

        write(&root, "examples/app-billing/src/lib.rs", "v2\n");
        let after = snapshot_tree(&root);
        assert_eq!(
            changed_between(&before, &after),
            vec!["examples/app-billing/src/lib.rs".to_string()],
            "one edit, one changed unit"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_batch_report_names_every_contract_field() {
        let root = fixture_root("render");
        write(&root, "config/dev.toml", "[app]\n");
        let report = classify_batch(&root, &["config/dev.toml".to_string()]);
        let text = render_batch(&report, None, Some(7));
        for needle in [
            "change class",
            "affected target",
            "kernel rebuilt?",
            "module artifacts",
            "generation",
            "activation result",
            "reason",
        ] {
            assert!(text.contains(needle), "report names {needle:?}: {text}");
        }
        assert!(text.contains("7 (last observed)"));

        // D23: the scheduler's verdict is authoritative over the path batch.
        let edited = unit_digests(&root);
        write(&root, "config/dev.toml", "[app]\nname = \"dev\"\n");
        let schedule = unit_schedule(&root, &edited);
        let with_units = render_batch(&report, Some(&schedule), Some(7));
        assert!(with_units.contains("units rebuilt       1/1 (0 unchanged)"));
        assert!(with_units.contains("affected target     none"));
        assert!(with_units.contains("absorbs the change in place"));

        let quiet = unit_schedule(&root, &unit_digests(&root));
        let nothing = render_batch(&report, Some(&quiet), Some(7));
        assert!(nothing.contains("units rebuilt       0/1 (1 unchanged)"));
        assert!(nothing.contains("nothing to apply"));
        assert!(nothing.contains("affected target     none"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_unit_cache_round_trips_and_preserves_the_recovered_snapshot() {
        let root = fixture_root("unit-cache");
        std::fs::create_dir_all(root.join("storage/framework")).unwrap();
        std::fs::write(
            root.join(DEV_STATE_FILE),
            r#"{"schema":1,"generation":3,"units":{"kernel":"old"}}"#,
        )
        .unwrap();

        let mut cache = load_unit_cache(&root);
        assert_eq!(cache.get("kernel").map(String::as_str), Some("old"));
        cache.insert("config".to_string(), "abc".to_string());
        save_unit_cache(&root, &cache).unwrap();

        let raw = std::fs::read_to_string(root.join(DEV_STATE_FILE)).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(doc["schema"], 1, "other writers' keys survive");
        assert_eq!(doc["generation"], 3);
        assert_eq!(doc["units"]["config"], "abc");
        assert_eq!(load_unit_cache(&root).len(), 2);

        std::fs::write(root.join(DEV_STATE_FILE), "not json").unwrap();
        assert!(
            load_unit_cache(&root).is_empty(),
            "a truncated scratch cache is cold, never fatal"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_scheduler_skips_a_rebuild_after_the_edit_is_reverted() {
        let root = fixture_root("unit-revert");
        write(
            &root,
            "examples/app-billing/Cargo.toml",
            "[package]\nname = \"kelson-mod-billing\"\nversion = \"0.1.0\"\n",
        );
        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn one() {}\n",
        );
        let baseline = unit_digests(&root);
        save_unit_cache(&root, &baseline).unwrap();
        let cache = load_unit_cache(&root);
        assert_eq!(cache, baseline, "the durable cache is the baseline");

        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn two() {}\n",
        );
        let schedule = unit_schedule(&root, &cache);
        assert_eq!(schedule.scope, BuildScope::Modules);
        assert_eq!(
            schedule.module_targets,
            vec!["kelson-mod-billing".to_string()]
        );
        assert!(!schedule.kernel_rebuild);

        write(
            &root,
            "examples/app-billing/src/lib.rs",
            "pub fn one() {}\n",
        );
        let quiet = unit_schedule(&root, &load_unit_cache(&root));
        assert!(quiet.decisions.is_empty(), "{:?}", quiet.decisions);
        assert_eq!(quiet.build_targets(), Vec::<String>::new());
        assert!(quiet.reason.contains("every watched unit matches"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn normalized_paths_accept_windows_and_absolute_forms() {
        let root = fixture_root("norm");
        let abs = root.join("config").join("dev.toml");
        assert_eq!(
            normalize_path(&root, &abs.display().to_string()),
            "config/dev.toml"
        );
        assert_eq!(
            normalize_path(&root, ".\\config\\dev.toml"),
            "config/dev.toml"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
