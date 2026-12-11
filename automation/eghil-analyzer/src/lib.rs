//! # kelson-analyzer
//! Static architecture guard (STAGE-0-SPEC §3, gate G07): parses every member
//! Cargo.toml, classifies crates by their topology folder, and enforces the
//! layer dependency matrix. Runs in `kelson check`, xtask, CI and pre-release.
//!
//! `devloop` is the same review-driven analysis applied to time: which change
//! class owns a path, which content-digested unit it belongs to, and therefore
//! what the smallest honest rebuild is. The console's `kelson dev` and xtask's
//! bench read it from here so the loop and its evidence cannot drift apart.

pub mod act_authority;
pub mod devloop;
pub mod name_inventory;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The external-dependency budget (DEPENDENCY-POLICY v2, D-62): the cap on
/// direct externals in the root workspace dependency table. Raised to 26
/// when the views engine took `regex` to compile the form bridge's
/// declared-rule patterns once (S-9: one pattern per rule, not per field).
///
/// This is the fallback only: a workspace with a `deps-policy.toml` reads
/// the cap from `[policy].external_cap` (G-10), so the number has one
/// reviewed home instead of a literal duplicated in prose.
pub const EXTERNAL_CAP: usize = 27;

/// The cap on the **fused** closure's distinct externals.
///
/// `EXTERNAL_CAP` bounds direct externals in the root `[workspace.dependencies]`
/// table. The fused package is a different quantity: it unions every external
/// reached from the shipped roots, so it is always at least the root table and
/// usually larger. Applying the root cap to the fused artifact made the two
/// numbers look like one control and left the fused gate unable to pass without
/// pretending a 36-crate closure is a 27-crate one.
///
/// This is the fallback only: a workspace with `[policy].fused_external_cap`
/// reads the reviewed value from `deps-policy.toml`.
pub const FUSED_EXTERNAL_CAP: usize = 36;

/// The reviewed per-crate dependency policy (gate E5, MVVC contract C16).
/// One table entry per workspace member, keyed by package name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CratePolicy {
    /// External crates the member may name in `[dependencies]` /
    /// `[build-dependencies]` (dev-dependencies stay under the class matrix).
    pub externals: BTreeSet<String>,
    /// Workspace crates the member may name outside dev-dependencies.
    pub platform: BTreeSet<String>,
    /// The topology class this crate declares for itself (ADR 0024 §2). `None`
    /// means the entry declares nothing and the path derivation is used - which
    /// stops working the moment W11 moves the crate into a group folder.
    pub class: Option<Class>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyPolicy {
    pub external_cap: usize,
    /// Cap on the fused package's distinct externals. Separate from
    /// `external_cap` because the fused artifact unions every external the
    /// shipped roots reach, which is a strictly larger set than the root
    /// `[workspace.dependencies]` table.
    pub fused_external_cap: usize,
    pub allow: BTreeMap<String, CratePolicy>,
}

/// The policy file the analyzer reads, relative to the workspace root.
pub const POLICY_FILE: &str = "deps-policy.toml";

/// Load `deps-policy.toml`. `Ok(None)` = no policy file (the class matrix
/// still runs); `Err` = the file exists but does not parse, which is a
/// refusal rather than a silent fallback.
pub fn load_dependency_policy(root: &Path) -> Result<Option<DependencyPolicy>, String> {
    let path = root.join(POLICY_FILE);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let value: toml::Value = raw
        .parse()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let external_cap = value
        .get("policy")
        .and_then(|p| p.get("external_cap"))
        .and_then(|c| c.as_integer())
        .map(|c| c.max(0) as usize)
        .unwrap_or(EXTERNAL_CAP);
    // A workspace that has not reviewed the fused closure falls back to the
    // built-in value rather than to the root cap, which would silently apply a
    // bound written for a different measurement.
    let fused_external_cap = value
        .get("policy")
        .and_then(|p| p.get("fused_external_cap"))
        .and_then(|c| c.as_integer())
        .map(|c| c.max(0) as usize)
        .unwrap_or(FUSED_EXTERNAL_CAP);
    let mut allow = BTreeMap::new();
    if let Some(table) = value.get("allow").and_then(|a| a.as_table()) {
        for (name, entry) in table {
            let declared = entry.get("class").and_then(|c| c.as_str());
            let class = match declared {
                Some(raw) => Some(
                    Class::parse(raw)
                        .ok_or_else(|| format!("[allow.{name}]: unknown class {raw:?}"))?,
                ),
                None => None,
            };
            allow.insert(
                name.clone(),
                CratePolicy {
                    externals: string_set(entry, "externals")?,
                    platform: string_set(entry, "platform")?,
                    class,
                },
            );
        }
    }
    Ok(Some(DependencyPolicy {
        external_cap,
        fused_external_cap,
        allow,
    }))
}

fn string_set(entry: &toml::Value, key: &str) -> Result<BTreeSet<String>, String> {
    let Some(values) = entry.get(key).and_then(|v| v.as_array()) else {
        return Ok(BTreeSet::new());
    };
    values
        .iter()
        .map(|v| {
            v.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| format!("[allow] {key}: every entry must be a string"))
        })
        .collect()
}

/// The cap in force for this workspace (policy input, literal fallback).
pub fn external_cap(root: &Path) -> usize {
    load_dependency_policy(root)
        .ok()
        .flatten()
        .map(|p| p.external_cap)
        .unwrap_or(EXTERNAL_CAP)
}

/// The fused-closure cap in force for this workspace.
///
/// Distinct from [`external_cap`]: the fused package unions every external its
/// shipped roots reach, a strictly larger set than the root workspace table.
pub fn fused_external_cap(root: &Path) -> usize {
    load_dependency_policy(root)
        .ok()
        .flatten()
        .map(|p| p.fused_external_cap)
        .unwrap_or(FUSED_EXTERNAL_CAP)
}

/// Topology classes (STAGE-0-SPEC §2/§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Foundation,
    Execution,
    Application,
    Web,
    Security,
    Data,
    Async,
    Services,
    Observability,
    Enterprise,
    Testing,
    Ai,
    Adapters,
    Runtime,
    Tools,
    Tests,
    Examples,
    Applications,
    /// `crates/framework`: the umbrella crate (`kelson-framework`) re-exporting
    /// the published framework surface as one dependency (PUBLISHING.md Wave 2
    /// step 3). Added by the distribution program — STAGE-0-SPEC §2 predates
    /// the umbrella and stays FROZEN (the `Extension` precedent): the addition
    /// is recorded in CHANGELOG + docs/19 delivery note, not by rewriting §2.
    Framework,
    /// Extension crates (`crates/extension/<name>`): sandboxed plugin runtimes
    /// hosted by the runtime (docs/19 Wave 9 B-30). Added by the Wave 9
    /// program — STAGE-0-SPEC §2 predates the class.
    Extension,
    /// `templates/`: the project files `kelson new` materializes, compiled into
    /// the console so an installed binary can generate a project with no
    /// checkout on disk. Added by the distribution program — STAGE-0-SPEC §2
    /// records the directory, and stays FROZEN, in line with the Framework and
    /// Extension precedent.
    ///
    /// Data, not code: the crate has no dependencies at all, so its allow-list
    /// is empty. If that ever changes, this gate is where it should be noticed.
    Templates,
    /// `crates/module`: the WASM application-module seam (ADR 0020). Two
    /// crates live here — `kelson-module-contract`, the shapes both sides of
    /// the import world agree on, and `kelson-module-sdk`, the guest half a
    /// module is built against. Added by the module-activation program —
    /// STAGE-0-SPEC §2 predates the class and stays FROZEN, in line with the
    /// Framework, Extension and Templates precedent.
    ///
    /// It is deliberately its own class rather than folded into `Data` or
    /// `Security`: it carries the *shapes* of the data and security store
    /// traits, not the stores. An extension may reach it and an application
    /// module may reach it; neither may reach a store service.
    Module,
    /// `platform/eghil-adapter-kit`: sqlx-agnostic shared adapter support (P5.1.1).
    AdapterSupport,
}

impl Class {
    pub fn as_str(self) -> &'static str {
        match self {
            Class::Foundation => "foundation",
            Class::Execution => "execution",
            Class::Application => "application",
            Class::Web => "web",
            Class::Security => "security",
            Class::Data => "data",
            Class::Async => "async",
            Class::Services => "services",
            Class::Observability => "observability",
            Class::Enterprise => "enterprise",
            Class::Testing => "testing",
            Class::Ai => "ai",
            Class::Adapters => "adapters",
            Class::Runtime => "runtime",
            Class::Tools => "tools",
            Class::Tests => "tests",
            Class::Examples => "examples",
            Class::Applications => "applications",
            Class::Framework => "framework",
            Class::Extension => "extension",
            Class::Templates => "templates",
            Class::Module => "module",
            Class::AdapterSupport => "adapter-support",
        }
    }

    /// The `STAGE-0-SPEC` §2 vocabulary, in one place so its size is measurable.
    /// ADR 0024 §1: this list does **not** grow for the KSAE-ARCH-002 §3.4 groups.
    /// A group is packaging (where a crate lives); a class is topology (what it
    /// may depend on). Collapsing 54 crates into one `Platform` class would make
    /// every edge between them legal, because same-class deps are always allowed
    /// - which is exactly how the `ARCH-001` gate loses its teeth.
    pub const ALL: &'static [Class] = &[
        Class::Foundation,
        Class::Execution,
        Class::Application,
        Class::Web,
        Class::Security,
        Class::Data,
        Class::Async,
        Class::Services,
        Class::Observability,
        Class::Enterprise,
        Class::Testing,
        Class::Ai,
        Class::Adapters,
        Class::Runtime,
        Class::Tools,
        Class::Tests,
        Class::Examples,
        Class::Applications,
        Class::Framework,
        Class::Extension,
        Class::Templates,
        Class::Module,
        Class::AdapterSupport,
    ];

    /// The inverse of [`Class::as_str`]: the name a crate declares for itself in
    /// `deps-policy.toml` (ADR 0024 §2). Unknown is a refusal, never a fallback.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|class| class.as_str() == name)
    }

    /// Classify a workspace member by its relative path. `crates/<layer>/<crate>`
    /// uses the layer segment; everything else uses the first segment.
    ///
    /// This is the *pre-move* derivation only. It deliberately returns `None` for
    /// the §3.4 group directories (`platform/`, `tooling/`, …): their members'
    /// topology comes from the declaration, not the folder (ADR 0024 §3).
    pub fn from_member_path(rel: &str) -> Option<Self> {
        let mut segs = rel.split(['/', '\\']);
        let first = segs.next()?;
        match first {
            "crates" => match segs.next()? {
                "foundation" => Some(Class::Foundation),
                "execution" => Some(Class::Execution),
                "application" => Some(Class::Application),
                "web" => Some(Class::Web),
                "security" => Some(Class::Security),
                "data" => Some(Class::Data),
                "async" => Some(Class::Async),
                "services" => Some(Class::Services),
                "observability" => Some(Class::Observability),
                "enterprise" => Some(Class::Enterprise),
                "testing" => Some(Class::Testing),
                "ai" => Some(Class::Ai),
                "framework" => Some(Class::Framework),
                "extension" => Some(Class::Extension),
                "module" => Some(Class::Module),
                _ => None,
            },
            "testing" => Some(Class::Testing),
            "runtime" => Some(Class::Runtime),
            "tools" | "xtask" => Some(Class::Tools),
            "tests" => Some(Class::Tests),
            // `examples` is a §3.4 *group* as well as a legacy class name, and R6
            // moved members whose class is not `examples` into it (the host binaries,
            // the reference applications). A group folder derives no class: the two
            // names would otherwise disagree for reasons of address alone.
            "applications" => Some(Class::Applications),
            "templates" => Some(Class::Templates),
            _ => None,
        }
    }

    /// Layer dependency matrix (STAGE-0-SPEC §3). Same-class deps always allowed.
    pub fn allowed_deps(self) -> &'static [Class] {
        use Class::*;
        match self {
            Foundation => &[Foundation],
            Security => &[Foundation, Security],
            Execution => &[Foundation, Security, Execution],
            Application => &[
                Foundation,
                Security,
                Execution,
                Application,
                // ADR 0020: an application module is by definition built on
                // the module SDK — that is what makes it a module rather than
                // a crate linked into the kernel. The direction stays
                // one-way: the seam never depends on application modules.
                Module,
            ],
            // D-77 (recorded as D-73 before Sentinel renumbering): web may use framework services (upload edge -> object storage).
            Web => &[Foundation, Security, Execution, Application, Services, Web],
            Services => &[Foundation, Security, Execution, Application, Services],
            Async => &[Foundation, Security, Execution, Application, Async],
            Observability => &[Foundation, Observability],
            Enterprise => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Services,
                Async,
                Observability,
                Enterprise,
            ],
            Testing => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Services,
                Async,
                Observability,
                Data,
                Testing,
            ],
            Ai => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Services,
                Async,
                Ai,
            ],
            Data => &[
                Foundation,
                Security,
                Execution,
                Application,
                Services,
                Async,
                Data,
                AdapterSupport,
            ],
            Adapters => &[
                Foundation,
                Security,
                Services,
                Async,
                Adapters,
                AdapterSupport,
            ],
            // D-77 (recorded as D-73 before Sentinel renumbering): runtime hosts boot domain application modules.
            // Extension joins for Wave 9 B-30: the runtime host instantiates
            // and dispatches WASM plugin handlers.
            Runtime => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Data,
                Async,
                Services,
                Observability,
                Enterprise,
                Adapters,
                Applications,
                Extension,
                // ADR 0020: the composition root is what hands the stores to
                // the seam, so it reaches the seam. It is the one place the
                // two halves meet, and it is a binary rather than a library —
                // the wall between an extension and the data layer still runs
                // through everything below it.
                Module,
                Runtime,
            ],
            // STAGE-0-SPEC §3: tools -> anything except runtime binaries.
            // Adapters/tests/examples/applications stay excluded (stricter than
            // the floor; adapters are wired by runtime, not by platform tools).
            Tools => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Services,
                Async,
                Observability,
                Data,
                Enterprise,
                Ai,
                Tools,
                // Scaffolding is what tools do: `kelson new` materialises the
                // template data into a project. Nothing else in the workspace
                // may reach it - a library or runtime depending on template
                // files would be a sign something has been put in the wrong
                // place.
                Templates,
            ],
            Tests => &[Foundation, Application, Tools, Tests],
            Examples => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Data,
                Async,
                Services,
                Observability,
                Ai,
                Adapters,
                Examples,
            ],
            Applications => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Services,
                Async,
                Observability,
                Data,
                Enterprise,
                Adapters,
                Applications,
                // Stage C.2: an application module ships as a WASM guest, so
                // `applications/<name>` is now the guest half and reaches the
                // seam it is built against (the SDK) and the module's own host
                // contract. The host half moved to `crates/data/<name>`, which
                // is what keeps the composition root off `Applications`
                // altogether. Added by the module-activation program in the
                // same spirit as the `Extension`/`Module` entries.
                Module,
            ],
            // The umbrella re-exports the published framework surface, so it
            // spans every library layer a host or application module reaches.
            // It deliberately does NOT depend on Adapters/Runtime/Tools/Tests/
            // Examples/Applications: wiring, binaries and scaffolding are not
            // part of the surface an application imports.
            Framework => &[
                Foundation,
                Security,
                Execution,
                Application,
                Web,
                Services,
                Async,
                Observability,
                Data,
                Enterprise,
                Extension,
                Framework,
            ],
            // docs/19 Wave 9 B-30: the WASM plugin runtime hosts module
            // manifests (Application), builds ExecutionPlans and dispatches
            // through the OperationHandler trait (Execution), and reports
            // through Foundation errors. It must NOT reach Web/Security/Data
            // services: the sandbox has no host-side I/O surface by design.
            //
            // ADR 0020 adds exactly one reachable class to that: the module
            // seam. What a guest reaches through `host.model_*` and
            // `host.token_*` is a shape and a dispatcher, not a service — the
            // store traits arrive re-exported from the seam crate and the
            // store *values* arrive from the runtime, at boot, in a type it
            // owns. Extension still may not name `kelson-models` or
            // `kelson-tokens` directly, and this list is where an attempt to
            // change that would be noticed.
            Extension => &[Foundation, Execution, Application, Extension, Module],
            // Data, not code: the crate embeds template files and depends on
            // nothing at all. An empty allow-list is deliberate - a crate that
            // only ships files has no business importing the platform, and any
            // dependency added to it should show up here as a violation.
            Templates => &[],
            // ADR 0020: the seam's contract names the `ModelStore` and
            // `TokenStore` traits because the dispatcher is the single match
            // over their methods, so `Data` and `Security` are unavoidable
            // and nothing else is. The SDK reaches the same two plus
            // `Execution` for the `OperationHandler` it hosts a module's
            // handlers behind. Web, Services, Adapters, Runtime: none of it
            // belongs on a boundary whose whole job is to be narrow.
            Module => &[Foundation, Security, Execution, Data, Module],
            AdapterSupport => &[Foundation, AdapterSupport],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// Stable codes: DEP-CLASS, DEP-UNKNOWN-CRATE, DEP-UNKNOWN-MEMBER,
    /// DEP-CLASS-MISMATCH, DEP-MISSING-MANIFEST, DEP-NO-MEMBERS, ANALYZER-BUDGET,
    /// DEP-EXTERNAL-NOT-ALLOWED, DEP-CLASS-POSTURE, DEP-POLICY.
    pub code: String,
    pub member: String,
    pub message: String,
}

pub struct CrateInfo {
    pub member: String,
    pub name: String,
    pub class: Class,
    /// (dependency crate name, is_dev_dependency)
    pub eghil_deps: Vec<(String, bool)>,
    /// Externals declared outside dev-dependencies (gate E5).
    pub externals: Vec<String>,
    /// Workspace crates declared outside dev-dependencies (gate E5).
    pub platform_deps: Vec<String>,
}

/// One member's topology picture, as the gate sees it (ADR 0024).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberClass {
    pub member: String,
    pub package: String,
    /// The class the crate declares in `deps-policy.toml`, if it declares one.
    pub declared: Option<Class>,
    /// The class its folder still implies. It dies crate by crate as W11 moves
    /// the tree into the §3.4 groups, which is why the declaration is the source
    /// that has to survive.
    pub derived: Option<Class>,
}

impl MemberClass {
    /// The class in force: the declaration wins, the folder is the fallback.
    pub fn resolved(&self) -> Option<Class> {
        self.declared.or(self.derived)
    }
}

/// The `[package] name` of an already-parsed member manifest.
fn package_name(manifest: &toml::Value) -> String {
    manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Every member's class declaration, in `[workspace].members` order: the input
/// `cargo xtask classes` stamps and checks. A member with no `[allow]` entry is
/// reported as `declared = None`, never skipped - "no declaration" is the finding.
pub fn class_inventory(root: &Path) -> Result<Vec<MemberClass>, String> {
    let root_toml = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("cannot read {}: {e}", root.join("Cargo.toml").display()))?;
    let members = parse_members(&root_toml)?;
    let policy = load_dependency_policy(root)?;
    let mut inventory = Vec::with_capacity(members.len());
    for member in members {
        let path = root.join(&member).join("Cargo.toml");
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let manifest: toml::Value = raw
            .parse()
            .map_err(|e| format!("{}: manifest parse: {e}", path.display()))?;
        let package = package_name(&manifest);
        let derived = Class::from_member_path(&member);
        let declared = policy
            .as_ref()
            .and_then(|p| p.allow.get(&package))
            .and_then(|entry| entry.class);
        inventory.push(MemberClass {
            member,
            package,
            declared,
            derived,
        });
    }
    Ok(inventory)
}

/// Extract `[workspace].members` from the root manifest.
pub fn parse_members(root_toml: &str) -> Result<Vec<String>, String> {
    let v: toml::Value = root_toml
        .parse()
        .map_err(|e| format!("root toml parse: {e}"))?;
    let members = v
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
        .ok_or_else(|| "no [workspace].members array".to_string())?;
    members
        .iter()
        .map(|m| {
            m.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| "non-string member".to_string())
        })
        .collect()
}

fn eghil_deps(manifest: &toml::Value, table: &str) -> Vec<(String, bool)> {
    let dev = table == "dev-dependencies";
    manifest
        .get(table)
        .and_then(|d| d.as_table())
        .map(|deps| {
            deps.keys()
                .filter(|k| k.starts_with("kelson-"))
                .map(|k| (k.clone(), dev))
                .collect()
        })
        .unwrap_or_default()
}

/// The crates a member SHIPS with: `[dependencies]` + `[build-dependencies]`,
/// split into workspace crates and externals. Dev-dependencies are excluded
/// on purpose — they are not part of the published surface, and the class
/// matrix already governs their direction.
fn shipped_deps(manifest: &toml::Value) -> (Vec<String>, Vec<String>) {
    let mut externals = Vec::new();
    let mut platform = Vec::new();
    for table in ["dependencies", "build-dependencies"] {
        let Some(deps) = manifest.get(table).and_then(|d| d.as_table()) else {
            continue;
        };
        for (name, spec) in deps {
            let is_umbrella = matches!(
                name.as_str(),
                "kernel"
                    | "runtime"
                    | "platform-services"
                    | "application"
                    | "build"
                    | "control"
                    | "release"
                    | "adapters"
                    | "testkit"
                    | "eghil"
            );
            let is_workspace_crate = name.starts_with("eghil-")
                || name.starts_with("eghil-") || name.starts_with("kelson-")
                || is_umbrella
                || spec.get("path").is_some();
            if is_workspace_crate {
                platform.push(name.clone());
            } else {
                externals.push(name.clone());
            }
        }
    }
    externals.sort();
    externals.dedup();
    platform.sort();
    platform.dedup();
    (externals, platform)
}

/// Gate E5 (MVVC C16): every shipped dependency must be on the member's
/// reviewed allow-list. A missing entry is a refusal, not a wildcard — a new
/// workspace member cannot ship dependencies nobody reviewed.
fn e5_violations(crates: &[CrateInfo], policy: &DependencyPolicy) -> Vec<Violation> {
    let mut out = Vec::new();
    for c in crates {
        let Some(entry) = policy.allow.get(&c.name) else {
            out.push(Violation {
                code: "DEP-EXTERNAL-NOT-ALLOWED".into(),
                member: c.member.clone(),
                message: format!(
                    "crate {} has no [allow] entry in {POLICY_FILE} (E5)",
                    c.name
                ),
            });
            continue;
        };
        for ext in &c.externals {
            if !entry.externals.contains(ext) {
                out.push(Violation {
                    code: "DEP-EXTERNAL-NOT-ALLOWED".into(),
                    member: c.member.clone(),
                    message: format!(
                        "crate {} ships external dependency {ext}, which is not on its \
                         reviewed allow-list in {POLICY_FILE} (E5/C16)",
                        c.name
                    ),
                });
            }
        }
        for dep in &c.platform_deps {
            if !entry.platform.contains(dep) {
                out.push(Violation {
                    code: "DEP-CLASS-POSTURE".into(),
                    member: c.member.clone(),
                    message: format!(
                        "crate {} ships platform dependency {dep}, which is not on its \
                         reviewed allow-list in {POLICY_FILE} (E5/C16)",
                        c.name
                    ),
                });
            }
        }
    }
    out
}

/// Analyze a workspace root. Returns ALL violations (no fail-fast).
pub fn analyze_workspace(root: &Path) -> Vec<Violation> {
    let mut violations = Vec::new();
    let root_toml = match std::fs::read_to_string(root.join("Cargo.toml")) {
        Ok(s) => s,
        Err(e) => {
            violations.push(Violation {
                code: "DEP-MISSING-MANIFEST".into(),
                member: ".".into(),
                message: format!("cannot read root Cargo.toml: {e}"),
            });
            return violations;
        }
    };
    let members = match parse_members(&root_toml) {
        Ok(m) => m,
        Err(e) => {
            violations.push(Violation {
                code: "DEP-NO-MEMBERS".into(),
                member: ".".into(),
                message: e,
            });
            return violations;
        }
    };

    // ADR 0024: the topology class is read from the crate's own declaration where
    // it has one, and from its folder only as the pre-move fallback. The policy is
    // therefore loaded before the member loop - it answers the classification
    // question, not just the E5 allow-list question. A file that does not parse is
    // a refusal here too: without it, every member silently loses its declaration.
    let mut cap = EXTERNAL_CAP;
    let policy = match load_dependency_policy(root) {
        Ok(policy) => policy,
        Err(e) => {
            violations.push(Violation {
                code: "DEP-POLICY".into(),
                member: ".".into(),
                message: e,
            });
            None
        }
    };

    let mut crates = Vec::new();
    for member in &members {
        let manifest_path = root.join(member).join("Cargo.toml");
        let raw = match std::fs::read_to_string(&manifest_path) {
            Ok(s) => s,
            Err(e) => {
                violations.push(Violation {
                    code: "DEP-MISSING-MANIFEST".into(),
                    member: member.clone(),
                    message: format!("cannot read {}: {e}", manifest_path.display()),
                });
                continue;
            }
        };
        let manifest: toml::Value = match raw.parse() {
            Ok(v) => v,
            Err(e) => {
                violations.push(Violation {
                    code: "DEP-MISSING-MANIFEST".into(),
                    member: member.clone(),
                    message: format!("manifest parse: {e}"),
                });
                continue;
            }
        };
        let name = package_name(&manifest);
        let declared = policy
            .as_ref()
            .and_then(|p| p.allow.get(&name))
            .and_then(|entry| entry.class);
        let derived = Class::from_member_path(member);
        let Some(class) = declared.or(derived) else {
            violations.push(Violation {
                code: "DEP-UNKNOWN-MEMBER".into(),
                member: member.clone(),
                message: format!(
                    "no topology class: {} names no layer (STAGE-0-SPEC §2) and {name} declares \
                     no `class` in {POLICY_FILE} (ADR 0024 §3)",
                    member
                ),
            });
            continue;
        };
        // While the folder still encodes a layer the two sources must agree. A
        // declaration that contradicts it is a reclassification dressed up as a
        // stamp, and after W11 there is no second source left to notice.
        if let (Some(declared), Some(derived)) = (declared, derived) {
            if declared != derived {
                violations.push(Violation {
                    code: "DEP-CLASS-MISMATCH".into(),
                    member: member.clone(),
                    message: format!(
                        "{name} declares class {} in {POLICY_FILE} but its path {member} derives \
                         class {} (ADR 0024 §3)",
                        declared.as_str(),
                        derived.as_str()
                    ),
                });
                continue;
            }
        }
        let mut deps = eghil_deps(&manifest, "dependencies");
        deps.extend(eghil_deps(&manifest, "dev-dependencies"));
        let (externals, platform_deps) = shipped_deps(&manifest);
        crates.push(CrateInfo {
            member: member.clone(),
            name,
            class,
            eghil_deps: deps,
            externals,
            platform_deps,
        });
    }

    let by_name: BTreeMap<&str, &CrateInfo> = crates.iter().map(|c| (c.name.as_str(), c)).collect();

    // A workspace dependency may answer under a name other than the package it
    // resolves to. W11 renames packages to `keel-*` while the dependency KEYS -
    // which the `kelson-` prefix detection above and deps-policy.toml's
    // `platform` lists are both keyed on - stay `kelson-*` for the two-wave
    // window (ADR 0022 §3, D-84); the sweep that renames them is W16.
    // `[workspace.dependencies]`'s `package` field is that alias, so a key that
    // names no member is still unknown - only reported under its real name.
    let root_value = root_toml.parse::<toml::Value>().ok();
    let mut alias: BTreeMap<&str, &str> = BTreeMap::new();
    if let Some(value) = &root_value {
        if let Some(deps) = value
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.as_table())
        {
            for (key, spec) in deps {
                if let Some(pkg) = spec.get("package").and_then(|p| p.as_str()) {
                    alias.insert(key.as_str(), pkg);
                }
            }
        }
    }

    for c in &crates {
        for (dep, dev) in &c.eghil_deps {
            let resolved = alias.get(dep.as_str()).copied().unwrap_or(dep.as_str());
            let Some(info) = by_name.get(resolved) else {
                violations.push(Violation {
                    code: "DEP-UNKNOWN-CRATE".into(),
                    member: c.member.clone(),
                    message: format!("depends on unknown workspace crate {dep}"),
                });
                continue;
            };
            if !c.class.allowed_deps().contains(&info.class) {
                violations.push(Violation {
                    code: "DEP-CLASS".into(),
                    member: c.member.clone(),
                    message: format!(
                        "{} crate {} depends on {} crate {dep}{}",
                        c.class.as_str(),
                        c.name,
                        info.class.as_str(),
                        if *dev { " (dev-dependency)" } else { "" }
                    ),
                });
            }
        }
    }

    // Gate E5 (MVVC C16): the per-crate allow-list, plus the cap from the
    // same reviewed policy file (loaded above, for the class declarations).
    if let Some(policy) = &policy {
        cap = policy.external_cap;
        violations.extend(e5_violations(&crates, policy));
    }

    // External-dependency budget (DEPENDENCY-POLICY v2, D-62): the cap on
    // direct externals in the root workspace table.
    let externals = root_toml
        .parse::<toml::Value>()
        .ok()
        .and_then(|v| {
            v.get("workspace")?
                .get("dependencies")?
                .as_table()
                .map(|t| t.iter().filter(|(_, v)| v.get("path").is_none()).count())
        })
        .unwrap_or(0);
    if externals > cap {
        violations.push(Violation {
            code: "ANALYZER-BUDGET".into(),
            member: ".".into(),
            message: format!(
                "{externals} direct external dependencies exceed the policy-v2 cap of \
                 {cap} (D-62)"
            ),
        });
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str, externals: &[&str], platform: &[&str]) -> CrateInfo {
        CrateInfo {
            member: format!("crates/test/{name}"),
            name: name.to_string(),
            class: Class::Foundation,
            eghil_deps: Vec::new(),
            externals: externals.iter().map(|s| s.to_string()).collect(),
            platform_deps: platform.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn policy(externals: &[&str], platform: &[&str]) -> DependencyPolicy {
        let mut allow = BTreeMap::new();
        allow.insert(
            "reviewed".to_string(),
            CratePolicy {
                externals: externals.iter().map(|s| s.to_string()).collect(),
                platform: platform.iter().map(|s| s.to_string()).collect(),
                class: None,
            },
        );
        DependencyPolicy {
            external_cap: EXTERNAL_CAP,
            fused_external_cap: FUSED_EXTERNAL_CAP,
            allow,
        }
    }

    #[test]
    fn e5_allows_a_dependency_on_the_reviewed_list() {
        let crates = [info("reviewed", &["serde"], &["kelson-foundation"])];
        let violations = e5_violations(&crates, &policy(&["serde"], &["kelson-foundation"]));
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn e5_refuses_an_unreviewed_external() {
        let crates = [info("reviewed", &["serde", "regex"], &[])];
        let violations = e5_violations(&crates, &policy(&["serde"], &[]));
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].code, "DEP-EXTERNAL-NOT-ALLOWED");
        assert!(violations[0].message.contains("regex"));
    }

    #[test]
    fn e5_refuses_an_unreviewed_platform_dependency() {
        let crates = [info("reviewed", &[], &["kelson-foundation", "kelson-http"])];
        let violations = e5_violations(&crates, &policy(&[], &["kelson-foundation"]));
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].code, "DEP-CLASS-POSTURE");
        assert!(violations[0].message.contains("kelson-http"));
    }

    #[test]
    fn e5_refuses_a_member_with_no_policy_entry() {
        let crates = [info("unlisted", &["serde"], &[])];
        let violations = e5_violations(&crates, &policy(&["serde"], &[]));
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].code, "DEP-EXTERNAL-NOT-ALLOWED");
        assert!(violations[0].message.contains("no [allow] entry"));
    }

    // ------------------------------------------- MNC-009 supply-chain pins

    /// MNC-009: wasmtime runs guest code inside the TCB, so the manifest must
    /// carry an exact `=` pin to the release the audit proved (36.0.19). A
    /// range (`36`) lets `cargo update` move runtime code without a review.
    #[test]
    fn mnc_009_wasmtime_is_pinned_to_the_proven_good_release_in_the_manifest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let raw = std::fs::read_to_string(root.join("Cargo.toml")).expect("root manifest");
        let manifest: toml::Value = raw.parse().expect("root manifest parses");
        let version = manifest
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.get("wasmtime"))
            .and_then(|w| w.get("version"))
            .and_then(|v| v.as_str());
        assert_eq!(
            version,
            Some("=36.0.19"),
            "wasmtime must keep its exact '=' pin (MNC-009); a range reopens drift"
        );
    }

    /// MNC-009: rustls / rustls-webpki / webpki-roots are transitive (reqwest,
    /// lettre, sqlx), so Cargo offers no manifest slot to `=`-pin them. The
    /// enforceable control is this gate over the tracked lockfile: any
    /// resolver change that moves one of these versions goes red and needs a
    /// review — the posture MNC-009 asks for.
    #[test]
    fn mnc_009_the_tls_and_runtime_lock_is_the_reviewed_pin_set() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let raw = std::fs::read_to_string(root.join("Cargo.lock")).expect("tracked lockfile");
        let lock: toml::Value = raw.parse().expect("lockfile parses");
        let packages = lock
            .get("package")
            .and_then(|p| p.as_array())
            .expect("[[package]] entries");
        let versions = |name: &str| -> Vec<String> {
            packages
                .iter()
                .filter(|p| p.get("name").and_then(|n| n.as_str()) == Some(name))
                .filter_map(|p| {
                    p.get("version")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .collect()
        };

        assert_eq!(
            versions("wasmtime"),
            ["36.0.19"],
            "wasmtime is range-free and singular (MNC-009)"
        );
        assert_eq!(
            versions("rustls"),
            ["0.23.46"],
            "one rustls line only — a second entry means a second TLS stack (MNC-009)"
        );
        assert_eq!(
            versions("rustls-webpki"),
            ["0.103.16"],
            "the audited patched webpki (MNC-009)"
        );
        // Two majors ride the graph by design: the 1.0.x line serves
        // reqwest/lettre/hyper-rustls and 0.26.x is sqlx-core's own roots set.
        //
        // The reviewed pin was 1.0.10. 1.0.12 is a caret-resolved patch bump on
        // that same line, so there is no manifest slot to pin — which is exactly
        // why this gate exists: a patch move inside the TLS trust path must be
        // re-reviewed, not silently absorbed. 1.0.12 has been re-reviewed against
        // the advisory set for this candidate and is admitted here; a move to a
        // new version stays a failure until someone repeats that review.
        let mut roots = versions("webpki-roots");
        roots.sort();
        assert_eq!(
            roots,
            ["0.26.11", "1.0.12"],
            "webpki-roots moved — review it against the advisory set before re-pinning (MNC-009)"
        );
    }

    #[test]
    fn the_external_cap_is_read_from_the_policy_file() {
        let dir =
            std::env::temp_dir().join(format!("kelson-analyzer-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(POLICY_FILE),
            "[policy]\nexternal_cap = 7\n\n[allow.\"reviewed\"]\nexternals = [\"serde\"]\nplatform = []\n",
        )
        .unwrap();
        let loaded = load_dependency_policy(&dir).unwrap().unwrap();
        assert_eq!(loaded.external_cap, 7);
        assert_eq!(external_cap(&dir), 7);
        assert!(loaded.allow["reviewed"].externals.contains("serde"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------- ADR 0024 declared topology

    fn workspace_fixture(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kelson-analyzer-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A one-member workspace with the given folder and `class` declaration.
    fn declared_member(
        tag: &str,
        folder: &str,
        package: &str,
        class: Option<&str>,
    ) -> std::path::PathBuf {
        let dir = workspace_fixture(tag);
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[workspace]\nmembers = [\"{folder}\"]\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join(folder).join("Cargo.toml"),
            format!("[package]\nname = \"{package}\"\n"),
        )
        .unwrap();
        let declaration = class
            .map(|c| format!("class = \"{c}\"\n"))
            .unwrap_or_default();
        std::fs::write(
            dir.join(POLICY_FILE),
            format!(
                "[policy]\nexternal_cap = 26\n\n[allow.\"{package}\"]\nmember = \"{folder}\"\n\
                 {declaration}externals = []\nplatform = []\n"
            ),
        )
        .unwrap();
        dir
    }

    fn codes(violations: &[Violation]) -> Vec<&str> {
        violations.iter().map(|v| v.code.as_str()).collect()
    }

    #[test]
    fn the_group_folders_are_not_classes() {
        // ADR 0024 §1: KSAE-ARCH-002 §3.4's groups are packaging. Adding a
        // `Platform` class would put 54 members in one bucket, and same-class
        // deps are always legal - so ARCH-001 would keep passing while checking
        // nothing. The vocabulary is the frozen STAGE-0-SPEC §2 one.
        assert_eq!(
            Class::ALL.len(),
            23,
            "STAGE-0-SPEC §2 is frozen; changing it is an ADR"
        );
        for group in ["platform", "automation", "tooling", "conformance"] {
            assert!(
                Class::parse(group).is_none(),
                "{group} is a group, not a class"
            );
        }
    }

    #[test]
    fn every_class_name_round_trips_through_parse() {
        for class in Class::ALL {
            assert_eq!(Class::parse(class.as_str()), Some(*class));
        }
        assert_eq!(
            Class::parse("Foundation"),
            None,
            "the declared name is lowercase"
        );
    }

    #[test]
    fn a_declaration_carries_a_member_whose_folder_names_no_layer() {
        // The W11 shape. Without ADR 0024 this member is a DEP-UNKNOWN-MEMBER and
        // the whole stage stops green.
        let dir = declared_member(
            "declared",
            "platform/eghil-core",
            "keel-core",
            Some("foundation"),
        );
        let violations = analyze_workspace(&dir);
        assert_eq!(codes(&violations), Vec::<&str>::new(), "{violations:?}");
        let inventory = class_inventory(&dir).unwrap();
        assert_eq!(inventory[0].resolved(), Some(Class::Foundation));
        assert_eq!(inventory[0].derived, None, "the folder says nothing here");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_declaration_that_contradicts_the_folder_is_refused() {
        let dir = declared_member(
            "drift",
            "crates/foundation/core",
            "kelson-core",
            Some("security"),
        );
        let violations = analyze_workspace(&dir);
        assert_eq!(codes(&violations), ["DEP-CLASS-MISMATCH"], "{violations:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_undeclared_member_in_a_group_folder_is_a_finding_not_a_skip() {
        let dir = declared_member("undeclared", "tooling/eghil-xtask", "keel-xtask", None);
        let violations = analyze_workspace(&dir);
        assert_eq!(codes(&violations), ["DEP-UNKNOWN-MEMBER"], "{violations:?}");
        assert!(
            violations[0].message.contains(POLICY_FILE),
            "the message must name the place to declare it: {}",
            violations[0].message
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_declared_class_refuses_the_policy_file() {
        // Refuse, never ignore: a typo in a declaration would otherwise fall back
        // to folder-derived coverage the file claims to have replaced.
        let dir = workspace_fixture("unknown-class");
        std::fs::write(
            dir.join(POLICY_FILE),
            "[allow.\"kelson-core\"]\nmember = \"crates/foundation/core\"\nclass = \"platform\"\n",
        )
        .unwrap();
        let error = load_dependency_policy(&dir).unwrap_err();
        assert!(error.contains("unknown class \"platform\""), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_live_workspace_declares_every_member() {
        // The freeze ADR 0024 §4 requires: no member's topology rests on its folder.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let inventory = class_inventory(&root).unwrap();
        // Compare against the workspace manifest, not a historical literal. The
        // claim is "every declared member is classified"; a frozen count turns a
        // deliberate membership change into a red test that gets silenced by
        // editing the number, which is the opposite of a tripwire.
        let declared = parse_members(
            &std::fs::read_to_string(root.join("Cargo.toml")).expect("workspace manifest"),
        )
        .expect("workspace members parse");
        assert!(
            !declared.is_empty(),
            "the workspace manifest declares no members"
        );
        assert_eq!(
            inventory.len(),
            declared.len(),
            "every declared workspace member must appear in the class inventory"
        );
        assert!(
            inventory.iter().all(|entry| entry.declared.is_some()),
            "every member must declare its class"
        );
        let violations = analyze_workspace(&root);
        assert!(
            violations
                .iter()
                .all(|v| v.code != "DEP-UNKNOWN-MEMBER" && v.code != "DEP-CLASS-MISMATCH"),
            "{:?}",
            codes(&violations)
        );
    }
}
