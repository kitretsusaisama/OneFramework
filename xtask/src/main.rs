//! xtask: repo-level automation for the Kelson platform.
//!
//! - `cargo xtask dep-rules`  architecture analyzer gate (same engine as `kelson check` and CI)
//!   plus the Wave 4 boot env-var lint Ã¢â‚¬â€ the one gate command enforces both
//! - `cargo xtask surface`    W18/SDK-001 (ADR 0031): the consumable-surface fence Ã¢â‚¬â€
//!   no engine or operator pipeline in the facade closure, and a bijection
//!   between the facade's documented exports and the registry's
//!   `surface = "facade"` entries (`--write` regenerates the block)
//! - `cargo xtask host-fixture` W18 (ADR 0031 Ã‚Â§4): the out-of-tree proof Ã¢â‚¬â€ the
//!   fixture's sources must name the facade alone, then its tests boot through
//!   `ApplicationHost` and assert the reserved host paths
//! - `cargo xtask sdk-fixture` W19 (ADR 0032 Ã‚Â§4): the two-door proof Ã¢â‚¬â€ the
//!   fixture's sources may name only the facade and the testkit (an internal
//!   crate behind `::` is the door's own path), then its eight family suites run
//!   the behaviour each door publishes
//! - `cargo xtask lint`       the boot env-var lint on its own (docs/19 L209)
//! - `cargo xtask cite-audit` the citation gate: every `file:line` in a ledger
//!   document must resolve *and* say what the sentence citing it says
//!   (`--ledger` runs the whole subject set, which now includes `conformance/**`)
//! - `cargo xtask semver`     cargo-semver-checks release gate (skips before the first release tag)
//! - `cargo xtask publish`    publish all publishable crates to crates.io in dependency order
//! - `cargo xtask bump X.Y.Z` bump the lockstep workspace version
//! - `cargo xtask fuse`       D17 one-crate packaging machine: flatten the publishable
//!   closure into a single `kelson` package (lib + bin) under `target/fuse/kelson`,
//!   ready for `cargo publish --dry-run`; `fuse --check` is the determinism gate
//! - `cargo xtask optimize`   D23 verified build cache for the fused package: stage,
//!   key every input, reuse Cargo only when identity and artifact bytes re-verify
//! - `cargo xtask bench`      D23/K5 fingerprint lane: deterministic unit/target
//!   counts for representative edits; `--timing` adds an advisory one-host clock;
//!   `--baseline` measures the P0-H/W6 developer-loop points and `--write`
//!   records `conformance/dev-loop-baseline.json` (ADR 0030 Ã‚Â§7)
//! - `cargo xtask zero-build-trace`
//!   ETW process-tracing evidence for zero-build validation;
//!   `--write` writes the validated report to `conformance/evidence/`.
//! - `cargo xtask fault`      D24 failure-evidence runner: one evidence lane per
//!   boundary in `harness-tester/FAILURE-TAXONOMY-CONTRACT.md`; skipped
//!   database lanes are NOT-RUN, never PASS (`--strict` fails on any NOT-RUN);
//!   `--bundle <dir>` writes per-lane evidence records binding each outcome to
//!   the commit, Cargo.lock, tool and gate definition
//! - `cargo xtask gate-bundle` W21Ã¢â‚¬â€œW23 close-out: the row-bound evidence bundler Ã¢â‚¬â€
//!   `fault --bundle` keys its records by fault *lane class*, which is not a Gate
//!   ID, so this command binds a lane *report* to an acceptance-matrix *row*
//!   (report bytes, gate-definition digest, run identity). Rows whose report
//!   states no verdict refuse (`GATE-BUNDLE-NO-VERDICT`) rather than being
//!   assumed green; `--apply` is required to write, and the register is never edited
//! - `cargo xtask gates`       W9 acceptance-register gate: every Gate ID is
//!   unique, well-formed (`PREFIX-NNN`) and in the declared namespace, every
//!   `exceptions.toml` gate reference resolves in `conformance/acceptance-matrix.csv`,
//!   and no analyzer diagnostic wears a gate prefix (ADR 0023)
//! - `cargo xtask rename-plan` W10 refactor freeze: derive `conformance/rename-manifest.toml`
//!   from the live workspace Ã¢â‚¬â€ every member mapped to its KSAE-ARCH-002 Ã‚Â§3.4 group and
//!   `keel-*` name, nothing colliding, the committed file never stale. Plans only:
//!   W11 performs the moves (`--write` emits, `--json` feeds the scoreboard)
//! - `cargo xtask classes`     ADR 0024 topology declarations: every member carries
//!   `class = "foundation"` (and friends) in `deps-policy.toml`, agreed against its
//!   folder, so the layer matrix survives W11 instead of collapsing into one group
//!   class (`--write` stamps, `--json` feeds the scoreboard)
//! - `cargo xtask dep-aliases` ADR 0051 collapsed-package alias rule: no member may
//!   declare the same package under two dependency keys â€” Cargo refuses that at
//!   manifest resolution, so one such pair stops the whole workspace from building.
//!   Also enforced inside `dep-rules`, which is why the aliases can never come back
//!   by accident (`keel-postgres` + `keel-mysql` in one manifest was the original break)
//! - `cargo xtask cite-repoint` ADR 0022 Ã‚Â§6 citation repointing for the W11 moves:
//!   which ledger citations name a path `conformance/rename-manifest.toml` moves, and
//!   what each would become. Dry-run reports the blast radius; `--apply` rewrites only
//!   the moves whose stage has landed, never guesses a tree, and fails on a citation
//!   it cannot re-anchor rather than exempting it
//! - `cargo xtask dist-manifest` D18: hash a release's build-matrix archives into
//!   `install-manifest.json` (the installers' and `self-update --check`'s input)
//! - `cargo xtask sbom`        D24: deterministic CycloneDX 1.5 bill of materials
//!   for the fused release; `--verify` regenerates and compares byte-for-byte
//! - `cargo xtask provenance`  D24: in-toto v1 / SLSA v1 statement over the
//!   manifest, SBOM and every archive; `--verify` re-derives every digest
//! - `cargo xtask docs-test`  W23/SDK-005: the documentation gate Ã¢â‚¬â€ the corpus is
//!   declared in code, every fence must be marked `rust,doc-test` (compiled and
//!   run against the fused package) or `rust,ignore` (explicitly exempt), and
//!   `--stale-proof` proves a stale snippet is refused with a compiler error
//! - `cargo xtask install-verify` W23/SDK-007: the consumer-side install proof Ã¢â‚¬â€
//!   sign a release-like directory, verify it through the same path a consumer
//!   uses, prove tampering and a missing signature both fail, then install and
//!   smoke-test the binary
//! - `cargo xtask sdk-clean-machine` W23/SDK-004: the checkout-free build proof Ã¢â‚¬â€
//!   generate a project from the fused package in a fresh temporary directory,
//!   assert the one-door dependency graph, build and test it, then re-run
//!   offline and plan with `kelson up --dry-run`
//! - `cargo xtask upgrade-fixture` W23/SDK-006: the codemod/upgrade proof Ã¢â‚¬â€
//!   upgrade the previous-minor fixture to the fused package, build the result,
//!   prove `kelson fix` is a byte-exact no-op, and prove a stale wasm guest
//!   rolls the transaction back byte-exact
//! - `cargo xtask ai-fixture` W23/SDK-008: the authoring-gate proof Ã¢â‚¬â€ the local
//!   composer and an external candidate are gated identically, every malformed
//!   candidate is refused with nothing written, a traversal module name is
//!   refused (D-101), and the accepted spec is wired into a scaffold that
//!   `kelson check` compiles and `cargo test` builds
//! - `cargo xtask unsafe-inventory` W15/SEC-002 (threat T4): the `unsafe` sites in
//!   the tree against the reviewed allowlist `conformance/unsafe-inventory.toml` Ã¢â‚¬â€
//!   an unreviewed crate, a count that drifted either way, or a stale entry fails
//!   (`--write` re-freezes the counts, `--json` feeds the scoreboard)
//!
//! `dep-rules`, `fuse --check` and `semver` run in CI; `publish`, `fuse`,
//! `optimize`, `bench`, `sbom`, `provenance`, `dist-manifest` and `bump` drive
//! the release process documented in PUBLISHING.md. `cite-audit` is the gate
//! behind the ledger documents' `file:line` citations Ã¢â‚¬â€ see
//! `docs/20-ARCHITECTURE-VERIFICATION.md`.

mod ai_fixture;
mod bench;
mod cite_audit;
mod cite_fix;
mod claims;
mod classes;
mod clean_machine;
mod collapse;
mod couplings;
mod db_gates;
mod decided;
mod delta;
mod dep_aliases;
mod dist;
mod docs_test;
mod evidence;
mod exceptions;
mod fault;
mod fuse;
mod gate_evidence;
mod gates;
mod graph_coverage;
mod host_fixture;
mod install_verify;
mod kernel_async_free;
mod matrix;
mod msrv;
mod name_inventory;
mod optimize;
mod provenance;
mod publish_surface;
mod rename;
mod repoint;
mod sbom;
mod sdk_fixture;
mod surface;
mod unsafe_inventory;
mod upgrade_fixture;
mod wasm_sync;
mod zero_build_trace;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Layer 1 of the zero-build tracer: `cargo xtask zero-build-trace` points
    // `RUSTC_WRAPPER` at this very executable, because Cargo takes one program
    // path and will not split a command line for it. A batch shim would need
    // `cmd.exe`, which `std::process::Command` does not launch for us, so the
    // wrapper role has to live here. `KEEL_RUSTC_WRAP_MODE` is set only in that
    // lane's environment, so this never shadows a real task name.
    if std::env::var_os("KEEL_RUSTC_WRAP_MODE").as_deref() == Some(std::ffi::OsStr::new("1")) {
        return delta::run_rustc_counter(&args);
    }
    let task = args.first().map(|s| s.as_str()).unwrap_or("help");
    match task {
        "dep-rules" => dep_rules(),
        "collapse" => collapse::run(&args[1..], root_dir()),
        "graph-coverage" => graph_coverage::run(root_dir()),
        "surface" => surface_cmd(&args[1..]),
        "publish-surface" => publish_surface::run(&args[1..], root_dir()),
        "host-fixture" => host_fixture::run(&args[1..], root_dir()),
        "sdk-fixture" => sdk_fixture::run(&args[1..], root_dir()),
        "lint" => lint(),
        "claims" => {
            let root = root_dir();
            let report = claims::check(root);
            for v in &report.violations {
                println!("claims [!!] {}: {v}", claims::CODE);
            }
            for doc in &report.skipped {
                println!(
                    "claims [--] {}: {doc} is not baselined yet (not a violation)",
                    claims::CODE
                );
            }
            println!("claims: {}", report.summary());
            if report.violations.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "semver" => semver(),
        "publish" => publish(&args[1..]),
        "cite-audit" => {
            match args.get(1) {
                None => {
                    println!("usage: cargo xtask cite-audit [--ledger] [<doc> Ã¢â‚¬Â¦]   (paths relative to the repo root)");
                    println!("example: cargo xtask cite-audit platform/eghil-platform/docs/20-ARCHITECTURE-VERIFICATION.md");
                    println!("  --ledger audits every subject: the named ledger documents plus conformance/**");
                    ExitCode::FAILURE
                }
                Some(_) => {
                    // `cite-audit` is the one subcommand whose inputs are relative to
                    // the *repository* root rather than the workspace root, because its
                    // subjects are the ledger documents and they live in the tree above
                    // this one. `root_dir()` is `platform/eghil-platform`, so the ladder
                    // in its own doc comment is walked here: one parent is the
                    // workspace, two is `<repo>/platform`, three is the repo root.
                    let repo = root_dir();
                    cite_audit::run(repo, &args[1..])
                }
            }
        }
        "bump" => match args.get(1) {
            Some(v) => bump(v),
            None => {
                println!("usage: cargo xtask bump <new-version>");
                ExitCode::FAILURE
            }
        },
        "fuse" => fuse::run(&args[1..], root_dir()),
        "optimize" => optimize::run(&args[1..], root_dir()),
        "bench" => bench::run(&args[1..], root_dir()),
        "fault" => fault::run(&args[1..], root_dir()),
        "gates" => matrix::run(root_dir()),
        "delta" => delta::run(&args[1..], root_dir()),
        "rustc-counter" => delta::run_rustc_counter(&args[1..]),
        "wasm-sync" => wasm_sync::run(&args[1..], root_dir()),
        "zero-build-trace" => zero_build_trace::run(&args[1..], root_dir()),
        "migration-pairs" => db_gates::run_migration_pairs(root_dir()),
        "rls-sync" => db_gates::run_rls_sync(root_dir()),
        "gate-bundle" => gate_evidence::run(&args[1..], root_dir()),
        "rename-plan" => rename::run(&args[1..], root_dir()),
        "classes" => classes::run(&args[1..], root_dir()),
        "kernel-async-free" => kernel_async_free::run(&root_dir()),
        "dep-aliases" => dep_aliases::run(&args[1..], root_dir()),
        "cite-repoint" => repoint::run(&args[1..], root_dir()),
        "cite-fix" => cite_fix::run(&args[1..], root_dir()),
        "move-couplings" => couplings::run(&args[1..], root_dir()),
        "dist-manifest" => dist::run(&args[1..], root_dir()),
        "sbom" => sbom::run(&args[1..], root_dir()),
        "provenance" => provenance::run(&args[1..], root_dir()),
        "docs-test" => docs_test::run(&args[1..], root_dir()),
        "install-verify" => install_verify::run(&args[1..], root_dir()),
        "sdk-clean-machine" => clean_machine::run(&args[1..], root_dir()),
        "upgrade-fixture" => upgrade_fixture::run(&args[1..], root_dir()),
        "ai-fixture" => ai_fixture::run(&args[1..], root_dir()),
        "unsafe-inventory" => unsafe_inventory::run(&args[1..], root_dir()),
        "msrv-check" => msrv::run(root_dir()),
        "name-inventory" => name_inventory::run(&args[1..], root_dir()),
        "gen-key" => gen_key(),
        _ => {
            println!("usage: cargo xtask <dep-rules|dep-aliases|collapse|graph-coverage|surface|publish-surface|host-fixture|sdk-fixture|lint|claims|gates|gate-bundle|rename-plan|classes|cite-audit|cite-repoint|move-couplings|semver|publish|bump|fuse|optimize|bench|fault|rustc-counter|zero-build-trace|sbom|provenance|dist-manifest|docs-test|install-verify|sdk-clean-machine|upgrade-fixture|ai-fixture|unsafe-inventory|msrv-check|gen-key>");
            ExitCode::SUCCESS
        }
    }
}

/// xtask lives at xtask/ (canonical top-level): one parent
/// up is the workspace root (`keel-platform`).
fn root_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// G14 / API-versioning gate (L72, D-71): run the external `cargo-semver-checks`
/// release gate over the public crates. The tool is an external binary Ã¢â‚¬â€ not a
/// workspace dependency Ã¢â‚¬â€ so it is invoked, never compiled in. When it is not
/// installed we warn and pass, so CI pins it in its own toolchain step.
///
/// MNC-051: before the first release tag there is no baseline to diff against,
/// so this gate cannot run. That is a real blind spot, and a `skipping gate`
/// line buried in a job log is how it stays invisible. The skip is printed as
/// a loud `[SKIP]` that names the lane and says it is not a pass; setting
/// `KSN_SEMVER_STRICT=1` turns the same condition into a failure for the lane
/// that is supposed to own the gate until the tag exists.
fn semver() -> ExitCode {
    let root = root_dir();
    match std::process::Command::new("git")
        .args(["tag", "-l", "kelson/platform-v*"])
        .current_dir(root)
        .output()
    {
        Ok(out) if out.status.success() => {
            if String::from_utf8_lossy(&out.stdout).trim().is_empty() {
                println!(
                    "{}",
                    semver_skip(
                        "no kelson/platform-v* release tag yet Ã¢â‚¬â€ no baseline to compare"
                    )
                );
                return semver_skip_exit();
            }
        }
        Ok(_) => println!("semver [WARN]: git tag query failed Ã¢â‚¬â€ proceeding to tool check"),
        Err(_) => println!("semver [WARN]: git unavailable Ã¢â‚¬â€ proceeding to tool check"),
    }
    // Probe first: a missing subcommand still returns an Ok status from cargo,
    // so only run the gate when the tool is actually installed.
    let installed = std::process::Command::new("cargo")
        .args(["semver-checks", "--version"])
        .current_dir(root)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !installed {
        println!(
            "{}",
            semver_skip(
                "cargo-semver-checks is not installed Ã¢â‚¬â€ `cargo install cargo-semver-checks`"
            )
        );
        return semver_skip_exit();
    }
    let status = std::process::Command::new("cargo")
        .args(["semver-checks", "check-release"])
        .current_dir(root)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("semver: no breaking changes detected");
            ExitCode::SUCCESS
        }
        Ok(s) => {
            println!("semver [!!]: breaking changes reported by cargo-semver-checks ({s})");
            ExitCode::FAILURE
        }
        Err(e) => {
            println!("semver [!!]: failed to invoke cargo-semver-checks: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The named lane that owns the API-versioning gate until a release tag exists.
const SEMVER_LANE: &str = "cargo xtask semver";

/// The one skip message both no-baseline paths print.
///
/// Kept as a function so the test can pin the wording: the row's complaint was
/// that the skip was silent, and a message nobody asserts is how it becomes
/// silent again.
fn semver_skip(reason: &str) -> String {
    format!(
        "semver [SKIP]: {reason}. This is NOT a pass Ã¢â‚¬â€ the API-versioning gate has no baseline \
         and breaking changes are unverified. Until the first `kelson/platform-v*` tag exists \
         this must be its own named CI lane (`{SEMVER_LANE}`), and this line must stay in the \
         job log. Set KSN_SEMVER_STRICT=1 to make the skip fail."
    )
}

/// A loud skip is still a skip: the default stays green so local gates and
/// pre-tag CI can run, and the lane that owns the gate opts into failure.
fn semver_skip_exit() -> ExitCode {
    match std::env::var("KSN_SEMVER_STRICT").as_deref() {
        Ok("1") | Ok("true") => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

fn dep_rules() -> ExitCode {
    let root = root_dir();
    let violations = eghil_analyzer::analyze_workspace(root);
    let env_violations = env_var_violations(root);
    let tautologies = sql_tautology_violations(root);
    let claims = claims::check(root);
    let mut code = ExitCode::SUCCESS;
    if violations.is_empty() {
        println!("dep-rules: clean");
    } else {
        for v in &violations {
            println!("dep-rules [!!] {} {}: {}", v.code, v.member, v.message);
        }
        code = ExitCode::FAILURE;
    }
    if env_violations.is_empty() {
        println!("lint: clean");
    } else {
        for v in &env_violations {
            println!("lint [!!] {v}");
        }
        code = ExitCode::FAILURE;
    }
    if tautologies.is_empty() {
        println!("sql: clean (no cross-tenant tautology)");
    } else {
        for v in &tautologies {
            println!("dep-rules [!!] {SQL_TAUTOLOGY} {v}");
        }
        code = ExitCode::FAILURE;
    }
    for v in &claims.violations {
        println!("claims [!!] {}: {v}", claims::CODE);
    }
    if !claims.violations.is_empty() {
        code = ExitCode::FAILURE;
    }
    println!("claims: {}", claims.summary());
    let adaptations = api_adaptation_violations(root);
    if adaptations.is_empty() {
        println!("api-adaptations: clean");
    } else {
        for v in &adaptations {
            println!("dep-rules [!!] K11 {v}");
        }
        code = ExitCode::FAILURE;
    }
    // ADR 0024 Ã‚Â§4: every member declares its topology class, so the layer matrix
    // keeps its teeth when W11 moves the crate out of the folder that implied it.
    let classes = classes::check(root);
    if classes.is_empty() {
        println!("classes: clean");
    } else {
        for v in &classes {
            println!("classes [!!] {v}");
        }
        code = ExitCode::FAILURE;
    }
    // ADR 0051: the collapsed adapter package kept its old crate names as
    // `[workspace.dependencies]` aliases. Each alias resolves to a real member and
    // is class-legal on its own, so no edge rule saw what happens when ONE member
    // declares two of them: Cargo aborts at manifest resolution and the whole
    // workspace stops compiling. This is the invariant that catches it.
    let aliases = dep_aliases::check(root);
    if aliases.is_empty() {
        println!("dep-aliases: clean (no member names one package twice)");
    } else {
        for v in &aliases {
            println!("dep-rules [!!] {}: {v}", dep_aliases::CODE);
        }
        code = ExitCode::FAILURE;
    }
    // W18 (ADR 0031 Ã‚Â§3): the facade is ports and contracts - its closure
    // carries no engine or operator internal, its direct deps are reviewed,
    // and the old-name aliases stay hidden (HOST-002).
    let surface = surface_violations(root);
    if surface.is_empty() {
        println!("surface: clean (closure and registry)");
    } else {
        for v in &surface {
            println!("surface [!!] {v}");
        }
        code = ExitCode::FAILURE;
    }
    code
}

/// W18 (ADR 0031): both halves of the consumable surface - the cargo-graph
/// fence (HOST-002) and the registry bijection (SDK-001).
fn surface_violations(root: &Path) -> Vec<String> {
    let mut violations = surface::graph_violations(root);
    violations.extend(surface::registry::violations(root));
    violations
}

/// W18 (ADR 0031): `cargo xtask surface [--write]` - the consumable-surface
/// fence; `--write` regenerates the registry's facade block from the facade
/// source, preserving reviewed ids and tiers.
fn surface_cmd(args: &[String]) -> ExitCode {
    let root = root_dir();
    if args.iter().any(|arg| arg == "--write") {
        return match surface::registry::write(root) {
            Ok(count) => {
                println!(
                    "surface: wrote {count} facade entries to {}",
                    surface::registry::REGISTRY_PATH
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                println!("surface [!!] {}: {e}", surface::registry::CODE);
                ExitCode::FAILURE
            }
        };
    }
    let violations = surface_violations(root);
    if violations.is_empty() {
        println!("surface: clean (closure and registry)");
        ExitCode::SUCCESS
    } else {
        for v in &violations {
            println!("surface [!!] {v}");
        }
        ExitCode::FAILURE
    }
}

/// K11 CI gate: a deprecated public API must ship an executable adaptation
/// rule, and every rule's ADR must resolve under `specs/ADR` (an ADR number
/// like `0014` matches `0014-*.md`). This is the registry half; the upgrade
/// engine's contract gate is the runtime half.
fn api_adaptation_violations(root: &Path) -> Vec<String> {
    let entries = eghil_contracts::api_registry::load_registry();
    eghil_contracts::api_registry::adaptation_coverage(&entries, |adr| {
        adr_resolves(&root.join("specs/ADR"), adr)
    })
}

fn adr_resolves(dir: &Path, adr: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_string();
        name == adr || name == format!("{adr}.md") || name.starts_with(&format!("{adr}-"))
    })
}

// ------------------------------------------------- boot env-var lint (Wave 4)

/// Wave 4 Phase 5 (docs/19 L209, closes L02): sanctioned boot paths Ã¢â‚¬â€ the
/// only files outside `tests/` allowed to read the process environment
/// directly. Configuration layering belongs in kelson-config (`apply_env` +
/// dotenv); everything else here is a binary entrypoint's boot concern
/// (config path, logging overrides, operational gates).
const SANCTIONED_ENV_PATHS: &[&str] = &[
    "platform/eghil-configuration/src/lib.rs",
    "platform/eghil-configuration/src/secrets.rs",
    "platform/eghil-logging/src/config.rs",
    // `kelson doctor` exists to inspect the developer's environment
    // (RFC-DX-001 §9.1: "Detect the active Rust toolchain when needed … Inspect
    // configuration … Identify missing dependencies"). Reading `DATABASE_URL`,
    // `APP_KEY` and friends IS its job, and it never echoes a value. Before
    // DX-001 this file read no environment at all because the command was a
    // static stub; adding the real check is what produced this finding.
    "tooling/eghil-cli/src/lib.rs",
    // The HTTP edge host was renamed `kelson-api` -> `kelson-demo` (Phase P)
    // together with its directory, and the directory moved again in W11 R6; these
    // two sanctioned paths must track the real file names or the tree scan reports
    // every boot-time env read in them as a violation.
    "examples/eghil-host-demo/src/lib.rs",
    "examples/eghil-host-demo/src/shell.rs",
    // `KEEL_SECRETS_DIR` is resolved here, at boot, to prove the secret root is
    // private before anything is loaded from it. It is a boot-time check in the
    // same host as `lib.rs`, so it belongs on the same sanctioned list.
    "examples/eghil-host-demo/src/context_security.rs",
    "examples/eghil-host-worker/src/main.rs",
    "tooling/eghil-console/src/main.rs",
    // xtask is repo automation and never ships in the fused crate, so a
    // build-time environment read there cannot reach a product boot. The one
    // read is SOURCE_DATE_EPOCH (the reproducible-builds convention), which
    // pins the SBOM timestamp instead of the wall clock.
    "tooling/eghil-xtask/src/sbom.rs",
    "xtask/src/sbom.rs",
    // The fault runner probes whether a service-gated lane's environment is
    // offered (DATABASE_URL) to classify BLOCKED vs FAIL. Repo automation,
    // never ships in the fused crate, so the read cannot reach a product boot.
    "tooling/eghil-xtask/src/fault.rs",
    "xtask/src/fault.rs",
    // The semver lane opt-in (KSN_SEMVER_STRICT) is read by the automation
    // entry point itself; like sbom/fault, it never ships in the fused crate.
    "tooling/eghil-xtask/src/main.rs",
    "xtask/src/main.rs",
    // The zero-build tracer's two layers are plumbed through the environment,
    // which is the only way to hand a RUSTC_WRAPPER to Cargo. Both reads are
    // lane-local: KEEL_RUSTC_COUNTER_LOG names this lane's ledger so it cannot
    // accumulate over a previous run, and SOURCE_DATE_EPOCH pins the artefact
    // timestamp exactly as sbom.rs does. Like sbom/fault, neither file ships in
    // the fused crate, so no product boot can observe them (ADR 0052 Â§4).
    "xtask/src/delta.rs",
    "xtask/src/zero_build_trace.rs",
    "tooling/eghil-testkit/src/live.rs",
    // The browser E2E driver (Dusk-equivalent) discovers a Chrome binary from
    // CHROME_PATH and the standard install roots (PROGRAMFILES, LOCALAPPDATA).
    // Like live.rs above it lives in the dev-only testkit crate, which the fuse
    // explicitly excludes ("testkit is dev-only", fuse.rs), so these reads are
    // test-harness binary discovery and can never reach a product boot.
    "crates/testkit/src/browser/mod.rs",
    "your-app/apps/api/src/main.rs",
    // W12 managed-source fixtures: Cargo build scripts read CARGO_MANIFEST_DIR
    // and OUT_DIR before the product binary exists. The fixtures are standalone,
    // outside the workspace and outside the fused crate.
    "conformance/fixtures/managed-source/auto-001-single-file/build.rs",
    "conformance/fixtures/managed-source/auto-002-multi-file/build.rs",
    "conformance/fixtures/managed-source/auto-003-diagnostics/build.rs",
];

/// The env-read needles, assembled at runtime so this scanner cannot match
/// its own source text (the literals never appear joined in the file).
fn env_read_needles() -> [String; 2] {
    [format!("{}(", "env::var"), format!("{}(", "env::var_os")]
}

/// Recursively collect `*.rs` files, skipping build/VCS trees. Shared by the
/// boot env-var lint and the SEC-002 unsafe scan (ADR 0029 Ã‚Â§2): both gates must
/// see the same tree or one of them reports a clean surface the other can walk
/// straight into.
/// Directories the shared Rust tree walker never descends into.
///
/// Every gate that inspects source (`unsafe-inventory`, `claims`, `dep-rules`,
/// `env` lint, `surface`, …) goes through this walker, so an entry here is
/// excluded from all of them.
///
/// `target` and `.git` are build/VCS output. `node_modules` is vendored JS.
/// `.claude` holds agent worktrees — full copies of this repository — which are
/// not source and not tracked, but would otherwise be scanned as though they
/// were: `unsafe-inventory` reported 48 violations from those copies instead of
/// from the real tree. `.tmp` is toolchain scratch (see `.gitignore`).
const WALK_EXCLUDED_DIRS: &[&str] = &["target", ".git", "node_modules", ".claude", ".tmp"];

pub(crate) fn collect_rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if WALK_EXCLUDED_DIRS.contains(&name.as_ref()) {
            continue;
        }
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Every environment read outside the sanctioned boot paths (tests
/// directories are exempt: integration suites probe DATABASE_URL etc.).
/// Sorted by `path:line` for stable output.
///
/// The scan is deliberately line-based, but three things are not runtime boot
/// surface and must not be reported as if they were:
///
/// * anything inside a `#[cfg(test)]` module — a unit test that reads an env
///   var has no effect on a production boot;
/// * a line inside a raw string literal (`r#"…"#`), which is *data* the crate
///   emits (the generated-application template carries `env::var` as text) and
///   never executes here;
/// * the sanctioned boot paths and `tests/` directories.
fn env_var_violations(root: &Path) -> Vec<String> {
    let needles = env_read_needles();
    let mut files = Vec::new();
    collect_rs_files(root, &mut files);
    let mut out = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        if SANCTIONED_ENV_PATHS.contains(&rel.as_str()) || rel.contains("/tests/") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        // Track the two regions that are not executable production code.
        // `cfg_test_depth` counts brace nesting inside a `#[cfg(test)]` module;
        // `in_raw_string` tracks a `r#"…"#` literal.
        let mut cfg_test_depth: Option<usize> = None;
        let mut depth: usize = 0;
        let mut in_raw_string = false;
        let mut pending_cfg_test = false;
        for (idx, line) in content.lines().enumerate() {
            let trimmed = line.trim();

            if trimmed.starts_with("#[cfg(test)]") {
                pending_cfg_test = true;
            }

            if in_raw_string {
                if trimmed.matches("\"#").count() > 0 {
                    in_raw_string = false;
                }
                continue;
            }
            if trimmed.contains("r#\"") && trimmed.matches("\"#").count() == 0 {
                in_raw_string = true;
                continue;
            }

            if cfg_test_depth.is_none()
                && !SANCTIONED_ENV_PATHS.contains(&rel.as_str())
                && needles.iter().any(|n| trimmed.contains(n))
            {
                out.push(format!(
                    "{rel}:{}: environment read outside the sanctioned boot paths",
                    idx + 1
                ));
            }

            depth += trimmed.matches('{').count();
            depth = depth.saturating_sub(trimmed.matches('}').count());

            if pending_cfg_test && trimmed.contains('{') {
                cfg_test_depth = Some(depth);
                pending_cfg_test = false;
            } else if let Some(test_depth) = cfg_test_depth {
                if depth < test_depth {
                    cfg_test_depth = None;
                }
            }
        }
    }
    out.sort();
    out
}

// ------------------------------------------------ SQL tautology gate (S-012)

const SQL_TAUTOLOGY: &str = "SQL-TAUTOLOGY";

/// FRESH-003/S-012: a `WHERE` clause that matches every tenant is refused.
/// The needle is assembled from pieces so this gate's own source does not
/// contain the literal it bans.
fn sql_tautology_violations(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    scan_sql_tautologies(root, root, &mut out);
    out.sort();
    out
}

fn scan_sql_tautologies(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if matches!(name.as_ref(), "target" | ".git" | "node_modules") {
                continue;
            }
            scan_sql_tautologies(&path, root, out);
            continue;
        }
        if !matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs") | Some("sql")
        ) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (idx, line) in content.lines().enumerate() {
            if contains_sql_tautology(line) {
                let rel = path.strip_prefix(root).unwrap_or(&path);
                out.push(format!(
                    "{}:{}: a WHERE clause that matches every tenant (S-012/FRESH-003)",
                    rel.display(),
                    idx + 1
                ));
            }
        }
    }
}

/// `1` + optional spaces + `=` + optional spaces + `1`, not embedded in a
/// longer identifier or number.
fn contains_sql_tautology(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'1' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                    j += 1;
                }
                if j < bytes.len()
                    && bytes[j] == b'1'
                    && (j + 1 == bytes.len() || !bytes[j + 1].is_ascii_alphanumeric())
                {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// `cargo xtask lint` on its own (also enforced through `dep-rules`).
fn lint() -> ExitCode {
    let violations = env_var_violations(root_dir());
    if violations.is_empty() {
        println!("lint: clean");
        return ExitCode::SUCCESS;
    }
    for v in &violations {
        println!("lint [!!] {v}");
    }
    ExitCode::FAILURE
}

/// A workspace member prepared for publishing.
struct Pkg {
    name: String,
    member: String,
    version: String,
    publishable: bool,
    /// Dependencies on other workspace members (normal + dev), by package name.
    internal_deps: Vec<String>,
}

fn load_workspace(root: &Path) -> Result<Vec<Pkg>, String> {
    let root_toml = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("cannot read root Cargo.toml: {e}"))?;
    let root_v: toml::Value = root_toml
        .parse()
        .map_err(|e| format!("root toml parse: {e}"))?;
    let ws_version = root_v
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "no [workspace.package].version".to_string())?
        .to_string();
    let members = eghil_analyzer::parse_members(&root_toml)?;

    // A workspace-inherited dependency is keyed `kelson-*` while the member it
    // resolves to may already be named `keel-*`: W11 renames packages, not the
    // dependency keys, and `[workspace.dependencies]`'s `package` field is the
    // alias between them (ADR 0022 Ã‚Â§3, D-84's two-wave window). `publish_order`
    // visits by package name, so a key is translated as it is collected.
    let root_value = root_toml.parse::<toml::Value>().ok();
    let alias: BTreeMap<&str, &str> = root_value
        .as_ref()
        .and_then(|rv| {
            rv.get("workspace")
                .and_then(|w| w.get("dependencies"))
                .and_then(|d| d.as_table())
        })
        .map(|deps| {
            deps.iter()
                .filter_map(|(key, spec)| {
                    spec.get("package")
                        .and_then(|p| p.as_str())
                        .map(|package| (key.as_str(), package))
                })
                .collect()
        })
        .unwrap_or_default();

    let mut pkgs = Vec::new();
    for member in members {
        let manifest_path = root.join(&member).join("Cargo.toml");
        let raw = std::fs::read_to_string(&manifest_path)
            .map_err(|e| format!("cannot read {}: {e}", manifest_path.display()))?;
        let v: toml::Value = raw
            .parse()
            .map_err(|e| format!("{member}: manifest parse: {e}"))?;
        let package = v
            .get("package")
            .ok_or_else(|| format!("{member}: no [package] section"))?;
        let name = package
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| format!("{member}: no package name"))?
            .to_string();
        let version = match package.get("version") {
            Some(toml::Value::String(s)) => s.clone(),
            Some(toml::Value::Table(t)) if t.get("workspace").is_some() => ws_version.clone(),
            _ => return Err(format!("{member}: no package version")),
        };
        let publishable = match package.get("publish") {
            None => true,
            Some(toml::Value::Boolean(b)) => *b,
            // Restricted registry list: still a publish target.
            Some(toml::Value::Array(_)) => true,
            _ => return Err(format!("{member}: malformed publish field")),
        };
        let mut internal_deps = Vec::new();
        for table in ["dependencies", "dev-dependencies"] {
            if let Some(deps) = v.get(table).and_then(|d| d.as_table()) {
                for key in deps.keys() {
                    if key.starts_with("kelson-") {
                        internal_deps.push(
                            alias
                                .get(key.as_str())
                                .copied()
                                .unwrap_or(key.as_str())
                                .to_string(),
                        );
                    }
                }
            }
        }
        internal_deps.sort();
        internal_deps.dedup();
        pkgs.push(Pkg {
            name,
            member,
            version,
            publishable,
            internal_deps,
        });
    }
    pkgs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(pkgs)
}

/// Topologically sort publishable crates so dependencies are published first.
/// Fails early when a publishable crate depends on a gated (publish = false)
/// crate, or on a crate that is not a workspace member.
fn publish_order(pkgs: &[Pkg]) -> Result<Vec<String>, String> {
    let by_name: BTreeMap<String, &Pkg> = pkgs.iter().map(|p| (p.name.clone(), p)).collect();
    let mut order = Vec::new();
    let mut visited: BTreeMap<String, u8> = BTreeMap::new(); // 0 = visiting, 1 = done

    fn visit(
        name: &str,
        by_name: &BTreeMap<String, &Pkg>,
        visited: &mut BTreeMap<String, u8>,
        order: &mut Vec<String>,
        stack: &mut Vec<String>,
    ) -> Result<(), String> {
        match visited.get(name) {
            Some(1) => return Ok(()),
            Some(_) => return Err(format!("dependency cycle detected through {name}")),
            None => {}
        }
        let pkg = by_name
            .get(name)
            .ok_or_else(|| format!("dependency {name} is not a workspace member"))?;
        if !pkg.publishable {
            return Err(format!(
                "publishable crate depends on gated crate: {} -> {name} (publish = false)",
                stack.join(" -> ")
            ));
        }
        visited.insert(name.to_string(), 0);
        stack.push(name.to_string());
        for dep in &pkg.internal_deps {
            visit(dep, by_name, visited, order, stack)?;
        }
        stack.pop();
        visited.insert(name.to_string(), 1);
        order.push(name.to_string());
        Ok(())
    }

    let mut stack = Vec::new();
    for pkg in pkgs {
        if pkg.publishable {
            visit(&pkg.name, &by_name, &mut visited, &mut order, &mut stack)?;
        }
    }
    Ok(order)
}

const PUBLISH_RETRIES: usize = 5;
const PUBLISH_RETRY_DELAY_SECS: u64 = 30;

/// Result of one `cargo publish` attempt.
enum PublishOutcome {
    /// Uploaded (or dry-run packaged + verified).
    Ok,
    /// Dry-run only: cargo refused to package because workspace-internal
    /// `kelson-*` dependencies are not on crates.io yet (first-publish
    /// bootstrap gap). The real wave publishes in dependency order, which
    /// resolves each dep before its dependents are attempted.
    Deferred(String),
    /// A real failure (manifest, files, guard, registry).
    Failed,
}

/// The unresolved package name when the only failure is the first-publish
/// bootstrap gap: workspace-internal `kelson-*` crates are absent from the
/// crates.io index until the wave runs, so cargo cannot package dependents.
fn bootstrap_missing(stderr: &str) -> Option<&str> {
    if !stderr.contains("location searched: crates.io index") {
        return None;
    }
    const PAT: &str = "no matching package named `";
    let rest = stderr.get(stderr.find(PAT)? + PAT.len()..)?;
    let name = &rest[..rest.find('`')?];
    name.starts_with("kelson-").then_some(name)
}

fn publish_one(root: &Path, name: &str, dry_run: bool) -> PublishOutcome {
    let max_attempts = if dry_run { 1 } else { PUBLISH_RETRIES };
    for attempt in 1..=max_attempts {
        let mut cmd = std::process::Command::new("cargo");
        cmd.args(["publish", "-p", name]).current_dir(root);
        if dry_run {
            cmd.arg("--dry-run");
        }
        let output = match cmd.output() {
            Ok(o) => o,
            Err(e) => {
                println!("publish [!!]: failed to invoke cargo publish for {name}: {e}");
                return PublishOutcome::Failed;
            }
        };
        if output.status.success() {
            println!("publish: {name} OK (attempt {attempt})");
            return PublishOutcome::Ok;
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if dry_run {
            if let Some(missing) = bootstrap_missing(&stderr) {
                println!(
                    "publish: {name} deferred (first-publish bootstrap gap: \
                     `{missing}` is not on crates.io yet Ã¢â‚¬â€ manifest and files \
                     validated; the real wave packages it in dependency order)"
                );
                return PublishOutcome::Deferred(missing.to_string());
            }
        }
        if !dry_run && (stderr.contains("already exists") || stderr.contains("already uploaded")) {
            println!("publish: {name} already published at this version Ã¢â‚¬â€ continuing");
            return PublishOutcome::Ok;
        }
        println!(
            "publish [!!]: cargo publish failed for {name} (attempt {attempt}/{max_attempts})"
        );
        for line in stderr.lines().rev().take(12) {
            println!("    {line}");
        }
        if attempt < max_attempts {
            println!("publish: waiting {PUBLISH_RETRY_DELAY_SECS}s for registry propagation before retry...");
            std::thread::sleep(std::time::Duration::from_secs(PUBLISH_RETRY_DELAY_SECS));
        }
    }
    PublishOutcome::Failed
}

/// Publish all publishable workspace crates to crates.io, in dependency order.
///
/// `--dry-run` packages and validates without uploading (no retries: a dry-run
/// failure is a real problem). Crates whose workspace-internal `kelson-*` deps
/// are not on crates.io yet are reported as `deferred` Ã¢â‚¬â€ the first-publish
/// bootstrap gap; the real wave publishes in dependency order, which resolves
/// each dep before its dependents are attempted. `--only a,b,c` restricts the
/// run to a subset. The final `XTASK-PUBLISH:` line is machine-readable for CI.
fn publish(args: &[String]) -> ExitCode {
    let mut dry_run = false;
    let mut only: Option<Vec<String>> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dry-run" => dry_run = true,
            "--only" => {
                i += 1;
                let Some(spec) = args.get(i) else {
                    println!("publish: --only needs a comma-separated crate list");
                    return ExitCode::FAILURE;
                };
                only = Some(
                    spec.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                );
            }
            other => {
                println!("publish [!!]: unknown flag {other}");
                println!("usage: cargo xtask publish [--dry-run] [--only crate1,crate2]");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let root = root_dir();
    let pkgs = match load_workspace(root) {
        Ok(p) => p,
        Err(e) => {
            println!("publish [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    let order = match publish_order(&pkgs) {
        Ok(o) => o,
        Err(e) => {
            println!("publish [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    let by_name: BTreeMap<&str, &Pkg> = pkgs.iter().map(|p| (p.name.as_str(), p)).collect();

    if let Some(list) = &only {
        for name in list {
            match by_name.get(name.as_str()) {
                None => {
                    println!("publish [!!]: --only crate {name} is not a workspace member");
                    return ExitCode::FAILURE;
                }
                Some(p) if !p.publishable => {
                    println!("publish [!!]: --only crate {name} is gated (publish = false)");
                    return ExitCode::FAILURE;
                }
                Some(_) => {}
            }
        }
    }

    let selected: Vec<&Pkg> = order
        .iter()
        .filter(|name| only.as_ref().map(|o| o.contains(name)).unwrap_or(true))
        .map(|name| by_name[name.as_str()])
        .collect();

    let mut skipped = 0;
    for pkg in &pkgs {
        if !pkg.publishable {
            println!("publish: skip {:<24} (publish = false)", pkg.name);
            skipped += 1;
        }
    }

    if selected.is_empty() {
        println!("publish: nothing selected to publish ({skipped} gated)");
        println!("XTASK-PUBLISH: version= crates= count=0 dry-run={dry_run}");
        return ExitCode::SUCCESS;
    }

    println!(
        "publish: {} crate(s) in dependency order, dry-run = {dry_run}",
        selected.len()
    );
    for (n, pkg) in selected.iter().enumerate() {
        println!(
            "publish: [{}/{}] {} v{} ({})",
            n + 1,
            selected.len(),
            pkg.name,
            pkg.version,
            pkg.member
        );
    }

    let version = selected[0].version.clone();
    let mut published = Vec::new();
    let mut deferred = Vec::new();
    for pkg in &selected {
        match publish_one(root, &pkg.name, dry_run) {
            PublishOutcome::Ok => published.push(pkg.name.clone()),
            PublishOutcome::Deferred(missing) => {
                published.push(pkg.name.clone());
                deferred.push(format!("{}({missing})", pkg.name));
            }
            PublishOutcome::Failed => return ExitCode::FAILURE,
        }
    }

    if !deferred.is_empty() {
        println!(
            "publish: {} crate(s) deferred to the real ordered wave (bootstrap gap)",
            deferred.len()
        );
    }
    println!(
        "XTASK-PUBLISH: version={version} crates={} count={} dry-run={dry_run} deferred={}",
        published.join(","),
        published.len(),
        deferred.len()
    );
    ExitCode::SUCCESS
}

/// Bump the lockstep workspace version: `[workspace.package].version` plus
/// every versioned internal dependency entry in `[workspace.dependencies]`.
fn bump(new_version: &str) -> ExitCode {
    let ok = new_version.split('.').count() == 3
        && new_version
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if !ok {
        println!("bump [!!]: version must be MAJOR.MINOR.PATCH (got {new_version})");
        return ExitCode::FAILURE;
    }
    let root = root_dir();
    let path = root.join("Cargo.toml");
    let raw = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            println!("bump [!!]: cannot read root Cargo.toml: {e}");
            return ExitCode::FAILURE;
        }
    };
    let v: toml::Value = match raw.parse() {
        Ok(v) => v,
        Err(e) => {
            println!("bump [!!]: root Cargo.toml does not parse: {e}");
            return ExitCode::FAILURE;
        }
    };
    let old = match v
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(|x| x.as_str())
    {
        Some(s) => s.to_string(),
        None => {
            println!("bump [!!]: no [workspace.package].version found");
            return ExitCode::FAILURE;
        }
    };
    if old == new_version {
        println!("bump: version is already {old} Ã¢â‚¬â€ nothing to do");
        return ExitCode::SUCCESS;
    }

    let old_dep_literal = format!("version = \"{old}\"");
    let new_dep_literal = format!("version = \"{new_version}\"");
    let mut expected = 0usize;
    let mut section = String::new();
    for line in raw.lines() {
        if let Some(s) = line.strip_prefix('[') {
            if let Some(e) = s.strip_suffix(']') {
                section = e.to_string();
            }
        }
        if section == "workspace.dependencies"
            && line.contains(&old_dep_literal)
            && line.contains(", path =")
        {
            expected += 1;
        }
    }
    if expected == 0 {
        println!("bump [!!]: no versioned internal dependency entries found Ã¢â‚¬â€ aborting");
        return ExitCode::FAILURE;
    }

    let mut pkg_hits = 0usize;
    let mut dep_hits = 0usize;
    let mut out = String::with_capacity(raw.len());
    let mut section = String::new();
    for line in raw.lines() {
        if let Some(s) = line.strip_prefix('[') {
            if let Some(e) = s.strip_suffix(']') {
                section = e.to_string();
            }
        }
        let mut next = line.to_string();
        if section == "workspace.package" && line.starts_with("version = ") {
            next = format!("version = \"{new_version}\"");
            pkg_hits += 1;
        } else if section == "workspace.dependencies"
            && line.contains(&old_dep_literal)
            && line.contains(", path =")
        {
            next = line.replace(&old_dep_literal, &new_dep_literal);
            dep_hits += 1;
        }
        out.push_str(&next);
        out.push('\n');
    }
    if pkg_hits != 1 || dep_hits != expected {
        println!(
            "bump [!!]: replacement mismatch (workspace.package lines = {pkg_hits}, dep entries = {dep_hits}/{expected}) Ã¢â‚¬â€ aborting"
        );
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::write(&path, out) {
        println!("bump [!!]: cannot write root Cargo.toml: {e}");
        return ExitCode::FAILURE;
    }
    println!(
        "bump: {old} -> {new_version} (workspace.package + {dep_hits} internal dependency entries)"
    );
    println!("bump: next Ã¢â‚¬â€ update CHANGELOG.md, then `just publish-dry`");
    ExitCode::SUCCESS
}

/// Generate a fresh local `KEEL_APP_KEY` (`base64:<44 chars>` = 32 random bytes).
fn gen_key() -> ExitCode {
    if let Ok(out) = std::process::Command::new("openssl")
        .args(["rand", "-base64", "32"])
        .output()
    {
        if out.status.success() {
            let b64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !b64.is_empty() {
                println!("base64:{b64}");
                return ExitCode::SUCCESS;
            }
        }
    }
    #[cfg(windows)]
    {
        let script = "$b=New-Object byte[] 32;[System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b);[Convert]::ToBase64String($b)";
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
        {
            if out.status.success() {
                let b64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !b64.is_empty() {
                    println!("base64:{b64}");
                    return ExitCode::SUCCESS;
                }
            }
        }
    }
    eprintln!("gen-key [!!]: neither `openssl` nor platform RNG command succeeded");
    ExitCode::FAILURE
}

#[cfg(test)]
mod env_lint_tests {
    use super::*;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kelson-xtask-envlint-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Wave 4 Phase 5: an env read outside the sanctioned boot paths is a
    /// violation; sanctioned files and tests/ directories are exempt.
    #[test]
    fn flags_env_reads_outside_sanctioned_paths() {
        let dir = temp_root("scan");
        let write = |rel: &str, body: &str| {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, body).unwrap();
        };
        // Fixture bodies come from the runtime-assembled needles so this
        // test's own source never contains the joined pattern either.
        let var_read = format!("std::{}\"X\")", env_read_needles()[0]);
        let var_os_read = format!("std::{}\"Y\")", env_read_needles()[1]);
        write(
            "crates/x/src/lib.rs",
            &format!("fn f() {{ let _ = {var_read}; }}\n"),
        );
        write(
            "tooling/eghil-console/src/main.rs",
            &format!("fn f() {{ let _ = {var_read}; }}\n"),
        );
        write(
            "crates/x/tests/probe.rs",
            &format!("fn f() {{ let _ = {var_os_read}; }}\n"),
        );
        write("crates/x/src/clean.rs", "fn f() { let _ = 1; }\n");

        let violations = env_var_violations(&dir);
        assert_eq!(
            violations,
            vec!["crates/x/src/lib.rs:1: environment read outside the sanctioned boot paths"],
            "one violation: sanctioned + tests paths are exempt, clean files ignored"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The scanner assembles its needles at runtime, so it never flags its
    /// own source; this proves the whole platform tree is lint-clean.
    #[test]
    fn platform_tree_is_env_lint_clean() {
        let violations = env_var_violations(root_dir());
        assert_eq!(violations, Vec::<String>::new());
    }

    /// MNC-051: before the first release tag the semver gate has no baseline.
    /// The skip must be impossible to mistake for a pass and must name the
    /// lane that owns the blind spot until the tag exists.
    #[test]
    fn pre_tag_semver_skip_is_loud_and_names_its_lane() {
        let message = semver_skip("no kelson/platform-v* release tag yet");
        assert!(message.contains("semver [SKIP]"), "{message}");
        assert!(message.contains("NOT a pass"), "{message}");
        assert!(message.contains(SEMVER_LANE), "{message}");
        assert!(message.contains("KSN_SEMVER_STRICT=1"), "{message}");
    }
}
