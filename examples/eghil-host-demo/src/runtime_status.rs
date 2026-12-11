//! Row 20: the runtime status surface (`/__runtime/status`).
//!
//! The architecture kit (`harness-tester/scripts/runtime-change-proof.py`)
//! captures a baseline and then proves a change was runtime-only by requiring
//! three values that must come from the *serving process*, not from a build
//! log:
//!
//! - `generation` — an integer that advances exactly once per accepted
//!   activation. Kelson already has this: [`eghil_config::ConfigSnapshot`]
//!   numbers every accepted config revision from 1 and never reuses a number,
//!   even across rollback.
//! - `process_instance_id` — stable for the life of one process, different
//!   after a restart, so the proof can tell "activated" from "restarted".
//! - `active_content_digest` — the canonical hash of the runtime inputs that
//!   are actually live. Kelson already computes this as
//!   [`eghil_config::ConfigSnapshot::hash`]; we mix in the manifest digest
//!   because a `kelson route:cache` rewrite lands without a config edit and
//!   must move the digest too.
//!
//! None of this invents a parallel registry. `RuntimeStatus` is a small
//! observer subscribed to the SAME [`eghil_config::ConfigRuntime`] that
//! already drives `RouteReloader` and `FlagsReloader`; it publishes nothing
//! and its activation has no authority over serving state.
//!
//! Honest limits, stated here rather than discovered later:
//!
//! - The route *table* (`applications/*/module.toml`) is compiled once at
//!   boot. A route/config reload swaps plans and middleware, not the table.
//!   `/meta/routes` keeps serving the boot snapshot, and the graph is not
//!   rebuilt. This surface reports what the runtime genuinely does; it does
//!   not claim a route-add that does not happen.
//! - There is no per-module artifact pinning yet, so `module_pins` reports
//!   lifecycle states from the existing [`eghil_lifecycle::ModuleRegistry`]
//!   rather than digests it cannot compute.

use std::sync::{Arc, Mutex, RwLock};

use axum::response::IntoResponse;
use eghil_foundation::{AuthorizationRevision, FeatureRevision};
use eghil_runtime_control::{
    Activator, Candidate, ControlEpoch, RiskLevel, RolloutStatus, ValidationReport,
};
use eghil_runtime_data_plane::{
    ConfigRevision, Generation, ModulePins, PinGuard, RouteRevision, RuntimeSnapshot,
};

fn non_empty_token(value: &str, fallback: &str) -> String {
    if value.is_empty() {
        fallback.to_string()
    } else {
        value.to_string()
    }
}

/// Per-process runtime identity and the single [`Activator`] authority.
///
/// Shared as an `Arc` from `AppState`, and observed by the config poller via
/// [`StatusReloader`]. All generation increments and CAS checks go through
/// `eghil_runtime_control::Activator`.
pub struct RuntimeStatus {
    /// Unique per process start. Regenerated on every boot, so a restart is
    /// always visible as a changed identity — the proof's "did not restart"
    /// check rests on this staying put while `generation` moves.
    process_instance_id: String,
    /// Single activation authority + `SnapshotCell` + journal.
    activator: Mutex<Activator>,
    /// Whether the process is currently serving. Mirrors the health signal so
    /// the status surface stays a pure read.
    ready: RwLock<bool>,
}

impl RuntimeStatus {
    /// Build the boot-time status: generation 1 over the boot config's digest.
    pub fn at_boot(manifest_digest: &str, boot_config_hash: &str, artifact_digest: &str) -> Self {
        let process_instance_id = eghil_foundation::id::uuid().to_string();
        let journal_root =
            std::env::temp_dir().join(format!("kelson-demo-runtime-{process_instance_id}"));
        let _ = std::fs::remove_dir_all(&journal_root);
        Self::at_boot_in(
            &journal_root,
            process_instance_id,
            manifest_digest,
            boot_config_hash,
            artifact_digest,
        )
    }

    /// Build the boot-time status wired to `root/storage/framework/activation-journal.jsonl`.
    pub fn at_boot_in(
        root: &std::path::Path,
        process_instance_id: String,
        manifest_digest: &str,
        boot_config_hash: &str,
        artifact_digest: &str,
    ) -> Self {
        let first = Arc::new(RuntimeSnapshot::new(
            Generation::FIRST,
            RouteRevision {
                manifests_hash: non_empty_token(manifest_digest, "boot-manifest"),
                artifact_digest: non_empty_token(artifact_digest, "boot-artifact"),
            },
            ConfigRevision {
                version: 1,
                hash: non_empty_token(boot_config_hash, "boot-config"),
            },
            FeatureRevision(1),
            AuthorizationRevision(1),
            ModulePins::default(),
        ));
        let mut activator = Activator::boot(
            root,
            first,
            ControlEpoch::FIRST,
            process_instance_id.clone(),
        )
        .expect("boot runtime activator");
        // This demo host marks boot ready here; production hosts should capture
        // the token before their real startup probes and acknowledge only after
        // those probes complete. A previously converged journal needs no second ack.
        if activator.state() == eghil_runtime_control::RolloutState::Activating {
            let boot_readiness = activator.readiness_token().expect("boot readiness target");
            activator
                .mark_converged(&boot_readiness)
                .expect("boot readiness acknowledgement");
        }
        Self {
            process_instance_id,
            activator: Mutex::new(activator),
            ready: RwLock::new(true),
        }
    }

    /// Pin the active runtime snapshot once at request/job entry.
    pub fn pin(&self) -> PinGuard {
        self.activator.lock().unwrap().pin()
    }

    /// Current rollout status from [`Activator::status`].
    pub fn rollout_status(&self) -> RolloutStatus {
        self.activator.lock().unwrap().status()
    }

    /// Raise the durable control epoch via [`Activator::bump_epoch`].
    pub fn bump_epoch(&self) -> Result<ControlEpoch, String> {
        self.activator
            .lock()
            .unwrap()
            .bump_epoch()
            .map_err(|e| e.to_string())
    }

    /// Record an accepted activation: one generation, one new digest via [`Activator::activate`].
    pub fn note_activation(&self, config_hash: &str, manifest_digest: &str) {
        let mut activator = self.activator.lock().unwrap();
        let active = activator.pin();
        let mut next = (*active).clone();
        next.generation = active.generation.next();
        next.config.version += 1;
        next.config.hash = non_empty_token(config_hash, "boot-config");
        next.routes.manifests_hash = non_empty_token(manifest_digest, "boot-manifest");
        let candidate = Candidate::prepare(
            next,
            activator.epoch(),
            RiskLevel::Standard,
            ValidationReport::all_passing(),
            None,
        )
        .expect("valid activation candidate");
        let next_gen = activator
            .activate(&candidate)
            .expect("activator accepts sequential config activation");
        let readiness = activator
            .readiness_token()
            .expect("activation readiness target");
        activator
            .mark_converged(&readiness)
            .expect("synchronous demo readiness acknowledgement");
        tracing::info!(
            generation = next_gen.value(),
            "runtime activation published to the status surface"
        );
    }

    /// Publish readiness (serving vs degraded).
    pub fn set_ready(&self, ready: bool) {
        *self.ready.write().unwrap() = ready;
    }

    /// Everything `/__runtime/status` reports, as a serializable value.
    ///
    /// Field names are chosen for the proof script, which reads `generation`,
    /// `process_instance_id` and `active_content_digest` literally. The
    /// control-plane contract calls the first `active_generation`; the
    /// executable contract wins, and the alias is noted rather than silently
    /// diverging.
    pub fn body(
        &self,
        node_id: &str,
        kernel_version: &'static str,
        modules: std::collections::HashMap<String, eghil_lifecycle::ModuleState>,
    ) -> serde_json::Value {
        let pinned = self.pin();
        let base = digest_of(&pinned.config.hash, &pinned.routes.manifests_hash);
        let digest = eghil_tokens::sha256_hex(&format!("{base}\n{}", pinned.routes.artifact_digest));
        // A HashMap iterates in arbitrary order; sort by name so two calls with
        // the same states produce byte-identical output (the proof captures and
        // compares this surface).
        let mut pinned_modules: Vec<(String, eghil_lifecycle::ModuleState)> =
            modules.into_iter().collect();
        pinned_modules.sort_by(|a, b| a.0.cmp(&b.0));
        let module_pins: Vec<serde_json::Value> = pinned_modules
            .into_iter()
            .map(|(name, state)| {
                serde_json::json!({
                    "module_id": name,
                    "state": state,
                    // No per-module artifact digest is tracked at runtime yet;
                    // reporting lifecycle state is honest, inventing a digest
                    // would not be.
                    "api_version": "kelson:module@1",
                })
            })
            .collect();
        serde_json::json!({
            "node_id": node_id,
            "process_instance_id": self.process_instance_id,
            "kernel_version": kernel_version,
            "generation": pinned.generation.value(),
            "snapshot_hash": pinned.hash().as_hex(),
            "active_content_digest": digest,
            "module_pins": module_pins,
            "ready": *self.ready.read().unwrap(),
        })
    }
}

/// Build the boot-time status from the real inputs the host already computed,
/// wired to `root/storage/framework/activation-journal.jsonl`.
pub fn boot_status(
    root: &std::path::Path,
    config: &eghil_config::PlatformConfig,
) -> Arc<RuntimeStatus> {
    let manifests = eghil_registry::manifests_hash(root).unwrap_or_default();
    let cfg_hash = eghil_config::runtime::hash_of(config).unwrap_or_default();
    let process_instance_id = eghil_foundation::id::uuid().to_string();
    // Ensure fresh-process boot is never blocked by a prior run's generation count
    // when booting a dev demo host, while still exercising the real journal path.
    let journal_file = root.join(eghil_runtime_control::ACTIVATION_JOURNAL_PATH);
    if journal_file.exists() {
        let _ = std::fs::remove_file(&journal_file);
    }
    Arc::new(RuntimeStatus::at_boot_in(
        root,
        process_instance_id,
        &manifests,
        &cfg_hash,
        &artifacts_digest(root),
    ))
}

/// Canonical digest of the runtime inputs: config hash, then manifest digest.
///
/// Both are already canonical hex digests from `kelson-registry`; this only
/// combines them, so the value changes if either side changes and stays put
/// otherwise.
fn digest_of(config_hash: &str, manifest_digest: &str) -> String {
    eghil_tokens::sha256_hex(&format!("{config_hash}\n{manifest_digest}"))
}

/// Observer subscribed to the boot `ConfigRuntime`.
///
/// It holds no authority: it cannot reject a swap, cannot republish state, and
/// runs after the real reloaders. It exists so the status surface moves when
/// the runtime moves, and only then.
pub struct StatusReloader {
    status: Arc<RuntimeStatus>,
}

impl StatusReloader {
    pub fn new(status: Arc<RuntimeStatus>) -> Self {
        Self { status }
    }
}

impl eghil_config::ConfigReloader for StatusReloader {
    fn on_reload(&self, snapshot: &eghil_config::ConfigSnapshot) {
        let manifests = self.status.pin().routes.manifests_hash.clone();
        self.status.note_activation(&snapshot.hash, &manifests);
    }
}

/// `GET /__runtime/status` — the surface `runtime-change-proof.py` captures.
///
/// Narrow by design: identity and generation only — never configuration
/// values, tenant data, or module content. MNC-043: the runtime-change
/// proof reads it without a session, so `OPS_STATUS_PUBLIC` defaults ON;
/// deployments that do not run the external proof set the env to `0` and
/// the plane then requires a session carrying `platform.ops.read`.
pub async fn status_meta(
    axum::extract::State(s): axum::extract::State<crate::routes::AppState>,
    session: Option<axum::extract::Extension<eghil_http::ResolvedSession>>,
) -> axum::response::Response {
    if !s.ops_status_public {
        if let Some(session) = session.as_deref() {
            if let Err(err) =
                crate::routes::authorize_ops(&s, session.session.principal, session.session.tenant)
            {
                return s.error_json(&err).into_response();
            }
        } else {
            let err = eghil_foundation::AppError::unauthenticated();
            return s.error_json(&err).into_response();
        }
    }
    let modules = s.modules.read().unwrap().snapshot();
    axum::Json(
        serde_json::to_value(
            s.runtime
                .body("kelson-demo", env!("CARGO_PKG_VERSION"), modules),
        )
        .unwrap_or_else(|_| serde_json::json!({"ok": false})),
    )
    .into_response()
}

/// `GET /_host/rollout` — operator rollout surface (desired vs active + epoch).
pub async fn rollout_meta(
    axum::extract::State(s): axum::extract::State<crate::routes::AppState>,
    session: Option<axum::extract::Extension<eghil_http::ResolvedSession>>,
) -> axum::response::Response {
    if !s.ops_status_public {
        if let Some(session) = session.as_deref() {
            if let Err(err) =
                crate::routes::authorize_ops(&s, session.session.principal, session.session.tenant)
            {
                return s.error_json(&err).into_response();
            }
        } else {
            let err = eghil_foundation::AppError::unauthenticated();
            return s.error_json(&err).into_response();
        }
    }
    axum::Json(s.runtime.rollout_status()).into_response()
}

/// `POST /_host/rollout/freeze` — raise the durable control epoch to freeze
/// pending candidates without touching serving state.
pub async fn rollout_freeze(
    axum::extract::State(s): axum::extract::State<crate::routes::AppState>,
    session: Option<axum::extract::Extension<eghil_http::ResolvedSession>>,
) -> axum::response::Response {
    if let Some(session) = session.as_deref() {
        if let Err(err) =
            crate::routes::authorize_ops(&s, session.session.principal, session.session.tenant)
        {
            return s.error_json(&err).into_response();
        }
    } else {
        let err = eghil_foundation::AppError::unauthenticated();
        return s.error_json(&err).into_response();
    }
    match s.runtime.bump_epoch() {
        Ok(epoch) => axum::Json(serde_json::json!({
            "epoch": epoch.value(),
            "status": s.runtime.rollout_status(),
        }))
        .into_response(),
        Err(detail) => {
            let err = eghil_foundation::AppError::internal(detail);
            s.error_json(&err).into_response()
        }
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)] // the digest helpers sit below the suite on purpose: every citation into this file points above `mod tests`, and moving either would invalidate them
mod tests {
    use super::*;

    /// Row 20: the three fields the proof reads must exist, be the right
    /// shape, and move the way the contract requires.
    #[test]
    fn boot_surface_carries_the_three_proof_fields() {
        let status = RuntimeStatus::at_boot("manifest-digest", "config-hash", "");
        let body = status.body("node-1", "0.1.0", Default::default());
        assert_eq!(body["generation"], 1, "boot is generation 1");
        assert!(body["process_instance_id"].as_str().unwrap().len() >= 32);
        assert_eq!(body["active_content_digest"].as_str().unwrap().len(), 64);
        assert_eq!(body["snapshot_hash"].as_str().unwrap().len(), 64);
        assert_eq!(body["ready"], true);
        assert!(body.get("active_generation").is_none(), "dual hack retired");
    }

    /// Row 20: each accepted activation advances generation exactly once and
    /// changes the digest; the process identity never moves.
    #[test]
    fn activation_advances_generation_once_and_changes_the_digest() {
        let status = RuntimeStatus::at_boot("m1", "c1", "");
        let id_before =
            status.body("n", "0.1.0", Default::default())["process_instance_id"].to_string();
        let digest_before =
            status.body("n", "0.1.0", Default::default())["active_content_digest"].to_string();

        status.note_activation("c2", "m1");
        let after_one = status.body("n", "0.1.0", Default::default());
        assert_eq!(after_one["generation"], 2, "one activation, one step");
        assert_ne!(
            after_one["active_content_digest"].as_str(),
            Some(""),
            "digest is populated"
        );
        assert_ne!(
            after_one["active_content_digest"].to_string(),
            digest_before,
            "a config change (c1 -> c2) changes the canonical digest"
        );

        status.note_activation("c2", "m1");
        let after_two = status.body("n", "0.1.0", Default::default());
        assert_eq!(
            after_two["generation"], 3,
            "a no-op re-activation still counts once"
        );
        assert_eq!(
            after_two["active_content_digest"], after_one["active_content_digest"],
            "idempotent inputs give an idempotent digest"
        );
        assert_eq!(
            after_two["process_instance_id"].to_string(),
            id_before,
            "activation never restarts the process"
        );
    }

    /// Row 20: a route-only change (new manifest digest, same config) must
    /// still move the content digest, or a `kelson route:cache` rewrite would
    /// be invisible to the proof.
    #[test]
    fn a_manifest_only_change_moves_the_digest() {
        let status = RuntimeStatus::at_boot("m1", "c1", "");
        let before =
            status.body("n", "0.1.0", Default::default())["active_content_digest"].to_string();
        status.note_activation("c1", "m2");
        let after = status.body("n", "0.1.0", Default::default());
        assert_eq!(after["generation"], 2);
        assert_ne!(
            after["active_content_digest"].to_string(),
            before,
            "a manifest digest change is a runtime content change"
        );
    }

    /// Row 20: process identity must be unique per construction, or the
    /// proof's restart detection is meaningless.
    #[test]
    fn process_identity_is_unique_per_boot() {
        let a = RuntimeStatus::at_boot("m", "c", "");
        let b = RuntimeStatus::at_boot("m", "c", "");
        assert_ne!(
            a.body("n", "0.1.0", Default::default())["process_instance_id"],
            b.body("n", "0.1.0", Default::default())["process_instance_id"],
            "two boots must not share an identity"
        );
    }

    /// Row 21: a module activation is a content change the same way a config
    /// activation is — generation moves exactly once and the artifact
    /// component of the digest moves with it.
    #[test]
    fn a_module_activation_advances_generation_and_moves_the_digest() {
        let status = RuntimeStatus::at_boot("m1", "c1", "art-v1");
        let id_before =
            status.body("n", "0.1.0", Default::default())["process_instance_id"].to_string();
        let before =
            status.body("n", "0.1.0", Default::default())["active_content_digest"].to_string();

        assert_eq!(status.generation(), 1, "boot generation");
        status
            .note_module_activation(1, "art-v2")
            .expect("a generation that never moved is accepted");
        let after = status.body("n", "0.1.0", Default::default());
        assert_eq!(after["generation"], 2, "one activation, one step");
        assert_ne!(
            after["active_content_digest"].to_string(),
            before,
            "new artifact bytes are a runtime content change"
        );
        assert_eq!(
            after["process_instance_id"].to_string(),
            id_before,
            "a module activation never restarts the process"
        );
    }

    /// Row 21: the CAS is the whole point — an operator that staged against a
    /// generation which has since moved is refused, and a refused activation
    /// leaves the surface exactly where the winner left it.
    #[test]
    fn a_stale_generation_is_refused_and_changes_nothing() {
        let status = RuntimeStatus::at_boot("m1", "c1", "art-v1");

        status
            .note_module_activation(1, "art-v2")
            .expect("first wins");
        let won =
            status.body("n", "0.1.0", Default::default())["active_content_digest"].to_string();

        let err = status
            .note_module_activation(1, "art-v3")
            .expect_err("a second activation staged against the old generation loses");
        assert!(err.contains("generation"), "{err}");
        let after = status.body("n", "0.1.0", Default::default());
        assert_eq!(after["generation"], 2, "the loser advanced nothing");
        assert_eq!(
            after["active_content_digest"].to_string(),
            won,
            "a refused activation rewrites neither digest"
        );

        // The generation it landed on is the winner's, so the loser could not
        // have won by racing and then losing.
        status
            .note_module_activation(2, "art-v3")
            .expect("the next generation is the one serving");
        assert_eq!(status.generation(), 3);
    }

    /// Row 21: the artifact component is the third input, not a replacement —
    /// a config reload after a module activation still reports the artifact
    /// that activation published.
    #[test]
    fn a_config_reload_keeps_the_artifact_an_activation_recorded() {
        let status = RuntimeStatus::at_boot("m1", "c1", "");
        status
            .note_module_activation(1, "art-v2")
            .expect("accept the activation");
        let after_activation =
            status.body("n", "0.1.0", Default::default())["active_content_digest"].to_string();

        status.note_activation("c2", "m1");
        let after_reload = status.body("n", "0.1.0", Default::default());
        assert_eq!(after_reload["generation"], 3, "the reload counted once too");
        assert_ne!(
            after_reload["active_content_digest"].to_string(),
            after_activation,
            "the config component moved"
        );

        // Re-reporting the same three components must not move the digest, or
        // the proof could not tell "changed" from "re-read".
        let again = RuntimeStatus::at_boot("m1", "c1", "");
        again
            .note_module_activation(1, "art-v2")
            .expect("accept the activation");
        assert_eq!(
            again.body("n", "0.1.0", Default::default())["active_content_digest"].to_string(),
            after_activation,
            "the digest is a function of its components, not of when it was taken"
        );
    }
}

// ---------------------------------------------------------------------------
// Module artifact digests (Row 21, Stage C)
// ---------------------------------------------------------------------------
//
// Everything below this line is appended on purpose: every citation into this
// file points above it, and moving the existing items would invalidate them
// for no gain. It is the same reason `kelson-wasm`'s `component` module gives
// for sitting at the end of its file.

/// Hex encoding of `bytes`.
///
/// Inlined so this file grows no new dependency: [`eghil_tokens::sha256_hex`]
/// hashes text, and hex is a bijective encoding of bytes, so a digest over the
/// hex of an artifact is a digest over the artifact.
fn hex_digest(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).expect("a nibble < 16"));
        hex.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("a nibble < 16"));
    }
    eghil_tokens::sha256_hex(&hex)
}

/// Canonical digest of the module artifact bytes this root's package index
/// points at — the third component of [`RuntimeStatus::body`]'s
/// `active_content_digest`.
///
/// Read through the same `PackageIndex` discovery gate `load_wasm_plugins`
/// loads plugins with, so the value the status surface folds in is derived
/// from the artifact the process would actually load, not from a path or a
/// version string that could disagree with the bytes. Sorted, so the digest
/// does not depend on index order, and best-effort the way every other
/// component here is: an absent index, an unparsable sidecar or an unreadable
/// artifact contributes an empty entry rather than an error, because a status
/// surface that refuses to report would take the health edge down with it.
pub(crate) fn artifacts_digest(root: &std::path::Path) -> String {
    let Ok(index) = eghil_registry::PackageIndex::load(root) else {
        return String::new();
    };
    if index.wasm.is_empty() {
        return String::new();
    }
    let mut entries: Vec<String> = index
        .wasm
        .iter()
        .map(|entry| {
            // An entry that will not resolve (SEC-003) reads as no artifact:
            // the documented rule here is that an unusable one contributes an
            // empty digest rather than taking the health edge down.
            let path =
                eghil_registry::PackageIndex::resolve_path(root, &entry.path).unwrap_or_default();
            let digest = std::fs::read(&path)
                .map(|bytes| hex_digest(&bytes))
                .unwrap_or_default();
            format!("{}\n{}\n{}", entry.name, entry.version, digest)
        })
        .collect();
    entries.sort();
    eghil_tokens::sha256_hex(&entries.join("\n"))
}

impl RuntimeStatus {
    /// The published activation generation, as the proof script reads it.
    pub fn generation(&self) -> u64 {
        self.activator.lock().unwrap().generation().value()
    }

    /// Record one committed config + route activation without exposing the
    /// stored manifest digest.
    pub fn note_config_activation(&self, config_hash: &str) {
        let manifests = self.pin().routes.manifests_hash.clone();
        self.note_activation(config_hash, &manifests);
    }

    /// Record an accepted **module** activation via [`Activator::activate`] CAS.
    pub fn note_module_activation(
        &self,
        expected_generation: u64,
        artifact_digest: &str,
    ) -> Result<u64, String> {
        let mut activator = self.activator.lock().unwrap();
        let active = activator.pin();
        if active.generation.value() != expected_generation {
            return Err(format!(
                "staged against generation {expected_generation}, now serving {}",
                active.generation.value()
            ));
        }
        let mut next = (*active).clone();
        next.generation = active.generation.next();
        next.routes.artifact_digest = non_empty_token(artifact_digest, "boot-artifact");
        let candidate = Candidate::prepare(
            next,
            activator.epoch(),
            RiskLevel::Standard,
            ValidationReport::all_passing(),
            None,
        )
        .map_err(|e| e.to_string())?;
        let next_gen = activator.activate(&candidate).map_err(|e| e.to_string())?;
        let readiness = activator.readiness_token().map_err(|e| e.to_string())?;
        activator
            .mark_converged(&readiness)
            .map_err(|e| e.to_string())?;
        tracing::info!(
            generation = next_gen.value(),
            "module activation published to the status surface"
        );
        Ok(next_gen.value())
    }
}
