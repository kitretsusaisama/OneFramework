//! W10 refactor freeze: the rename manifest and the plan gate.
//!
//! ADR 0022 §2 says the mapping "is *generated* as a reviewable file
//! (`conformance/rename-manifest.toml`) in W10". This module is the generator, and
//! `cargo xtask rename-plan` is the gate that keeps the reviewed file honest:
//!
//! 1. **Coverage.** Every workspace member must map to a target. An unmapped member
//!    is a violation, never a guess — a crate that silently keeps a `kelson-*` name
//!    while its neighbours move is the failure mode the manifest exists to prevent.
//! 2. **Uniqueness.** Two members may not claim one target directory or one package
//!    name. `crates/data/appointments` and `applications/appointments` both end at
//!    "appointments" and only the rules below keep them apart.
//! 3. **Freshness.** The committed manifest must equal the bytes this tree derives.
//!    Add a crate, rename a layer, or edit the rules, and the file goes stale in CI.
//! 4. **Topology preserved.** Each row carries the crate's `class` (ADR 0024 §5), so
//!    the freeze records that `crates/data/postgres` arrives in `adapters/` *as a
//!    `data` crate*. The §3.4 group is packaging; the dependency matrix runs on the
//!    class, and a move that changed one silently would make `ARCH-001` unfalsifiable.
//!
//! Nothing here moves a file. W11 does the moves, stage by stage (ADR 0022 §8's
//! R1-R6); this is the plan those commits are checked against, and the reason W11 can
//! be reviewed as a diff instead of a search-and-destroy.
//!
//! The naming decoupling is encoded per row: the *directory* and the *package name*
//! changed to `keel-*` in W11, and the `[lib] name` followed in W16 (ADR 0022 §3).
//! W11-W12 pinned the old `kelson_*` identifiers for a two-wave deprecation window
//! so ~2,284 test headers, macro paths, `deps-policy.toml` accounting and
//! `SANCTIONED_ENV_PATHS` kept resolving while the tree was rearranged around them;
//! the pin is now over and the manifest records the post-sweep identifiers.

use std::path::Path;
use std::process::ExitCode;

/// Where the reviewed manifest lives, relative to the workspace root.
pub const MANIFEST_FILE: &str = "conformance/rename-manifest.toml";

/// The rule table the manifest is generated from, relative to the workspace
/// root. `move-couplings` skips it for the same reason it skips `MANIFEST_FILE`:
/// this file names members by construction — `plan()` matches on their paths,
/// and `LANDED` holds the pre-move path of every move that has already happened,
/// which is data that must outlive the path it names (the code reads identities
/// from where the crate lives now, so nothing breaks when the two diverge).
pub const RULES_FILE: &str = "xtask/src/rename.rs";

/// One member's planned move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Current directory, relative to the workspace root (`crates/foundation/core`).
    pub source: String,
    /// Current package name (`kelson-core`).
    pub current_package: String,
    /// The identifier the crate exports: its `[lib] name` (or the bin-derived
    /// form for a bin-only member). Pinned at `kelson_*` through W11-W12 and
    /// flipped to `keel_*` by W16 (ADR 0022 §3).
    pub lib_name: String,
    /// KSAE-ARCH-002 §3.4 group (`platform`, `adapters`, …).
    pub group: String,
    /// The topology class in force (`foundation`, `data`, …). ADR 0024 §5: the
    /// group says where the crate will live; the class says what it may depend
    /// on, and only the second one is what `ARCH-001` is about. Recording it
    /// here is what makes a reclassification during W11 a reviewed diff instead
    /// of a green gate.
    pub class: &'static str,
    /// Planned package name (`keel-core`).
    pub package: String,
    /// Planned directory (`platform/keel-core`).
    pub target: String,
    /// ADR 0022 §8 stage in which the move lands.
    pub stage: &'static str,
}

/// The package-name rules: KSAE-ARCH-002 §3.4's seven groups, per ADR 0022 §2.
///
/// Returns `None` for a source no rule claims, and the gate turns that into a
/// violation. Order matters: the specific `crates/data/...` arms come before the
/// catch-all, because `data` is the one layer that splits across three targets
/// (entities to `platform/`, repositories to `platform/keel-repo-*`, engines to
/// `adapters/`) — that split *is* the ARCH-001 gate's reclassification.
fn plan(source: &str) -> Option<(&'static str, String, &'static str)> {
    let group_package = |group: &'static str, stage, package: String| Some((group, package, stage));

    // `crates/` collapses into the groups it belongs to.
    match source {
        "crates/foundation/kernel" => return group_package("crates", "R1", "kernel".into()),
        "crates/execution/runtime" => return group_package("crates", "R3", "runtime".into()),
        "crates/application/application" => {
            return group_package("crates", "R3", "application".into())
        }
        "crates/application/control" => return group_package("crates", "R3", "control".into()),
        "crates/services/platform-services" => {
            return group_package("crates", "R4", "platform-services".into())
        }
        "crates/tools/build" => return group_package("crates", "R6", "build".into()),
        "crates/security/release" => return group_package("crates", "R2", "release".into()),
        "crates/adapters/adapters" => return group_package("crates", "R4", "adapters".into()),
        "crates/testing/testkit" => return group_package("crates", "R6", "testkit".into()),
        "crates/framework" => return group_package("framework", "R5", "keel".into()),
        // ADR 0022 §2 (line 102) named the empty `crates/kernel/runtime-core/`
        // directory as what becomes the two NEW W14 runtime crates (ADR 0028),
        // and §8 folded "the empty runtime-core pair" into R6. The pair has no
        // pre-move manifest to read, so the two leaves are the predecessor paths
        // the freeze records: coverage stays total, and neither row maps a crate
        // to itself.
        "crates/kernel/runtime-core/control" => {
            return group_package("platform", "R6", "keel-runtime-control".into())
        }
        "crates/kernel/runtime-core/data-plane" => {
            return group_package("platform", "R6", "keel-runtime-data-plane".into())
        }
        // W18 (ADR 0031) created the application host. The composition root
        // lived inside `runtime/kelson-demo`; the predecessor path held no
        // crate, so the row records a creation (ADR 0022 §8), not a move.
        "crates/application/host" => {
            return group_package("platform", "R6", "keel-application-host".into())
        }
        "crates/data/postgres" => {
            return group_package("adapters", "R4", "keel-persistence-postgres".into())
        }
        "crates/data/mysql" => {
            return group_package("adapters", "R4", "keel-persistence-mysql".into())
        }
        "crates/data/models" => return group_package("platform", "R4", "keel-entities".into()),
        "crates/foundation/context" => {
            return group_package("platform", "R2", "keel-context".into())
        }
        "crates/adapters/kit" => return group_package("platform", "R4", "keel-adapter-kit".into()),
        _ => {}
    }
    if let Some(rest) = source.strip_prefix("crates/data/") {
        return group_package("platform", "R4", format!("keel-repo-{rest}"));
    }
    for (prefix, group, stage) in [
        ("crates/foundation/", "platform", "R1"),
        ("crates/security/", "platform", "R2"),
        ("crates/execution/", "platform", "R3"),
        ("crates/application/", "platform", "R3"),
        ("crates/web/", "platform", "R3"),
        ("crates/async/", "platform", "R4"),
        ("crates/services/", "platform", "R4"),
        ("crates/enterprise/", "platform", "R4"),
        ("crates/observability/", "platform", "R4"),
        ("crates/extension/", "platform", "R5"),
        ("crates/module/", "platform", "R5"),
        ("crates/ai/", "platform", "R5"),
    ] {
        if let Some(rest) = source.strip_prefix(prefix) {
            // `crates/foundation/core` -> keel-core; a nested member keeps its path
            // so two leaves under different parents cannot collide.
            let name = rest.replace('/', "-");
            return group_package(group, stage, format!("keel-{name}"));
        }
    }

    // Already-grouped trees: the package name changes, the directory does not.
    if let Some(rest) = source.strip_prefix("adapters/") {
        let name = rest.strip_prefix("kelson-").unwrap_or(rest);
        return group_package("adapters", "R4", format!("keel-{name}"));
    }
    if let Some(rest) = source.strip_prefix("applications/") {
        return group_package("examples", "R6", format!("app-{rest}"));
    }
    if let Some(rest) = source.strip_prefix("examples/") {
        let name = rest.strip_prefix("kelson-").unwrap_or(rest);
        return group_package("examples", "R6", format!("keel-example-{name}"));
    }
    match source {
        "runtime/kelson-demo" => return group_package("examples", "R6", "keel-host-demo".into()),
        "runtime/kelson-worker" => {
            return group_package("examples", "R6", "keel-host-worker".into())
        }
        "tools/kelson-console" => return group_package("tooling", "R6", "keel-console".into()),
        "tools/kelson-cli" => return group_package("tooling", "R6", "kelson-cli".into()),
        "tools/kelson-analyzer" => {
            return group_package("automation", "R6", "keel-analyzer".into())
        }
        "tools/kelson-codegen" => return group_package("automation", "R6", "keel-codegen".into()),
        "testing/testkit" => return group_package("tooling", "R6", "keel-testkit".into()),
        "testing/module-marker" => {
            return group_package("tooling", "R6", "keel-module-marker".into())
        }
        "tests/architecture" => {
            return group_package("conformance", "R6", "keel-arch-validation".into())
        }
        "templates" => return group_package("tooling", "R6", "keel-templates".into()),
        "xtask" => return group_package("tooling", "R6", "keel-xtask".into()),
        _ => {}
    }
    None
}

/// The `[package] name` of a member, and the identifier ADR 0022 §3 pins for the
/// W11-W12 window: the `[lib] name` (which cargo derives from the package name,
/// hyphens to underscores, when the manifest does not pin one), or — for a member
/// with no library target at all — the `[[bin]] name`.
fn identities(root: &Path, source: &str) -> Result<(String, String), String> {
    let dir = root.join(source);
    let path = dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let value: toml::Value = text
        .parse()
        .map_err(|e| format!("{source}: manifest parse: {e}"))?;
    let package = value
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .ok_or_else(|| format!("{source}: no package name"))?
        .to_string();
    let declared = value
        .get("lib")
        .and_then(|l| l.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string);
    let bin = value
        .get("bin")
        .and_then(|b| b.as_array())
        .and_then(|b| b.first())
        .and_then(|b| b.get("name"))
        .and_then(|n| n.as_str())
        .map(|n| n.replace('-', "_"));
    // A member with no library target has no `use` header to keep resolving: the
    // name other code spells is its *executable*, so recording the package-derived
    // form there would freeze an identifier nothing references. A member that does
    // have a library keeps the package-derived form even when it also ships a bin —
    // the library is the surface the pin exists for.
    let lib = declared.unwrap_or_else(|| match (bin, dir.join("src/lib.rs").is_file()) {
        (Some(bin), false) => bin,
        _ => package.replace('-', "_"),
    });
    Ok((package, lib))
}

/// Stages that have already landed: `target -> the source the manifest records`.
///
/// A member that now lives at its W11 path still derives the row it was planned
/// with. `source` stays the pre-move path, so the manifest keeps describing the
/// move that happened instead of collapsing into a rule that maps a crate to
/// itself (which `a_target_that_duplicates_a_current_name_is_refused` would then
/// be right to refuse). `cite-repoint` and `move-couplings` read the same rows to
/// decide that a stage has landed — source gone, target present — so this table
/// is the record of what has moved. Grow it one stage at a time, in the commit
/// that performs that stage's `git mv`s (ADR 0022 §8) — or, for a crate a wave
/// *creates* from a predecessor that held nothing, in that crate's own commit,
/// with the ADR that names the predecessor as its `source`.
const LANDED: &[(&str, &str)] = &[
    ("adapters/keel-cache-memory", "adapters/kelson-cache-memory"),
    ("adapters/keel-cache-redis", "adapters/kelson-cache-redis"),
    ("adapters/keel-mail-smtp", "adapters/kelson-mail-smtp"),
    ("adapters/keel-persistence-mysql", "crates/data/mysql"),
    ("adapters/keel-persistence-postgres", "crates/data/postgres"),
    ("adapters/keel-push-fcm", "adapters/kelson-push-fcm"),
    (
        "adapters/keel-ratelimit-redis",
        "adapters/kelson-ratelimit-redis",
    ),
    (
        "adapters/keel-search-pgvector",
        "adapters/kelson-search-pgvector",
    ),
    (
        "adapters/keel-session-redis",
        "adapters/kelson-session-redis",
    ),
    ("adapters/keel-sms-msg91", "adapters/kelson-sms-msg91"),
    (
        "adapters/keel-storage-local",
        "adapters/kelson-storage-local",
    ),
    ("adapters/keel-storage-s3", "adapters/kelson-storage-s3"),
    ("adapters/keel-webhooks", "adapters/kelson-webhooks"),
    ("automation/keel-analyzer", "tools/kelson-analyzer"),
    ("automation/keel-codegen", "tools/kelson-codegen"),
    ("conformance/keel-arch-validation", "tests/architecture"),
    ("crates/adapters", "crates/adapters/adapters"),
    ("crates/application", "crates/application/application"),
    ("crates/build", "crates/tools/build"),
    ("crates/control", "crates/application/control"),
    ("crates/kernel", "crates/foundation/kernel"),
    (
        "crates/platform-services",
        "crates/services/platform-services",
    ),
    ("crates/release", "crates/security/release"),
    ("crates/runtime", "crates/execution/runtime"),
    ("crates/testkit", "crates/testing/testkit"),
    ("examples/app-appointments", "applications/appointments"),
    ("examples/app-counter", "applications/counter"),
    ("examples/app-echo", "applications/echo"),
    ("examples/app-oauth2", "applications/oauth2"),
    ("examples/keel-example-minimal", "examples/minimal"),
    ("examples/keel-example-reference", "examples/reference"),
    ("examples/keel-host-demo", "runtime/kelson-demo"),
    ("examples/keel-host-worker", "runtime/kelson-worker"),
    ("framework/keel", "crates/framework"),
    ("platform/keel-adapter-kit", "crates/adapters/kit"),
    ("platform/keel-agents", "crates/ai/agents"),
    // Created in W18 (ADR 0031) from a predecessor that held nothing.
    ("platform/keel-application-host", "crates/application/host"),
    ("platform/keel-audit", "crates/observability/audit"),
    ("platform/keel-buffer", "crates/observability/buffer"),
    ("platform/keel-cache", "crates/services/cache"),
    ("platform/keel-client", "crates/ai/client"),
    ("platform/keel-command", "crates/execution/command"),
    (
        "platform/keel-composition",
        "crates/application/composition",
    ),
    (
        "platform/keel-configuration",
        "crates/application/configuration",
    ),
    ("platform/keel-context", "crates/foundation/context"),
    ("platform/keel-contract", "crates/module/contract"),
    ("platform/keel-contracts", "crates/foundation/contracts"),
    ("platform/keel-core", "crates/foundation/core"),
    ("platform/keel-deployment", "crates/enterprise/deployment"),
    ("platform/keel-elevation", "crates/security/elevation"),
    ("platform/keel-engine", "crates/execution/engine"),
    ("platform/keel-entities", "crates/data/models"),
    ("platform/keel-events", "crates/async/events"),
    ("platform/keel-export", "crates/observability/export"),
    (
        "platform/keel-feature-flags",
        "crates/enterprise/feature-flags",
    ),
    ("platform/keel-http", "crates/web/http"),
    ("platform/keel-http-client", "crates/services/http-client"),
    ("platform/keel-identity", "crates/security/identity"),
    ("platform/keel-integrity", "crates/security/integrity"),
    ("platform/keel-jobs", "crates/async/jobs"),
    ("platform/keel-lifecycle", "crates/foundation/lifecycle"),
    ("platform/keel-logging", "crates/observability/logging"),
    ("platform/keel-mcp", "crates/ai/mcp"),
    ("platform/keel-metrics", "crates/observability/metrics"),
    (
        "platform/keel-notifications",
        "crates/services/notifications",
    ),
    ("platform/keel-ownership", "crates/security/ownership"),
    ("platform/keel-pipeline", "crates/observability/pipeline"),
    ("platform/keel-policies", "crates/security/policies"),
    ("platform/keel-query", "crates/execution/query"),
    ("platform/keel-realtime", "crates/services/realtime"),
    ("platform/keel-registry", "crates/application/registry"),
    (
        "platform/keel-repo-appointments",
        "crates/data/appointments",
    ),
    ("platform/keel-repo-consents", "crates/data/consents"),
    ("platform/keel-repo-oauth2", "crates/data/oauth2"),
    // Orders shipped after the freeze alongside the other two repo contracts;
    // without a row here it was the one member of 79 that resolved to no target,
    // so the coverage gate refused the whole tree over a single missing line.
    ("platform/keel-repo-orders", "crates/data/orders"),
    // Created, not moved: ADR 0022 §2's empty `crates/kernel/runtime-core/` pair
    // became these two crates in W14 (ADR 0028). The predecessor held no manifest
    // and no tracked file (§8), so the "move" needed no `git mv` — the rows exist
    // so coverage stays total and each crate's birth class is frozen here.
    (
        "platform/keel-runtime-control",
        "crates/kernel/runtime-core/control",
    ),
    (
        "platform/keel-runtime-data-plane",
        "crates/kernel/runtime-core/data-plane",
    ),
    ("platform/keel-scheduler", "crates/async/scheduler"),
    ("platform/keel-scopes", "crates/security/scopes"),
    ("platform/keel-sdk", "crates/module/sdk"),
    ("platform/keel-search", "crates/services/search"),
    ("platform/keel-sessions", "crates/security/sessions"),
    ("platform/keel-storage", "crates/services/storage"),
    ("platform/keel-telemetry", "crates/observability/telemetry"),
    ("platform/keel-tenancy", "crates/enterprise/tenancy"),
    ("platform/keel-tokens", "crates/security/tokens"),
    ("platform/keel-tools", "crates/ai/tools"),
    ("platform/keel-tracing", "crates/observability/tracing"),
    ("platform/keel-transaction", "crates/execution/transaction"),
    ("platform/keel-validation", "crates/foundation/validation"),
    ("platform/keel-views", "crates/web/views"),
    ("platform/keel-wasm", "crates/extension/wasm"),
    ("tooling/keel-console", "tools/kelson-console"),
    ("tooling/keel-module-marker", "testing/module-marker"),
    ("tooling/keel-templates", "templates"),
    ("tooling/keel-testkit", "testing/testkit"),
    ("tooling/keel-xtask", "xtask"),
    ("tooling/kelson-cli", "tools/kelson-cli"),
];

/// The pre-move source of a member that has already moved, if it has.
fn landed_source(member: &str) -> Option<&'static str> {
    LANDED
        .iter()
        .find(|(target, _)| *target == member)
        .map(|(_, source)| *source)
}

/// Whether a path is known from prior landed moves recorded in LANDED.
pub fn is_landed_path(tail: &str) -> bool {
    LANDED.iter().any(|(target, source)| {
        [*target, *source].iter().any(|base| {
            tail == *base
                || tail.strip_prefix(base).is_some_and(|r| r.starts_with('/'))
                || base.strip_prefix(tail).is_some_and(|r| r.starts_with('/'))
        })
    })
}

/// Derive every row from the live workspace, plus the violations found on the way.
/// Rows are ordered by source, so the rendering is byte-deterministic.
pub fn derive(root: &Path) -> (Vec<Row>, Vec<String>) {
    let mut violations = Vec::new();
    let mut rows = Vec::new();

    let raw = match std::fs::read_to_string(root.join("Cargo.toml")) {
        Ok(raw) => raw,
        Err(e) => return (rows, vec![format!("Cargo.toml: {e}")]),
    };
    let members = match keel_analyzer::parse_members(&raw) {
        Ok(members) => members,
        Err(e) => return (rows, vec![e]),
    };

    // ADR 0024: the class the row records is the crate's declaration, with the
    // folder only as the pre-move fallback - the same order the analyzer uses, so
    // the freeze and the gate can never disagree about what a crate is.
    let policy = match keel_analyzer::load_dependency_policy(root) {
        Ok(policy) => policy,
        Err(e) => return (rows, vec![format!("{}: {e}", keel_analyzer::POLICY_FILE)]),
    };

    let mut by_target: Vec<(String, String)> = Vec::new();
    let mut by_package: Vec<(String, String)> = Vec::new();
    for member in &members {
        // A landed member already lives at its target. The row keeps the pre-move
        // `source` so the manifest still describes the move, while the identities
        // are read from where the crate actually is now — `crates/foundation/core`
        // no longer exists to be read after R1.
        let (source, live) = match landed_source(member) {
            Some(pre_move) => (pre_move, member.as_str()),
            None => (member.as_str(), member.as_str()),
        };
        let Some((group, package, stage)) = plan(source) else {
            violations.push(format!(
                "{source}: no rename rule — add it to tooling/keel-xtask/src/rename.rs (ADR 0022 §2) rather than letting the member keep a kelson-* name in a keel-* tree"
            ));
            continue;
        };
        let (current_package, lib_name) = match identities(root, live) {
            Ok(pair) => pair,
            Err(e) => {
                violations.push(e);
                continue;
            }
        };
        let declared = policy
            .as_ref()
            .and_then(|p| p.allow.get(&current_package))
            .and_then(|entry| entry.class);
        let Some(class) = declared.or_else(|| keel_analyzer::Class::from_member_path(source))
        else {
            violations.push(format!(
                "{source}: no topology class to freeze - neither {} declares one nor does the \
                 folder name a layer (ADR 0024 §5)",
                keel_analyzer::POLICY_FILE
            ));
            continue;
        };
        let target = format!("{group}/{package}");
        // A rule that maps a crate to itself is still refused — but for a landed
        // row the current name is the name the move gave it, which is the point
        // of the move rather than evidence that nothing happened.
        if package == current_package && source == live {
            violations.push(format!(
                "{source}: target package {package:?} is already its current name — the rule is not doing anything"
            ));
        }
        if let Some((_, other)) = by_target.iter().find(|(p, _)| *p == target) {
            violations.push(format!("{source} and {other} both claim target {target}"));
        }
        if let Some((_, other)) = by_package.iter().find(|(p, _)| *p == package) {
            violations.push(format!(
                "{source} and {other} both claim package {package:?}"
            ));
        }
        by_target.push((target.clone(), source.to_string()));
        by_package.push((package.clone(), source.to_string()));
        rows.push(Row {
            source: source.to_string(),
            current_package,
            lib_name,
            group: group.to_string(),
            class: class.as_str(),
            package,
            target,
            stage,
        });
    }
    rows.sort_by(|a, b| a.source.cmp(&b.source));
    (rows, violations)
}

/// Render the manifest. Deterministic: the rows arrive sorted, and the header is
/// fixed text, so two runs over the same tree produce the same bytes.
pub fn render(rows: &[Row]) -> String {
    let mut out = String::from(
        "# conformance/rename-manifest.toml - the W10 refactor freeze (ADR 0022 §2).\n\
         # GENERATED by `cargo xtask rename-plan --write`; `cargo xtask rename-plan`\n\
         # refuses it when the bytes no longer match what this workspace derives. Edit\n\
         # the rules in tooling/keel-xtask/src/rename.rs, never this file.\n\
         #\n\
         # `target` is the W11 directory; `package` the W11 package name; `lib_name` is\n\
         # the identifier the crate exports after W16's flip (ADR 0022 §3), so a `use`\n\
         # header names the lib and not the package.\n\
         # `stage` is the ADR 0022 §8 commit that performs the move.\n\
         # `class` is the topology the move must PRESERVE (ADR 0024 §5). The group\n\
         # says where a crate lives; the class says what it may depend on, and the\n\
         # ARCH-001 gate runs on the second. A stage that changes one is a reviewed\n\
         # diff here, not a silent reclassification behind a green dep-rules.\n\
         #\n",
    );
    for row in rows {
        out.push_str(&format!(
            "[[move]]\nsource = \"{src}\"\ntarget = \"{tgt}\"\ngroup = \"{group}\"\nclass = \
             \"{class}\"\npackage = \"{package}\"\nlib_name = \"{lib}\"\nstage = \"{stage}\"\n\n",
            src = row.source,
            tgt = row.target,
            group = row.group,
            class = row.class,
            package = row.package,
            lib = row.lib_name,
            stage = row.stage,
        ));
    }
    out
}

/// Compare the committed manifest with what the tree derives now.
pub fn check(root: &Path) -> Vec<String> {
    let (rows, mut violations) = derive(root);
    if !violations.is_empty() {
        return violations;
    }
    match std::fs::read_to_string(root.join(MANIFEST_FILE)) {
        Err(e) => {
            violations.push(format!(
                "{MANIFEST_FILE}: {e} — run `cargo xtask rename-plan --write`"
            ));
        }
        Ok(text) => {
            if text != render(&rows) {
                violations.push(format!(
                    "{MANIFEST_FILE} is stale: it no longer matches the {} members this workspace derives — run `cargo xtask rename-plan --write` and review the diff",
                    rows.len()
                ));
            }
        }
    }
    violations
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let write = args.iter().any(|a| a == "--write");
    let as_json = args.iter().any(|a| a == "--json");
    for flag in args {
        if flag.starts_with('-') && flag != "--write" && flag != "--json" {
            println!("rename-plan [!!] unknown flag {flag}");
            println!("usage: cargo xtask rename-plan [--write|--json]");
            return ExitCode::FAILURE;
        }
    }

    let (rows, violations) = derive(root);
    for violation in &violations {
        println!("rename-plan [!!] {violation}");
    }
    if !violations.is_empty() {
        println!(
            "rename-plan: {} violation(s) over {} mapped member(s)",
            violations.len(),
            rows.len()
        );
        return ExitCode::FAILURE;
    }

    if write {
        let text = render(&rows);
        if let Err(e) = std::fs::write(root.join(MANIFEST_FILE), &text) {
            println!("rename-plan [!!] {MANIFEST_FILE}: {e}");
            return ExitCode::FAILURE;
        }
        println!(
            "rename-plan: wrote {MANIFEST_FILE} ({} move(s))",
            rows.len()
        );
        return ExitCode::SUCCESS;
    }

    let mut stages: Vec<(&'static str, usize)> = Vec::new();
    let mut groups: Vec<(String, usize)> = Vec::new();
    for row in &rows {
        if let Some(slot) = stages.iter_mut().find(|(s, _)| *s == row.stage) {
            slot.1 += 1;
        } else {
            stages.push((row.stage, 1));
        }
        if let Some(slot) = groups.iter_mut().find(|(g, _)| *g == row.group) {
            slot.1 += 1;
        } else {
            groups.push((row.group.clone(), 1));
        }
    }
    stages.sort_by_key(|(s, _)| *s);
    groups.sort_by(|a, b| a.0.cmp(&b.0));

    if as_json {
        let value = serde_json::json!({
            "members": rows.len(),
            "stages": stages.iter().map(|(s, n)| serde_json::json!({"stage": s, "moves": n})).collect::<Vec<_>>(),
            "groups": groups.iter().map(|(g, n)| serde_json::json!({"group": g, "members": n})).collect::<Vec<_>>(),
            "moves": rows.iter().map(|r| serde_json::json!({
                "source": r.source, "target": r.target, "group": r.group, "class": r.class,
                "package": r.package, "lib_name": r.lib_name, "stage": r.stage,
            })).collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value)
                .unwrap_or_else(|e| format!("{{\"error\": {e:?}}}"))
        );
    } else {
        for row in &rows {
            println!(
                "rename-plan: [{}] {} -> {} (package {}, lib {})",
                row.stage, row.source, row.target, row.package, row.lib_name
            );
        }
    }
    println!(
        "rename-plan: {} member(s) mapped; stages {}; groups {}",
        rows.len(),
        stages
            .iter()
            .map(|(s, n)| format!("{s}:{n}"))
            .collect::<Vec<_>>()
            .join(" "),
        groups
            .iter()
            .map(|(g, n)| format!("{g}:{n}"))
            .collect::<Vec<_>>()
            .join(" "),
    );
    let stale = check(root);
    for violation in &stale {
        println!("rename-plan [!!] {violation}");
    }
    if stale.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("keel-rename-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn every_live_member_maps_to_a_target() {
        // The coverage rule. A new crate with no rule is a failure here, not a
        // silent kelson-* straggler in a keel-* tree.
        let (rows, violations) = derive(crate::root_dir());
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
        // Every live member must yield exactly one move row. Compare against
        // the workspace manifest rather than a frozen literal: the invariant is
        // "coverage is total", and a literal made a legitimate membership
        // change fail this test for a reason unrelated to coverage.
        let declared = keel_analyzer::parse_members(
            &std::fs::read_to_string(crate::root_dir().join("Cargo.toml"))
                .expect("workspace manifest"),
        )
        .expect("workspace members parse");
        assert_eq!(
            rows.len(),
            declared.len(),
            "every declared member must map to exactly one move target"
        );
    }

    #[test]
    fn a_created_crate_is_covered_by_its_predecessor_row() {
        // W14 created the runtime pair from ADR 0022 §2's empty directory. A new
        // crate may not be "exempt" from coverage, and it may not claim a rename
        // that never happened either: it inherits the predecessor path the ADR
        // names, which keeps the row honest and the no-op rule intact.
        let (group, pkg, stage) =
            plan("crates/kernel/runtime-core/data-plane").expect("data-plane");
        assert_eq!(group, "platform");
        assert_eq!(pkg, "keel-runtime-data-plane");
        assert_eq!(stage, "R6");
        let (group, pkg, stage) = plan("crates/kernel/runtime-core/control").expect("control");
        assert_eq!(group, "platform");
        assert_eq!(pkg, "keel-runtime-control");
        assert_eq!(stage, "R6");
    }

    #[test]
    fn the_data_layer_splits_and_nothing_collides() {
        let target = |src: &str| {
            let (group, package, _) = plan(src).expect(src);
            format!("{group}/{package}")
        };
        assert_eq!(
            target("crates/data/postgres"),
            "adapters/keel-persistence-postgres"
        );
        assert_eq!(
            target("crates/data/mysql"),
            "adapters/keel-persistence-mysql"
        );
        assert_eq!(target("crates/data/models"), "platform/keel-entities");
        assert_eq!(
            target("crates/data/appointments"),
            "platform/keel-repo-appointments"
        );
        // The two "appointments" crates must not end up in one directory.
        assert_eq!(
            target("applications/appointments"),
            "examples/app-appointments"
        );
        assert_eq!(target("crates/foundation/core"), "platform/keel-core");
        assert_eq!(target("crates/framework"), "framework/keel");
        assert_eq!(target("runtime/kelson-demo"), "examples/keel-host-demo");
        assert_eq!(target("xtask"), "tooling/keel-xtask");
    }

    #[test]
    fn a_binary_keeps_its_name_even_when_the_package_moves() {
        // ADR 0022 §3: directories and packages became `keel-*`, W16 flipped the
        // lib identifiers, and binary names are never aliased - a user-visible
        // `kelson-demo` / `kelson-worker` must still resolve.
        let (group, pkg, _) = plan("runtime/kelson-demo").unwrap();
        assert_eq!(pkg, "keel-host-demo");
        assert_eq!(group, "examples");
        let (group, pkg, _) = plan("runtime/kelson-worker").unwrap();
        assert_eq!(pkg, "keel-host-worker");
        assert_eq!(group, "examples");
    }

    #[test]
    fn the_manifest_freezes_the_topology_not_just_the_address() {
        let (rows, violations) = derive(crate::root_dir());
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
        let find = |src: &str| rows.iter().find(|r| r.source == src).expect(src).clone();
        assert_eq!(find("crates/foundation/kernel").class, "foundation");
        assert_eq!(find("crates/security/release").class, "security");
        assert_eq!(find("crates/execution/runtime").class, "execution");
        assert_eq!(find("xtask").class, "tools");
        assert!(
            rows.iter().all(|r| !r.class.is_empty()),
            "every row carries a class"
        );
        assert!(render(&rows).contains("class = \"foundation\""));
    }

    #[test]
    fn an_unmapped_source_is_a_violation_not_a_guess() {
        let dir = fixture("unmapped");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"somewhere/new-crate\"]\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("somewhere/new-crate")).unwrap();
        std::fs::write(
            dir.join("somewhere/new-crate/Cargo.toml"),
            "[package]\nname = \"new-crate\"\n",
        )
        .unwrap();
        let (rows, violations) = derive(&dir);
        assert!(rows.is_empty());
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(violations[0].contains("no rename rule"), "{violations:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_target_that_duplicates_a_current_name_is_refused() {
        // A rule that maps `xtask` to `xtask` looks harmless and is not: the whole
        // point of the manifest is that the tree it describes actually changes.
        let dir = fixture("noop");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"xtask\"]\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("xtask")).unwrap();
        std::fs::write(
            dir.join("xtask/Cargo.toml"),
            "[package]\nname = \"keel-xtask\"\n",
        )
        .unwrap();
        let (_, violations) = derive(&dir);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("already its current name")),
            "{violations:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_manifest_is_parsed_not_string_matched() {
        // The [lib] name is what stays pinned, so reading it wrong inverts the
        // whole W11-W12 risk control.
        let dir = fixture("libname");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\"]\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::write(dir.join("a/Cargo.toml"), "[package]\nname = \"kelson-a\"\n").unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(
            dir.join("b/Cargo.toml"),
            "[package]\nname = \"kelson-b\"\n\n[lib]\nname = \"pinned_name\"\n",
        )
        .unwrap();
        assert_eq!(
            identities(&dir, "a").unwrap(),
            ("kelson-a".into(), "kelson_a".into())
        );
        assert_eq!(
            identities(&dir, "b").unwrap(),
            ("kelson-b".into(), "pinned_name".into())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rendered_manifest_is_byte_deterministic() {
        let (rows, violations) = derive(crate::root_dir());
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
        assert_eq!(render(&rows), render(&rows));
        assert!(render(&rows).contains("[[move]]\nsource = \"crates/foundation/kernel\""));
    }

    #[test]
    fn the_committed_manifest_matches_the_live_workspace() {
        // The freeze itself: the reviewed file must equal what the tree derives.
        let violations = check(crate::root_dir());
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }
}
