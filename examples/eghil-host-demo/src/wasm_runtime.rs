//! C3 / MNC-037 — the live WASM generation set and the `wasm:promote` reload
//! subscriber.
//!
//! The plugin lifecycle itself (`prepare → commit → drain`, ADR 0019 §6) is
//! owned by `kelson-wasm`; this module owns the *host-side* half the demo was
//! missing:
//!
//! * [`WasmRuntime`] remembers which generation each module name is serving.
//!   A promoted generation is staged exactly like the HTTP admin edge stages
//!   one (read-only until the commit), then swapped in a single write; the
//!   generation it replaced is handed to [`drain_generation`], which refuses
//!   new calls immediately and waits for the ones already inside under a
//!   ceiling.
//! * [`PromoteReloader`] turns `kelson promote` into a reload trigger. The
//!   console writes `storage/framework/module-pins.json`; the poller notices
//!   the mtime move, enforces the same pin gate boot enforces, and activates
//!   every installed module whose indexed version is no longer the one
//!   serving. A pin that disagrees with the installed bytes refuses the whole
//!   refresh — the serving generation keeps serving.
//!
//! ## Why the swap publishes before it drains
//!
//! Draining first would leave a window with no generation serving at all:
//! dispatch would answer `KSN_WASM_LIFECYCLE` for a module that still has a
//! perfectly good successor prepared. Publishing first means new requests
//! take the new generation, and the old one is reachable only by calls that
//! already pinned its handler — exactly the population `drain` waits for.
//!
//! ## Why the drain is bounded and its timeout is not a failed activation
//!
//! The activity that keeps an old generation alive is a guest call already
//! running under its own fuel/deadline budget. The ceiling stops an operator
//! request (or the poller) waiting forever; it does not mean the swap failed.
//! The new generation is already serving, and the retired generation's state
//! is latched to `draining`, so no new call can enter it. The caller logs the
//! stragglers and moves on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

use eghil_config::{ConfigReloader, ConfigSnapshot};
use eghil_registry::PackageIndex;
use eghil_wasm::{ModuleHostServices, WasmPlugin};

use crate::routes::module_routes;
use crate::routes::AppState;

/// How long a superseded generation may keep in-flight calls before the swap
/// stops waiting for it.
///
/// This is a host-side wait, not a guest budget: the calls being waited on are
/// already bounded by the plugin's own execution timeout. Five seconds is
/// deliberately longer than the shipped modules' declarations so the normal
/// case is "the drain observed zero or a completing call", while an operator
/// request still answers in a predictable time.
pub const DRAIN_CEILING: Duration = Duration::from_secs(5);

/// The module-name → generation map the serving edge and the reload subscriber
/// share.
///
/// The cell is swapped as a whole under a write lock and read as a whole under
/// a read lock, so a reader never observes one module promoted and another
/// half-promoted by the same activation. Poison is recovered: a panic while
/// holding the lock cannot make a running host stop answering, and the map is
/// either the complete previous value or the complete new one.
pub struct WasmRuntime {
    root: PathBuf,
    generations: RwLock<BTreeMap<String, Arc<WasmPlugin>>>,
    /// The stores a generation's seam imports reach. Set once by the boot
    /// provider; a promoted generation is wired to the very same set before it
    /// is committed, so an activation changes the code, never the data plane.
    services: OnceLock<ModuleHostServices>,
    drain_ceiling: Duration,
}

impl WasmRuntime {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            generations: RwLock::new(BTreeMap::new()),
            services: OnceLock::new(),
            drain_ceiling: DRAIN_CEILING,
        }
    }

    /// Override the drain ceiling (tests and future configuration surface).
    #[must_use]
    pub fn with_drain_ceiling(mut self, ceiling: Duration) -> Self {
        self.drain_ceiling = ceiling;
        self
    }

    /// The workspace root package paths resolve against.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn drain_ceiling(&self) -> Duration {
        self.drain_ceiling
    }

    /// Record the boot generations. Called once, after the provider has wired
    /// their services and before the bus is assembled.
    pub fn record(&self, plugins: &[Arc<WasmPlugin>]) {
        let mut cell = self.generations.write().unwrap_or_else(|e| e.into_inner());
        for plugin in plugins {
            cell.insert(plugin.manifest().module.name.clone(), Arc::clone(plugin));
        }
    }

    /// Hand every promoted generation the stores the seam imports reach.
    ///
    /// Boot installs these on the bundle before dispatch is wired; a
    /// generation staged at runtime gets the identical set. `Err` carries the
    /// services back only when a second install was attempted — the boot set
    /// is a property of the deployment, not something a reload renegotiates.
    pub fn set_services(&self, services: ModuleHostServices) -> Result<(), ModuleHostServices> {
        self.services.set(services)
    }

    pub fn services(&self) -> Option<&ModuleHostServices> {
        self.services.get()
    }

    pub fn current(&self, module: &str) -> Option<Arc<WasmPlugin>> {
        self.generations
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(module)
            .cloned()
    }

    /// What each module name is serving, as `name -> manifest version`.
    pub fn serving_versions(&self) -> BTreeMap<String, String> {
        self.generations
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(name, plugin)| (name.clone(), plugin.manifest().module.version.clone()))
            .collect()
    }

    /// Make `plugin` the generation serving `module`; returns the one it
    /// replaced, which the caller drains.
    pub fn swap(&self, module: &str, plugin: Arc<WasmPlugin>) -> Option<Arc<WasmPlugin>> {
        self.generations
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(module.to_string(), plugin)
    }
}

/// Retire a superseded generation without parking an async worker for the
/// whole ceiling.
///
/// `WasmPlugin::drain` is a synchronous wait by design (it observes an atomic
/// the guest call releases). On a multi-thread runtime `block_in_place` lets
/// the remaining workers keep serving while this one waits; a current-thread
/// runtime (the test harness) has nothing else to schedule, so waiting inline
/// is the honest answer rather than a second runtime.
pub fn drain_generation(
    plugin: Arc<WasmPlugin>,
    ceiling: Duration,
) -> Result<(), eghil_wasm::WasmError> {
    let drain = || plugin.drain(ceiling);
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(drain),
            _ => drain(),
        },
        Err(_) => drain(),
    }
}

/// `kelson promote` / `kelson pkg:add` subscriber.
///
/// The trigger is the pair of files the console writes: the pin map and the
/// package index. Either moving re-runs the decision; an unchanged pair is a
/// no-op, so the 500 ms poll costs one `stat` per file rather than an index
/// parse per tick.
#[derive(Clone)]
pub struct PromoteReloader {
    state: AppState,
    root: PathBuf,
    stamp: Arc<Mutex<Option<PromoteStamp>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PromoteStamp {
    pins: Option<SystemTime>,
    index: Option<SystemTime>,
}

impl PromoteReloader {
    pub fn new(state: AppState, root: PathBuf) -> Self {
        let reloader = Self {
            state,
            root,
            stamp: Arc::new(Mutex::new(None)),
        };
        reloader.mark();
        reloader
    }

    /// Baseline the pins/index probes at boot.
    pub fn mark(&self) {
        *self.stamp.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.current_stamp());
    }

    /// True when either file moved since the last probe. Advances the stamp on
    /// EVERY probe (success or refusal) so a malformed pin file cannot
    /// hot-loop the poller; the operator's fix moves mtime and re-arms it.
    pub fn artifact_changed(&self) -> bool {
        let current = self.current_stamp();
        let mut stamp = self.stamp.lock().unwrap_or_else(|e| e.into_inner());
        let changed = stamp.as_ref() != Some(&current);
        *stamp = Some(current);
        changed
    }

    fn current_stamp(&self) -> PromoteStamp {
        PromoteStamp {
            pins: mtime(&self.root.join(eghil_registry::MODULE_PINS_PATH)),
            index: mtime(&PackageIndex::packages_path(&self.root)),
        }
    }

    /// Enforce the pin gate and activate every module whose indexed version is
    /// no longer the one serving.
    ///
    /// Returns the names activated. A refused module does not abort the batch
    /// — each activation is its own compare-and-swap and its own status
    /// generation — but the returned `Err` names every failure so the poller's
    /// log is one line an operator can act on.
    pub fn refresh(&self) -> Result<Vec<String>, String> {
        self.mark();

        let serving = self.state.wasm.serving_versions();
        let candidates = promotions(&self.root, &serving)?;
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let mut activated = Vec::new();
        let mut failures = Vec::new();
        for (name, version) in candidates {
            match module_routes::activate_module(&self.state, &name) {
                Ok(body) => {
                    tracing::info!(
                        module = %name,
                        version = %version,
                        generation = body.generation,
                        "wasm:promote published a new generation"
                    );
                    activated.push(name);
                }
                Err(error) => failures.push(format!("{name} {version}: {}", error.public_message)),
            }
        }
        if failures.is_empty() {
            Ok(activated)
        } else {
            Err(failures.join("; "))
        }
    }
}

impl ConfigReloader for PromoteReloader {
    fn on_reload(&self, snapshot: &ConfigSnapshot) {
        tracing::debug!(
            version = snapshot.version,
            "config revision accepted: checking wasm promote pins"
        );
        if let Err(error) = self.refresh() {
            tracing::warn!(
                %error,
                "wasm promote refresh refused: keeping the current generations"
            );
        }
    }
}

/// Load the pin/index gate and return the modules that need publishing.
///
/// Split from [`PromoteReloader::refresh`] so the decision is testable without
/// a booted host: the inputs are the workspace root and what is serving.
pub fn promotions(
    root: &Path,
    serving: &BTreeMap<String, String>,
) -> Result<Vec<(String, String)>, String> {
    let index = PackageIndex::load(root)?;
    // The same gate boot enforces. A pin naming a version the index does not
    // install refuses the whole refresh: activating the unpinned bytes instead
    // is exactly what the pin exists to prevent.
    index.verify_pinned_boot(root)?;
    Ok(pending_promotions(&index, serving))
}

/// The pure half of [`promotions`]: indexed modules whose installed version
/// differs from the serving generation. An indexed module that is not serving
/// at all is a candidate too (a module installed after boot).
fn pending_promotions(
    index: &PackageIndex,
    serving: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    index
        .wasm
        .iter()
        .filter_map(|entry| match serving.get(&entry.name) {
            Some(version) if version == &entry.version => None,
            _ => Some((entry.name.clone(), entry.version.clone())),
        })
        .collect()
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root_with(pins: Option<&str>) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "kelson-promote-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(root.join("storage/framework")).expect("root");
        std::fs::write(
            root.join("packages.toml"),
            r#"
[[wasm]]
name = "echo"
version = "0.2.0"
path = "echo.wasm"
manifest = "echo.toml"

[[wasm]]
name = "idle"
version = "1.0.0"
path = "idle.wasm"
manifest = "idle.toml"
"#,
        )
        .expect("index");
        if let Some(pins) = pins {
            std::fs::write(root.join(eghil_registry::MODULE_PINS_PATH), pins).expect("pins");
        }
        root
    }

    fn serving(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(name, version)| ((*name).to_string(), (*version).to_string()))
            .collect()
    }

    /// The decision is version-based, not mtime-based: a pin file rewritten
    /// with the same content promotes nothing, and a module already serving
    /// the indexed version is not re-activated just because it is indexed.
    #[test]
    fn only_modules_whose_installed_version_moved_are_promoted() {
        let root = root_with(Some(r#"{"echo": "0.2.0"}"#));
        let pending = promotions(&root, &serving(&[("echo", "0.1.0"), ("idle", "1.0.0")]))
            .expect("pins agree");
        assert_eq!(pending, vec![("echo".to_string(), "0.2.0".to_string())]);

        // Nothing moved for the serving set: a rewriting promote is a no-op.
        assert!(
            promotions(&root, &serving(&[("echo", "0.2.0"), ("idle", "1.0.0")]))
                .expect("pins agree")
                .is_empty()
        );
    }

    /// A pin that disagrees with the installed bytes refuses before any
    /// activation is attempted — the boot gate and the reload gate are one.
    #[test]
    fn a_pin_that_disagrees_with_the_index_refuses_the_refresh() {
        let root = root_with(Some(r#"{"echo": "0.1.0"}"#));
        let error = promotions(&root, &serving(&[("echo", "0.1.0")]))
            .expect_err("the pin names a version the index does not install");
        assert!(error.contains("installed version is 0.2.0"), "{error}");
    }

    /// A module installed after boot (indexed, pinned, not serving) is a
    /// candidate: otherwise `pkg:add` would need a restart to be reachable.
    #[test]
    fn a_module_installed_after_boot_is_a_candidate() {
        let root = root_with(None);
        let pending =
            promotions(&root, &serving(&[("echo", "0.2.0")])).expect("no pins to enforce");
        assert_eq!(pending, vec![("idle".to_string(), "1.0.0".to_string())]);
    }
}
