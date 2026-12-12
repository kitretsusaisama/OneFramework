//! eghil — the platform CLI (11-SPEC §34, item 29). Implemented: doctor,
//! about, check, graph/modules/route:list/event:list/capabilities,
//! make:module,
//! make:migration, migrate/migrate:status/migrate:fresh, seed, key:generate,
//! config:dump, cache:clear, up/down, job:list, queue:work/failed/retry,
//! schedule:list/run, db:inspect, shell (v1.1 B-29 interactive console).
//! S4 adds the developer platform: inspect
//! (execution/delta/authorization/n-plus-one), replay --dry-run, benchmark
//! (baseline + budget gate), upgrade report, security checks, interactive
//! prompts for scaffolds/destructive ops. Remaining commands print an
//! explicit gate-pending marker until their milestone lands.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use adapters::database::mysql::DbPool;
use clap::{Parser, Subcommand};
use eghil_config::{Environment, PlatformConfig};
use eghil_execution::{ExecutionTrace, FileTraceStore, TraceStore};

mod ai_spec;
mod attest;
mod config_optimize;
mod dev;
mod observe;
mod promotion;
mod upgrade;

#[derive(Parser)]
#[command(name = "eghil", version, about = "Eghil platform CLI", long_about = None)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Environment doctor: toolchain, config, database assets, compose file.
    Doctor {
        /// Print the capability inventory (`--json` for the machine form the
        /// upgrade contract gate consumes).
        #[arg(long)]
        capabilities: bool,
        /// Machine-readable capability inventory.
        #[arg(long)]
        json: bool,
        /// With --capabilities: diff the project's features against a
        /// release's install manifest (the attestation unit).
        #[arg(long, requires = "capabilities")]
        manifest: Option<String>,
    },
    /// D25: audit the compliance wiring the project claims — the consent
    /// capture path and the PHI read-audit trail — against the compiled
    /// graph. Read-only.
    #[command(name = "compliance:audit")]
    ComplianceAudit {
        /// Machine-readable report.
        #[arg(long)]
        json: bool,
    },
    /// Capture the diagnostics bundle: the effective configuration, the
    /// schema's version and what is behind it, the route artifact, the
    /// modules and the dead jobs - the state a support ticket needs, in one
    /// command. Best effort: it is produced even when the database is down.
    #[command(name = "diagnose")]
    Diagnose,
    /// Architecture gate G07: dependency matrix + budget analyzer.
    Check,
    /// Laravel-style environment report (docs/19 L222): framework/app
    /// version, env/debug, database/cache/queue/session drivers, flag
    /// snapshot, graph counts, dependency budget.
    About,
    /// B-27 profiling wrapper: build the target, then record it with samply
    /// (spawned out-of-process when installed; the manual flamegraph
    /// workflow is documented in docs/13-OPERATIONS.md).
    Profile {
        #[command(subcommand)]
        target: ProfileTarget,
    },
    /// Scaffold a new domain module (applications/<name>); prompts when the name is omitted.
    #[command(name = "make:module")]
    MakeModule {
        /// Module name, [a-z][a-z0-9-]* (prompts interactively when omitted).
        name: Option<String>,
        #[arg(long, default_value = "tenant")]
        plane: String,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// Create a new timestamped SQL migration file.
    #[command(name = "make:migration")]
    MakeMigration {
        /// Migration name, [a-z0-9_]+.
        name: String,
    },
    /// Generate a scaffold file inside a module (item 30).
    Make {
        /// Kind: eghil-codegen GENERATOR_KINDS — migration, seeder, factory,
        /// job, event, listener, command, query, policy, workflow, model,
        /// test, resource, request, controller + Wave 5's cast, channel,
        /// component, exception, mail, notification, observer, rule, scope,
        /// job-middleware, middleware, view.
        kind: String,
        /// Thing being generated (snake_case).
        name: String,
        /// Target module under applications/ (required except for migration).
        #[arg(long)]
        module: Option<String>,
    },
    /// Compile the platform graph from all module.toml manifests.
    Graph,
    /// List registered modules.
    Modules,
    /// Wave 8 B-24: show the packages.toml index with per-entry manifest +
    /// ABI compatibility (fail-closed exit when any entry is unusable).
    #[command(name = "pkg:list")]
    PkgList,
    /// Wave 8 B-24: validate a package manifest (module.toml) and append it
    /// to packages.toml so graph compile merges it.
    #[command(name = "pkg:add")]
    PkgAdd {
        /// Package directory containing module.toml: root-relative, and it
        /// must stay inside the workspace root (SEC-003).
        path: String,
    },
    /// Wave 8 B-25: materialize an indexed package's migrations, config and
    /// assets into the app; views register under the package namespace at
    /// boot (no copy). Idempotent: identical files are skipped, differing
    /// files are reported as conflicts and skipped unless --force.
    #[command(name = "publish")]
    Publish {
        /// Indexed package name (eghil pkg:list).
        package: String,
        /// Overwrite existing files whose content differs.
        #[arg(long)]
        force: bool,
    },
    /// List all declared routes (duplicate check is in the graph gate).
    #[command(name = "route:list")]
    RouteList {
        /// Output format: table or json.
        #[arg(long, default_value = "table")]
        format: String,
        /// Keep routes whose name contains this text (case-insensitive).
        #[arg(long)]
        name: Option<String>,
        /// Keep routes whose path contains this text (case-insensitive).
        #[arg(long)]
        path: Option<String>,
        /// Keep routes on this plane (api or web).
        #[arg(long)]
        plane: Option<String>,
    },
    /// Wave 1: resolve every route's middleware chain + bindings + validation
    /// and write storage/framework/routes.json (pinned to a manifest hash).
    /// Boot refuses to serve when the artifact goes stale.
    #[command(name = "route:cache")]
    RouteCache,
    /// Wave 1: delete storage/framework/routes.json (boot falls back to
    /// live route resolution).
    #[command(name = "route:clear")]
    RouteClear,
    /// W13 (ADR 0027): write the canonical Application Plan to
    /// storage/framework/application-plan.json. Boot refuses to serve when a
    /// present plan no longer equals the plan the graph derives.
    #[command(name = "plan:cache")]
    PlanCache,
    /// W13 (ADR 0027): delete storage/framework/application-plan.json (boot
    /// falls back to live derivation).
    #[command(name = "plan:clear")]
    PlanClear,
    /// Wave 2: precompile every template under `[views].paths` into the
    /// compiled cache (`[views].cache_dir`, default storage/framework/views).
    #[command(name = "view:cache")]
    ViewCache,
    /// Wave 2: drop every compiled view cache entry (boot recompiles on
    /// demand; a corrupt or stale entry never survives a clear).
    #[command(name = "view:clear")]
    ViewClear,
    /// Wave 5: warm every boot-pinning artifact in order (route:cache ->
    /// plan:cache -> config:cache -> view:cache), aborting on the first
    /// failure so a broken step never leaves a half-warm deploy.
    #[command(name = "optimize")]
    Optimize,
    /// Wave 5: drop all four boot-pinning artifacts (route:cache,
    /// plan:cache, config:cache, view:cache); boot falls back to live
    /// compilation.
    #[command(name = "optimize:clear")]
    OptimizeClear,
    /// List declared events.
    #[command(name = "event:list")]
    EventList,
    /// List the capability catalog.
    Capabilities,
    /// Generate the MCP tool manifest from the platform graph (item 34, L49).
    #[command(name = "mcp:tools")]
    McpTools {
        /// Output format: table or json.
        #[arg(long, default_value = "table")]
        format: String,
        /// Write the JSON manifest to this file — the served surface an app
        /// publishes (the app serves the same bytes it would print).
        #[arg(long)]
        write: Option<String>,
    },
    /// D25: author a spec from a requirement. The author proposes; the gate
    /// decides — the candidate is parsed by the real manifest parser, its
    /// rules by the real rule grammar, its fields against the declared input
    /// shape, and the module must compile into the real graph. Nothing is
    /// written unless every gate passes.
    #[command(name = "ai:spec")]
    AiSpec {
        /// The requirement, in one line.
        requirement: String,
        /// Read an external author's candidate (JSON) instead of composing
        /// one locally. It goes through the same gate.
        #[arg(long)]
        from_json: Option<String>,
        /// Directory the accepted spec lands in (default ./ai-spec).
        #[arg(long, default_value = "ai-spec")]
        out: String,
        /// Print the accepted spec instead of writing it.
        #[arg(long)]
        print: bool,
        /// Print the machine-readable report.
        #[arg(long)]
        json: bool,
    },
    /// Emit OpenAPI 3.1 from the platform graph for SDK generation (item L71).
    #[command(name = "sdk:openapi")]
    SdkOpenapi {
        /// Write the document to a file instead of stdout.
        #[arg(long)]
        output: Option<String>,
    },
    /// New application project from the project template (compiles immediately).
    New {
        /// Project name, [a-z][a-z0-9-]* (prompts interactively when omitted).
        name: Option<String>,
        #[arg(long, default_value = "tenant")]
        plane: String,
        #[arg(long, default_value = "")]
        description: String,
        /// Use the SPA-first starter template: auth-wired module + web shell (S9).
        #[arg(long)]
        with_starter: bool,
        /// Database driver recorded in eghil.toml and used by `eghil up`.
        #[arg(long, default_value = "postgres", value_parser = ["postgres", "mysql"])]
        db: String,
        /// Enable the live view transport (the stable `realtime` feature).
        #[arg(long)]
        realtime: bool,
        /// Non-healthcare scaffold: strip the consent-capture and PHI
        /// read-audit block that ships on by default.
        #[arg(long)]
        bare: bool,
        /// Create a SELF-CONTAINED project outside any cargo workspace: its
        /// own `[workspace]` table and exactly one `eghil` dependency, so it
        /// builds on a machine that has never seen this checkout. Outside a
        /// workspace this is the default layout.
        #[arg(long)]
        standalone: bool,
        /// Contributor mode: point the single `eghil` dependency at a local
        /// checkout (workspace umbrella or a fused package directory) instead
        /// of the published version.
        #[arg(long, requires = "standalone")]
        deps_root: Option<String>,
    },
    /// Smallest-unit rebuild supervisor (D21): classify changed paths, build
    /// only the owning artifact, absorb data-only changes in the running host,
    /// and restart the host only when kernel-owned source changed.
    Dev {
        /// Classify the given paths and print the plan (no watch, no build).
        #[arg(long)]
        once: bool,
        /// Paths to classify with --once (workspace-relative or absolute).
        #[arg(long = "paths", value_name = "PATH")]
        paths: Vec<String>,
        /// Machine-readable batch report.
        #[arg(long)]
        json: bool,
        /// Quiet window in milliseconds before a change batch is processed.
        #[arg(long, default_value_t = 300)]
        debounce: u64,
        /// Runtime status URL used to observe the serving generation.
        #[arg(long, default_value = "http://127.0.0.1:8180/__runtime/status")]
        status_url: String,
        /// Watch and classify without spawning the host.
        #[arg(long)]
        no_host: bool,
    },
    /// Run the local app loop: eghil-demo (+ optional worker) in one command (S7 B-08).
    Serve {
        /// Also start eghil-worker alongside eghil-demo.
        #[arg(long)]
        worker: bool,
    },
    /// Interactive platform console (v1.1 B-29): a Tinker-class REPL over the
    /// booted engine that dispatches under the principal you log in as.
    Shell,
    /// Prune aged/trashed rows for every registered prunable model (Wave 3
    /// Phase 6): boots eghil-demo in `--prune` maintenance mode and prints
    /// per-model purge counts (no server, no REPL).
    #[command(name = "model:prune")]
    ModelPrune {
        /// Rows purged per store pass (clamped to the 200-row page cap).
        #[arg(long, default_value_t = 200)]
        chunk: u32,
        /// Tenant whose rows to prune (tenant-scoped models match no rows
        /// without it).
        #[arg(long)]
        tenant: Option<String>,
    },
    /// Build runtime binaries and write the release manifest (RELEASE.md).
    Build {
        /// dev or release.
        #[arg(long, default_value = "release")]
        profile: String,
        /// D23: verify and reuse a recorded build when the source tree,
        /// toolchain, profile, package set and artifact bytes are identical;
        /// a miss prints its reason and builds normally.
        #[arg(long)]
        use_cache: bool,
        /// Shared CARGO_TARGET_DIR for cached builds (default: <root>/target,
        /// where the artifacts already live).
        #[arg(long)]
        cache_dir: Option<String>,
    },
    /// Wave 5: cargo-test wrapper — streams the harness output and prints a
    /// pass/fail summary.
    Test {
        /// Add --features pg-tests (requires the compose database:
        /// DATABASE_URL in the environment or <root>/.env).
        #[arg(long)]
        pg: bool,
    },
    /// Wave 5: execute a routes/console.toml command through the CommandBus
    /// under the operator principal (capability-checked; runs inside
    /// eghil-demo — the dep-rules matrix keeps tools from linking runtime
    /// crates, same posture as `eghil shell`/`eghil model:prune`).
    #[command(name = "call")]
    Call {
        /// Command name from routes/console.toml.
        name: String,
        /// JSON input payload (default {}).
        input: Option<String>,
        /// Operator principal (uuid); defaults to the first active principal
        /// in dev/test — staging/production refuse without it.
        #[arg(long)]
        principal: Option<String>,
        /// Tenant (uuid); defaults to the dev/test fallback tenant.
        #[arg(long)]
        tenant: Option<String>,
    },
    /// Apply pending database migrations.
    Migrate,
    /// Show migration status (applied vs pending).
    #[command(name = "migrate:status")]
    MigrateStatus,
    /// Show what `migrate` WOULD apply, and check the pending set against the
    /// expand-and-contract rule. Read-only: applies nothing, drops nothing.
    #[command(name = "migrate:plan")]
    MigratePlan,
    /// Drop and recreate the schema, then migrate (dev/test only).
    #[command(name = "migrate:fresh")]
    MigrateFresh,
    /// Wave 5: revert the last migration batch (default 1) in reverse
    /// filename order — pair migrations only; forward-only single-file
    /// migrations (database/migrations) never roll back.
    #[command(name = "migrate:rollback")]
    MigrateRollback {
        /// Number of batches to revert (default 1).
        #[arg(long, default_value_t = 1)]
        step: u32,
    },
    /// Wave 5: revert every applied pair migration in reverse order
    /// (dev/test only — the full-history revert is destructive).
    #[command(name = "migrate:reset")]
    MigrateReset,
    /// Wave 5: revert `--step` batches (default 1) and re-apply pending
    /// migrations (dev/test only — the rollback window is destructive).
    #[command(name = "migrate:refresh")]
    MigrateRefresh {
        /// Number of batches to revert before re-applying (default 1).
        #[arg(long, default_value_t = 1)]
        step: u32,
    },
    /// Wave 5: create the pair bookkeeping table (eghil_migrations) without
    /// running any migration files.
    #[command(name = "migrate:install")]
    MigrateInstall,
    /// Run seeders (idempotent; comma-separated names with --only).
    Seed {
        #[arg(long)]
        only: Option<String>,
    },
    /// Generate a new application key and store it in the config .env.
    #[command(name = "key:generate")]
    KeyGenerate,
    /// Dump the effective configuration (secrets redacted).
    #[command(name = "config:dump")]
    ConfigDump,
    /// Wave 4 Phase 5: pin the frozen effective config to
    /// storage/framework/config.json + content hash (boot hash-checks and
    /// refuses drift, identical semantics to route:cache).
    #[command(name = "config:cache")]
    ConfigCache,
    /// Wave 4 Phase 5: delete storage/framework/config.json (boot reads the
    /// live config without the drift pin).
    #[command(name = "config:clear")]
    ConfigClear,
    /// D23 profile-aware codegen: audit the project's `eghil` feature set
    /// against the framework areas its sources actually import, and rewrite
    /// the one dependency line to the minimal set (unknown features are
    /// preserved verbatim).
    #[command(name = "config:optimize")]
    ConfigOptimize {
        /// Print the plan and the rewritten manifest without writing it.
        #[arg(long)]
        dry_run: bool,
        /// Machine-readable migration report.
        #[arg(long)]
        json: bool,
    },
    /// Phase 3 §4.1: validate the current config file (schema gate), print
    /// its content hash and the drift state against the pinned
    /// config.json artifact, with timing. A running server's poller picks
    /// up a valid edit within its interval and swaps without a restart
    /// (route/flag swaps measured <50ms); this command is the operator's
    /// pre-flight + report for that path. Exits non-zero when the config
    /// is invalid.
    #[command(name = "config:reload")]
    ConfigReload,
    /// Wave 4 Phase 5: print one config section (secrets redacted).
    #[command(name = "config:show")]
    ConfigShow {
        /// Section: app, database, auth, otp, storage, limits, telemetry,
        /// views, http.
        key: String,
        /// Print JSON instead of TOML.
        #[arg(long)]
        json: bool,
    },
    /// Wave 8 B-25: materialize only the package's [config] table to
    /// config/packages/<name>.toml (the editable boot layer; publish scope
    /// restricted to config — no migrations or assets).
    #[command(name = "config:publish")]
    ConfigPublish {
        /// Indexed package name (eghil pkg:list).
        package: String,
        /// Overwrite an existing published copy whose content differs.
        #[arg(long)]
        force: bool,
    },
    /// Wave 4 Phase 5: print the environment summary (config file layering,
    /// redacted key facts, config-cache pin state).
    #[command(name = "env")]
    Env,
    /// Clear the application cache.
    #[command(name = "cache:clear")]
    CacheClear,
    /// Wave 4 Phase 5: remove exactly one cache key (routes | config |
    /// views:<template>).
    #[command(name = "cache:forget")]
    CacheForget {
        /// Cache key: routes, config, or views:<template>.
        key: String,
    },
    /// Bring the dev fabric up: Docker services, wait for the database, then
    /// migrate + seed (workspace) or write the project's dev `.env`
    /// (standalone). Also removes the maintenance file.
    Up {
        /// Print the exact steps without running anything.
        #[arg(long)]
        dry_run: bool,
        /// Do not start Docker; use a database you already run.
        #[arg(long)]
        no_docker: bool,
    },
    /// Maintenance mode: serve 503 until "eghil up".
    Down {
        /// Retry-After seconds announced to clients.
        #[arg(long)]
        retry: Option<u64>,
        /// Bypass secret (header or query).
        #[arg(long)]
        secret: Option<String>,
    },
    /// List jobs (optionally filtered by status).
    #[command(name = "job:list")]
    JobList {
        /// pending | running | succeeded | failed | dead.
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Process jobs via the eghil-worker binary.
    #[command(name = "queue:work")]
    QueueWork {
        #[arg(long)]
        once: bool,
    },
    /// List dead jobs awaiting manual retry.
    #[command(name = "queue:failed")]
    QueueFailed,
    /// Requeue a dead/failed job.
    #[command(name = "queue:retry")]
    QueueRetry {
        /// Job id (uuid).
        id: String,
    },
    /// Wave 5: purge every pending job (dev/test only — queued work is lost).
    #[command(name = "queue:clear")]
    QueueClear,
    /// Wave 5: delete every dead job (their forensic rows are gone after).
    #[command(name = "queue:flush")]
    QueueFlush,
    /// Wave 5: delete one dead job.
    #[command(name = "queue:forget")]
    QueueForget {
        /// Dead job id (uuid).
        id: String,
    },
    /// Wave 5: queue depth + oldest pending age snapshot (alerting).
    #[command(name = "queue:monitor")]
    QueueMonitor,
    /// Wave 5: prune dead jobs that ended before --hours (default 168 = 7 days).
    #[command(name = "queue:prune-failed")]
    QueuePruneFailed {
        /// Age cutoff in hours (jobs ended before now - hours are deleted).
        #[arg(long, default_value_t = 168)]
        hours: u64,
    },
    /// Wave 5: prune terminal batch records older than --hours (default 72).
    /// The batch ledger is not persisted yet — reports an honest empty run.
    #[command(name = "queue:prune-batches")]
    QueuePruneBatches {
        /// Age cutoff in hours (default 72).
        #[arg(long, default_value_t = 72)]
        hours: u64,
    },
    /// Wave 5: write the restart signal file running workers honor
    /// (cooperative stop between jobs; supervisors then respawn them).
    #[command(name = "queue:restart")]
    QueueRestart,
    /// Wave 5: supervise a eghil-worker child and auto-restart it on exit
    /// (with crash-loop backoff); Ctrl-C stops the supervisor.
    #[command(name = "queue:listen")]
    QueueListen,
    /// Wave 5: requeue every failed member of a batch. The batch ledger is
    /// not persisted yet — fails closed with the per-job alternative.
    #[command(name = "queue:retry-batch")]
    QueueRetryBatch {
        /// Batch id (uuid).
        id: String,
    },
    /// List registered schedules.
    #[command(name = "schedule:list")]
    ScheduleList,
    /// Run due schedules once.
    #[command(name = "schedule:run")]
    ScheduleRun,
    /// Wave 5: scheduler daemon — tick every 60s and run due items (each due
    /// schedule fires as a durable job; last-fired state persists to
    /// storage/framework/schedule-state.json so restarts do not re-fire).
    #[command(name = "schedule:work")]
    ScheduleWork {
        /// Seconds between ticks (spec default 60).
        #[arg(long, default_value_t = 60)]
        every: u64,
    },
    /// Wave 5: dry-run — print what would fire now without executing.
    #[command(name = "schedule:test")]
    ScheduleTest,
    /// Database inventory: tables + row counts.
    #[command(name = "db:inspect")]
    DbInspect,
    /// Wave 5: server metadata (driver, server version, database) plus the
    /// db:inspect table inventory with row counts.
    #[command(name = "db:show")]
    DbShow,
    /// Wave 5: write a normalized DDL snapshot of the migrated schema to
    /// database/schema.sql (review artifact — never executed by migrate).
    #[command(name = "db:schema:dump")]
    DbSchemaDump,
    /// Wave 5: create the public/storage symlink to the local disk root
    /// (storage/local). Refuses to overwrite; --force replaces an existing
    /// link or file (a real directory is never deleted automatically).
    #[command(name = "storage:link")]
    StorageLink {
        /// Replace an existing link/file at public/storage.
        #[arg(long)]
        force: bool,
    },
    /// Inspect recorded executions: what = execution|delta|authorization|n-plus-one.
    Inspect {
        /// execution | delta | authorization | n-plus-one.
        what: String,
        /// Execution id (uuid); omit for the recent list / n-plus-one scan.
        id: Option<String>,
        /// How many recent traces to list/scan.
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Repeat-count threshold for N+1 detection.
        #[arg(long, default_value_t = 3)]
        threshold: usize,
    },
    /// Replay a recorded execution (Original vs Replay comparison).
    Replay {
        /// Execution id (uuid) from `eghil inspect execution`.
        id: String,
        /// Show what would be replayed without executing anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Framework benchmark vs baseline (G15); rejects regressions beyond budget.
    Benchmark {
        /// Persist the current numbers as the new baseline.
        #[arg(long)]
        save_baseline: bool,
        /// Allowed regression per phase, in percent.
        #[arg(long, default_value_t = 10.0)]
        budget: f64,
        /// Timed iterations per phase.
        #[arg(long, default_value_t = 300)]
        iterations: usize,
    },
    /// Upgrade the project's single `eghil` dependency: plan (default),
    /// `--dry-run` (write the plan), `--apply` (backup -> rewrite -> codemods
    /// -> contract gate -> report), `--watch` (CI gate), or `--live` (the same
    /// pipeline, then the existing promote machinery). In the framework
    /// checkout itself it prints the legacy release report.
    Upgrade {
        /// Write eghil-upgrade-plan.json and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Apply the plan transactionally.
        #[arg(long)]
        apply: bool,
        /// Target framework version (default: the version this CLI ships).
        #[arg(long)]
        to: Option<String>,
        /// Point the eghil dependency at a fused package or a checkout.
        #[arg(long)]
        deps_root: Option<String>,
        /// Exit non-zero when the project is behind the target (CI drift gate).
        #[arg(long)]
        watch: bool,
        /// Apply, then promote the release through the existing pipeline.
        #[arg(long)]
        live: bool,
        /// Permit a MAJOR jump; docs/API-STABILITY.md must name the target.
        #[arg(long)]
        allow_breaking: bool,
        /// Print the plan/report as one JSON object.
        #[arg(long)]
        json: bool,
        /// Downgrade post-apply verification to contract-inventory only.
        #[arg(long)]
        no_verify: bool,
        /// Promotion plan for --live (default storage/framework/promotion.json).
        #[arg(long)]
        promotion_plan: Option<String>,
    },
    /// D100: apply the registry's codemods without moving the version pin.
    /// The plan (default) and `--apply` share `eghil upgrade`'s engine —
    /// same registry, same backup, same contract gate, same report.
    Fix {
        /// Write eghil-upgrade-plan.json and change nothing (the default).
        #[arg(long)]
        plan: bool,
        /// Apply the pending codemods transactionally.
        #[arg(long)]
        apply: bool,
        /// Target framework version the codemods are planned against
        /// (default: the version this CLI ships).
        #[arg(long)]
        to: Option<String>,
        /// Point the eghil dependency at a fused package or a checkout.
        #[arg(long)]
        deps_root: Option<String>,
        /// Print the plan/report as one JSON object.
        #[arg(long)]
        json: bool,
        /// Downgrade post-apply verification to contract-inventory only.
        #[arg(long)]
        no_verify: bool,
    },
    /// Security checks: secrets hygiene, dependency policy, trace locality (L74).
    Security,
    /// Show the current release manifest (written by `eghil build`).
    Release {
        /// Re-hash every listed artifact and compare it with the recorded digest.
        #[arg(long)]
        verify: bool,
        /// Verify a published release's evidence chain instead of the local
        /// build manifest: the install manifest, the SBOM it names, every
        /// archive, the capability notes they carry and the provenance
        /// statement that ties them together. Read-only.
        #[arg(long)]
        dist: Option<String>,
        /// With --dist: refuse a release that ships no provenance statement.
        #[arg(long, requires = "dist")]
        require_provenance: bool,
        /// With --dist: verify the provenance statement's detached signature
        /// against this trust root (`trust/release-signing.toml` format,
        /// ADR 0034). Defaults to `<root>/trust/release-signing.toml` when
        /// that file exists; with no trust root the signature is reported as
        /// unchecked.
        #[arg(long, requires = "dist")]
        trust: Option<String>,
    },
    /// D18: check whether a newer Eghil release exists (read-only; installing
    /// is the attested installer's job, never a silent self-replace).
    #[command(name = "self-update")]
    SelfUpdate {
        /// Perform the check. Required: there is no `--apply` in this release.
        #[arg(long)]
        check: bool,
        /// Manifest file, full manifest URL, or release base URL. Defaults to
        /// EGHIL_RELEASE_BASE, then the newest GitHub Release.
        #[arg(long)]
        manifest: Option<String>,
        /// Print one JSON object for automation.
        #[arg(long)]
        json: bool,
    },
    /// D20e: update-channel advisory for the project pin. `--check` reads the
    /// release manifest (stable lockstep by default; `--channel edge` is an
    /// explicit opt-in preview). Read-only: it never changes a pin.
    Update {
        /// Read the release manifest and compare it with the project pin.
        #[arg(long)]
        check: bool,
        /// stable (default) | edge (preview).
        #[arg(long, default_value = "stable")]
        channel: String,
        /// Manifest file, full manifest URL, or release base URL.
        #[arg(long)]
        manifest: Option<String>,
        /// Print one JSON object for automation.
        #[arg(long)]
        json: bool,
    },
    /// List registered platform flags and their rollout state.
    #[command(name = "flag:list")]
    FlagList,
    /// Set a flag stage: disabled|internal|1%|10%|50%|100% (optionally per tenant).
    #[command(name = "flag:set")]
    FlagSet {
        name: String,
        stage: String,
        /// Restrict the stage to one tenant id (uuid).
        #[arg(long)]
        tenant: Option<String>,
    },
    /// Sentinel telemetry: status, logs, errors, traces, incidents, audit chain, cost (S5).
    Observe {
        #[command(subcommand)]
        what: observe::ObserveCmd,
    },
    /// §7.2 (Phase 4): promote a release through the four-stage pipeline —
    /// deploy (module pins) -> migrate (pairs) -> activate (config) ->
    /// canary — checkpointing first and restoring every dimension
    /// automatically if any health gate fails (KEEL-004).
    #[command(name = "promote")]
    Promote {
        /// Promotion plan carrying the release id and its five-dimension
        /// target (default storage/framework/promotion.json).
        #[arg(long)]
        plan: Option<String>,
        /// Print the plan and the stages that would run; change nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// §7.1 (Phase 4): restore all five dimensions to the checkpoint saved
    /// by `eghil promote`.
    #[command(name = "rollback")]
    Rollback {
        /// Checkpoint to restore (default storage/framework/promotion.checkpoint.json).
        #[arg(long)]
        checkpoint: Option<String>,
        /// Show the checkpoint without restoring anything.
        #[arg(long)]
        dry_run: bool,
    },
}

/// B-27 `eghil profile` targets: the two long-running runtimes.
#[derive(Subcommand)]
enum ProfileTarget {
    /// Record eghil-demo (the HTTP edge) under samply.
    Api,
    /// Record eghil-worker (queue consumer) under samply.
    Worker,
}

impl ProfileTarget {
    /// Cargo package selector for `cargo build -p`.
    fn package(&self) -> &'static str {
        match self {
            ProfileTarget::Api => "eghil-host-demo",
            ProfileTarget::Worker => "eghil-host-worker",
        }
    }

    /// Built binary name under `target/debug`. Differs from the package since
    /// the W8 rename: the package moved, the shipped binary name did not.
    fn binary(&self) -> &'static str {
        match self {
            ProfileTarget::Api => "eghil-demo",
            ProfileTarget::Worker => "eghil-worker",
        }
    }
}

fn workspace_root() -> anyhow::Result<PathBuf> {
    let mut dir = std::env::current_dir()?;
    loop {
        let cand = dir.join("Cargo.toml");
        if cand.exists() {
            let raw = std::fs::read_to_string(&cand)?;
            if raw.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            anyhow::bail!(
                "no workspace Cargo.toml found above {}",
                std::env::current_dir()?.display()
            );
        }
    }
}

fn config_path(root: &Path) -> PathBuf {
    match std::env::var("EGHIL_CONFIG") {
        Ok(path) => PathBuf::from(path),
        Err(_) => root.join("config/dev.toml"),
    }
}

fn load_config(root: &Path) -> anyhow::Result<PlatformConfig> {
    let path = config_path(root);
    PlatformConfig::load(Some(&path)).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Run a future on a multi-threaded runtime. Multi-threaded is required (not
/// just preferred): the durable store ports bridge sync calls via
/// `block_in_place`, which panics on single-threaded runtimes, and pooled
/// connections must stay on the runtime that created them.
fn rt<F: std::future::Future<Output = anyhow::Result<ExitCode>>>(
    future: F,
) -> anyhow::Result<ExitCode> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime builds")
        .block_on(future)
}

/// Wave 9 B-31: driver-selected pool — `[database].driver` picks the
/// Postgres or MySQL probe. Every database command dispatches on the
/// selected driver (Phase C lifted the pairs family, Phase E lifted
/// `db:schema:dump`, Phase F lifted promotion — `eghil promote`/
/// `eghil rollback` wire their events/migration/probe ports on this same
/// enum); no command in this console is pg-only anymore.
async fn db_pool(root: &Path) -> anyhow::Result<DbPool> {
    let cfg = load_config(root)?;
    let db = cfg.database.as_ref().ok_or_else(|| {
        anyhow::anyhow!("no database configured in {}", config_path(root).display())
    })?;
    match cfg.database_driver() {
        eghil_config::DatabaseDriver::Postgres => {
            adapters::database::postgres::create_pool(&db.url, db.max_connections)
                .await
                .map(DbPool::Postgres)
                .map_err(|e| anyhow::anyhow!("{e}"))
        }
        eghil_config::DatabaseDriver::MySql => {
            adapters::database::mysql::create_pool(&db.url, db.max_connections)
                .await
                .map(DbPool::MySql)
                .map_err(|e| anyhow::anyhow!("{e}"))
        }
    }
}

/// Wave 9 B-31: driver-selected queue-admin store — every `queue:*` command
/// builds its handle here, so both drivers expose one admin surface.
fn job_store_admin(pool: &DbPool) -> Arc<dyn eghil_jobs::JobStoreAdmin> {
    match pool {
        DbPool::Postgres(p) => Arc::new(adapters::database::postgres::PgJobStore::new(p.clone())),
        DbPool::MySql(p) => Arc::new(adapters::database::mysql::MySqlJobStore::new(p.clone())),
    }
}

/// Wave 9 B-31: driver-selected job store for the enqueue paths
/// (`schedule:work` ticks through `&dyn JobStore`).
fn job_store(pool: &DbPool) -> Arc<dyn eghil_jobs::JobStore> {
    match pool {
        DbPool::Postgres(p) => Arc::new(adapters::database::postgres::PgJobStore::new(p.clone())),
        DbPool::MySql(p) => Arc::new(adapters::database::mysql::MySqlJobStore::new(p.clone())),
    }
}

/// Wave 9 B-31: driver-selected batch ledger (`queue:prune-batches`,
/// `queue:retry-batch`).
fn batch_ledger(pool: &DbPool) -> Arc<dyn eghil_jobs::BatchLedger> {
    match pool {
        DbPool::Postgres(p) => {
            Arc::new(adapters::database::postgres::PgBatchLedger::new(p.clone()))
        }
        DbPool::MySql(p) => Arc::new(adapters::database::mysql::MySqlBatchLedger::new(p.clone())),
    }
}

/// `SELECT version()` on whichever driver the pool selected (both servers
/// expose it; the statement itself is dialect-neutral).
async fn server_version(pool: &DbPool) -> anyhow::Result<String> {
    match pool {
        DbPool::Postgres(p) => sqlx::query_scalar("SELECT version()")
            .fetch_one(p)
            .await
            .map_err(|e| anyhow::anyhow!("server version: {e}")),
        DbPool::MySql(p) => sqlx::query_scalar("SELECT version()")
            .fetch_one(p)
            .await
            .map_err(|e| anyhow::anyhow!("server version: {e}")),
    }
}

/// Current database name — `current_database()` on Postgres, `DATABASE()`
/// on MySQL (B-31 dialect twin).
async fn current_database(pool: &DbPool) -> anyhow::Result<String> {
    match pool {
        DbPool::Postgres(p) => sqlx::query_scalar("SELECT current_database()")
            .fetch_one(p)
            .await
            .map_err(|e| anyhow::anyhow!("current database: {e}")),
        DbPool::MySql(p) => sqlx::query_scalar("SELECT DATABASE()")
            .fetch_one(p)
            .await
            .map_err(|e| anyhow::anyhow!("current database: {e}")),
    }
}

fn main() -> ExitCode {
    // The derived parser for the whole command surface, plus the dispatch
    // frame, needs more than the 1 MiB Windows reserves for a main thread in
    // debug builds; clap's `CommandFactory::command()` overflows before the
    // first subcommand is even read. Every serious Rust CLI (rustc included)
    // runs its body on an explicitly sized thread for exactly this reason.
    match std::thread::Builder::new()
        .name("eghil-cli".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(run)
    {
        Ok(handle) => handle.join().unwrap_or(ExitCode::FAILURE),
        Err(_) => run(),
    }
}

fn run() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.cmd {
        Cmd::Doctor {
            capabilities,
            json,
            manifest,
        } => doctor_cmd(capabilities, json, manifest.as_deref()),
        Cmd::ComplianceAudit { json } => compliance_audit_cmd(json),
        Cmd::Check => check(),
        Cmd::About => rt(about()),
        Cmd::Profile { target } => profile(target),
        Cmd::MakeModule {
            name,
            plane,
            description,
        } => make_module_cmd(name, &plane, &description),
        Cmd::MakeMigration { name } => make_migration(&name),
        Cmd::Graph => graph_report(),
        Cmd::Modules => modules_list(),
        Cmd::PkgList => pkg_list(),
        Cmd::PkgAdd { path } => pkg_add(&path),
        Cmd::Publish { package, force } => publish_cmd(&package, force),
        Cmd::RouteList {
            format,
            name,
            path,
            plane,
        } => route_list(&format, name.as_deref(), path.as_deref(), plane.as_deref()),
        Cmd::ViewCache => view_cache(),
        Cmd::ViewClear => view_clear(),
        Cmd::Optimize => optimize(),
        Cmd::OptimizeClear => optimize_clear(),
        Cmd::RouteCache => route_cache(),
        Cmd::RouteClear => route_clear(),
        Cmd::PlanCache => plan_cache(),
        Cmd::PlanClear => plan_clear(),
        Cmd::EventList => event_list(),
        Cmd::Capabilities => capabilities_list(),
        Cmd::McpTools { format, write } => mcp_tools(&format, write.as_deref()),
        Cmd::AiSpec {
            requirement,
            from_json,
            out,
            print,
            json,
        } => ai_spec::run(&requirement, from_json.as_deref(), Some(&out), print, json),
        Cmd::SdkOpenapi { output } => sdk_openapi(output),
        Cmd::Diagnose => rt(diagnose()),
        Cmd::Migrate => rt(migrate()),
        Cmd::MigrateStatus => rt(migrate_status()),
        Cmd::MigratePlan => rt(migrate_plan()),
        Cmd::MigrateFresh => rt(migrate_fresh()),
        Cmd::MigrateRollback { step } => rt(migrate_rollback(step)),
        Cmd::MigrateReset => rt(migrate_reset()),
        Cmd::MigrateRefresh { step } => rt(migrate_refresh(step)),
        Cmd::MigrateInstall => rt(migrate_install()),
        Cmd::Seed { only } => rt(seed(only)),
        Cmd::KeyGenerate => key_generate(),
        Cmd::ConfigDump => config_dump(),
        Cmd::CacheClear => cache_clear(),
        Cmd::ConfigCache => config_cache(),
        Cmd::ConfigClear => config_clear(),
        Cmd::ConfigOptimize { dry_run, json } => config_optimize::run(dry_run, json),
        Cmd::ConfigReload => config_reload(),
        Cmd::ConfigShow { key, json } => config_show(&key, json),
        Cmd::ConfigPublish { package, force } => config_publish_cmd(&package, force),
        Cmd::Env => env_summary(),
        Cmd::CacheForget { key } => cache_forget(&key),
        Cmd::Up { dry_run, no_docker } => rt(up(dry_run, no_docker)),
        Cmd::Down { retry, secret } => down(retry, secret),
        Cmd::JobList { status, limit } => rt(job_list(status, limit)),
        Cmd::QueueWork { once } => queue_work(once),
        Cmd::QueueFailed => rt(queue_failed()),
        Cmd::QueueRetry { id } => rt(queue_retry(&id)),
        Cmd::QueueClear => rt(queue_clear()),
        Cmd::QueueFlush => rt(queue_flush()),
        Cmd::QueueForget { id } => rt(queue_forget(&id)),
        Cmd::QueueMonitor => rt(queue_monitor()),
        Cmd::QueuePruneFailed { hours } => rt(queue_prune_failed(hours)),
        Cmd::QueuePruneBatches { hours } => rt(queue_prune_batches(hours)),
        Cmd::QueueRestart => queue_restart(),
        Cmd::QueueListen => queue_listen(),
        Cmd::QueueRetryBatch { id } => rt(queue_retry_batch(&id)),
        Cmd::ScheduleList => schedule_info("schedule:list"),
        Cmd::ScheduleRun => schedule_info("schedule:run"),
        Cmd::ScheduleWork { every } => schedule_work(every),
        Cmd::ScheduleTest => schedule_test(),
        Cmd::DbInspect => rt(db_inspect()),
        Cmd::DbShow => rt(db_show()),
        Cmd::DbSchemaDump => rt(db_schema_dump()),
        Cmd::StorageLink { force } => storage_link(force),
        Cmd::Test { pg } => run_tests(pg),
        Cmd::Call {
            name,
            input,
            principal,
            tenant,
        } => call_command(
            &name,
            input.as_deref(),
            principal.as_deref(),
            tenant.as_deref(),
        ),
        Cmd::New {
            name,
            plane,
            description,
            with_starter,
            db,
            realtime,
            bare,
            standalone,
            deps_root,
        } => new_project_cmd(
            name,
            NewProjectOptions {
                plane: &plane,
                description: &description,
                with_starter,
                db: &db,
                realtime,
                bare,
                standalone,
                deps_root: deps_root.as_deref(),
            },
        ),
        Cmd::Make { kind, name, module } => make_kind(&kind, &name, module),
        Cmd::Build {
            profile,
            use_cache,
            cache_dir,
        } => build(&profile, use_cache, cache_dir.as_deref()),
        Cmd::Dev {
            once,
            paths,
            json,
            debounce,
            status_url,
            no_host,
        } => dev::dev_cmd(dev::DevOptions {
            once,
            paths,
            json,
            debounce_ms: debounce,
            status_url,
            no_host,
        }),
        Cmd::Serve { worker } => serve(worker),
        Cmd::Shell => shell_console(),
        Cmd::ModelPrune { chunk, tenant } => model_prune(chunk, tenant),
        Cmd::Release {
            verify,
            dist,
            require_provenance,
            trust,
        } => release_manifest(
            verify,
            dist.as_deref(),
            require_provenance,
            trust.as_deref(),
        ),
        Cmd::SelfUpdate {
            check,
            manifest,
            json,
        } => self_update(check, manifest.as_deref(), json),
        Cmd::Update {
            check,
            channel,
            manifest,
            json,
        } => update_cmd(check, &channel, manifest.as_deref(), json),
        Cmd::FlagList => flag_list(),
        Cmd::FlagSet {
            name,
            stage,
            tenant,
        } => flag_set(&name, &stage, tenant),
        Cmd::Inspect {
            what,
            id,
            limit,
            threshold,
        } => inspect(&what, id.as_deref(), limit, threshold),
        Cmd::Replay { id, dry_run } => replay(&id, dry_run),
        Cmd::Benchmark {
            save_baseline,
            budget,
            iterations,
        } => benchmark(save_baseline, budget, iterations),
        Cmd::Upgrade {
            dry_run,
            apply,
            to,
            deps_root,
            watch,
            live,
            allow_breaking,
            json,
            no_verify,
            promotion_plan,
        } => upgrade_cmd(UpgradeCli {
            dry_run,
            apply,
            to,
            deps_root,
            watch,
            live,
            allow_breaking,
            json,
            no_verify,
            promotion_plan,
        }),
        Cmd::Fix {
            plan,
            apply,
            to,
            deps_root,
            json,
            no_verify,
        } => fix_cmd(FixCli {
            plan,
            apply,
            to,
            deps_root,
            json,
            no_verify,
        }),
        Cmd::Security => security_check(),
        Cmd::Observe { what } => observe::dispatch(what),
        Cmd::Promote { plan, dry_run } => rt(promote(plan, dry_run)),
        Cmd::Rollback {
            checkpoint,
            dry_run,
        } => rt(rollback(checkpoint, dry_run)),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

// ------------------------------------------------------------- infra checks

fn tool_version(bin: &str, arg: &str) -> String {
    std::process::Command::new(bin)
        .arg(arg)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "NOT FOUND".into())
}

fn line(ok: bool, label: &str, detail: &str) -> bool {
    println!("  {} {label}: {detail}", if ok { "[ok]" } else { "[!!]" });
    ok
}

/// Advisory checks report a missing *optional* dev convenience without failing
/// the run. `docker compose` is documented as optional (`01-GETTING-STARTED`
/// Prerequisites), and a workspace may legitimately carry no pinned toolchain -
/// ADR 0014 §5 leaves the MSRV floor to the convergence port. Folding both into
/// `all_ok` made `doctor` unable to exit 0 on a fresh clone, contradicting the
/// documented "doctor and check must be clean" gate. A required check that
/// cannot pass is not a gate, it is noise.
fn advisory(ok: bool, label: &str, detail: &str) -> bool {
    println!("  {} {label}: {detail}", if ok { "[ok]" } else { "[--]" });
    ok
}

fn doctor() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    println!("eghil doctor — workspace {}", root.display());
    let mut all_ok = true;
    let mut advisory_notes: Vec<&str> = Vec::new();

    let rustc = tool_version("rustc", "--version");
    all_ok &= line(rustc != "NOT FOUND", "rustc", &rustc);
    let cargo = tool_version("cargo", "--version");
    all_ok &= line(cargo != "NOT FOUND", "cargo", &cargo);

    let toolchain = root.join("rust-toolchain.toml");
    if !advisory(
        toolchain.exists(),
        "rust-toolchain.toml",
        &toolchain.display().to_string(),
    ) {
        advisory_notes.push("no pinned toolchain");
    }

    let cfg = root.join("config/dev.toml");
    let cfg_ok = cfg.exists()
        && std::fs::read_to_string(&cfg)
            .ok()
            .and_then(|s| s.parse::<toml::Value>().ok())
            .is_some();
    all_ok &= line(cfg_ok, "config/dev.toml", "present + parses");

    let compose = root.join("docker-compose.yml");
    if !advisory(
        compose.exists(),
        "docker-compose.yml",
        "postgres + minio for local dev",
    ) {
        advisory_notes
            .push("no docker-compose.yml (`docker compose up -d` for postgres-backed dev)");
    }

    let migrations = root.join("database/migrations");
    let count = std::fs::read_dir(&migrations)
        .map(|d| d.count())
        .unwrap_or(0);
    all_ok &= line(
        count > 0,
        "migrations",
        &format!("{count} file(s) in database/migrations"),
    );

    let roles = root.join("database/roles.sql");
    all_ok &= line(
        roles.exists(),
        "roles.sql",
        "role separation (owner != runtime)",
    );

    let members = std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|s| eghil_analyzer::parse_members(&s).ok())
        .unwrap_or_default();
    all_ok &= line(
        !members.is_empty(),
        "workspace members",
        &format!("{}", members.len()),
    );

    if !advisory_notes.is_empty() {
        println!();
        println!("  advisory (not failing): {}", advisory_notes.join("; "));
    }
    if !all_ok {
        return Ok(ExitCode::FAILURE);
    }
    println!("doctor complete.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 4 Phase 8 (docs/19 L222): `eghil about` — the Laravel-style report.
/// Config + flag registry/store + compiled graph + the workspace dependency
/// table, all read-only. The database server version is a best-effort
/// `SELECT version()`: an absent or unreachable database degrades to a note,
/// never a failure.
async fn about() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let db_version = db_server_version(&root).await;
    print!("{}", about_report(&root, db_version.as_deref())?);
    Ok(ExitCode::SUCCESS)
}

/// Build the `eghil about` report for an explicit workspace root.
/// `db_version` is the best-effort server-version ping (None = no database
/// configured or unreachable); the golden-fields test drives this directly.
fn about_report(root: &Path, db_version: Option<&str>) -> anyhow::Result<String> {
    let cfg = load_config(root)?;
    let mut out = String::from("eghil about\n\n");
    out.push_str(&format!(
        "  Framework           {}\n",
        env!("CARGO_PKG_VERSION")
    ));
    out.push_str(&format!("  Application         {}\n", cfg.app.name));
    out.push_str(&format!(
        "  Application version {}\n",
        workspace_version(root)
    ));
    out.push_str(&format!("  Environment         {}\n", cfg.app.env.as_str()));
    out.push_str(&format!("  Debug               {}\n", cfg.app.debug));

    match cfg.database.as_ref().filter(|db| !db.url.is_empty()) {
        None => out.push_str("  Database            none (no database configured)\n"),
        Some(db) => {
            let driver = db_url_scheme(&db.url);
            match db_version {
                Some(version) => {
                    out.push_str(&format!("  Database            {driver} - {version}\n"))
                }
                None => out.push_str(&format!(
                    "  Database            {driver} - server version unreachable\n"
                )),
            }
        }
    }

    // Driver selection mirrors the runtime: REDIS_URL present + reachable
    // picks redis for the cache port (eghil-demo run) and the job store
    // (eghil-worker, which falls back to the database queue, then memory).
    let has_db = cfg.database.as_ref().is_some_and(|db| !db.url.is_empty());
    let redis = std::env::var("REDIS_URL").is_ok();
    out.push_str(&format!(
        "  Cache driver        {}\n",
        if redis { "redis" } else { "memory" }
    ));
    out.push_str(&format!(
        "  Queue driver        {}\n",
        if redis {
            "redis"
        } else if has_db {
            "database"
        } else {
            "memory"
        }
    ));

    // Flag snapshot through the same registry/store/evaluation path boot
    // uses; sessions are on exactly when the `app.sessions` flag evaluates.
    let (registered, enabled) = flag_snapshot(root, cfg.app.env.as_str())?;
    out.push_str(&format!(
        "  Session driver      {}\n",
        if enabled.contains("app.sessions") {
            "cookie"
        } else {
            "disabled"
        }
    ));
    out.push_str(&format!(
        "  Flags               {registered} registered, {} enabled\n",
        enabled.len()
    ));

    // Compiled graph counts; a broken graph still reports — `eghil check`
    // carries the violations.
    let compiled = discover_manifests(root).and_then(|manifests| {
        eghil_registry::PlatformGraph::compile(manifests)
            .map_err(|v| anyhow::anyhow!("{} violation(s)", v.len()))
    });
    match compiled {
        Ok(graph) => {
            let routes: usize = graph.modules.iter().map(|m| m.routes.len()).sum();
            out.push_str(&format!(
                "  Graph               {} modules, {routes} routes, {} operations\n",
                graph.modules.len(),
                graph.operations.len()
            ));
        }
        Err(e) => out.push_str(&format!("  Graph               unavailable ({e})\n")),
    }

    match external_deps(root) {
        Some((external, _, _)) => {
            // MVA-009: the budget is the analyzer's single source of truth
            // (`cargo xtask dep-rules` enforces the same constant) — the
            // report and the gate can no longer drift apart.
            let cap = eghil_analyzer::external_cap(root);
            let state = if external > cap {
                "OVER BUDGET"
            } else {
                "within budget"
            };
            out.push_str(&format!(
                "  Dependencies        {external}/{cap} direct external ({state})\n"
            ));
        }
        None => out.push_str("  Dependencies        (workspace Cargo.toml unreadable)\n"),
    }
    let (support, policy) = upgrade::compatibility_lines(env!("CARGO_PKG_VERSION"));
    out.push_str(&format!("  Compatibility       {support}\n"));
    out.push_str(&format!("  Upgrade policy      {policy}\n"));
    Ok(out)
}

/// Best-effort database server version for `about`: configured and
/// reachable -> the `SELECT version()` string; anything else -> None (the
/// report degrades, it never fails on an absent or unreachable database).
async fn db_server_version(root: &Path) -> Option<String> {
    let cfg = load_config(root).ok()?;
    let db = cfg.database.as_ref()?;
    if db.url.is_empty() {
        return None;
    }
    let pool = db_pool(root).await.ok()?;
    server_version(&pool).await.ok()
}

/// `[workspace.package] version` from the root Cargo.toml (the application
/// version), falling back to the framework's own version.
fn workspace_version(root: &Path) -> String {
    std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|raw| raw.parse::<toml::Value>().ok())
        .and_then(|v| {
            v.get("workspace")?
                .get("package")?
                .get("version")?
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

/// URL scheme of a database DSN (`postgres://...` -> `postgres`); an opaque
/// URL without a scheme reports `unknown`.
fn db_url_scheme(url: &str) -> &str {
    url.split_once("://")
        .map(|(scheme, _)| scheme)
        .unwrap_or("unknown")
}

/// Flag facts for `about`: (registered definitions, enabled set), resolved
/// through the same registry/store/evaluation path boot uses. The actor is
/// the fixed nil principal so percentage stages never reshuffle the report.
fn flag_snapshot(
    root: &Path,
    environment: &str,
) -> anyhow::Result<(usize, std::collections::BTreeSet<String>)> {
    let registry = Arc::new(eghil_feature_flags::platform_registry());
    let registered = registry.definitions().len();
    let store: Arc<dyn eghil_feature_flags::FlagStore> = Arc::new(
        eghil_feature_flags::FileFlagStore::new(eghil_feature_flags::default_flags_path(root)),
    );
    let capabilities = std::collections::BTreeSet::new();
    let input = eghil_feature_flags::FlagInput {
        environment,
        tenant: None,
        region: None,
        capabilities: &capabilities,
        actor: eghil_foundation::PrincipalId::from_uuid(uuid::Uuid::nil()),
        internal_actor: true,
    };
    let service = eghil_feature_flags::FlagService::new(registry, store);
    let snapshot = service
        .snapshot(&input)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok((registered, snapshot.flags))
}

fn check() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    println!("eghil check — architecture gate G07");
    let raw = std::fs::read_to_string(root.join("Cargo.toml"))?;
    // G07 ranks the edges BETWEEN workspace members. A standalone project
    // declares no members: its whole dependency graph is the one `eghil`
    // facade, so there is no intra-workspace edge to rank. Skipping the matrix
    // there is honest; refusing it would report the adopter's own layout as a
    // violation. A root manifest that does not parse stays a refusal, and every
    // other gate below runs either way.
    let matrix = match eghil_analyzer::parse_members(&raw) {
        Ok(members) => Some((members, eghil_analyzer::analyze_workspace(&root))),
        Err(e) if e == "no [workspace].members array" => {
            println!(
                "  [skip] no [workspace].members: this project's graph is the eghil facade \
                 alone, so the member matrix has nothing to rank"
            );
            None
        }
        Err(e) => return Err(anyhow::anyhow!("{e}")),
    };
    let mut failures = 0usize;
    if let Some((members, violations)) = matrix {
        for v in &violations {
            println!("  [!!] {} ({}): {}", v.code, v.member, v.message);
        }
        if violations.is_empty() {
            println!(
                "  [ok] dependency matrix + budgets clean ({} members)",
                members.len()
            );
        }
        failures += violations.len();
    }

    // Wave 1 graph gates: the platform graph must compile and the middleware
    // catalog must resolve every route's chain (GRAPH-MW-UNKNOWN;
    // collect-all, fail-closed). The companion GRAPH-BINDING-RESOLVER gate
    // needs the live route.bindings registry (modules register resolvers
    // during boot), so it runs at eghil-demo boot, not here.
    match discover_manifests(&root) {
        Ok(manifests) => match eghil_registry::PlatformGraph::compile(manifests) {
            Ok(graph) => match eghil_registry::MiddlewareCatalog::load(&root) {
                Ok(catalog) => {
                    let mw = eghil_registry::middleware_violations(&graph, &catalog);
                    for v in &mw {
                        println!("  [!!] {}: {}", v.code, v.message);
                    }
                    if mw.is_empty() {
                        println!("  [ok] graph compiles; middleware catalog resolves every route");
                    } else {
                        failures += mw.len();
                    }
                }
                Err(e) => {
                    println!("  [!!] GRAPH-MW-UNKNOWN: middleware.toml rejected: {e}");
                    failures += 1;
                }
            },
            Err(graph_violations) => {
                for v in &graph_violations {
                    println!("  [!!] {}: {}", v.code, v.message);
                }
                failures += graph_violations.len();
            }
        },
        Err(e) => {
            println!("  [!!] GRAPH-MANIFEST: {e:#}");
            failures += 1;
        }
    }

    // Wave M1: the module pins are part of what `eghil check` reviews. A
    // workspace whose pins disagree with the installed index would refuse to
    // boot, so CI should be able to see it here rather than at deploy time.
    match eghil_registry::PackageIndex::load(&root) {
        Ok(index) => match index.verify_pinned_boot(&root) {
            Ok(0) => {}
            Ok(n) => println!("  [ok] {n} module pin(s) verified against the index"),
            Err(e) => {
                println!("  [!!] MODULE-PIN-MISMATCH: {e}");
                failures += 1;
            }
        },
        Err(e) => {
            println!("  [!!] GRAPH-MANIFEST: package index: {e}");
            failures += 1;
        }
    }

    // E1/C07: the build-time template lint over every configured root.
    match views_engine(&root) {
        Ok(engine) => match engine.lint_roots_all() {
            Ok(n) => {
                println!("  [ok] MVVC template lint: {n} template(s), no un-namespaced root reads")
            }
            Err(e) => {
                println!("  [!!] {e}");
                failures += 1;
            }
        },
        Err(e) => {
            println!("  [!!] MVVC-LINT-ROOT-READ: views engine unavailable: {e:#}");
            failures += 1;
        }
    }

    if failures == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

// ---------------------------------------------------------------- scaffolds

fn make_module(name: &str, plane: &str, description: &str) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let target = module_target(&root, name)?;
    let spec = eghil_codegen::ModuleSpec {
        name: name.to_string(),
        plane: plane.to_string(),
        description: if description.is_empty() {
            format!("Module {name}")
        } else {
            description.to_string()
        },
        target,
    };
    let written = eghil_codegen::write_module(&root, &spec).map_err(|e| anyhow::anyhow!(e))?;
    eghil_codegen::add_workspace_member(&root, &spec.member_path())
        .map_err(|e| anyhow::anyhow!(e))?;
    for p in written {
        let rel: std::path::PathBuf = p
            .strip_prefix(&root)
            .map(|r| r.to_path_buf())
            .unwrap_or_else(|_| p.clone());
        println!("  + {}", rel.display());
    }
    println!("  + workspace member {}", spec.member_path());
    println!("module {name} scaffolded. Run: cargo check to compile it.");
    Ok(ExitCode::SUCCESS)
}

/// Pick the scaffold target from the workspace root: a generated standalone
/// project carries `eghil.toml` and gets a module under `modules/` whose
/// `eghil` dependency is copied from the project root (so a path-resolved
/// project stays path-resolved); the framework workspace gets
/// `applications/<name>` with the one umbrella dependency by relative path.
fn module_target(root: &Path, name: &str) -> anyhow::Result<eghil_codegen::ModuleTarget> {
    let profile = root.join("eghil.toml");
    if profile.exists() {
        if let Some(dependency) = project_eghil_dependency(root)? {
            return Ok(eghil_codegen::ModuleTarget::Standalone {
                eghil_dependency: dependency,
            });
        }
        // A hand-written profile without a root manifest dependency still gets
        // a working module: pin the version this console ships.
        let raw = std::fs::read_to_string(&profile)?;
        let parsed: toml::Value = raw
            .parse()
            .map_err(|e| anyhow::anyhow!("{}: {e}", profile.display()))?;
        let version = parsed
            .get("project")
            .and_then(|p| p.get("framework"))
            .and_then(|v| v.as_str())
            .unwrap_or(EGHIL_DIST_VERSION);
        return Ok(eghil_codegen::ModuleTarget::Standalone {
            eghil_dependency: format!("{{ version = \"={version}\" }}"),
        });
    }
    let umbrella = relative_path(
        &root.join("applications").join(name),
        &root.join("framework/eghil"),
    );
    Ok(eghil_codegen::ModuleTarget::Workspace {
        umbrella_path: toml_path(&umbrella),
    })
}

/// The project root's `eghil` dependency, rendered as a TOML inline table.
/// Only the generated shape is accepted: a path (optionally aliased to
/// `eghil`) or an exact version, plus the feature list.
fn project_eghil_dependency(root: &Path) -> anyhow::Result<Option<String>> {
    let manifest = root.join("Cargo.toml");
    let raw = match std::fs::read_to_string(&manifest) {
        Ok(raw) => raw,
        Err(_) => return Ok(None),
    };
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| anyhow::anyhow!("{}: {e}", manifest.display()))?;
    let Some(table) = parsed
        .get("dependencies")
        .and_then(|d| d.get("eghil"))
        .and_then(|d| d.as_table())
    else {
        return Ok(None);
    };
    let features = table
        .get("features")
        .and_then(|f| f.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|f| f.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut parts = Vec::new();
    if let Some(path) = table.get("path").and_then(|p| p.as_str()) {
        if let Some(package) = table.get("package").and_then(|p| p.as_str()) {
            parts.push(format!("package = \"{package}\""));
        }
        parts.push(format!("path = \"{}\"", toml_path(Path::new(path))));
    } else if let Some(version) = table.get("version").and_then(|v| v.as_str()) {
        parts.push(format!("version = \"{version}\""));
    } else {
        return Ok(None);
    }
    if !features.is_empty() {
        let list = features
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("features = [{list}]"));
    }
    Ok(Some(format!("{{ {} }}", parts.join(", "))))
}

fn make_migration(name: &str) -> anyhow::Result<ExitCode> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        anyhow::bail!("migration name must match [a-z0-9_]+");
    }
    let root = workspace_root()?;
    let stamp = time::OffsetDateTime::now_utc()
        .format(&time::macros::format_description!(
            "[year][month][day][hour][minute][second]"
        ))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let file_name = format!("{stamp}_{name}.sql");
    let path = root.join("database/migrations").join(&file_name);
    if path.exists() {
        anyhow::bail!("{} already exists", path.display());
    }
    std::fs::write(&path, format!("-- {name}\n"))?;
    let rel = path.strip_prefix(&root).unwrap_or(&path);
    println!("  + {}", rel.display());
    println!("migration created. Migrations are embedded at compile time; run: eghil migrate.");
    Ok(ExitCode::SUCCESS)
}

// -------------------------------------------------------------------- graph

/// Discovery is one shared, fail-closed implementation in `eghil-registry`
/// (`discover_manifests`): the `applications/`+`modules/` layout walk, the
/// root `packages.toml` index and the Wave 2 root route files, with an
/// index declaration that reads the very file the walk read collapsed to one
/// declaration (only byte-identical copies collapse — a name resolved to
/// different content stays a duplicate). The console used to keep its own
/// copy of that rule, which is exactly how it missed 26a653a and refused
/// `graph`/`check`/`route:cache`/`optimize` on the shipped workspace
/// (P0 finding F3). Thin wrapper so callers keep `anyhow` context.
fn discover_manifests(root: &Path) -> anyhow::Result<Vec<eghil_registry::ModuleManifest>> {
    eghil_registry::discover_manifests(root).map_err(anyhow::Error::msg)
}

fn compile_graph(root: &Path) -> Result<eghil_registry::PlatformGraph, ExitCode> {
    let manifests = discover_manifests(root).map_err(|e| {
        eprintln!("error: {e:#}");
        ExitCode::FAILURE
    })?;
    eghil_registry::PlatformGraph::compile(manifests).map_err(|violations| {
        for v in &violations {
            eprintln!("  [!!] {}: {}", v.code, v.message);
        }
        ExitCode::FAILURE
    })
}

fn graph_report() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let graph = match compile_graph(&root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    println!(
        "platform graph: {} module(s), {} operation(s), {} event(s)",
        graph.modules.len(),
        graph.operations.len(),
        graph.events.len()
    );
    for (op, module) in &graph.operations {
        println!("  op    {op} ({module})");
    }
    for (event, module) in &graph.events {
        println!("  event {event} ({module})");
    }
    if graph.modules.is_empty() {
        println!("  (no modules registered yet — foundation stage)");
    }
    // Wave M1: report the pin state beside the graph. An unpinned workspace
    // says so explicitly rather than printing nothing, so "no pins" and "pins
    // not checked" are distinguishable.
    match eghil_registry::PackageIndex::load(&root) {
        Ok(index) => match index.verify_pinned_boot(&root) {
            Ok(0) => {
                println!("  pins  (none declared — WASM modules run at their indexed version)")
            }
            Ok(n) => println!("  pins  {n} verified against the index"),
            Err(e) => {
                println!("  [!!] MODULE-PIN-MISMATCH: {e}");
                return Ok(ExitCode::FAILURE);
            }
        },
        Err(e) => {
            println!("  [!!] GRAPH-MANIFEST: package index: {e}");
            return Ok(ExitCode::FAILURE);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn modules_list() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let graph = match compile_graph(&root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    for m in &graph.modules {
        println!(
            "  {:<20} v{} maturity={:?} plane={:?} capabilities={}",
            m.name(),
            m.module.version,
            m.module.maturity,
            m.module.plane,
            m.capabilities.len()
        );
    }
    if graph.modules.is_empty() {
        println!("  (none)");
    }
    Ok(ExitCode::SUCCESS)
}

// --------------------------------------------------------------- packages

fn pkg_list() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    pkg_list_at(&root)
}

/// `eghil pkg:list` — every indexed package with its manifest + ABI status.
/// Fail-closed: any unusable entry (missing/malformed manifest, ABI
/// mismatch) exits non-zero so CI can gate on it, while still printing the
/// full index for diagnosis.
fn pkg_list_at(root: &Path) -> anyhow::Result<ExitCode> {
    let index = eghil_registry::PackageIndex::load(root).map_err(|e| anyhow::anyhow!("{}", e))?;
    if index.package.is_empty() {
        println!("  (no packages - eghil pkg:add <path> to register one)");
        return Ok(ExitCode::SUCCESS);
    }
    let mut broken = false;
    for entry in &index.package {
        match index.entry_manifest(root, entry) {
            Ok(manifest) => {
                let compatible = manifest.module.api == eghil_registry::MODULE_ABI;
                if !compatible {
                    broken = true;
                }
                println!(
                    "  {:<24} v{:<10} path={:<28} abi={} {}",
                    entry.name,
                    entry.version,
                    entry.path,
                    manifest.module.api,
                    if compatible {
                        "compatible"
                    } else {
                        "INCOMPATIBLE (eghil graph refuses it)"
                    }
                );
            }
            Err(err) => {
                broken = true;
                println!(
                    "  {:<24} v{:<10} path={:<28} invalid: {err}",
                    entry.name, entry.version, entry.path
                );
            }
        }
    }
    println!(
        "packages: {} indexed ({})",
        index.package.len(),
        if broken {
            "NOT graph-ready"
        } else {
            "graph-ready"
        }
    );
    Ok(if broken {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn pkg_add(path: &str) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    pkg_add_at(&root, path)
}

/// `eghil pkg:add <path>` — validate the package's `module.toml` (the
/// package v1 contract) and append it to `packages.toml`. Duplicates are
/// refused by name and by resolved directory; an ABI mismatch only warns
/// (the index records what exists — `eghil pkg:list` and graph compile are
/// the fail-closed gates). The argument is contained by the same rule the
/// index is read with (SEC-003 / ADR 0029 §4): the root this command runs
/// against is the only base, so an absolute path or a `..` is refused rather
/// than recorded as an absolute entry nothing else will resolve.
fn pkg_add_at(root: &Path, path: &str) -> anyhow::Result<ExitCode> {
    let dir = eghil_registry::resolve_contained(root, path).map_err(|e| anyhow::anyhow!("{}", e))?;
    let manifest_path = dir.join("module.toml");
    if !manifest_path.exists() {
        anyhow::bail!(
            "no module.toml at {} - a package v1 ships a manifest",
            manifest_path.display()
        );
    }
    let raw = std::fs::read_to_string(&manifest_path)
        .map_err(|e| anyhow::anyhow!("{}: {e}", manifest_path.display()))?;
    let manifest = eghil_registry::ModuleManifest::from_toml(&raw)
        .map_err(|v| anyhow::anyhow!("{}: {}", manifest_path.display(), v.message))?;
    let mut index =
        eghil_registry::PackageIndex::load(root).map_err(|e| anyhow::anyhow!("{}", e))?;
    let name = manifest.name().to_string();
    // ADR 0034: a workspace with a trust root refuses to index a package the
    // discovery rule would refuse — indexing a divergent artifact is the
    // first half of running it.
    eghil_registry::verify_package_attestation(root, &dir, &manifest)
        .map_err(|e| anyhow::anyhow!("package {name}: {e}"))?;
    if index.contains_name(&name) {
        anyhow::bail!("package {name} is already indexed (eghil pkg:list)");
    }
    if index.contains_dir(root, &dir) {
        anyhow::bail!("{} is already indexed under another name", dir.display());
    }
    // Containment above guarantees `dir` is `root.join(typed)`, so the
    // portable root-relative form is always the one to store.
    let stored = dir
        .strip_prefix(root)
        .expect("a contained path is rooted at the workspace root")
        .display()
        .to_string();
    index.append(eghil_registry::PackageEntry {
        name: name.clone(),
        version: manifest.module.version.clone(),
        path: stored.clone(),
    });
    index.save(root).map_err(|e| anyhow::anyhow!("{}", e))?;
    println!(
        "package {name} v{} added -> {} (path={stored})",
        manifest.module.version,
        eghil_registry::PackageIndex::packages_path(root).display()
    );
    if manifest.module.api != eghil_registry::MODULE_ABI {
        println!(
            "warning: manifest api={} does not match host MODULE_ABI={} - eghil graph will refuse it",
            manifest.module.api,
            eghil_registry::MODULE_ABI
        );
    }
    println!("eghil graph merges it fail-closed; eghil pkg:list shows ABI status");
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------- publish (Wave 8)

/// What one publish run did (printed by the command wrappers, asserted by
/// tests). Paths are workspace-root-relative.
#[derive(Debug, Default, PartialEq, Eq)]
struct PublishOutcome {
    /// Targets written this run.
    written: Vec<PathBuf>,
    /// Targets whose bytes already matched (the idempotent no-op).
    unchanged: usize,
    /// Targets whose existing content differs - skipped without --force.
    conflicts: Vec<PathBuf>,
    /// `<name>::` view namespaces whose package ships a views/ directory
    /// (registered at boot by the views engine - views are never copied).
    view_namespaces: Vec<String>,
}

impl PublishOutcome {
    /// A skipped conflict means the publish did not fully land: fail
    /// closed so CI notices (review the drift, re-run with --force).
    fn exit_code(&self) -> ExitCode {
        if self.conflicts.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}

/// Publish scope: the full surface, or config only (`config:publish`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum PublishScope {
    /// Migrations + config + assets (+ the view-namespace report).
    All,
    /// Only config/packages/<name>.toml.
    ConfigOnly,
}

fn publish_cmd(package: &str, force: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let outcome = publish_at(&root, package, force, PublishScope::All)?;
    print_publish_outcome(&outcome);
    Ok(outcome.exit_code())
}

fn config_publish_cmd(package: &str, force: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let outcome = publish_at(&root, package, force, PublishScope::ConfigOnly)?;
    print_publish_outcome(&outcome);
    Ok(outcome.exit_code())
}

fn print_publish_outcome(outcome: &PublishOutcome) {
    for path in &outcome.written {
        println!("  + {}", path.display());
    }
    for path in &outcome.conflicts {
        println!(
            "  ! {} (conflict: content differs, use --force)",
            path.display()
        );
    }
    for ns in &outcome.view_namespaces {
        println!(
            "  = {ns}:: registered at boot from the package views/ directory (no files copied)"
        );
    }
    println!(
        "publish: {} written, {} unchanged, {} conflict(s)",
        outcome.written.len(),
        outcome.unchanged,
        outcome.conflicts.len()
    );
    if outcome
        .written
        .iter()
        .any(|p| p.starts_with("database/migrations"))
    {
        println!("note: migrations are embedded at compile time; rebuild before eghil migrate");
    }
}

/// Wave 8 B-25: materialize an indexed package's resources (docs/15
/// "Publish contract"). Source -> target:
/// `<pkg>/database/migrations/{v}_{desc}.sql` becomes
/// `database/migrations/{v}_{name}_{desc}.sql` (sqlx keys migrations by
/// the leading integer, so the version stays first and the package name
/// namespaces the rest - byte-deterministic, therefore idempotent), the
/// manifest `[config]` table becomes `config/packages/<name>.toml` (the
/// editable overlay boot reads), `<pkg>/public/**` becomes
/// `public/vendor/<name>/**`, and `views/` registers under `<name>::` at
/// boot (never copied). Every target is byte-compared: identical =
/// unchanged, different = conflict (skipped unless --force), missing =
/// written. A non-empty conflict set exits FAILURE.
fn publish_at(
    root: &Path,
    package: &str,
    force: bool,
    scope: PublishScope,
) -> anyhow::Result<PublishOutcome> {
    let index = eghil_registry::PackageIndex::load(root).map_err(|e| anyhow::anyhow!("{}", e))?;
    let entry = index
        .package
        .iter()
        .find(|e| e.name == package)
        .ok_or_else(|| {
            anyhow::anyhow!("package {package} is not indexed (eghil pkg:list shows the index)")
        })?;
    let manifest = index
        .entry_manifest(root, entry)
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    if manifest.name() != package {
        anyhow::bail!(
            "index entry {package} drifted from its manifest (named {}); re-run eghil pkg:add <path>",
            manifest.name()
        );
    }
    let pkg_dir = eghil_registry::PackageIndex::entry_dir(root, entry)
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    let mut outcome = PublishOutcome::default();

    // Config (both scopes): the manifest [config] table materializes into
    // the editable boot layer config/packages/<name>.toml. Full publish
    // treats it as optional; config:publish requires it.
    match (scope, manifest.config.as_ref()) {
        (PublishScope::ConfigOnly, None) => {
            anyhow::bail!("package {package} ships no [config] table to publish");
        }
        (PublishScope::ConfigOnly, Some(config)) | (PublishScope::All, Some(config)) => {
            if !config.is_table() {
                anyhow::bail!("package {package}: [config] must be a table");
            }
            let bytes = published_config_bytes(package, config)?;
            materialize(
                root,
                &root
                    .join("config")
                    .join("packages")
                    .join(format!("{package}.toml")),
                &bytes,
                force,
                &mut outcome,
            )?;
        }
        (PublishScope::All, None) => {}
    }
    if scope == PublishScope::ConfigOnly {
        return Ok(outcome);
    }

    // Migrations: validated sources publish name-prefixed after the sqlx
    // integer version; a version already present under a different file
    // name is refused (applied migrations are keyed by version, so a
    // duplicate would break `eghil migrate`).
    let mdir = pkg_dir.join("database").join("migrations");
    if mdir.is_dir() {
        let mut sources = Vec::new();
        walk_files(&mdir, &mut sources).map_err(|e| anyhow::anyhow!("{}: {e}", mdir.display()))?;
        sources.sort();
        let target_dir = root.join("database").join("migrations");
        let mut existing: Vec<(i64, String)> = Vec::new();
        if target_dir.is_dir() {
            let mut files = Vec::new();
            walk_files(&target_dir, &mut files)
                .map_err(|e| anyhow::anyhow!("{}: {e}", target_dir.display()))?;
            files.sort();
            for f in files {
                if let Some(name) = f.file_name().and_then(|n| n.to_str()) {
                    // Unparsable leftovers cannot collide by version.
                    if let Ok((version, _)) = migration_source_parts(name) {
                        existing.push((version, name.to_string()));
                    }
                }
            }
        }
        let mut seen: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
        for src in &sources {
            let file_name = src.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
                anyhow::anyhow!("migration file name is not UTF-8: {}", src.display())
            })?;
            let (version, desc) = migration_source_parts(file_name)?;
            if let Some(prev) = seen.insert(version, file_name.to_string()) {
                anyhow::bail!(
                    "package {package} migrations {prev} and {file_name} share version {version}; give each a unique integer prefix"
                );
            }
            let target_name = format!("{version}_{package}_{desc}.sql");
            for (ex_version, ex_name) in &existing {
                if *ex_version == version && *ex_name != target_name {
                    anyhow::bail!(
                        "migration version {version} collides with database/migrations/{ex_name}; re-stamp {file_name} with a free version"
                    );
                }
            }
            let bytes =
                std::fs::read(src).map_err(|e| anyhow::anyhow!("{}: {e}", src.display()))?;
            materialize(
                root,
                &target_dir.join(&target_name),
                &bytes,
                force,
                &mut outcome,
            )?;
        }
    }

    // Assets: <pkg>/public/** -> public/vendor/<name>/**.
    let pdir = pkg_dir.join("public");
    if pdir.is_dir() {
        let mut files = Vec::new();
        walk_files(&pdir, &mut files).map_err(|e| anyhow::anyhow!("{}: {e}", pdir.display()))?;
        files.sort();
        for src in files {
            let rel = src
                .strip_prefix(&pdir)
                .map_err(|_| anyhow::anyhow!("{} escapes the package", src.display()))?;
            let bytes =
                std::fs::read(&src).map_err(|e| anyhow::anyhow!("{}: {e}", src.display()))?;
            materialize(
                root,
                &root.join("public").join("vendor").join(package).join(rel),
                &bytes,
                force,
                &mut outcome,
            )?;
        }
    }

    // Views: registered under <name>:: at boot, never copied.
    if pkg_dir.join("views").is_dir() {
        outcome.view_namespaces.push(package.to_string());
    }

    Ok(outcome)
}

/// Deterministic bytes for the published config copy (header + the
/// manifest [config] table) - byte-identical re-materialization is what
/// makes `config:publish` idempotent.
fn published_config_bytes(package: &str, config: &toml::Value) -> anyhow::Result<Vec<u8>> {
    let body = toml::to_string(config)
        .map_err(|e| anyhow::anyhow!("package {package}: [config] serialize: {e}"))?;
    Ok(format!(
        "# Package {package} config (materialized from its module.toml [config]\n\
         # table by `eghil config:publish`). Edit values here to override the\n\
         # package defaults; the app config file still wins over this file.\n\
         {body}"
    )
    .into_bytes())
}

/// One publish target: identical content is the idempotent no-op,
/// different content is a conflict (overwritten only with --force), and a
/// missing target writes. The outcome records what happened.
fn materialize(
    root: &Path,
    target: &Path,
    bytes: &[u8],
    force: bool,
    outcome: &mut PublishOutcome,
) -> anyhow::Result<()> {
    let rel = target.strip_prefix(root).unwrap_or(target).to_path_buf();
    if target.is_file() {
        let existing =
            std::fs::read(target).map_err(|e| anyhow::anyhow!("{}: {e}", target.display()))?;
        if existing == bytes {
            outcome.unchanged += 1;
        } else if force {
            std::fs::write(target, bytes)
                .map_err(|e| anyhow::anyhow!("{}: {e}", target.display()))?;
            outcome.written.push(rel);
        } else {
            outcome.conflicts.push(rel);
        }
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| anyhow::anyhow!("{}: {e}", parent.display()))?;
    }
    std::fs::write(target, bytes).map_err(|e| anyhow::anyhow!("{}: {e}", target.display()))?;
    outcome.written.push(rel);
    Ok(())
}

/// Package migration file contract: `<integer version>_<description>.sql`
/// (lowercase description - the same rule `eghil make:migration` enforces).
/// sqlx parses the leading part as i64 and applies migrations by that
/// number, so the version must lead the published filename too.
fn migration_source_parts(name: &str) -> anyhow::Result<(i64, String)> {
    let (version_raw, rest) = name.split_once('_').ok_or_else(|| {
        anyhow::anyhow!(
            "migration {name} must be named <version>_<description>.sql: an integer version prefix leads (sqlx orders migrations by that number)"
        )
    })?;
    if version_raw.is_empty() || !version_raw.bytes().all(|b| b.is_ascii_digit()) {
        anyhow::bail!(
            "migration {name} must start with an integer version prefix (sqlx orders migrations by it, e.g. 20260901000001_{name})"
        );
    }
    let version: i64 = version_raw.parse().map_err(|_| {
        anyhow::anyhow!("migration {name}: version prefix {version_raw} does not fit i64")
    })?;
    let desc = rest
        .strip_suffix(".sql")
        .ok_or_else(|| anyhow::anyhow!("migration {name} must end in .sql"))?;
    if desc.is_empty()
        || !desc
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        anyhow::bail!(
            "migration {name}: description must match [a-z0-9_]+ (the rule eghil make:migration enforces)"
        );
    }
    Ok((version, desc.to_string()))
}

/// One row of `route:list` (the table and json formats share it).
#[derive(Debug)]
struct RouteRow {
    method: String,
    path: String,
    module: String,
    operation: String,
    /// `api` (default) or `web` — the declared route plane.
    plane: String,
    /// Owning `[[route_groups]]` name (empty when the route is ungrouped).
    group: String,
    version: String,
    deprecated: bool,
    name: String,
}

/// Build the `route:list` rows for `graph` through the optional filters
/// (19-PARITY "route:list filters"). `--plane` is an EXACT match and is
/// validated up front so a typo never silently matches nothing; `--name`
/// and `--path` are case-insensitive substring filters. Group prefix and
/// group plane are already merged into the spec at parse time
/// (`registry::apply_groups`), so the rows show what the edge serves.
fn route_rows(
    graph: &eghil_registry::PlatformGraph,
    name_filter: Option<&str>,
    path_filter: Option<&str>,
    plane_filter: Option<&str>,
) -> anyhow::Result<Vec<RouteRow>> {
    let plane_filter = match plane_filter {
        Some(raw) => {
            let plane = raw.to_ascii_lowercase();
            if plane != "api" && plane != "web" {
                anyhow::bail!("unknown plane {plane:?} (expected api or web)");
            }
            Some(plane)
        }
        None => None,
    };
    let contains = |filter: Option<&str>, value: &str| match filter {
        None => true,
        Some(needle) => value.to_lowercase().contains(&needle.to_lowercase()),
    };
    let mut rows = Vec::new();
    for m in &graph.modules {
        for r in &m.routes {
            let row = RouteRow {
                method: r.method.clone(),
                path: r.path.clone(),
                module: m.name().to_string(),
                operation: r.operation.clone(),
                plane: r.plane.clone().unwrap_or_else(|| "api".to_string()),
                group: r.group.clone().unwrap_or_default(),
                version: r.version.clone(),
                deprecated: r.deprecated,
                name: r.name.clone().unwrap_or_default(),
            };
            if let Some(plane) = &plane_filter {
                if &row.plane != plane {
                    continue;
                }
            }
            if !contains(name_filter, &row.name) || !contains(path_filter, &row.path) {
                continue;
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

fn route_list(
    format: &str,
    name: Option<&str>,
    path: Option<&str>,
    plane: Option<&str>,
) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    route_list_at(&root, format, name, path, plane)
}

fn route_list_at(
    root: &Path,
    format: &str,
    name: Option<&str>,
    path: Option<&str>,
    plane: Option<&str>,
) -> anyhow::Result<ExitCode> {
    let graph = match compile_graph(root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    let rows = route_rows(&graph, name, path, plane)?;
    match format {
        "json" => {
            let json: Vec<serde_json::Value> = rows
                .iter()
                .map(|r| {
                    serde_json::json!({
                        "method": r.method,
                        "path": r.path,
                        "module": r.module,
                        "operation": r.operation,
                        "plane": r.plane,
                        "group": r.group,
                        "version": r.version,
                        "deprecated": r.deprecated,
                        // Absent names stay `null` (the pre-Wave-2 shape).
                        "name": if r.name.is_empty() {
                            serde_json::Value::Null
                        } else {
                            serde_json::Value::String(r.name.clone())
                        },
                    })
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&json)?);
        }
        "table" => {
            if rows.is_empty() {
                println!("  (none)");
            } else {
                println!(
                    "  {:<6} {:<4} {:<34} -> {:<26} {:<7}  {:<12} {:<10} NAME",
                    "METHOD", "PLANE", "PATH", "MODULE.OPERATION", "VERSION", "GROUP", "DEPRECATED"
                );
                for row in &rows {
                    let target = format!("{}.{}", row.module, row.operation);
                    println!(
                        "  {:<6} {:<4} {:<34} -> {:<26} {:<7}  {:<12} {:<10} {}",
                        row.method,
                        row.plane,
                        row.path,
                        target,
                        row.version,
                        row.group,
                        if row.deprecated { "deprecated" } else { "" },
                        row.name,
                    );
                }
            }
        }
        other => anyhow::bail!("unknown format {other:?} (expected table or json)"),
    }
    Ok(ExitCode::SUCCESS)
}

/// Wave 1 route cache: compile the graph, resolve every route's middleware
/// chain/bindings/validation against the catalog, and write the pinned
/// artifact (storage/framework/routes.json). Boot refuses a stale artifact
/// (hash mismatch vs manifests + middleware.toml), so this must be re-run
/// after any manifest change.
fn route_cache() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    route_cache_at(&root)
}

/// Testable core of route:cache against an explicit workspace root.
fn route_cache_at(root: &Path) -> anyhow::Result<ExitCode> {
    let graph = match compile_graph(root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    let catalog = eghil_registry::MiddlewareCatalog::load(root)
        .map_err(|e| anyhow::anyhow!("middleware catalog rejected: {e}"))?;
    let plans = eghil_registry::resolve_route_plans(&graph, &catalog).map_err(|violations| {
        anyhow::anyhow!(
            "route resolution failed: {}",
            violations
                .iter()
                .map(|v| format!("{}: {}", v.code, v.message))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let artifact = eghil_registry::RouteCacheArtifact {
        module_abi: eghil_registry::MODULE_ABI,
        manifest_hash: eghil_registry::manifests_hash(root)
            .map_err(|e| anyhow::anyhow!("manifest hash failed: {e}"))?,
        plans: plans.clone(),
    };
    let path = eghil_registry::route_cache_path(root);
    artifact
        .write(&path)
        .map_err(|e| anyhow::anyhow!("route cache write failed: {e}"))?;
    let rel = path.strip_prefix(root).unwrap_or(&path);
    println!("  + {} ({} routes)", rel.display(), plans.len());
    println!("route cache written. Boot now pins on this artifact; re-run after manifest changes or use route:clear.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 1: delete the route cache artifact (boot falls back to live
/// route resolution from the catalog).
fn route_clear() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    route_clear_at(&root)
}

/// Testable core of route:clear against an explicit workspace root.
fn route_clear_at(root: &Path) -> anyhow::Result<ExitCode> {
    let path = eghil_registry::route_cache_path(root);
    if path.exists() {
        std::fs::remove_file(&path)?;
        let rel = path.strip_prefix(root).unwrap_or(&path);
        println!("  - {}", rel.display());
        println!("route cache cleared; boot resolves routes live.");
    } else {
        println!("no route cache present ({}).", path.display());
    }
    Ok(ExitCode::SUCCESS)
}

/// W13 (ADR 0027): write the canonical Application Plan artifact. Boot
/// refuses any present plan that no longer equals the plan the graph derives
/// (T7 "boot refuses on plan-hash mismatch"), so this must be re-run after
/// any manifest or `middleware.toml` change.
fn plan_cache() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    plan_cache_at(&root)
}

/// Testable core of plan:cache against an explicit workspace root.
fn plan_cache_at(root: &Path) -> anyhow::Result<ExitCode> {
    let graph = match compile_graph(root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    let catalog = eghil_registry::MiddlewareCatalog::load(root)
        .map_err(|e| anyhow::anyhow!("middleware catalog rejected: {e}"))?;
    let plan =
        eghil_registry::ApplicationPlan::from_graph(&graph, &catalog).map_err(|violations| {
            anyhow::anyhow!(
                "plan resolution failed: {}",
                violations
                    .iter()
                    .map(|v| format!("{}: {}", v.code, v.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })?;
    let path = eghil_registry::application_plan_path(root);
    plan.write_pin(&path)
        .map_err(|e| anyhow::anyhow!("application plan write failed: {e}"))?;
    let rel = path.strip_prefix(root).unwrap_or(&path);
    println!(
        "  + {} ({} modules, {} routes, {} services)",
        rel.display(),
        plan.modules.len(),
        plan.routes.len(),
        plan.services.len()
    );
    println!(
        "application plan written (sha256 {}). Boot now pins on it; re-run after manifest changes or use plan:clear.",
        plan.hash()
    );
    Ok(ExitCode::SUCCESS)
}

/// W13 (ADR 0027): delete the Application Plan artifact (boot falls back to
/// live derivation).
fn plan_clear() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    plan_clear_at(&root)
}

/// Testable core of plan:clear against an explicit workspace root.
fn plan_clear_at(root: &Path) -> anyhow::Result<ExitCode> {
    let path = eghil_registry::application_plan_path(root);
    if path.exists() {
        std::fs::remove_file(&path)?;
        let rel = path.strip_prefix(root).unwrap_or(&path);
        println!("  - {}", rel.display());
        println!("application plan cleared; boot derives the plan live.");
    } else {
        println!("no application plan present ({}).", path.display());
    }
    Ok(ExitCode::SUCCESS)
}

fn event_list() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let graph = match compile_graph(&root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    for (event, module) in &graph.events {
        println!("  {event:<40} ({module})");
    }
    if graph.events.is_empty() {
        println!("  (none)");
    }
    Ok(ExitCode::SUCCESS)
}

fn sdk_openapi(output: Option<String>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let graph = match compile_graph(&root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    let document =
        eghil_codegen::openapi::emit_openapi(&graph, "eghil-platform", env!("CARGO_PKG_VERSION"));
    let rendered = serde_json::to_string_pretty(&document)?;
    match output {
        Some(path) => {
            std::fs::write(&path, rendered)?;
            println!("  + {path}");
        }
        None => println!("{rendered}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn mcp_tools(format: &str, write: Option<&str>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let graph = match compile_graph(&root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    let tools = eghil_ai_mcp::tools_from_graph(&graph);
    if let Some(path) = write {
        // The served surface: the app publishes exactly these bytes.
        let manifest =
            eghil_ai_mcp::generate_manifest("eghil-platform", env!("CARGO_PKG_VERSION"), &tools);
        let body = serde_json::to_string_pretty(&manifest)?;
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    anyhow::anyhow!("mcp:tools: cannot create {}: {e}", parent.display())
                })?;
            }
        }
        std::fs::write(path, format!("{body}\n"))
            .map_err(|e| anyhow::anyhow!("mcp:tools: cannot write {path}: {e}"))?;
        println!("mcp:tools: wrote {path} ({} tool(s))", tools.len());
        return Ok(ExitCode::SUCCESS);
    }
    match format {
        "json" => {
            let manifest =
                eghil_ai_mcp::generate_manifest("eghil-platform", env!("CARGO_PKG_VERSION"), &tools);
            println!("{}", serde_json::to_string_pretty(&manifest)?);
        }
        "table" => {
            for spec in &tools {
                println!(
                    "  {:<32} {:<32} {}",
                    spec.name,
                    spec.operation.as_str(),
                    spec.capability.as_deref().unwrap_or("-"),
                );
            }
            if tools.is_empty() {
                println!("  (none — no modules registered yet)");
            }
        }
        other => anyhow::bail!("unknown format {other:?} (expected table or json)"),
    }
    Ok(ExitCode::SUCCESS)
}

fn capabilities_list() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let graph = match compile_graph(&root) {
        Ok(g) => g,
        Err(code) => return Ok(code),
    };
    for m in &graph.modules {
        for (cap, spec) in &m.capabilities {
            println!("  {}.{}  profile={:?}", m.name(), cap, spec.profile);
        }
    }
    if graph.modules.iter().all(|m| m.capabilities.is_empty()) {
        println!("  (none)");
    }
    Ok(ExitCode::SUCCESS)
}

// -------------------------------------------------------------- migrations

/// AppError rendered for CLI stderr: the internal detail (pair names, SQL
/// text) when present. HTTP envelopes keep that detail out of responses —
/// a terminal is the operator's own, and `[DB_ERROR] a database error
/// occurred` would hide which migration broke.
fn db_err(e: eghil_foundation::AppError) -> anyhow::Error {
    match e.internal {
        Some(detail) => anyhow::anyhow!("{detail}"),
        None => anyhow::anyhow!("{e}"),
    }
}

/// MNC-017: resolve a migration set against the deployment's root.
///
/// The runtime directory wins over the embedded literal so a fused bundle
/// (`assets/database/...`) and a workspace checkout (`database/...`) both
/// report the set the drivers would actually boot with at this root. The
/// literal stays the fallback -- it is also a D17 fuse acceptance anchor.
/// A directory that exists but holds no `.sql` files is NOT a set (fall
/// through); an existing-but-unreadable directory fails closed.
fn runtime_migrator(
    root: &std::path::Path,
    rel_dirs: [&str; 2],
    embedded: fn() -> sqlx::migrate::Migrator,
) -> anyhow::Result<sqlx::migrate::Migrator> {
    for rel in rel_dirs {
        let dir = root.join(rel);
        let resolved = match sqlx::migrate::resolve_blocking(&dir) {
            Ok(resolved) => resolved,
            Err(_) if !dir.exists() => continue,
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "mnc_017: unreadable migration directory {}: {e}",
                    dir.display()
                ));
            }
        };
        if resolved.is_empty() {
            continue; // an empty directory is not a migration set.
        }
        let migrations = resolved.into_iter().map(|(m, _)| m).collect::<Vec<_>>();
        return Ok(sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(migrations),
            ..sqlx::migrate::Migrator::DEFAULT
        });
    }
    Ok(embedded())
}

fn migrator(root: &std::path::Path) -> anyhow::Result<sqlx::migrate::Migrator> {
    // Same source eghil-postgres boots with (MNC-017: runtime dir first,
    // embedded literal as the no-directory fallback).
    runtime_migrator(
        root,
        ["assets/database/migrations", "database/migrations"],
        || sqlx::migrate!("../../database/migrations"),
    )
}

fn mysql_migrator(root: &std::path::Path) -> anyhow::Result<sqlx::migrate::Migrator> {
    // Wave 9 B-31: the forward MySQL twin set, same source eghil-mysql boots
    // with (each driver embeds its own directory -- sqlx bookkeeping shares
    // the `_sqlx_migrations` table per database). MNC-017: runtime dir first.
    runtime_migrator(
        root,
        [
            "assets/database/migrations-mysql",
            "database/migrations-mysql",
        ],
        || sqlx::migrate!("../../database/migrations-mysql"),
    )
}

/// The diagnostics bundle: the state a support ticket needs.
///
/// One command captures what an operator would otherwise spend an afternoon
/// collecting by hand: the effective configuration, the schema's version and
/// what is behind it, the route artifact, the modules and the dead jobs.
///
/// Everything is **best effort**: the bundle is still produced when the
/// database is down - that is exactly the moment it is needed - so a failed
/// probe is reported as a line, not as a failed command.
fn diagnose_text(root: &Path) -> anyhow::Result<String> {
    let mut out = String::new();
    out.push_str("eghil diagnostics bundle\n");
    out.push_str("==========================\n");
    out.push_str(&format!("the workspace: {}\n", root.display()));

    out.push_str("\nTHE ENVIRONMENT\n");
    match env_summary_text(root) {
        Ok(text) => out.push_str(&text),
        Err(e) => out.push_str(&format!("the environment could not be read: {e}\n")),
    }

    out.push_str("\nTHE ROUTES\n");
    let artifact = root.join("storage").join("framework").join("routes.json");
    match std::fs::read_to_string(&artifact) {
        Ok(raw) => match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(value) => {
                let hash = value
                    .get("manifest_hash")
                    .and_then(|h| h.as_str())
                    .unwrap_or("(none)");
                let plans = value
                    .get("plans")
                    .and_then(|p| p.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                out.push_str(&format!("the artifact: {}\n", artifact.display()));
                out.push_str(&format!("the manifest hash: {hash}\n"));
                out.push_str(&format!("the routes: {plans}\n"));
                let mut modules: Vec<String> = value
                    .get("plans")
                    .and_then(|p| p.as_array())
                    .map(|plans| {
                        plans
                            .iter()
                            .filter_map(|p| p.get("module").and_then(|m| m.as_str()))
                            .map(|m| m.to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                modules.sort();
                modules.dedup();
                out.push_str(&format!(
                    "the modules: {}\n",
                    if modules.is_empty() {
                        "(none)".to_string()
                    } else {
                        modules.join(", ")
                    }
                ));
            }
            Err(e) => out.push_str(&format!("the artifact could not be parsed: {e}\n")),
        },
        Err(e) => out.push_str(&format!("the artifact could not be read: {e}\n")),
    }
    Ok(out)
}

/// The database half of the bundle (best effort).
async fn diagnose_database_text(root: &Path) -> String {
    let mut out = String::new();
    out.push_str("\nTHE SCHEMA\n");
    let pool = match db_pool(root).await {
        Ok(pool) => pool,
        Err(e) => {
            out.push_str(&format!("the database could not be reached: {e}\n"));
            return out;
        }
    };
    match &pool {
        DbPool::MySql(p) => {
            match adapters::database::mysql::upgrade::schema_state(p, root).await {
                Ok(state) => {
                    out.push_str(&format!("the version: {}\n", state.version));
                    out.push_str(&format!("the required: {}\n", state.required_version));
                    out.push_str(&format!(
                        "the applied: {} migrations\n",
                        state.applied.len()
                    ));
                    out.push_str(&format!(
                        "the pending: {}\n",
                        if state.pending.is_empty() {
                            "none (the schema is current)".to_string()
                        } else {
                            state.pending.join(", ")
                        }
                    ));
                }
                Err(e) => out.push_str(&format!("the schema state could not be read: {e}\n")),
            }
            match adapters::database::mysql::pairs::applied(p).await {
                Ok(applied) => out.push_str(&format!(
                    "the applied pairs: {}\n",
                    if applied.is_empty() {
                        "none".to_string()
                    } else {
                        applied
                            .iter()
                            .map(|(name, _)| name.clone())
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                )),
                Err(e) => out.push_str(&format!("the applied pairs could not be read: {e}\n")),
            }
        }
        DbPool::Postgres(p) => {
            // The Postgres twin has no schema version yet; the applied set is
            // still worth reporting.
            match applied_versions(&DbPool::Postgres(p.clone())).await {
                versions if versions.is_empty() => out.push_str("the applied: none\n"),
                versions => out.push_str(&format!("the applied: {} migrations\n", versions.len())),
            }
        }
    }

    out.push_str("\nTHE QUEUE\n");
    match job_store_admin(&pool).list(Some(eghil_jobs::JobStatus::Dead), 200) {
        Ok(jobs) => out.push_str(&format!(
            "the dead jobs awaiting a manual retry: {}\n",
            jobs.len()
        )),
        Err(e) => out.push_str(&format!("the queue could not be read: {e}\n")),
    }
    out
}

#[cfg(test)]
mod diagnose_tests {
    use super::*;

    #[test]
    fn the_diagnostics_bundle_reports_the_state() {
        // A TEMP root, not the real workspace: loading the real config
        // pulls the repository's .env into the process environment, which
        // would leak into the other tests in this binary.
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-diagnose-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::write(
            dir.join("config").join("dev.toml"),
            r#"[app]
name = "eghil"
env = "dev"

[auth]
jwt_secret = "unit-test-secret-value"

[database]
url = "postgres://user:db-password@localhost:5432/eghil"
"#,
        )
        .unwrap();

        let text = diagnose_text(&dir).expect("the bundle is built");
        assert!(text.contains("eghil diagnostics bundle"));
        assert!(text.contains("THE ENVIRONMENT"), "{text}");
        assert!(text.contains("THE ROUTES"), "{text}");
        // The environment section carries the effective config, with the
        // database password masked (a bundle goes into a ticket).
        assert!(text.contains("database:"), "{text}");
        assert!(
            !text.contains("db-password"),
            "the password must be masked: {text}"
        );
        // The route artifact is absent in the temp root: the bundle says so
        // rather than failing.
        assert!(text.contains("the artifact could not be read"), "{text}");

        std::fs::remove_dir_all(&dir).ok();
    }
}

// The container image must agree with the runtime it ships.
//
// The Dockerfile is the one artefact in the repository that cannot be
// executed on this host (there is no Docker daemon), so its correctness is
// asserted statically instead: the toolchain, the port, the config, the
// module artifacts and the non-root posture must all agree with the
// runtime, or this case fails.
//
// The defects this catches are the ones a drifted Dockerfile actually has:
// a compiler that is not the pinned one, a port that is not the one the
// config listens on, a healthcheck that probes the wrong port (or a runtime
// image with no curl in it), and a runtime stage that ships neither the
// config nor the WASM artifacts the boot loads.

/// The port the demo's config listens on.
///
/// A test helper: the container case checks that the image exposes the
/// port the config listens on.
#[cfg(test)]
fn configured_port(root: &Path) -> u16 {
    let raw = std::fs::read_to_string(root.join("config").join("dev.toml"))
        .expect("the dev config is readable");
    raw.lines()
        .find_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix("listen")?;
            let rest = rest.trim_start().strip_prefix('=')?.trim();
            let value = rest.trim_matches(|c| c == '"' || c == '\'');
            value
                .rsplit_once(':')
                .and_then(|(_, port)| port.parse().ok())
        })
        .expect("the config declares a listen port")
}

/// The Rust version the workspace is pinned to.
///
/// The pin lives one level above the build context (the Dockerfile's context
/// is the crate workspace), so the lookup walks up until it finds it.
///
/// A test helper: the container case checks that the image builds with the
/// pinned toolchain.
#[cfg(test)]
fn pinned_toolchain(root: &Path) -> String {
    let mut dir = Some(root);
    while let Some(current) = dir {
        let candidate = current.join("rust-toolchain.toml");
        if candidate.exists() {
            let raw = std::fs::read_to_string(&candidate).expect("the toolchain pin is readable");
            return raw
                .lines()
                .find_map(|line| {
                    let rest = line.trim().strip_prefix("channel")?;
                    let rest = rest.trim_start().strip_prefix('=')?.trim();
                    Some(rest.trim_matches('"').to_string())
                })
                .expect("the toolchain file declares a channel");
        }
        dir = current.parent();
    }
    panic!("no rust-toolchain.toml above {root:?}");
}

#[cfg(test)]
mod container_tests {
    use super::*;

    #[test]
    fn the_container_image_agrees_with_the_runtime() {
        let root = workspace_root().expect("the workspace root");
        let dockerfile =
            std::fs::read_to_string(root.join("Dockerfile")).expect("the Dockerfile is readable");

        // 1. The builder's Rust version is the pinned one.
        let pinned = pinned_toolchain(&root);
        let major_minor: String = pinned.split('.').take(2).collect::<Vec<_>>().join(".");
        assert!(
            dockerfile.contains(&format!("FROM rust:{major_minor}-")),
            "the image must build with the pinned toolchain {pinned}: {dockerfile}"
        );

        // 2. The exposed port is the one the config listens on.
        let port = configured_port(&root);
        assert!(
            dockerfile.contains(&format!("EXPOSE {port}")),
            "the image must expose the configured port {port}: {dockerfile}"
        );

        // 3. The healthcheck probes that port, and the runtime image has a
        //    client to probe with.
        assert!(
            dockerfile.contains(&format!("127.0.0.1:{port}/healthz")),
            "the healthcheck must probe the configured port {port}: {dockerfile}"
        );
        assert!(
            dockerfile.contains("curl") && dockerfile.contains("ca-certificates"),
            "the runtime image needs a client for the healthcheck: {dockerfile}"
        );

        // 4. The runtime stage ships the config the boot reads and the
        //    package index the module artifacts are resolved through.
        for required in [
            "COPY --from=builder /app/config /app/config",
            "COPY --from=builder /app/packages.toml /app/packages.toml",
        ] {
            assert!(
                dockerfile.contains(required),
                "the runtime stage must ship {required}: {dockerfile}"
            );
        }

        // 5. The module artifacts are copied: the boot resolves every path
        //    in packages.toml against the working directory.
        let index = std::fs::read_to_string(root.join("packages.toml"))
            .expect("the package index is readable");
        for line in index.lines() {
            let Some(rest) = line.trim().strip_prefix("path") else {
                continue;
            };
            let Some(value) = rest.trim_start().strip_prefix('=') else {
                continue;
            };
            let artifact = value.trim().trim_matches('"');
            let top = artifact.split('/').next().unwrap_or_default();
            assert!(
                dockerfile.contains(&format!("COPY --from=builder /app/{top} /app/{top}")),
                "the module artifact {artifact} is not in the image (the {top} tree is not copied): {dockerfile}"
            );
        }

        // 6. The image runs as a non-root user.
        assert!(
            dockerfile.contains("USER eghil"),
            "the image must run as a non-root user: {dockerfile}"
        );
    }
}

/// The `eghil diagnose` command.
async fn diagnose() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let mut text = diagnose_text(&root)?;
    text.push_str(&diagnose_database_text(&root).await);
    print!("{text}");
    Ok(ExitCode::SUCCESS)
}

async fn migrate() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let pair_applied = match &pool {
        DbPool::Postgres(p) => adapters::database::postgres::run_migrations(p, &root)
            .await
            .map_err(db_err)?,
        DbPool::MySql(p) => adapters::database::mysql::run_migrations(p, &root)
            .await
            .map_err(db_err)?,
    };
    for name in &pair_applied {
        println!("  + {name}");
    }
    println!("migrations applied.");
    Ok(ExitCode::SUCCESS)
}

/// Forward-only migrations already applied (the shared `_sqlx_migrations`
/// bookkeeping table — both drivers write it and both read it the same way).
async fn applied_versions(pool: &DbPool) -> Vec<i64> {
    match pool {
        DbPool::Postgres(p) => {
            sqlx::query_scalar(
                "SELECT version FROM _sqlx_migrations WHERE success ORDER BY version",
            )
            .fetch_all(p)
            .await
        }
        DbPool::MySql(p) => {
            sqlx::query_scalar(
                "SELECT version FROM _sqlx_migrations WHERE success ORDER BY version",
            )
            .fetch_all(p)
            .await
        }
    }
    .unwrap_or_default()
}

/// Pair migrations already applied (the shared `eghil_migrations` table).
async fn applied_pair_names(pool: &DbPool) -> Vec<String> {
    match pool {
        DbPool::Postgres(p) => {
            sqlx::query_scalar("SELECT migration FROM eghil_migrations ORDER BY migration")
                .fetch_all(p)
                .await
        }
        DbPool::MySql(p) => {
            sqlx::query_scalar("SELECT migration FROM eghil_migrations ORDER BY migration")
                .fetch_all(p)
                .await
        }
    }
    .unwrap_or_default()
}

/// Pair migrations present in the tree for the connected driver, as
/// `(name, up_sql)`. The two crates define their own `PairMigration`, so this
/// collapses them to a driver-agnostic shape; a scan failure is fatal, because
/// silently returning zero pairs would render every pair as "nothing to do".
fn scanned_pair_sql(root: &Path, pool: &DbPool) -> anyhow::Result<Vec<(String, String)>> {
    let pairs: Vec<(String, String)> = match pool {
        DbPool::Postgres(_) => adapters::database::postgres::pairs::scan_pairs(root)
            .map_err(db_err)?
            .into_iter()
            .map(|p| (p.migration, p.up_sql))
            .collect(),
        DbPool::MySql(_) => adapters::database::mysql::pairs::scan_pairs(root)
            .map_err(db_err)?
            .into_iter()
            .map(|p| (p.migration, p.up_sql))
            .collect(),
    };
    Ok(pairs)
}

/// Pair migration names present in the tree for the connected driver.
fn scanned_pair_names(root: &Path, pool: &DbPool) -> anyhow::Result<Vec<String>> {
    Ok(scanned_pair_sql(root, pool)?
        .into_iter()
        .map(|(name, _)| name)
        .collect())
}

async fn migrate_status() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let applied = applied_versions(&pool).await;
    // B-31: each driver lists its OWN embedded set (database/migrations vs
    // database/migrations-mysql); the applied bookkeeping table is shared.
    let migrator = match &pool {
        DbPool::Postgres(_) => migrator(&root)?,
        DbPool::MySql(_) => mysql_migrator(&root)?,
    };
    let mut pending = 0usize;
    for migration in migrator.iter() {
        let is_applied = applied.contains(&migration.version);
        if !is_applied {
            pending += 1;
        }
        println!(
            "  {:<8} {:<16} {}",
            if is_applied { "applied" } else { "PENDING" },
            migration.version,
            migration.description
        );
    }
    // Wave 5: rollback-capable pairs (eghil_migrations may not exist yet —
    // status stays read-only, so a missing bookkeeping table just means
    // every pair is pending). B-31 Phase C: both drivers share one pairs
    // directory and one bookkeeping table, so the listing is driver-agnostic
    // — only the connection (and which crate scans) changes.
    let pair_applied = applied_pair_names(&pool).await;
    let scanned = scanned_pair_names(&root, &pool)?;
    for pair in scanned {
        let is_applied = pair_applied.contains(&pair);
        if !is_applied {
            pending += 1;
        }
        println!(
            "  {:<8} {} (pair)",
            if is_applied { "applied" } else { "PENDING" },
            pair
        );
    }
    println!("{pending} pending migration(s).");
    Ok(ExitCode::SUCCESS)
}

// ----------------------------------------------------- migrate:plan (Wave M3)
//
// The expand-and-contract rule lives in `docs/rust/10-STRUCTURE-AND-GUIDELINES.md`
// (Process Guidelines):
//
//   "add nullable/with-default -> backfill -> switch reads -> drop old in
//    NEXT release; CREATE INDEX CONCURRENTLY; no table rewrite locks during
//    business hours."
//
// Until this command it was prose only — nothing inspected a migration before
// running it (verification-doc finding 22: "Documented practice, no
// tooling"). This is the tooling half: report what `eghil migrate` WOULD
// apply, and check that pending set against the rule. It is read-only by
// construction — it issues the same two SELECTs `migrate:status` does and runs
// no DDL of any kind.

/// One expand-and-contract finding. Advisory findings are printed but do not
/// fail the command; fatal ones do.
#[derive(Debug)]
struct PlanFinding {
    code: &'static str,
    advisory: bool,
    message: String,
}

/// Collapse runs of whitespace so multi-line DDL still matches a substring
/// search. The console has no `regex` dependency and a span scan needs none.
fn ws_norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Does this (upper-cased, whitespace-normalised) SQL build an index?
fn has_index_ddl(upper: &str) -> bool {
    upper.contains("CREATE INDEX") || upper.contains("CREATE UNIQUE INDEX")
}

/// Scan one migration's SQL against the documented expand-and-contract rule.
///
/// `postgres` gates the check that only means something on PostgreSQL: MySQL
/// has no `CREATE INDEX CONCURRENTLY`, so reporting its absence there would be
/// a defect in this command rather than in the migration.
fn plan_scan(sql: &str, postgres: bool) -> Vec<PlanFinding> {
    let mut out = Vec::new();
    let upper = ws_norm(&sql.to_uppercase());

    // EAC-001 — expand and contract shipped in one release. The rule drops the
    // old column in the NEXT release, so a file that both adds and drops is
    // doing both halves at once and breaks readers still on the old schema. A
    // drop-only migration is fine: that IS the next release.
    if upper.contains("ADD COLUMN")
        && (upper.contains("DROP COLUMN") || upper.contains("DROP TABLE"))
    {
        out.push(PlanFinding {
            code: "EAC-001",
            advisory: false,
            message: "adds a column and drops one in the same migration; the old column is dropped in the NEXT release".into(),
        });
    }

    // EAC-002 — `CREATE INDEX CONCURRENTLY` cannot run inside a transaction,
    // and sqlx wraps each migration in one unless the file starts with
    // `-- no-transaction` (sqlx-core src/migrate/source.rs:127). Without that
    // header the migration errors at apply time, so this is not advisory.
    if upper.contains("CONCURRENTLY") && !sql.starts_with("-- no-transaction") {
        out.push(PlanFinding {
            code: "EAC-002",
            advisory: false,
            message: "uses CONCURRENTLY without a `-- no-transaction` first line; Postgres refuses it inside the transaction sqlx wraps each migration in".into(),
        });
    }

    // EAC-003 — advisory on purpose. Every migration already in the tree builds
    // its indexes without CONCURRENTLY (measured: 9 of 9 on each driver), so a
    // fatal verdict here would condemn applied history instead of new work and
    // fail CI for a change nobody is making.
    if postgres && !upper.contains("CONCURRENTLY") && has_index_ddl(&upper) {
        out.push(PlanFinding {
            code: "EAC-003",
            advisory: true,
            message: "CREATE INDEX without CONCURRENTLY holds a table lock while it builds; the rule asks for CONCURRENTLY (which needs `-- no-transaction`)".into(),
        });
    }

    // EAC-004 — the rule's first clause, "add nullable/with-default". A column
    // added NOT NULL with no DEFAULT forces a table rewrite to fill it, which
    // is the very lock the same rule forbids during business hours. The
    // column definition is read only up to the next CHECK/CONSTRAINT, so an
    // inline `CHECK (x IS NOT NULL)` naming another column cannot be mistaken
    // for a missing default.
    for stmt in upper.split(';') {
        if !stmt.contains("ADD COLUMN") {
            continue;
        }
        for clause in stmt.split("ADD COLUMN").skip(1) {
            let end = clause
                .find("CHECK ")
                .or_else(|| clause.find("CONSTRAINT "))
                .unwrap_or(clause.len());
            let decl = &clause[..end];
            if decl.contains("NOT NULL") && !decl.contains("DEFAULT") {
                out.push(PlanFinding {
                    code: "EAC-004",
                    advisory: false,
                    message: "adds a NOT NULL column with no DEFAULT; the rule asks for nullable or with-default, and filling it rewrites the table".into(),
                });
                break;
            }
        }
    }

    out
}

async fn migrate_plan() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let postgres = matches!(pool, DbPool::Postgres(_));
    let applied = applied_versions(&pool).await;
    // Same embedded sets `migrate:status` reads (B-31: each driver lists its
    // OWN directory), so this plan cannot disagree with what `migrate` would do.
    let migrator = match &pool {
        DbPool::Postgres(_) => migrator(&root)?,
        DbPool::MySql(_) => mysql_migrator(&root)?,
    };

    println!("eghil migrate:plan — read-only; applies nothing and drops nothing");
    println!(
        "  driver: {}   source: {}",
        if postgres { "postgres" } else { "mysql" },
        if postgres {
            "database/migrations"
        } else {
            "database/migrations-mysql"
        }
    );

    // (label, pending SQL) in apply order.
    let mut pending: Vec<(String, String)> = Vec::new();
    for migration in migrator.iter() {
        if !applied.contains(&migration.version) {
            pending.push((
                format!("v{}  {}", migration.version, migration.description),
                migration.sql.to_string(),
            ));
        }
    }
    let pair_applied = applied_pair_names(&pool).await;
    for (name, up_sql) in scanned_pair_sql(&root, &pool)? {
        if !pair_applied.contains(&name) {
            pending.push((format!("{name}  (pair)"), up_sql));
        }
    }

    if pending.is_empty() {
        println!("  [ok] nothing pending — the database is up to date");
        return Ok(ExitCode::SUCCESS);
    }

    println!("  plan ({} to apply, in order):", pending.len());
    for (label, _) in &pending {
        println!("    + apply {label}");
    }

    // Expand-and-contract, over exactly the set above. Applied migrations are
    // deliberately NOT scanned: they are history, and a verdict you cannot act
    // on is noise rather than a gate.
    println!("  expand/contract (docs/rust/10-STRUCTURE-AND-GUIDELINES.md):");
    let mut fatal = 0usize;
    let mut advisory = 0usize;
    for (label, sql) in &pending {
        for f in plan_scan(sql, postgres) {
            if f.advisory {
                advisory += 1;
                println!("    [??] {} {}: {}", f.code, label, f.message);
            } else {
                fatal += 1;
                println!("    [!!] {} {}: {}", f.code, label, f.message);
            }
        }
    }
    if fatal == 0 && advisory == 0 {
        println!("    [ok] no expand-and-contract violations in the pending set");
    } else {
        println!(
            "  {} fatal, {} advisory finding(s) over {} pending migration(s)",
            fatal,
            advisory,
            pending.len()
        );
    }

    if fatal == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

async fn migrate_fresh() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    refuse_destructive_outside_dev_test("migrate:fresh", cfg.app.env)?;
    if std::env::var_os("EGHIL_FORCE").is_none()
        && !confirm("migrate:fresh DROPS the public schema and re-runs every migration. Continue?")
    {
        anyhow::bail!("aborted (set EGHIL_FORCE=1 to skip the prompt in scripts)");
    }
    let pool = db_pool(&root).await?;
    // The schema drop happens outside the migration lock (fresh is dev/test
    // only and confirmed); the migration run that follows locks inside
    // run_migrations — locking here too would deadlock against it on a
    // second connection.
    match &pool {
        DbPool::Postgres(p) => {
            sqlx::query("DROP SCHEMA public CASCADE")
                .execute(p)
                .await
                .map_err(|e| anyhow::anyhow!("drop schema: {e}"))?;
            sqlx::query("CREATE SCHEMA public")
                .execute(p)
                .await
                .map_err(|e| anyhow::anyhow!("create schema: {e}"))?;
        }
        DbPool::MySql(p) => {
            // B-31: MySQL has no cascadeable schema inside a database — drop
            // every table (bookkeeping included) with FK checks off, then the
            // forward run rebuilds from zero. Dev/test only, like pg.
            //
            // Phase H: FOREIGN_KEY_CHECKS is SESSION-scoped, so the switch
            // and every DROP must share ONE pooled connection — as pooled
            // checkouts the SET never reached the drops and MySQL refused the
            // first FK-referenced table (error 3730 on `memberships`). The
            // held-connection shape matches migrate_rollback below.
            let mut conn = p
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("drop schema: connect: {e}"))?;
            sqlx::query("SET FOREIGN_KEY_CHECKS = 0")
                .execute(&mut *conn)
                .await
                .map_err(|e| anyhow::anyhow!("drop schema: {e}"))?;
            let tables: Vec<String> = sqlx::query_scalar(
                "SELECT table_name FROM information_schema.tables WHERE table_schema = DATABASE()",
            )
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| anyhow::anyhow!("list tables: {e}"))?;
            for table in &tables {
                sqlx::query(&format!("DROP TABLE IF EXISTS `{table}`"))
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| anyhow::anyhow!("drop table {table}: {e}"))?;
            }
            sqlx::query("SET FOREIGN_KEY_CHECKS = 1")
                .execute(&mut *conn)
                .await
                .map_err(|e| anyhow::anyhow!("restore FK checks: {e}"))?;
        }
    }
    let pair_applied = match &pool {
        DbPool::Postgres(p) => adapters::database::postgres::run_migrations(p, &root)
            .await
            .map_err(db_err)?,
        DbPool::MySql(p) => adapters::database::mysql::run_migrations(p, &root)
            .await
            .map_err(db_err)?,
    };
    for name in &pair_applied {
        println!("  + {name}");
    }
    println!("schema dropped, recreated and migrated.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: revert the last `steps` migration batches (pair migrations only;
/// legacy single-file migrations stay forward-only). Not env-gated: rollback
/// is the bounded recovery op (`--step`, default 1).
async fn migrate_rollback(steps: u32) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    // Session-scoped lock on both drivers (`pg_advisory_lock(7259)` /
    // `GET_LOCK('eghil:migrate')`): acquire, roll back, and release on one
    // pooled connection (a concurrent migrate serializes instead of
    // interleaving). The MySQL pair runs without a transaction — DDL
    // auto-commits — so a failure reports which statements already ran.
    let reverted = match pool {
        DbPool::Postgres(pool) => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("migrate: connect: {e}"))?;
            adapters::database::postgres::acquire_migration_lock(&mut *conn)
                .await
                .map_err(db_err)?;
            let outcome =
                adapters::database::postgres::pairs::rollback(&mut *conn, &root, steps).await;
            let released = adapters::database::postgres::release_migration_lock(&mut *conn).await;
            let reverted = outcome.map_err(db_err)?;
            released.map_err(db_err)?;
            reverted
        }
        DbPool::MySql(pool) => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("migrate: connect: {e}"))?;
            adapters::database::mysql::acquire_migration_lock(&mut *conn)
                .await
                .map_err(db_err)?;
            let outcome =
                adapters::database::mysql::pairs::rollback(&mut *conn, &root, steps).await;
            let released = adapters::database::mysql::release_migration_lock(&mut *conn).await;
            let reverted = outcome.map_err(db_err)?;
            released.map_err(db_err)?;
            reverted
        }
    };
    if reverted.is_empty() {
        println!("nothing to roll back ({steps} batch(es) requested).");
        return Ok(ExitCode::SUCCESS);
    }
    for name in &reverted {
        println!("  - {name}");
    }
    println!(
        "rolled back {} pair migration(s); forward-only singles untouched.",
        reverted.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// §7 (Phase 4): everything `eghil promote`/`eghil rollback` drive, wired once.
///
/// The five dimension ports live in `eghil-deployment` (Enterprise class,
/// which may reach neither `Data` nor `Extension`); this is the Tools-class
/// composition root that supplies the concrete adapters.
struct PromotionWiring {
    executor: Arc<eghil_deployment::rollback::RollbackExecutor>,
    config: Arc<promotion::ConfigAdapter>,
    events: Arc<promotion::EventAdapter>,
    pool: DbPool,
}

/// Build the wiring against `db` — either driver (B-31 Phase F). The pooled
/// ports below (events, migration adapter, health probes) dispatch on
/// `DbPool`, the same enum every other console command selects on; Phase 4
/// wired `PgPool` directly and this function used to refuse MySQL — the
/// last pg-only code path in either console (the refusal helper is deleted
/// with it).
fn wire_promotion(root: &Path, db: &DbPool) -> anyhow::Result<PromotionWiring> {
    let config =
        Arc::new(promotion::ConfigAdapter::boot(root).map_err(|e| anyhow::anyhow!("{e}"))?);
    let events = Arc::new(promotion::EventAdapter::new(db.clone()));
    let modules = promotion::ModulePinAdapter::new(root);
    // No application `JobRegistry`: the CLI does not link application
    // handlers (same posture as `eghil call`). The queue itself is still
    // consulted — see `JobAdapter`'s doc for why both sources matter.
    let jobs = Arc::new(promotion::JobAdapter::new(
        job_store_admin(db),
        Arc::new(eghil_jobs::JobRegistry::new()),
    ));
    let migrations = promotion::MigrationAdapter::new(root.to_path_buf(), db.clone());

    let executor = Arc::new(eghil_deployment::rollback::RollbackExecutor::new(
        config.clone(),
        Arc::new(migrations),
        Arc::new(modules),
        jobs,
        events.clone(),
    ));
    Ok(PromotionWiring {
        executor,
        config,
        events,
        pool: db.clone(),
    })
}

/// `eghil promote` (§7.2): run the four-stage pipeline against the plan,
/// checkpointing first and letting the pipeline auto-rollback on a failed
/// health gate.
async fn promote(plan: Option<String>, dry_run: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let plan_path = promotion::resolve(&root, plan.as_deref(), promotion::PLAN_PATH);
    let artifact = promotion::load_plan(&plan_path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let checkpoint_path = promotion::resolve(&root, None, promotion::CHECKPOINT_PATH);

    let db = db_pool(&root).await?;
    let wiring = wire_promotion(&root, &db)?;

    let probes = promotion::promotion_probes(
        &root,
        wiring.pool.clone(),
        artifact.target.db_version,
        wiring.config.clone(),
        wiring.events.clone(),
    );
    let pipeline = eghil_deployment::promote::PromotionPipeline::new(
        wiring.executor.clone(),
        probes,
        // **F-10**: the promotion's concurrency lock — a file on the
        // release volume ✓, so a second operator (or a second host that
        // can see the release ✓) is told the promotion is running ✓
        // instead of interleaving with it ✓.
        std::sync::Arc::new(eghil_deployment::lock::FilePromotionLock::new(&root)),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;

    if dry_run {
        println!("plan:       {}", plan_path.display());
        println!("release:    {}", artifact.release);
        println!(
            "target:     {}",
            serde_json::to_string_pretty(&artifact.target).map_err(|e| anyhow::anyhow!("{e}"))?
        );
        println!("stages:     post-deploy -> post-migrate -> post-traffic -> canary");
        println!("checkpoint: {}", checkpoint_path.display());
        return Ok(ExitCode::SUCCESS);
    }

    // §7.2 `create_checkpoint`, taken BEFORE anything moves and persisted so
    // a later `eghil rollback` restores exactly this state.
    let checkpoint = wiring
        .executor
        .checkpoint()
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    promotion::save_checkpoint(&checkpoint_path, &checkpoint)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("checkpoint -> {}", checkpoint_path.display());

    let state = pipeline
        .promote(artifact.clone())
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    println!(
        "promoted {} ({:?}); checkpoint retained at {}",
        artifact.release,
        state,
        checkpoint_path.display()
    );
    Ok(ExitCode::SUCCESS)
}

/// `eghil rollback` (§7.1): restore every dimension to the saved checkpoint.
async fn rollback(checkpoint: Option<String>, dry_run: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let checkpoint_path =
        promotion::resolve(&root, checkpoint.as_deref(), promotion::CHECKPOINT_PATH);
    let target =
        promotion::load_checkpoint(&checkpoint_path).map_err(|e| anyhow::anyhow!("{e}"))?;

    if dry_run {
        println!("checkpoint: {}", checkpoint_path.display());
        println!(
            "{}",
            serde_json::to_string_pretty(&target).map_err(|e| anyhow::anyhow!("{e}"))?
        );
        return Ok(ExitCode::SUCCESS);
    }

    let db = db_pool(&root).await?;
    let wiring = wire_promotion(&root, &db)?;

    // The read-only job/event guards run first inside `rollback`, so an
    // incompatible target refuses with NOTHING half-moved — the error below
    // is that refusal, not a partial rollback.
    let report = wiring
        .executor
        .rollback(&target)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    println!("config -> revision {}", report.config_version);
    if report.migrations_rolled_back {
        for name in &report.reverted {
            println!("  - {name}");
        }
    } else {
        println!("migrations: untouched (checkpoint carried no schema watermark)");
    }
    println!(
        "module pins rewritten: {} | guards: jobs ok, events ok",
        report.pins_written
    );
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: revert every applied pair migration (dev/test only — mirrors
/// migrate:fresh's gate; `migrate` rebuilds what this drops).
async fn migrate_reset() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    refuse_destructive_outside_dev_test("migrate:reset", cfg.app.env)?;
    if std::env::var_os("EGHIL_FORCE").is_none()
        && !confirm(
            "migrate:reset reverts EVERY applied pair migration (schema objects drop). Continue?",
        )
    {
        anyhow::bail!("aborted (set EGHIL_FORCE=1 to skip the prompt in scripts)");
    }
    let pool = db_pool(&root).await?;
    let reverted = match pool {
        DbPool::Postgres(pool) => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("migrate: connect: {e}"))?;
            adapters::database::postgres::acquire_migration_lock(&mut *conn)
                .await
                .map_err(db_err)?;
            let outcome = adapters::database::postgres::pairs::reset(&mut *conn, &root).await;
            let released = adapters::database::postgres::release_migration_lock(&mut *conn).await;
            let reverted = outcome.map_err(db_err)?;
            released.map_err(db_err)?;
            reverted
        }
        DbPool::MySql(pool) => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("migrate: connect: {e}"))?;
            adapters::database::mysql::acquire_migration_lock(&mut *conn)
                .await
                .map_err(db_err)?;
            let outcome = adapters::database::mysql::pairs::reset(&mut *conn, &root).await;
            let released = adapters::database::mysql::release_migration_lock(&mut *conn).await;
            let reverted = outcome.map_err(db_err)?;
            released.map_err(db_err)?;
            reverted
        }
    };
    for name in &reverted {
        println!("  - {name}");
    }
    println!(
        "reset: reverted {} pair migration(s); run migrate to rebuild.",
        reverted.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: rollback `steps` batches then re-apply (dev/test only — the
/// rollback window drops schema objects before recreating them).
async fn migrate_refresh(steps: u32) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    refuse_destructive_outside_dev_test("migrate:refresh", cfg.app.env)?;
    if std::env::var_os("EGHIL_FORCE").is_none()
        && !confirm(&format!(
            "migrate:refresh rolls back {steps} batch(es) (schema objects drop) and re-applies. Continue?"
        ))
    {
        anyhow::bail!("aborted (set EGHIL_FORCE=1 to skip the prompt in scripts)");
    }
    let pool = db_pool(&root).await?;
    // One lock across rollback + re-apply so no run interleaves between the
    // two phases (session-scoped on both drivers).
    let outcome = match pool {
        DbPool::Postgres(pool) => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("migrate: connect: {e}"))?;
            adapters::database::postgres::acquire_migration_lock(&mut *conn)
                .await
                .map_err(db_err)?;
            let outcome =
                match adapters::database::postgres::pairs::rollback(&mut *conn, &root, steps).await
                {
                    Err(e) => Err(e),
                    Ok(reverted) => {
                        match adapters::database::postgres::run_migrations_held(&mut *conn, &root)
                            .await
                        {
                            Ok(pair_applied) => Ok((reverted, pair_applied)),
                            Err(e) => Err(e),
                        }
                    }
                };
            let released = adapters::database::postgres::release_migration_lock(&mut *conn).await;
            let outcome = outcome.map_err(db_err)?;
            released.map_err(db_err)?;
            outcome
        }
        DbPool::MySql(pool) => {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|e| anyhow::anyhow!("migrate: connect: {e}"))?;
            adapters::database::mysql::acquire_migration_lock(&mut *conn)
                .await
                .map_err(db_err)?;
            let outcome = match adapters::database::mysql::pairs::rollback(&mut *conn, &root, steps)
                .await
            {
                Err(e) => Err(e),
                Ok(reverted) => {
                    match adapters::database::mysql::run_migrations_held(&mut *conn, &root).await {
                        Ok(pair_applied) => Ok((reverted, pair_applied)),
                        Err(e) => Err(e),
                    }
                }
            };
            let released = adapters::database::mysql::release_migration_lock(&mut *conn).await;
            let outcome = outcome.map_err(db_err)?;
            released.map_err(db_err)?;
            outcome
        }
    };
    let (reverted, pair_applied) = outcome;
    for name in &reverted {
        println!("  - {name}");
    }
    for name in &pair_applied {
        println!("  + {name}");
    }
    println!(
        "refresh: reverted {} migration(s), applied {} pair migration(s).",
        reverted.len(),
        pair_applied.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: create the pair bookkeeping table without running files.
async fn migrate_install() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    // Same table name and columns on both drivers (B-31 Phase C): the
    // bookkeeping table is driver-owned, the statement is identical.
    match &pool {
        DbPool::Postgres(p) => adapters::database::postgres::pairs::install(p)
            .await
            .map_err(db_err)?,
        DbPool::MySql(p) => adapters::database::mysql::pairs::install(p)
            .await
            .map_err(db_err)?,
    }
    println!(
        "{} bookkeeping table ready (no migration files run).",
        adapters::database::postgres::pairs::PAIRS_TABLE
    );
    Ok(ExitCode::SUCCESS)
}

// --------------------------------------------------------------------- seed

/// The seed environment gate (F-7): seeders write real rows, so they run
/// only in dev/test. Staging and production are refused — the same posture
/// `migrate:refresh` applies, and the same one the truncate path enforces in
/// the store. Without it, `eghil seed` against a production `DATABASE_URL`
/// would populate a live database.
fn refuse_seed_outside_dev_test(env: Environment) -> anyhow::Result<()> {
    if env.is_prod() || matches!(env, Environment::Staging) {
        anyhow::bail!("seed refuses to run outside dev/test");
    }
    Ok(())
}

/// The **destructive** commands refuse outside dev/test — the same posture
/// as `eghil seed` ✓, extracted so every gate is unit-testable ✓ (the
/// destructive migrations drop the schema ✓, the queue purge drops the
/// jobs ✓, and neither may run in staging or production ✓).
fn refuse_destructive_outside_dev_test(command: &str, env: Environment) -> anyhow::Result<()> {
    if env.is_prod() || matches!(env, Environment::Staging) {
        anyhow::bail!("{command} refuses to run outside dev/test");
    }
    Ok(())
}

async fn seed(only: Option<String>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    refuse_seed_outside_dev_test(cfg.app.env)?;
    let pool = db_pool(&root).await?;
    let only: Option<Vec<String>> = only.map(|list| {
        list.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    });
    // B-31: driver-selected registry — each fabric runs its own seeder set
    // (the SeedReport types are per-crate, so the pass normalizes the two
    // `(inserted, skipped)` pairs before rendering).
    let results: Vec<(String, (u64, u64))> = match &pool {
        DbPool::Postgres(p) => {
            let mut registry = adapters::database::postgres::SeederRegistry::new();
            registry
                .register(Arc::new(adapters::database::postgres::DevTenantSeeder))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            registry
                .run(p, only.as_deref())
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .into_iter()
                .map(|(name, report)| (name, (report.inserted, report.skipped)))
                .collect()
        }
        DbPool::MySql(p) => {
            let mut registry = adapters::database::mysql::SeederRegistry::new();
            registry
                .register(Arc::new(adapters::database::mysql::DevTenantSeeder))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            registry
                .run(p, only.as_deref())
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .into_iter()
                .map(|(name, report)| (name, (report.inserted, report.skipped)))
                .collect()
        }
    };
    for (name, (inserted, skipped)) in &results {
        println!("  {name}: inserted={inserted} skipped={skipped}");
    }
    println!("seed complete ({} seeder(s)).", results.len());
    Ok(ExitCode::SUCCESS)
}

// --------------------------------------------------------- config and keys

fn key_generate() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let key = eghil_config::keys::generate_app_key();
    let cfg_path = config_path(&root);
    let dir = eghil_config::dotenv::config_dir_of(&cfg_path);
    let env_file = dir.join(".env");
    let mut lines: Vec<String> = std::fs::read_to_string(&env_file)
        .map(|raw| raw.lines().map(String::from).collect())
        .unwrap_or_default();
    let mut replaced = false;
    for entry in lines.iter_mut() {
        if entry.starts_with("EGHIL_APP_KEY=") {
            *entry = format!("EGHIL_APP_KEY={key}");
            replaced = true;
        }
    }
    if !replaced {
        lines.push(format!("EGHIL_APP_KEY={key}"));
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&env_file, lines.join("\n") + "\n")?;
    println!("application key set successfully ({}).", env_file.display());
    Ok(ExitCode::SUCCESS)
}

fn config_dump() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    println!("{}", serde_json::to_string_pretty(&cfg.redacted_json())?);
    Ok(ExitCode::SUCCESS)
}

fn cache_clear() -> anyhow::Result<ExitCode> {
    println!("cache: nothing to clear — platform caches are in-process per node (MemoryCache).");
    println!("Restart api/worker processes to reset them.");
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------- config cache (Wave 4)

/// Wave 4 Phase 5: write the frozen effective config + content hash to
/// storage/framework/config.json. Boot re-derives the effective config and
/// hash-checks the artifact (drift-refuse, identical to route:cache).
fn config_cache() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    config_cache_at(&root)
}

/// Testable core of config:cache against an explicit workspace root.
fn config_cache_at(root: &Path) -> anyhow::Result<ExitCode> {
    let cfg = load_config(root)?.freeze();
    let json = cfg.cache_json();
    let artifact = eghil_registry::ConfigCacheArtifact {
        abi: eghil_registry::CONFIG_CACHE_ABI,
        config_hash: eghil_registry::config_hash(&json),
        config: json,
    };
    let path = eghil_registry::config_cache_path(root);
    artifact
        .write(&path)
        .map_err(|e| anyhow::anyhow!("config cache write failed: {e}"))?;
    let rel = path.strip_prefix(root).unwrap_or(&path);
    println!("  + {} (hash {})", rel.display(), artifact.config_hash);
    println!("config cache written. Boot now pins on this artifact; re-run after config changes or use config:clear.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 4 Phase 5: delete the config cache artifact (boot reads the live
/// config without the drift pin).
fn config_clear() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    config_clear_at(&root)
}

/// Phase 3 §4.1: validate + report for the hot-reload path.
fn config_reload() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    config_reload_at(&root)
}

/// Testable core of config:reload against an explicit workspace root:
/// schema-gate the load (invalid config errors out — exit non-zero),
/// hash the effective config, and diff against the pinned artifact.
fn config_reload_at(root: &Path) -> anyhow::Result<ExitCode> {
    let started = std::time::Instant::now();
    let cfg = load_config(root)?.freeze();
    let json = cfg.cache_json();
    let hash = eghil_registry::config_hash(&json);
    let elapsed = started.elapsed();
    println!(
        "config valid (schema gate passed) in {}ms",
        elapsed.as_millis()
    );
    println!("  effective hash: {hash}");
    let path = eghil_registry::config_cache_path(root);
    match eghil_registry::ConfigCacheArtifact::load(&path)
        .map_err(|e| anyhow::anyhow!("config cache unreadable: {e}"))?
    {
        None => {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            println!(
                "  pin: absent ({}) — boot and reloads read the live config",
                rel.display()
            );
        }
        Some(artifact) => {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            if artifact.config_hash == hash {
                println!(
                    "  pin: {rel} matches — running servers already serve this revision",
                    rel = rel.display()
                );
            } else {
                println!(
                    "  pin: {} is STALE (pinned {}, live {hash}) — re-run config:cache to re-pin, or config:clear to drop it",
                    rel.display(),
                    artifact.config_hash
                );
            }
        }
    }
    println!("reload report done — a running server swaps to this revision without a restart.");
    Ok(ExitCode::SUCCESS)
}

/// Testable core of config:clear against an explicit workspace root.
fn config_clear_at(root: &Path) -> anyhow::Result<ExitCode> {
    let path = eghil_registry::config_cache_path(root);
    if path.exists() {
        std::fs::remove_file(&path)?;
        let rel = path.strip_prefix(root).unwrap_or(&path);
        println!("  - {}", rel.display());
        println!("config cache cleared; boot reads the live config.");
    } else {
        println!("no config cache present ({}).", path.display());
    }
    Ok(ExitCode::SUCCESS)
}

/// Known top-level config sections for `eghil config:show` lookups.
const CONFIG_SECTIONS: &[&str] = &[
    "app",
    "database",
    "auth",
    "otp",
    "storage",
    "limits",
    "telemetry",
    "views",
    "http",
    "mail",
    "i18n",
    "security",
    "identity",
];

/// Wave 4 Phase 5: print one config section with every secret redacted
/// (`--json` for JSON, TOML otherwise).
fn config_show(key: &str, json: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    println!("{}", config_show_text(&root, key, json)?);
    Ok(ExitCode::SUCCESS)
}

/// Testable core of config:show: renders one section of the redacted config.
fn config_show_text(root: &Path, key: &str, json: bool) -> anyhow::Result<String> {
    let cfg = load_config(root)?;
    let redacted = cfg.redacted_json();
    let Some(section) = redacted.get(key) else {
        anyhow::bail!(
            "unknown config section {key:?}; known sections: {}",
            CONFIG_SECTIONS.join(", ")
        );
    };
    if section.is_null() {
        anyhow::bail!("config section {key:?} is not configured");
    }
    if json {
        return Ok(serde_json::to_string_pretty(section)?);
    }
    toml::to_string_pretty(section).map_err(|e| {
        anyhow::anyhow!("section {key:?} is not TOML-renderable ({e}); retry with --json")
    })
}

/// Wave 4 Phase 5 (`eghil env`): environment summary — the config file the
/// layering resolved, redacted key facts and the config-cache pin state.
fn env_summary() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    print!("{}", env_summary_text(&root)?);
    Ok(ExitCode::SUCCESS)
}

/// Testable core of `eghil env` (returns the summary instead of printing).
fn env_summary_text(root: &Path) -> anyhow::Result<String> {
    let cfg_path = config_path(root);
    let cfg = load_config(root)?;
    let mut out = String::new();
    out.push_str(&format!("environment: {}\n", cfg.app.env.as_str()));
    // The active profile: the configuration RECORDS the effective profile
    // (the environment wins, the file's own name is the fallback), so the
    // operator sees the preset the instance actually runs.
    let profile = cfg.app.profile.clone();
    if profile.is_empty() {
        out.push_str("profile: (none)\n");
    } else {
        out.push_str(&format!("profile: {profile}\n"));
    }
    out.push_str(&format!(
        "app: {} (listen {})\n",
        cfg.app.name, cfg.app.listen
    ));
    out.push_str(&format!("config file: {}\n", cfg_path.display()));
    match cfg.database.as_ref() {
        Some(db) => out.push_str(&format!(
            "database: {} (max_connections {}, run_migrations {})\n",
            eghil_config::mask_url_password(&db.url),
            db.max_connections,
            db.run_migrations
        )),
        None => out.push_str("database: not configured\n"),
    }
    out.push_str(&format!("otp: {}\n", cfg.otp.provider));
    // The cache driver the deployment selects: the operator must be able to
    // see WHICH infrastructure the instance is configured to use (and a
    // reload can change it without a restart).
    out.push_str(&format!(
        "cache: driver={} endpoint={}\n",
        cfg.cache.driver.as_str(),
        cfg.cache
            .redis_url
            .as_deref()
            .map(eghil_config::mask_url_password)
            .unwrap_or_else(|| "(none)".to_string())
    ));
    let disks = if cfg.storage.disks.is_empty() {
        "(none)".to_string()
    } else {
        cfg.storage
            .disks
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(",")
    };
    out.push_str(&format!(
        "storage: endpoint={} bucket={} default={} disks={}\n",
        cfg.storage.endpoint, cfg.storage.bucket, cfg.storage.default, disks
    ));
    out.push_str(&format!(
        "limits: default_monthly_operations={}\n",
        cfg.limits.default_monthly_operations
    ));
    out.push_str(&format!(
        "views: {} path(s), cache_dir={}\n",
        cfg.views.paths.len(),
        cfg.views.cache_dir.as_deref().unwrap_or("(disabled)")
    ));
    out.push_str(&format!(
        "http: problem_json={} encrypt_cookies={}\n",
        cfg.http.problem_json, cfg.http.encrypt_cookies
    ));
    out.push_str(&format!(
        "i18n: default={} paths={}\n",
        cfg.i18n.default,
        cfg.i18n.paths.join(",")
    ));
    out.push_str(&format!(
        "gates: require_verified_email={} debug={}\n",
        cfg.app.require_verified_email, cfg.app.debug
    ));
    out.push_str(&format!(
        "secrets: app.key={} auth.jwt_secret={}\n",
        secret_state(cfg.app.key.as_str()),
        secret_state(cfg.auth.jwt_secret.as_str())
    ));
    let cache_path = eghil_registry::config_cache_path(root);
    match eghil_registry::ConfigCacheArtifact::load(&cache_path)
        .map_err(|e| anyhow::anyhow!("{e}"))?
    {
        Some(artifact) => out.push_str(&format!(
            "config cache: present (hash {})\n",
            artifact.config_hash
        )),
        None => out.push_str("config cache: not cached (run eghil config:cache)\n"),
    }
    Ok(out)
}

/// Redaction state of one secret for the `eghil env` summary.
fn secret_state(value: &str) -> &'static str {
    if value.is_empty() {
        "empty"
    } else if eghil_config::keys::is_placeholder(value) {
        "placeholder"
    } else {
        "set"
    }
}

// -------------------------------------------------------- cache:forget (Wave 4)

/// Wave 4 Phase 5 (`eghil cache:forget <key>`): remove exactly one cache key.
/// The caches that outlive a process are the framework disk artifacts
/// (routes, config) and the compiled view entries; in-process MemoryCache
/// keys belong to the running node (see cache:clear).
fn cache_forget(key: &str) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    cache_forget_at(&root, key)
}

/// Testable core of cache:forget against an explicit workspace root.
fn cache_forget_at(root: &Path, key: &str) -> anyhow::Result<ExitCode> {
    match key {
        "routes" => forget_artifact(root, eghil_registry::route_cache_path(root), key),
        "config" => forget_artifact(root, eghil_registry::config_cache_path(root), key),
        _ => {
            let Some(name) = key.strip_prefix("views:") else {
                anyhow::bail!(
                    "unknown cache key {key:?}; known keys: routes, config, views:<template>"
                );
            };
            if name.is_empty() {
                anyhow::bail!(
                    "cache key `views:` needs a template name (e.g. views:dashboard.index)"
                );
            }
            let engine = views_engine(root)?;
            let removed = engine
                .forget_cache(name)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            if removed {
                println!("cache: forgot {key}");
                return Ok(ExitCode::SUCCESS);
            }
            anyhow::bail!("cache key {key:?} not found (no compiled entry)")
        }
    }
}

/// Forget one single-file framework artifact (routes / config).
fn forget_artifact(root: &Path, path: std::path::PathBuf, key: &str) -> anyhow::Result<ExitCode> {
    if path.exists() {
        std::fs::remove_file(&path)?;
        let rel = path.strip_prefix(root).unwrap_or(&path);
        println!("cache: forgot {key} ({})", rel.display());
        Ok(ExitCode::SUCCESS)
    } else {
        anyhow::bail!("cache key {key:?} not found ({})", path.display())
    }
}

// -------------------------------------------------------------------- views

/// Wave 2: precompile every discoverable template under `[views].paths`
/// into the compiled cache (`[views].cache_dir`). Boot serves from this
/// cache (mtime + content hash), so a release runs view:cache after the
/// templates ship.
fn view_cache() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    view_cache_at(&root)
}

fn view_cache_at(root: &Path) -> anyhow::Result<ExitCode> {
    let engine = views_engine(root)?;
    // E1/C07: the build-time template lint runs before anything is
    // precompiled. A bound template that reads a root key outside `vm.*`
    // is a broken build, not a page that renders blank.
    let linted = engine
        .lint_roots_all()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("view:cache: {linted} templates linted (bound root reads, C07)");
    let cached = engine
        .precompile_all()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    match engine.config().cache_dir.as_ref() {
        Some(dir) => println!(
            "view:cache: {cached} templates compiled into {}",
            dir.display()
        ),
        None => println!(
            "view:cache: {cached} templates compiled (no [views] cache_dir; disk cache disabled)"
        ),
    }
    Ok(ExitCode::SUCCESS)
}

/// Wave 2: drop every compiled view cache entry — the in-process memo plus
/// the `*.json` artifacts under the cache dir. Boot recompiles on demand,
/// so a corrupt or stale entry never survives a clear.
fn view_clear() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    view_clear_at(&root)
}

fn view_clear_at(root: &Path) -> anyhow::Result<ExitCode> {
    let engine = views_engine(root)?;
    let cleared = engine.clear_cache().map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("view:clear: {cleared} compiled views cleared");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: `eghil optimize` warms every boot-pinning artifact in the
/// documented order (route:cache -> plan:cache -> config:cache -> view:cache)
/// and aborts on the first failure — a graph-gate refusal never proceeds to
/// plan, config or view, so a broken deploy fails fast instead of half-warm.
fn optimize() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    optimize_at(&root)
}

/// Testable core of optimize against an explicit workspace root.
fn optimize_at(root: &Path) -> anyhow::Result<ExitCode> {
    let code = route_cache_at(root)
        .map_err(|e| anyhow::anyhow!("optimize aborted at route:cache: {e:#}"))?;
    if code != ExitCode::SUCCESS {
        anyhow::bail!("optimize aborted at route:cache (graph gate refused the artifact)");
    }
    let code = plan_cache_at(root)
        .map_err(|e| anyhow::anyhow!("optimize aborted at plan:cache: {e:#}"))?;
    if code != ExitCode::SUCCESS {
        anyhow::bail!("optimize aborted at plan:cache");
    }
    let code = config_cache_at(root)
        .map_err(|e| anyhow::anyhow!("optimize aborted at config:cache: {e:#}"))?;
    if code != ExitCode::SUCCESS {
        anyhow::bail!("optimize aborted at config:cache");
    }
    let code = view_cache_at(root)
        .map_err(|e| anyhow::anyhow!("optimize aborted at view:cache: {e:#}"))?;
    if code != ExitCode::SUCCESS {
        anyhow::bail!("optimize aborted at view:cache");
    }
    println!("optimize: route, plan, config and view caches are warm.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: `eghil optimize:clear` removes all four boot-pinning artifacts.
/// Every step is attempted (a clear never leaves one cache behind because
/// another delete failed); the first error is reported afterwards.
fn optimize_clear() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    optimize_clear_at(&root)
}

/// Testable core of optimize:clear against an explicit workspace root.
fn optimize_clear_at(root: &Path) -> anyhow::Result<ExitCode> {
    let results = [
        route_clear_at(root),
        plan_clear_at(root),
        config_clear_at(root),
        view_clear_at(root),
    ];
    if let Some(err) = results.into_iter().find_map(Result::err) {
        return Err(err);
    }
    println!("optimize:clear: route, plan, config and view caches are cold.");
    Ok(ExitCode::SUCCESS)
}

/// Build the views engine from the loaded `[views]` section — the CLI twin
/// of the boot conversion in `eghil-demo`. The dependency matrix forbids
/// `application -> web`, so each consumer maps the plain-data section
/// itself (same rules: relative paths resolve against the workspace root,
/// empty paths fall back to resources/views).
///
/// MVA-002 (one roots truth): this engine must resolve EXACTLY the template
/// set the boot's engine does — the config paths, the platform-shipped view
/// root riding last (deduped, same as the boot), and the indexed package
/// view namespaces installed through the engine's shared installer.
fn views_engine(root: &Path) -> anyhow::Result<eghil_views::ViewsEngine> {
    let cfg = load_config(root)?;
    let env = cfg.app.env.as_str();
    let mut views_cfg = views_config(&cfg.views, root, env);
    let shipped = root.join("runtime/eghil-demo/views");
    if !views_cfg.paths.contains(&shipped) && shipped.is_dir() {
        views_cfg.paths.push(shipped);
    }
    let engine = eghil_views::ViewsEngine::new(views_cfg);
    for missing in engine.missing_roots() {
        eprintln!(
            "warning: configured view root does not exist: {}",
            missing.display()
        );
    }
    let mut namespaces = std::collections::HashMap::new();
    if let Ok(index) = eghil_registry::PackageIndex::load(root) {
        for entry in &index.package {
            let Ok(dir) = eghil_registry::PackageIndex::entry_dir(root, entry) else {
                // SEC-003: an entry naming a path outside the root has no views
                // to serve, and the graph compile refused that index already.
                continue;
            };
            namespaces.insert(entry.name.clone(), dir.join("views"));
        }
    }
    engine.install_package_view_namespaces(namespaces);
    Ok(engine)
}

fn views_config(
    section: &eghil_config::ViewsSection,
    root: &Path,
    env: &str,
) -> eghil_views::ViewsConfig {
    let resolve = |raw: &str| {
        let path = std::path::PathBuf::from(raw);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    };
    let mut paths: Vec<std::path::PathBuf> = section.paths.iter().map(|p| resolve(p)).collect();
    if paths.is_empty() {
        paths.push(root.join("resources/views"));
    }
    eghil_views::ViewsConfig {
        paths,
        cache_dir: section.cache_dir.as_deref().map(resolve),
        env: section.env.clone().unwrap_or_else(|| env.to_string()),
    }
}

// -------------------------------------------------------------- maintenance

/// The project profile a standalone `eghil new` writes.
struct ProjectProfile {
    name: String,
    db_driver: String,
    db_port: u16,
}

impl ProjectProfile {
    fn database_url(&self) -> String {
        if self.db_driver == "mysql" {
            format!(
                "mysql://root:eghil_dev_only@127.0.0.1:{}/eghil_dev_only",
                self.db_port
            )
        } else {
            format!(
                "postgres://eghil:eghil_dev_only@127.0.0.1:{}/eghil_dev_only",
                self.db_port
            )
        }
    }
}

fn read_project_profile(root: &Path) -> anyhow::Result<Option<ProjectProfile>> {
    let path = root.join("eghil.toml");
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let project = parsed.get("project");
    let database = parsed.get("database");
    let db_driver = database
        .and_then(|d| d.get("driver"))
        .and_then(|v| v.as_str())
        .unwrap_or("postgres")
        .to_string();
    let default_port = if db_driver == "mysql" { 3306 } else { 5432 };
    let db_port = database
        .and_then(|d| d.get("port"))
        .and_then(|v| v.as_integer())
        .and_then(|p| u16::try_from(p).ok())
        .unwrap_or(default_port);
    Ok(Some(ProjectProfile {
        name: project
            .and_then(|p| p.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("project")
            .to_string(),
        db_driver,
        db_port,
    }))
}

/// The compose file that belongs to a workspace/project: local first, then the
/// platform-level file a framework checkout carries one directory up.
fn compose_file(root: &Path) -> Option<PathBuf> {
    for name in ["docker-compose.yml", "docker-compose.yaml"] {
        let local = root.join(name);
        if local.exists() {
            return Some(local);
        }
        if let Some(parent) = root.parent() {
            let above = parent.join(name);
            if above.exists() {
                return Some(above);
            }
        }
    }
    None
}

/// `host:port` inside a database URL, with the driver default port when the
/// URL omits one.
fn db_endpoint(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default_port = match scheme {
        "mysql" => 3306,
        "postgres" | "postgresql" => 5432,
        _ => return None,
    };
    let authority = rest.split('/').next()?;
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    match host_port.rsplit_once(':') {
        Some((host, port)) => Some((
            host.trim_matches(['[', ']']).to_string(),
            port.parse().ok()?,
        )),
        None => Some((host_port.to_string(), default_port)),
    }
}

async fn wait_for_tcp(host: &str, port: u16, timeout: std::time::Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if tokio::net::TcpStream::connect((host, port)).await.is_ok() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

fn docker_available() -> bool {
    std::process::Command::new("docker")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

struct UpPlan {
    label: String,
    database_url: String,
    endpoint: Option<(String, u16)>,
    compose: Option<PathBuf>,
    has_project: bool,
    steps: Vec<String>,
    notes: Vec<String>,
}

/// Everything `eghil up` is about to do, resolved from the project profile
/// (or the workspace config) without running anything. Shared by the real
/// run and `--dry-run`, so the plan a user reads is the code path that runs.
fn plan_up(root: &Path, no_docker: bool) -> anyhow::Result<UpPlan> {
    let project = read_project_profile(root)?;
    let compose = compose_file(root);
    let database_url = match &project {
        Some(p) => p.database_url(),
        None => load_config(root)
            .ok()
            .and_then(|c| c.database.map(|d| d.conn.url))
            .unwrap_or_default(),
    };
    let endpoint = db_endpoint(&database_url);
    let label = match &project {
        Some(p) => format!("project {}", p.name),
        None => "workspace".to_string(),
    };

    let compose_step = match (&compose, no_docker) {
        (_, true) => "starting Docker: skipped (--no-docker)".to_string(),
        (Some(path), false) => format!("docker compose -f {} up -d", path.display()),
        (None, false) => {
            "starting Docker: no docker-compose.yml beside the project or its parent".to_string()
        }
    };
    let endpoint_step = match &endpoint {
        Some((host, port)) => format!("wait until {host}:{port} accepts connections"),
        None => "wait for the database: no DATABASE_URL configured".to_string(),
    };
    let mut steps = vec![compose_step, endpoint_step];
    let mut notes = Vec::new();
    match &project {
        Some(_) => {
            steps.push("write .env with the dev DATABASE_URL when missing".to_string());
            steps.push("remove the maintenance file".to_string());
            notes.push(
                "this standalone project has no migrations/ or seeders yet; \
                 create one with: eghil make:migration init"
                    .to_string(),
            );
        }
        None => {
            steps.push("eghil migrate".to_string());
            steps.push("eghil seed".to_string());
            steps.push("remove the maintenance file".to_string());
        }
    }
    notes.push(format!(
        "Docker availability: {}; the migration/seed steps work against any \
         reachable database, so --no-docker is the honest lane without Docker.",
        if docker_available() {
            "found"
        } else {
            "NOT FOUND on PATH"
        }
    ));
    Ok(UpPlan {
        label,
        database_url,
        endpoint,
        compose,
        has_project: project.is_some(),
        steps,
        notes,
    })
}

/// `eghil up`: one command to a running, seeded dev fabric.
///
/// Workspace mode: compose services -> wait for the database -> migrations ->
/// seed -> maintenance file removed. Standalone project mode: compose services
/// -> dev `.env` -> maintenance file removed (a generated project has no
/// migrations or seeders until you create them; that is stated, not guessed).
/// `--dry-run` prints the exact plan, which is also what the unit suite
/// asserts on hosts without Docker.
async fn up(dry_run: bool, no_docker: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let plan = plan_up(&root, no_docker)?;
    println!("eghil up — {} at {}", plan.label, root.display());

    if dry_run {
        println!("  plan (dry run, nothing executed):");
        for (i, step) in plan.steps.iter().enumerate() {
            println!("  {}. {step}", i + 1);
        }
        println!("  notes:");
        for note in &plan.notes {
            println!("  - {note}");
        }
        return Ok(ExitCode::SUCCESS);
    }

    if !no_docker {
        let path = plan.compose.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "no docker-compose.yml found beside {} or its parent. Start your \
                 database yourself and re-run with --no-docker.",
                root.display()
            )
        })?;
        if !docker_available() {
            anyhow::bail!(
                "docker is not on PATH, so the dev fabric cannot be started. Install \
                 Docker, or start a database yourself and re-run `eghil up --no-docker`."
            );
        }
        println!("  fabric: docker compose -f {} up -d", path.display());
        let status = std::process::Command::new("docker")
            .arg("compose")
            .arg("-f")
            .arg(path)
            .args(["up", "-d"])
            .status()
            .map_err(|e| anyhow::anyhow!("cannot run docker compose: {e}"))?;
        if !status.success() {
            anyhow::bail!("docker compose failed with status {status}");
        }
    }

    let Some((host, port)) = plan.endpoint else {
        anyhow::bail!(
            "no database configured: set DATABASE_URL (environment or .env) or a \
             [database] section in {}",
            config_path(&root).display()
        );
    };
    println!("  waiting for {host}:{port} ...");
    if !wait_for_tcp(&host, port, std::time::Duration::from_secs(60)).await {
        anyhow::bail!(
            "database did not accept connections at {host}:{port} within 60s. \
             Check `docker compose ps` and the database logs."
        );
    }
    println!("  database is reachable.");

    if plan.has_project {
        let env = root.join(".env");
        if !env.exists() {
            std::fs::write(&env, format!("DATABASE_URL={}\n", plan.database_url))?;
            println!("  + .env (dev DATABASE_URL)");
        }
        println!("  migrations: none in this project yet (create one: eghil make:migration init)");
        println!("  seed: skipped (no project seeder yet)");
    } else {
        if migrate().await? != ExitCode::SUCCESS {
            anyhow::bail!("migrations failed; the fabric is up but the schema is not current");
        }
        if seed(None).await? != ExitCode::SUCCESS {
            anyhow::bail!("seeding failed; the fabric is up but has no dev tenant");
        }
    }

    if eghil_http::read_down_file(&root).is_some() {
        eghil_http::remove_down_file(&root).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("  maintenance file removed.");
    }
    if plan.has_project {
        println!("eghil up: fabric ready. Serve the module through the framework host next.");
    } else {
        println!("eghil up: fabric ready and seeded. Start serving with: eghil serve");
    }
    Ok(ExitCode::SUCCESS)
}

fn down(retry: Option<u64>, secret: Option<String>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let file = eghil_http::MaintenanceFile {
        retry_secs: retry,
        secret,
        started_at: Some(time::OffsetDateTime::now_utc()),
    };
    let has_secret = file.secret.is_some();
    eghil_http::write_down_file(&root, &file).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!(
        "application is DOWN (retry_after={:?}, secret={}).",
        retry,
        if has_secret { "set" } else { "none" }
    );
    Ok(ExitCode::SUCCESS)
}

// -------------------------------------------------------------------- jobs

fn parse_job_status(raw: &str) -> anyhow::Result<eghil_jobs::JobStatus> {
    use eghil_jobs::JobStatus;
    Ok(match raw {
        "pending" => JobStatus::Pending,
        "running" => JobStatus::Running,
        "succeeded" => JobStatus::Succeeded,
        "failed" => JobStatus::Failed,
        "dead" => JobStatus::Dead,
        other => anyhow::bail!(
            "unknown status {other:?} (expected pending|running|succeeded|failed|dead)"
        ),
    })
}

fn print_jobs(jobs: &[eghil_jobs::DurableJob]) {
    for job in jobs {
        println!(
            "  {}  {:<20} q={:<10} {:<9} {}/{}  {}",
            &job.id.to_string()[..8],
            job.name,
            job.queue,
            format!("{:?}", job.status).to_lowercase(),
            job.attempt,
            job.max_attempts,
            job.last_error.as_deref().unwrap_or("")
        );
    }
    if jobs.is_empty() {
        println!("  (none)");
    }
}

async fn job_list(status: Option<String>, limit: usize) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let status = match status {
        Some(raw) => Some(parse_job_status(&raw)?),
        None => None,
    };
    let store = job_store_admin(&pool);
    let jobs = store
        .list(status, limit)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    print_jobs(&jobs);
    Ok(ExitCode::SUCCESS)
}

async fn queue_failed() -> anyhow::Result<ExitCode> {
    use eghil_jobs::JobStatus;
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    let jobs = store
        .list(Some(JobStatus::Dead), 50)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("dead jobs awaiting manual retry:");
    print_jobs(&jobs);
    Ok(ExitCode::SUCCESS)
}

async fn queue_retry(id: &str) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let job_id = uuid::Uuid::parse_str(id).map_err(|e| anyhow::anyhow!("invalid job id: {e}"))?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    store.requeue(job_id).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("job {job_id} requeued (pending).");
    Ok(ExitCode::SUCCESS)
}

/// Shared worker-binary resolution for queue:work and queue:listen: the
/// eghil-worker next to this eghil executable.
fn worker_binary() -> anyhow::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow::anyhow!("cannot resolve executable directory"))?;
    let binary = if cfg!(windows) {
        "eghil-worker.exe"
    } else {
        "eghil-worker"
    };
    let worker = dir.join(binary);
    if !worker.exists() {
        anyhow::bail!("eghil-worker not found next to eghil ({binary}); build it with: cargo build -p eghil-host-worker");
    }
    Ok(worker)
}

fn queue_work(once: bool) -> anyhow::Result<ExitCode> {
    let worker = worker_binary()?;
    let mut command = std::process::Command::new(&worker);
    if once {
        command.arg("--once");
    }
    println!("starting {} ...", worker.display());
    let status = command.status()?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Wave 5: purge every pending job — dev/test + confirm gate (the
/// migrate:fresh shape); queued work in prod goes through the queue's own
/// lifecycle instead.
async fn queue_clear() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    refuse_destructive_outside_dev_test("queue:clear", cfg.app.env)?;
    if std::env::var_os("EGHIL_FORCE").is_none()
        && !confirm("queue:clear deletes EVERY pending job (queued work is lost). Continue?")
    {
        anyhow::bail!("aborted (set EGHIL_FORCE=1 to skip the prompt in scripts)");
    }
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    let purged = store.purge_pending().map_err(db_err)?;
    println!("queue:clear: {purged} pending job(s) purged.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: delete every dead job (forensic rows are gone afterwards —
/// queue:prune-failed is the age-bounded variant).
async fn queue_flush() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    let pruned = store
        .prune_dead(eghil_jobs::flush_cutoff())
        .map_err(db_err)?;
    println!("queue:flush: {pruned} dead job(s) deleted.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: delete one dead job (unknown id or not dead = refusal).
async fn queue_forget(id: &str) -> anyhow::Result<ExitCode> {
    let job_id = uuid::Uuid::parse_str(id).map_err(|e| anyhow::anyhow!("invalid job id: {e}"))?;
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    if !store.delete_dead(job_id).map_err(db_err)? {
        anyhow::bail!("job {job_id} is not a dead job (nothing forgotten)");
    }
    println!("job {job_id} forgotten.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: queue depth + oldest pending age snapshot.
async fn queue_monitor() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    let snap = store.snapshot().map_err(db_err)?;
    print!(
        "{}",
        render_queue_monitor(&snap, time::OffsetDateTime::now_utc())
    );
    Ok(ExitCode::SUCCESS)
}

/// Render queue:monitor output (pure — unit-tested without a store).
fn render_queue_monitor(snap: &eghil_jobs::QueueSnapshot, now: time::OffsetDateTime) -> String {
    let mut out = String::from("queue depth:\n");
    out.push_str(&format!("  pending:   {}", snap.pending));
    if let Some(oldest) = snap.oldest_pending {
        out.push_str(&format!(" (oldest {})", format_age(now - oldest)));
    }
    out.push('\n');
    out.push_str(&format!("  running:   {}\n", snap.running));
    out.push_str(&format!("  dead:      {}\n", snap.dead));
    out.push_str(&format!("  succeeded: {}\n", snap.succeeded));
    out
}

/// Compact human age: 45s / 3m20s / 2h5m.
fn format_age(age: time::Duration) -> String {
    let total = age.whole_seconds().max(0);
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}h{minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m{seconds}s")
    } else {
        format!("{seconds}s")
    }
}

/// Wave 5: prune dead jobs that ended before now - --hours (default 168).
async fn queue_prune_failed(hours: u64) -> anyhow::Result<ExitCode> {
    let hours = i64::try_from(hours).map_err(|_| anyhow::anyhow!("--hours out of range"))?;
    if hours < 1 {
        anyhow::bail!("--hours must be at least 1");
    }
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    let cutoff = time::OffsetDateTime::now_utc() - time::Duration::hours(hours);
    let pruned = store.prune_dead(cutoff).map_err(db_err)?;
    println!("queue:prune-failed: {pruned} dead job(s) older than {hours}h deleted.");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5/6 P9: prune terminal batch records older than --hours (default
/// 72). The durable ledger (B-32) ages finished records out strictly
/// before the cutoff; unfinished batches are never pruned, and the count
/// printed is what the DELETE actually removed.
async fn queue_prune_batches(hours: u64) -> anyhow::Result<ExitCode> {
    let hours = i64::try_from(hours).map_err(|_| anyhow::anyhow!("--hours out of range"))?;
    if hours < 1 {
        anyhow::bail!("--hours must be at least 1");
    }
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let ledger = batch_ledger(&pool);
    let cutoff = time::OffsetDateTime::now_utc() - time::Duration::hours(hours);
    let pruned = ledger.prune(cutoff).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("queue:prune-batches: pruned {pruned} batch record(s) (cutoff {hours}h).");
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: write the restart signal file running workers honor.
fn queue_restart() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let path = eghil_jobs::write_queue_restart_signal(&root)
        .map_err(|e| anyhow::anyhow!("queue:restart signal write: {e}"))?;
    let rel = path.strip_prefix(&root).unwrap_or(&path);
    println!("  + {}", rel.display());
    println!(
        "restart signal written; running workers stop after their current job (supervisors respawn them — see queue:listen)."
    );
    Ok(ExitCode::SUCCESS)
}

/// Wave 5: supervise eghil-worker — respawn on every exit with a crash-loop
/// backoff so an instantly-dying worker never spins the supervisor hot.
/// Returns only through Ctrl-C (the OS default handler ends the supervisor
/// and its console-attached child together).
fn queue_listen() -> anyhow::Result<ExitCode> {
    let worker = worker_binary()?;
    println!(
        "queue:listen: supervising {} (Ctrl-C stops the supervisor)",
        worker.display()
    );
    let mut generation = 0u64;
    loop {
        generation += 1;
        let started = std::time::Instant::now();
        let status = match std::process::Command::new(&worker).status() {
            Ok(status) => status,
            Err(e) => {
                eprintln!("queue:listen: cannot start the worker: {e}");
                std::thread::sleep(std::time::Duration::from_secs(1));
                continue;
            }
        };
        let how = status
            .code()
            .map(|c| format!("exit {c}"))
            .unwrap_or_else(|| "signal".to_string());
        println!("queue:listen: worker generation {generation} ended ({how}); restarting");
        if started.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}

/// Wave 5/6 P9: requeue every failed/dead member of a batch — the durable
/// ledger (B-32) carries membership, the job store carries member state,
/// and the operation is the very `BatchOps::retry` the HTTP
/// `POST /api/v1/batches/{id}/retry` runs. The id validates first so a
/// typo fails before any connection is attempted.
async fn queue_retry_batch(id: &str) -> anyhow::Result<ExitCode> {
    use eghil_jobs::BatchOps;
    let batch_id =
        uuid::Uuid::parse_str(id).map_err(|e| anyhow::anyhow!("invalid batch id: {e}"))?;
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let store = job_store_admin(&pool);
    let ledger = batch_ledger(&pool);
    let outcome = BatchOps::new(&*ledger, &*store)
        .retry(batch_id)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!(
        "queue:retry-batch {id}: requeued {} failed member(s) ({} pending, {} running, {} succeeded, {} missing).",
        outcome.requeued, outcome.pending, outcome.running, outcome.succeeded, outcome.missing
    );
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------- schedules

fn schedule_info(command: &str) -> anyhow::Result<ExitCode> {
    println!("{command}: no module schedules registered yet.");
    println!("Schedules are declared by modules through ScheduleRegistry (eghil-scheduling); the framework surface is in place, module content lands with S3.");
    Ok(ExitCode::SUCCESS)
}

/// The registry `schedule:work`/`schedule:test` consume (docs/19). Schedule
/// items are registered by module boot code through the scheduler service;
/// the CLI source starts EMPTY — no module registers schedules yet — the same
/// honest posture as `schedule:list` and `eghil model:prune` ("none"). This
/// function is the single seam where a future declarative source lands.
fn schedule_registry(
    _root: &Path,
) -> Result<eghil_scheduling::ScheduleRegistry, eghil_foundation::AppError> {
    Ok(eghil_scheduling::ScheduleRegistry::new())
}

/// What the `schedule:test` dry run would do: everything registered plus the
/// subset due at `now` against the persisted last-fired state. Pure over the
/// registry (the crate documents `due` as a pure function of items, state
/// and now) — nothing fires, no state is written.
fn schedule_test_plan(
    registry: &eghil_scheduling::ScheduleRegistry,
    state: &[(String, time::OffsetDateTime)],
    now: time::OffsetDateTime,
) -> Result<SchedulePlan, eghil_foundation::AppError> {
    let due = registry
        .due(state, now)?
        .into_iter()
        .map(|item| (item.name.clone(), item.operation.clone()))
        .collect();
    Ok(SchedulePlan {
        registered: registry.names(),
        due,
    })
}

/// The plan rendered for the terminal (pure — asserted directly by tests).
/// Disabled items appear in the registry list but never in the due set.
fn schedule_test_lines(plan: &SchedulePlan) -> Vec<String> {
    if plan.registered.is_empty() {
        return vec![
            "schedule:test: no schedules registered yet (nothing would fire).".to_string(),
        ];
    }
    let mut lines = vec![format!(
        "schedule:test: {} registered, {} due now.",
        plan.registered.len(),
        plan.due.len()
    )];
    for (name, operation) in &plan.due {
        lines.push(format!("  would fire: {name} -> {operation}"));
    }
    let not_due = plan
        .registered
        .iter()
        .filter(|name| !plan.due.iter().any(|(d, _)| d == *name))
        .cloned()
        .collect::<Vec<_>>();
    if !not_due.is_empty() {
        lines.push(format!("  not due: {}", not_due.join(", ")));
    }
    lines
}

/// Registered names + due-now (name, operation) pairs: the dry-run answer.
struct SchedulePlan {
    registered: Vec<String>,
    due: Vec<(String, String)>,
}

/// Wave 5: `eghil schedule:test` — print what would fire now without
/// executing (reads the persisted state, executes nothing, writes nothing).
fn schedule_test() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let registry = schedule_registry(&root).map_err(db_err)?;
    let state = eghil_scheduling::load_state(&root).map_err(db_err)?;
    let plan =
        schedule_test_plan(&registry, &state, time::OffsetDateTime::now_utc()).map_err(db_err)?;
    for line in schedule_test_lines(&plan) {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

/// One `schedule:work` pass: fire every due schedule as a durable job — the
/// worker's L35 semantics (`item.operation`, `max_attempts = 1`, the item's
/// payload; `queue:work` processes it) — then persist last-fired state so a
/// restart or a `schedule:test` does not re-fire.
fn schedule_tick(
    runner: &eghil_scheduling::SchedulerRunner,
    store: &dyn eghil_jobs::JobStore,
    root: &Path,
    now: time::OffsetDateTime,
) -> Result<Vec<String>, eghil_foundation::AppError> {
    let failures_seen = runner.failures().len();
    let fired = runner.tick(now, |item| {
        let mut def = eghil_jobs::JobDef::new(item.operation.clone());
        def.max_attempts = 1;
        store.enqueue(eghil_jobs::build_from_def(&def, item.payload.clone(), now))?;
        Ok(())
    })?;
    if !fired.is_empty() || runner.failures().len() > failures_seen {
        // Wave 6 P4: persists last-fired AND failures — a failing item is
        // recorded by the tick, never fatal to the pass.
        eghil_scheduling::save_state_doc(root, &runner.state_doc())?;
    }
    Ok(fired)
}

/// Wave 5: `eghil schedule:work` — the scheduler daemon (docs/19: tick every
/// 60s, run due items). With nothing registered it reports the empty posture
/// and exits before touching the database — a daemon over an empty registry
/// would only spin (the `schedule:list`/`model:prune` "none" shape).
/// Otherwise it ticks forever, firing due items as durable jobs and saving
/// state after every firing pass; Ctrl-C stops the loop.
fn schedule_work(every: u64) -> anyhow::Result<ExitCode> {
    rt(async move {
        let root = workspace_root()?;
        let registry = schedule_registry(&root).map_err(db_err)?;
        let count = registry.names().len();
        if count == 0 {
            println!("schedule:work: no schedules registered yet — nothing to fire.");
            return Ok(ExitCode::SUCCESS);
        }
        let state = eghil_scheduling::load_state_doc(&root).map_err(db_err)?;
        let runner = eghil_scheduling::SchedulerRunner::with_state_doc(Arc::new(registry), state);
        let pool = db_pool(&root).await?;
        let store = job_store(&pool);
        let every = every.max(1);
        println!("schedule:work: {count} schedule(s) registered; ticking every {every}s (Ctrl-C stops; state saves after each firing pass)");
        loop {
            let now = time::OffsetDateTime::now_utc();
            match schedule_tick(&runner, &*store, &root, now) {
                Ok(fired) if !fired.is_empty() => {
                    println!("  [{}] fired: {}", rfc3339(now), fired.join(", "));
                }
                Ok(_) => {}
                Err(e) => eprintln!("schedule:work: tick failed: {}", db_err(e)),
            }
            tokio::time::sleep(std::time::Duration::from_secs(every)).await;
        }
    })
}

// -------------------------------------------------------------- db inspect

/// Public tables with their row counts (shared by db:inspect and db:show).
/// Wave 9 B-31: pg_catalog on Postgres, information_schema on MySQL — same
/// shape, same ordering, base tables only.
async fn table_row_counts(pool: &DbPool) -> anyhow::Result<Vec<(String, i64)>> {
    let tables: Vec<String> = match pool {
        DbPool::Postgres(p) => {
            sqlx::query_scalar(
                "SELECT tablename FROM pg_catalog.pg_tables WHERE schemaname = 'public' ORDER BY tablename",
            )
            .fetch_all(p)
            .await
        }
        DbPool::MySql(p) => {
            sqlx::query_scalar(
                "SELECT table_name FROM information_schema.tables \
                 WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' \
                 ORDER BY table_name",
            )
            .fetch_all(p)
            .await
        }
    }
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut out = Vec::with_capacity(tables.len());
    for table in tables {
        let count: i64 = match pool {
            DbPool::Postgres(p) => {
                sqlx::query_scalar(&format!("SELECT COUNT(*) FROM \"{table}\""))
                    .fetch_one(p)
                    .await
            }
            DbPool::MySql(p) => {
                sqlx::query_scalar(&format!("SELECT COUNT(*) FROM `{table}`"))
                    .fetch_one(p)
                    .await
            }
        }
        .map_err(|e| anyhow::anyhow!("count {table}: {e}"))?;
        out.push((table, count));
    }
    Ok(out)
}

async fn db_inspect() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let counts = table_row_counts(&pool).await?;
    // B-31: MySQL's schema vocabulary is the current database, not a
    // `public` schema; the Postgres line stays byte-identical.
    let scope = if matches!(pool, DbPool::MySql(_)) {
        "current database"
    } else {
        "public schema"
    };
    println!("{scope}: {} table(s)", counts.len());
    for (table, count) in &counts {
        println!("  {:<24} {count}", table);
    }
    Ok(ExitCode::SUCCESS)
}

/// Server + schema facts behind `db:show`, kept as data so the rendering is
/// unit-testable without a database.
struct DbSummary {
    driver: String,
    server: String,
    database: String,
    tables: Vec<(String, i64)>,
}

/// Wave 5: `db:show` — driver, server version, database name, and the
/// table inventory with row counts (db:inspect extended with server
/// metadata).
async fn db_show() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let cfg = load_config(&root)?;
    let pool = db_pool(&root).await?;
    let driver = cfg
        .database
        .as_ref()
        .and_then(|db| db.url.split("://").next())
        .filter(|scheme| !scheme.is_empty())
        .unwrap_or("postgresql")
        .to_string();
    let server = server_version(&pool).await?;
    let database = current_database(&pool).await?;
    let summary = DbSummary {
        driver,
        server,
        database,
        tables: table_row_counts(&pool).await?,
    };
    print!("{}", render_db_show(&summary));
    Ok(ExitCode::SUCCESS)
}

/// Render `db:show` output (pure — unit-tested without a database).
fn render_db_show(summary: &DbSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!("driver:   {}\n", summary.driver));
    out.push_str(&format!("server:   {}\n", summary.server));
    out.push_str(&format!("database: {}\n", summary.database));
    out.push_str(&format!("tables:   {}\n", summary.tables.len()));
    for (table, rows) in &summary.tables {
        out.push_str(&format!("  {:<28} {rows:>10}\n", table));
    }
    out
}

// ---------------------------------------------------- schema dump (db:schema:dump)

/// One column of the normalized snapshot (ordinal order upstream).
struct SchemaColumn {
    name: String,
    data_type: String,
    not_null: bool,
    default_expr: Option<String>,
}

/// One table: columns in ordinal order, primary-key columns in key order,
/// and full CREATE INDEX statements (PK indexes excluded — rendered inline).
struct SchemaTable {
    name: String,
    columns: Vec<SchemaColumn>,
    primary_key: Vec<String>,
    indexes: Vec<String>,
}

/// Column catalog (public schema), sorted by table then ordinal.
const SCHEMA_COLUMNS_SQL: &str = r#"SELECT c.relname AS table_name,
       a.attnum AS ordinal,
       a.attname AS column_name,
       format_type(a.atttypid, a.atttypmod) AS data_type,
       a.attnotnull AS not_null,
       pg_get_expr(d.adbin, d.adrelid) AS default_expr
  FROM pg_catalog.pg_class c
  JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
  JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid
  LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
 WHERE n.nspname = 'public' AND c.relkind = 'r'
   AND a.attnum > 0 AND NOT a.attisdropped
 ORDER BY c.relname, a.attnum"#;

/// Primary-key columns (public schema), sorted by table then key position.
const SCHEMA_PRIMARY_KEYS_SQL: &str = r#"SELECT c.relname AS table_name, a.attname AS column_name
  FROM pg_catalog.pg_index ix
  JOIN pg_catalog.pg_class c ON c.oid = ix.indrelid
  JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
  JOIN LATERAL unnest(ix.indkey) WITH ORDINALITY AS k(attnum, ord) ON true
  JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
 WHERE n.nspname = 'public' AND ix.indisprimary AND k.attnum > 0
 ORDER BY c.relname, k.ord"#;

/// Secondary indexes (public schema; primary-key indexes excluded),
/// sorted by table then index name.
const SCHEMA_INDEXES_SQL: &str = r#"SELECT c.relname AS table_name, pg_get_indexdef(ix.indexrelid) AS index_def
  FROM pg_catalog.pg_index ix
  JOIN pg_catalog.pg_class c ON c.oid = ix.indrelid
  JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND NOT ix.indisprimary
 ORDER BY c.relname, ix.indexrelid::regclass::text"#;

/// Fetch the migrated schema from the live catalog, assembled into
/// [`SchemaTable`]s (tables without columns — impossible in practice — are
/// skipped rather than rendered as empty DDL).
async fn fetch_schema_tables(
    pool: &adapters::database::postgres::PgPool,
) -> anyhow::Result<Vec<SchemaTable>> {
    #[derive(sqlx::FromRow)]
    struct ColRow {
        table_name: String,
        column_name: String,
        data_type: String,
        not_null: bool,
        default_expr: Option<String>,
    }
    #[derive(sqlx::FromRow)]
    struct PkRow {
        table_name: String,
        column_name: String,
    }
    #[derive(sqlx::FromRow)]
    struct IdxRow {
        table_name: String,
        index_def: String,
    }

    let mut tables: std::collections::BTreeMap<String, SchemaTable> =
        std::collections::BTreeMap::new();
    let cols: Vec<ColRow> = sqlx::query_as(SCHEMA_COLUMNS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|e| anyhow::anyhow!("schema columns: {e}"))?;
    for row in cols {
        tables
            .entry(row.table_name.clone())
            .or_insert_with(|| SchemaTable {
                name: row.table_name.clone(),
                columns: Vec::new(),
                primary_key: Vec::new(),
                indexes: Vec::new(),
            })
            .columns
            .push(SchemaColumn {
                name: row.column_name,
                data_type: row.data_type,
                not_null: row.not_null,
                default_expr: row.default_expr,
            });
    }
    let pks: Vec<PkRow> = sqlx::query_as(SCHEMA_PRIMARY_KEYS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|e| anyhow::anyhow!("schema primary keys: {e}"))?;
    for row in pks {
        if let Some(table) = tables.get_mut(&row.table_name) {
            table.primary_key.push(row.column_name);
        }
    }
    let idxs: Vec<IdxRow> = sqlx::query_as(SCHEMA_INDEXES_SQL)
        .fetch_all(pool)
        .await
        .map_err(|e| anyhow::anyhow!("schema indexes: {e}"))?;
    for row in idxs {
        if let Some(table) = tables.get_mut(&row.table_name) {
            table.indexes.push(row.index_def);
        }
    }
    Ok(tables.into_values().collect())
}

/// One table of the MySQL snapshot: the server's own `SHOW CREATE TABLE`
/// statement (B-31 Phase E). MySQL has no catalog function that
/// reconstructs table DDL, and `information_schema` cannot express
/// generated-column expressions, so the server's rendering is the source —
/// `mysqldump` and Laravel's `schema:dump` read the same bytes (the
/// render fn applies the two byte-stability normalizations).
struct MySqlSchemaTable {
    name: String,
    create_sql: String,
}

/// Base tables of the current database — the same inventory `db:show`
/// reports through information_schema.
const MYSQL_SCHEMA_TABLES_SQL: &str = r#"SELECT table_name
  FROM information_schema.tables
 WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE'
 ORDER BY table_name"#;

/// Fetch the MySQL schema: the connected database's name plus one
/// `SHOW CREATE TABLE` per base table, keyed through a BTreeMap so the
/// render order is byte-deterministic (the same ordering rule as the
/// Postgres renderer). `SHOW CREATE TABLE` is preparable on MySQL 8.0.44
/// (probed — the same COM_STMT_PREPARE path sqlx's `query_as` takes).
async fn fetch_mysql_schema_tables(
    pool: &adapters::database::mysql::MySqlPool,
) -> anyhow::Result<(String, Vec<MySqlSchemaTable>)> {
    let database: String = sqlx::query_scalar("SELECT DATABASE()")
        .fetch_one(pool)
        .await
        .map_err(|e| anyhow::anyhow!("current database: {e}"))?;
    let names: Vec<String> = sqlx::query_scalar(MYSQL_SCHEMA_TABLES_SQL)
        .fetch_all(pool)
        .await
        .map_err(|e| anyhow::anyhow!("schema tables: {e}"))?;
    let mut statements: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    for name in names {
        let row: (String, String) = sqlx::query_as(&format!("SHOW CREATE TABLE `{name}`"))
            .fetch_one(pool)
            .await
            .map_err(|e| anyhow::anyhow!("show create table {name}: {e}"))?;
        statements.insert(name, row.1);
    }
    let tables = statements
        .into_iter()
        .map(|(name, create_sql)| MySqlSchemaTable { name, create_sql })
        .collect();
    Ok((database, tables))
}

/// Wave 5: `db:schema:dump` — normalized DDL snapshot of the migrated
/// schema, written to database/schema.sql for review. The file is never
/// executed by migrate (migrations stay the source of truth).
/// B-31 Phase E: the snapshot dispatches on driver — Postgres renders the
/// pg_catalog reconstruction, MySQL renders the server's own
/// `SHOW CREATE TABLE` statements (docs/05-DATABASE); same banner, same
/// layout, each dialect's own DDL (a Postgres dump never applies to MySQL
/// — ADR 0010 non-goal).
async fn db_schema_dump() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let pool = db_pool(&root).await?;
    let (snapshot, table_count) = match pool {
        DbPool::Postgres(pool) => {
            let tables = fetch_schema_tables(&pool).await?;
            (render_schema_snapshot(&tables), tables.len())
        }
        DbPool::MySql(pool) => {
            let (database, tables) = fetch_mysql_schema_tables(&pool).await?;
            (
                render_mysql_schema_snapshot(&database, &tables),
                tables.len(),
            )
        }
    };
    let path = root.join("database").join("schema.sql");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, &snapshot).map_err(|e| anyhow::anyhow!("schema snapshot write: {e}"))?;
    let rel = path.strip_prefix(&root).unwrap_or(&path);
    println!(
        "  + {} ({} table(s), normalized DDL)",
        rel.display(),
        table_count
    );
    println!("database/schema.sql written — review artifact; migrate never executes it.");
    Ok(ExitCode::SUCCESS)
}

/// Render the normalized snapshot (pure — unit-tested without a database):
/// tables sorted by name, one statement per table, PK inline, secondary
/// indexes after their table, deterministic formatting.
fn render_schema_snapshot(tables: &[SchemaTable]) -> String {
    let mut out = String::new();
    out.push_str("-- eghil normalized schema snapshot (generated by `eghil db:schema:dump`)\n");
    out.push_str("-- Review artifact: `eghil migrate` never executes this file.\n");
    if tables.is_empty() {
        out.push_str("-- (no tables in schema public)\n");
        return out;
    }
    let mut sorted: Vec<&SchemaTable> = tables.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    for table in sorted {
        out.push_str(&format!("CREATE TABLE \"{}\" (\n", table.name));
        let mut lines: Vec<String> = table
            .columns
            .iter()
            .map(|c| {
                let mut line = format!("  \"{}\" {}", c.name, c.data_type);
                if c.not_null {
                    line.push_str(" NOT NULL");
                }
                if let Some(default) = &c.default_expr {
                    line.push_str(&format!(" DEFAULT {default}"));
                }
                line
            })
            .collect();
        if !table.primary_key.is_empty() {
            let pk: Vec<String> = table
                .primary_key
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect();
            lines.push(format!("  PRIMARY KEY ({})", pk.join(", ")));
        }
        out.push_str(&lines.join(",\n"));
        out.push_str("\n);\n");
        for index in &table.indexes {
            out.push_str(&format!("{index};\n"));
        }
        out.push('\n');
    }
    out
}

/// Strip the data-dependent `AUTO_INCREMENT=<n>` table option so the
/// snapshot depends on the schema alone (defensive: 0/25 shipped tables
/// carry an AUTO_INCREMENT column — probed on 8.0.44 — but a future
/// migration could). The clause only appears in the table options,
/// space-separated; any other continuation after `=` is kept verbatim
/// (never guess at DDL bytes we do not recognize).
fn strip_auto_increment(create_sql: &str) -> String {
    let mut out = String::with_capacity(create_sql.len());
    let mut rest = create_sql;
    while let Some(pos) = rest.find(" AUTO_INCREMENT=") {
        let (head, tail) = rest.split_at(pos);
        let after = &tail[" AUTO_INCREMENT=".len()..];
        out.push_str(head);
        if !after.starts_with(|c: char| c.is_ascii_digit()) {
            out.push_str(" AUTO_INCREMENT=");
            rest = after;
            continue;
        }
        let digits = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        rest = &after[digits..];
    }
    out.push_str(rest);
    out
}

/// Strip column-level `CHARACTER SET`/`COLLATE` clauses that merely repeat
/// the statement's own table options, so the snapshot replays to bytes the
/// server renders back unchanged. MySQL's `SHOW CREATE TABLE` is not a
/// round trip: a column that inherited the table charset renders as
/// ``x COLLATE <table collation>`` (the two bookkeeping tables'
/// `utf8mb4_unicode_ci`), and replaying *that* text marks the column
/// explicit — the next render expands it to `CHARACTER SET utf8mb4
/// COLLATE ...`, a one-shot difference on every re-apply (probed on
/// 8.0.44: inherited -> COLLATE-only -> explicit -> fixed point).
/// Restoring the inherited form is semantics-preserving (charset and
/// collation come from the table) and makes dump -> replay -> dump
/// byte-identical. Only backtick-quoted column lines are touched; the
/// options line and any collation differing from the table's stay verbatim.
fn strip_table_redundant_collation(create_sql: &str) -> String {
    let table_collation = match create_sql.find("COLLATE=") {
        Some(pos) => {
            let rest = &create_sql[pos + "COLLATE=".len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            &rest[..end]
        }
        None => return create_sql.to_string(),
    };
    if table_collation.is_empty() {
        return create_sql.to_string();
    }
    let collate_token = format!("COLLATE {table_collation}");
    let mut out = String::with_capacity(create_sql.len());
    for line in create_sql.split_inclusive('\n') {
        // Column definitions only: two-space indent + backtick-quoted name.
        // Options, KEY and CONSTRAINT lines never match.
        if !line.starts_with("  `") {
            out.push_str(line);
            continue;
        }
        let stripped = match line.find(&collate_token) {
            Some(pos) => {
                let after = pos + collate_token.len();
                let boundary = line[after..]
                    .chars()
                    .next()
                    .map(|c| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(true);
                if !boundary {
                    out.push_str(line);
                    continue;
                }
                // Include `CHARACTER SET <charset> ` when it precedes the collation.
                let mut start = pos;
                if let Some(cs) = line[..pos].rfind("CHARACTER SET ") {
                    let between = &line[cs + "CHARACTER SET ".len()..pos];
                    let adjacent = between.ends_with(' ')
                        && between[..between.len() - 1]
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_');
                    if adjacent {
                        start = cs;
                    }
                }
                // Consume exactly one separating space to the left.
                if start > 0 && line.as_bytes()[start - 1] == b' ' {
                    start -= 1;
                }
                format!("{}{}", &line[..start], &line[after..])
            }
            None => line.to_string(),
        };
        out.push_str(&stripped);
    }
    out
}

/// Render the MySQL snapshot (pure — unit-tested without a database): the
/// same banner and layout contract as the Postgres renderer — tables sorted
/// by name, one statement per table, `;`-terminated, a blank line after
/// each table — where each statement is the server's `SHOW CREATE TABLE`
/// output narrowed by exactly two byte-stability normalizations
/// ([`strip_auto_increment`], [`strip_table_redundant_collation`]) so
/// dump -> replay -> dump is byte-identical. The dialect line records
/// provenance: this file is MySQL DDL, and a Postgres snapshot never
/// applies to it (ADR 0010 non-goal).
fn render_mysql_schema_snapshot(database: &str, tables: &[MySqlSchemaTable]) -> String {
    let mut out = String::new();
    out.push_str("-- eghil normalized schema snapshot (generated by `eghil db:schema:dump`)\n");
    out.push_str("-- Review artifact: `eghil migrate` never executes this file.\n");
    out.push_str(
        "-- mysql dialect: SHOW CREATE TABLE per table (AUTO_INCREMENT counter \
         / table-redundant column COLLATE stripped - byte-stable replay).\n",
    );
    if tables.is_empty() {
        out.push_str(&format!("-- (no tables in database `{database}`)\n"));
        return out;
    }
    let mut sorted: Vec<&MySqlSchemaTable> = tables.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    for table in sorted {
        let stmt = strip_auto_increment(table.create_sql.trim_end());
        let stmt = strip_table_redundant_collation(&stmt);
        let stmt = stmt.strip_suffix(';').unwrap_or(stmt.as_str());
        out.push_str(stmt);
        out.push_str(";\n\n");
    }
    out
}

// -------------------------------------------------------- project and make

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Where `eghil new` gets its template files from.
///
/// A checkout is preferred whenever its templates are actually present, so a
/// contributor editing one sees the edit on the next run instead of a stale
/// copy baked into the binary. The compiled-in copy is the fallback, and it is
/// the reason this console can be published at all: a binary installed from
/// crates.io has no checkout beside it, and reading templates off disk would
/// leave it generating nothing.
enum TemplateSource {
    /// `<workspace>/tooling/eghil-templates/...`, read at generation time.
    Disk(PathBuf),
    /// Compiled in by the `eghil-templates` crate.
    Embedded(&'static [eghil_templates::TemplateFile]),
}

impl TemplateSource {
    /// Every file of the template as (project-relative path, body), sorted by
    /// path. Both arms sort, so the two sources produce the same project in
    /// the same order.
    fn files(&self) -> anyhow::Result<Vec<(String, String)>> {
        let mut out: Vec<(String, String)> = match self {
            TemplateSource::Disk(dir) => {
                let mut paths = Vec::new();
                walk_files(dir, &mut paths)?;
                paths.sort();
                let mut files = Vec::with_capacity(paths.len());
                for path in paths {
                    let rel = path.strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
                    files.push((rel, std::fs::read_to_string(&path)?));
                }
                files
            }
            TemplateSource::Embedded(entries) => entries
                .iter()
                .map(|(rel, body)| ((*rel).to_string(), (*body).to_string()))
                .collect(),
        };
        out.sort();
        // A checkout's line endings belong to whoever last edited it, and the
        // compiled-in copy's belong to whoever built the binary - autocrlf
        // decides, and it differs between machines. Normalising here means the
        // same template produces the same bytes wherever it came from, and
        // that a Windows checkout and a Linux one generate identical projects.
        for (_, body) in &mut out {
            if body.contains('\r') {
                *body = body.replace("\r\n", "\n");
            }
        }
        Ok(out)
    }
}

/// Pick the source for one template.
///
/// Disk wins only when the directory is really there; everything else - an
/// installed console, a checkout stripped of its templates - falls back to the
/// copy compiled into the binary.
fn template_source(workspace: Option<&Path>, with_starter: bool) -> TemplateSource {
    let rel = if with_starter {
        "tooling/eghil-templates/starter-template"
    } else {
        "tooling/eghil-templates/project-template"
    };
    if let Some(root) = workspace {
        let dir = root.join(rel);
        if dir.is_dir() {
            return TemplateSource::Disk(dir);
        }
    }
    TemplateSource::Embedded(if with_starter {
        eghil_templates::STARTER_TEMPLATE
    } else {
        eghil_templates::PROJECT_TEMPLATE
    })
}

/// Where a generated project lands, and how its single dependency is
/// expressed. Every arm emits exactly one `eghil` line: version-pinned for an
/// installed binary, path-pinned for a contributor checkout.
enum ProjectLayout {
    /// Contributor workspace: `applications/<name>`, joined as a member. The
    /// umbrella crate carries the whole framework surface under `eghil::`.
    Workspace { umbrella: PathBuf },
    /// Self-contained project beside the cwd: its own `[workspace]` table.
    Standalone { dep: EghilDep },
}

/// How a generated project resolves `eghil`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EghilDep {
    /// The published crate, pinned to the exact version this console ships in.
    Version,
    /// A local fused package directory (the `xtask fuse` staging tree or an
    /// extracted published crate).
    FusedPath(PathBuf),
    /// A contributor checkout's umbrella crate (`eghil`, aliased
    /// `eghil` so every generated source imports through one root).
    UmbrellaPath(PathBuf),
}

/// The version generated manifests pin. The console and the fused artifact
/// compile from the same workspace version, so a project can never be pinned
/// to a version this CLI did not come from.
const EGHIL_DIST_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The template placeholder `eghil new` replaces with the dependency line.
const EGHIL_DEP_MARKER: &str = "__KELSON_DEPENDENCY__";

/// Compliance blocks, delimited so `eghil new --bare` can remove them without
/// guessing at code shape. Both comment styles are accepted: Rust sources use
/// `//`, manifests use `#`.
const COMPLIANCE_START: &str = "// >>> eghil:compliance >>>";
const COMPLIANCE_END: &str = "// <<< eghil:compliance <<<";
const COMPLIANCE_START_HASH: &str = "# >>> eghil:compliance >>>";
const COMPLIANCE_END_HASH: &str = "# <<< eghil:compliance <<<";

/// Remove every compliance block (markers included) from a rendered file.
fn strip_compliance_blocks(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut inside = false;
    for line in raw.split_inclusive('\n') {
        let t = line.trim();
        if t == COMPLIANCE_START || t == COMPLIANCE_START_HASH {
            inside = true;
        } else if t == COMPLIANCE_END || t == COMPLIANCE_END_HASH {
            inside = false;
        } else if !inside {
            out.push_str(line);
        }
    }
    out
}

/// Lexical relative path from `from_dir` to `to`; falls back to `to` when the
/// two live on different roots (a different Windows drive cannot be relative).
fn relative_path(from_dir: &Path, to: &Path) -> PathBuf {
    let from: Vec<std::path::Component> = from_dir.components().collect();
    let target: Vec<std::path::Component> = to.components().collect();
    let common = from.iter().zip(&target).take_while(|(a, b)| a == b).count();
    if common == 0 && matches!(from.first(), Some(std::path::Component::Prefix(_))) {
        return to.to_path_buf();
    }
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for component in &target[common..] {
        out.push(component.as_os_str());
    }
    out
}

/// The one dependency line a generated manifest carries.
fn eghil_dep_line(dep: &EghilDep, features: &[String]) -> String {
    let mut parts = Vec::new();
    match dep {
        EghilDep::Version => parts.push(format!("version = \"={EGHIL_DIST_VERSION}\"")),
        EghilDep::FusedPath(path) => {
            parts.push(format!("path = \"{}\"", toml_path(path)));
        }
        EghilDep::UmbrellaPath(path) => {
            parts.push("package = \"eghil\"".to_string());
            parts.push(format!("path = \"{}\"", toml_path(path)));
        }
    }
    if !features.is_empty() {
        let list = features
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("features = [{list}]"));
    }
    format!("eghil = {{ {} }}", parts.join(", "))
}

/// Render the template manifest into its final shape for one layout, then
/// prove the shape before anything is written: exactly one dependency, no
/// checkout paths in version mode, and the right workspace table.
fn render_manifest(
    raw: &str,
    layout: &ProjectLayout,
    features: &[String],
) -> anyhow::Result<String> {
    if !raw.contains(EGHIL_DEP_MARKER) {
        anyhow::bail!("template manifest has no {EGHIL_DEP_MARKER} placeholder");
    }
    let dep = match layout {
        ProjectLayout::Workspace { umbrella } => EghilDep::UmbrellaPath(umbrella.clone()),
        ProjectLayout::Standalone { dep } => dep.clone(),
    };
    let mut out = raw.replace(EGHIL_DEP_MARKER, &eghil_dep_line(&dep, features));
    if matches!(layout, ProjectLayout::Standalone { .. }) {
        out = out.replacen("[dependencies]", "[workspace]\n\n[dependencies]", 1);
    }
    verify_manifest(&out, layout)?;
    Ok(out)
}

/// The one-dependency invariant, machine-checked on the rendered text.
fn verify_manifest(text: &str, layout: &ProjectLayout) -> anyhow::Result<()> {
    let parsed: toml::Value = text
        .parse()
        .map_err(|e| anyhow::anyhow!("generated manifest does not parse: {e}"))?;
    let deps = parsed
        .get("dependencies")
        .and_then(|d| d.as_table())
        .ok_or_else(|| anyhow::anyhow!("generated manifest has no [dependencies] table"))?;
    if deps.len() != 1 || !deps.contains_key("eghil") {
        let names = deps.keys().cloned().collect::<Vec<_>>().join(", ");
        anyhow::bail!(
            "generated manifest must declare exactly one dependency (`eghil`); found [{names}]"
        );
    }
    let spec = deps.get("eghil").and_then(|d| d.as_table());
    let declared_path = spec.and_then(|t| t.get("path")).and_then(|p| p.as_str());
    match layout {
        ProjectLayout::Workspace { .. } => {
            if declared_path.is_none() {
                anyhow::bail!("workspace project must point `eghil` at the umbrella crate");
            }
        }
        ProjectLayout::Standalone { dep } => match dep {
            EghilDep::Version => {
                let version = spec
                    .and_then(|t| t.get("version"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let expected = format!("={EGHIL_DIST_VERSION}");
                if version != expected {
                    anyhow::bail!(
                        "version-pinned project must declare eghil = \"{expected}\", found {version:?}"
                    );
                }
                if declared_path.is_some() {
                    anyhow::bail!("version-pinned project must not carry a path dependency");
                }
            }
            EghilDep::FusedPath(_) | EghilDep::UmbrellaPath(_) => {
                if declared_path.is_none() {
                    anyhow::bail!("contributor project must carry a path dependency");
                }
            }
        },
    }
    let has_workspace = parsed.get("workspace").is_some();
    match layout {
        ProjectLayout::Standalone { .. } if !has_workspace => {
            anyhow::bail!("standalone project must carry its own [workspace] table");
        }
        ProjectLayout::Workspace { .. } if has_workspace => {
            anyhow::bail!("in-workspace project must not carry a [workspace] table");
        }
        _ => {}
    }
    Ok(())
}

/// Resolve `--deps-root` into the dependency mode it names. Contributor mode
/// only: the default emitted manifest is version-pinned and touches no
/// checkout.
fn classify_deps_root(raw: &str) -> anyhow::Result<EghilDep> {
    let path = PathBuf::from(raw);
    let path = path.canonicalize().map_err(|e| {
        anyhow::anyhow!(
            "--deps-root {} is not a readable directory: {e}",
            path.display()
        )
    })?;
    let manifest = path.join("Cargo.toml");
    if !manifest.exists() {
        anyhow::bail!(
            "--deps-root {} has no Cargo.toml; point it at a eghil checkout \
             or a fused eghil package directory",
            path.display()
        );
    }
    let text = std::fs::read_to_string(&manifest)?;
    let parsed: toml::Value = text
        .parse()
        .map_err(|e| anyhow::anyhow!("{}: {e}", manifest.display()))?;
    let name = parsed
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str());
    // Both distribution shapes are, after the ADR-0054 rename, a package named
    // eghil. They are told apart by the marker the fusion step emits:
    // 	arget/fuse/eghil carries [package.metadata.eghil] (the installer
    // reads it), while the in-tree umbrella at ramework/eghil does not.
    if name == Some("eghil") {
        let fused = parsed
            .get("package")
            .and_then(|p| p.get("metadata"))
            .and_then(|m| m.get("eghil"))
            .is_some();
        return Ok(if fused {
            EghilDep::FusedPath(path)
        } else {
            EghilDep::UmbrellaPath(path)
        });
    }
    let umbrella = path.join("framework/eghil");
    if umbrella.join("Cargo.toml").exists() {
        return Ok(EghilDep::UmbrellaPath(umbrella));
    }
    anyhow::bail!(
        "--deps-root {} is neither a fused `eghil` package nor a eghil \
         workspace checkout (expected framework/eghil/Cargo.toml)",
        path.display()
    )
}

/// Everything `eghil new` decides besides the name. Grouped so the command
/// surface and the generator cannot drift apart through positional flags.
struct NewProjectOptions<'a> {
    plane: &'a str,
    description: &'a str,
    with_starter: bool,
    db: &'a str,
    realtime: bool,
    bare: bool,
    standalone: bool,
    deps_root: Option<&'a str>,
}

/// eghil new: materialize the template into `applications/<name>` inside a
/// eghil workspace, or into a self-contained `./<name>` project when run
/// outside one (or with `--standalone`). Both layouts carry exactly one
/// `eghil` dependency; neither needs to read this checkout.
fn new_project(name: &str, options: &NewProjectOptions<'_>) -> anyhow::Result<ExitCode> {
    let description = if options.description.is_empty() {
        format!("Project {name}")
    } else {
        options.description.to_string()
    };
    eghil_codegen::validate_name(name, options.plane).map_err(|e| anyhow::anyhow!("{e}"))?;

    let cwd = std::env::current_dir()?;
    let workspace = workspace_root().ok();

    // Placement: `--standalone` always wins; otherwise a eghil workspace
    // hosts `applications/<name>`; with no workspace above the cwd the
    // installed binary generates a self-contained project - the checkout-free
    // path is the default, not a special mode.
    let host_workspace = if options.standalone {
        None
    } else {
        workspace.as_ref()
    };
    let target_root;
    let layout;
    if let Some(root) = host_workspace {
        target_root = root.join("applications").join(name);
        // The emitted path is relative to the project directory, so the
        // checkout can move without breaking the generated manifest.
        layout = ProjectLayout::Workspace {
            umbrella: relative_path(&target_root, &root.join("framework/eghil")),
        };
    } else {
        let dep = match options.deps_root {
            Some(raw) => classify_deps_root(raw)?,
            None => EghilDep::Version,
        };
        target_root = cwd.join(name);
        layout = ProjectLayout::Standalone { dep };
    }
    if target_root.exists() {
        anyhow::bail!("{} already exists", target_root.display());
    }

    let features = if options.realtime {
        vec!["realtime".to_string()]
    } else {
        Vec::new()
    };
    let compliance = !options.bare && options.with_starter;

    // Where each relative path in the "created" listing is anchored.
    let list_base: &Path = host_workspace.map(|p| p.as_path()).unwrap_or(&target_root);

    let source = template_source(workspace.as_deref(), options.with_starter);
    let crate_name = format!("eghil-{name}");
    let mut written = Vec::new();
    for (rel, raw) in source.files()? {
        let mut content = raw
            .replace("__PROJECT_NAME__", name)
            .replace("__PROJECT_CRATE__", &crate_name)
            .replace("__PROJECT_DESCRIPTION__", &description);
        if rel == "Cargo.toml" {
            content = render_manifest(&content, &layout, &features)?;
        } else if options.bare {
            content = strip_compliance_blocks(&content);
        }
        let target = target_root.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, content)?;
        written.push(target);
    }

    // A resolved profile beside the project: `eghil up` and the optimizer read
    // this instead of re-deriving choices from flags.
    let template_label = match (options.with_starter, options.bare) {
        (true, true) => "starter-bare",
        (true, false) => "starter-compliance",
        (false, true) => "project-bare",
        (false, false) => "project",
    };
    let profile = target_root.join("eghil.toml");
    std::fs::write(
        &profile,
        project_profile(
            name,
            options.plane,
            template_label,
            options.db,
            options.realtime,
            compliance,
        ),
    )?;
    written.push(profile);

    // A standalone project has no enclosing fabric: carry its compose file,
    // dev URL and dev config so `eghil up` has something real to start and
    // every config-reading command has a file to read.
    if matches!(layout, ProjectLayout::Standalone { .. }) {
        let compose = target_root.join("docker-compose.yml");
        std::fs::write(&compose, dev_compose(options.db))?;
        written.push(compose);
        let env = target_root.join(".env");
        std::fs::write(&env, dev_env(options.db))?;
        written.push(env);
        let cfg_dir = target_root.join("config");
        std::fs::create_dir_all(&cfg_dir)?;
        let cfg = cfg_dir.join("dev.toml");
        std::fs::write(&cfg, dev_config(name))?;
        written.push(cfg);
        // The root `.env` above serves `eghil up` and `eghil test --pg`; the
        // running application reads dotenv files *next to its config file*, so
        // the same values must exist there or a fresh project boots with no
        // database and every generator step after it fails confusingly.
        let app_env = cfg_dir.join(".env");
        std::fs::write(&app_env, dev_env(options.db))?;
        written.push(app_env);
        let ignore = target_root.join(".gitignore");
        std::fs::write(&ignore, "/target\n.env\n")?;
        written.push(ignore);
    }

    for path in &written {
        let rel = path.strip_prefix(list_base).unwrap_or(path);
        println!("  + {}", rel.display());
    }
    match &layout {
        ProjectLayout::Workspace { .. } => {
            let root = host_workspace
                .ok_or_else(|| anyhow::anyhow!("workspace layout without a host workspace"))?;
            eghil_codegen::add_workspace_member(root, &format!("applications/{name}"))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            println!("  + workspace member applications/{name}");
            println!(
                "project {name} created at applications/{name} (one dependency: eghil via the umbrella crate)."
            );
        }
        ProjectLayout::Standalone { dep } => {
            println!(
                "project {name} created at ./{name} (one dependency: eghil {}).",
                match dep {
                    EghilDep::Version => format!("= \"={EGHIL_DIST_VERSION}\""),
                    EghilDep::FusedPath(p) => format!("via path {}", toml_path(p)),
                    EghilDep::UmbrellaPath(p) => {
                        format!("via the umbrella crate at {}", toml_path(p))
                    }
                }
            );
        }
    }
    if compliance {
        println!(
            "compliance defaults ON: consent.record/consent.status + a PHI read-audit trail \
             (regenerate with --bare for non-healthcare)."
        );
    }
    if options.with_starter {
        println!("starter extras:");
        println!(
            "  - web/index.html + web/app.js — SPA shell talking to /auth/* and your module routes"
        );
        println!("  - module.toml routes are named — generate URLs with the graph and OpenAPI client via: eghil sdk:openapi");
    }
    print_ladder(name, matches!(layout, ProjectLayout::Standalone { .. }));
    println!("Verify: cargo check -p {crate_name}");
    Ok(ExitCode::SUCCESS)
}

/// The resolved profile `eghil new` writes next to every project.
fn project_profile(
    name: &str,
    plane: &str,
    template: &str,
    db: &str,
    realtime: bool,
    compliance: bool,
) -> String {
    let port = if db == "mysql" { 3306 } else { 5432 };
    format!(
        r#"# eghil.toml — resolved by `eghil new`; edit freely.
# `eghil up` reads this file to bring the matching dev fabric up.
[project]
name = "{name}"
plane = "{plane}"
template = "{template}"
framework = "{EGHIL_DIST_VERSION}"

[database]
driver = "{db}"
url-env = "DATABASE_URL"
port = {port}

[runtime]
realtime = {realtime}

[compliance]
consent = {compliance}
phi-read-audit = {compliance}
"#
    )
}

/// Dev-only compose file for a standalone project: one database service, the
/// application itself stays on the host. Credentials are deliberately the
/// same throwaway pair the framework's own dev compose uses.
fn dev_compose(db: &str) -> String {
    if db == "mysql" {
        "services:\n  db:\n    image: mysql:8\n    environment:\n      MYSQL_ROOT_PASSWORD: eghil_dev_only\n      MYSQL_DATABASE: eghil_dev_only\n    ports:\n      - \"3306:3306\"\n    healthcheck:\n      test: [\"CMD\", \"mysqladmin\", \"ping\", \"-h\", \"127.0.0.1\", \"-peghil_dev_only\"]\n      interval: 2s\n      timeout: 2s\n      retries: 30\n".to_string()
    } else {
        "services:\n  db:\n    image: postgres:16-alpine\n    environment:\n      POSTGRES_USER: eghil\n      POSTGRES_PASSWORD: eghil_dev_only\n      POSTGRES_DB: eghil_dev_only\n    ports:\n      - \"5432:5432\"\n    healthcheck:\n      test: [\"CMD-SHELL\", \"pg_isready -U eghil -d eghil_dev_only\"]\n      interval: 2s\n      timeout: 2s\n      retries: 30\n".to_string()
    }
}

/// The dev `DATABASE_URL` for a standalone project; `eghil up` also writes
/// this into `.env` when it is missing.
fn dev_env(db: &str) -> String {
    if db == "mysql" {
        "DATABASE_URL=mysql://root:eghil_dev_only@127.0.0.1:3306/eghil_dev_only\n".to_string()
    } else {
        "DATABASE_URL=postgres://eghil:eghil_dev_only@127.0.0.1:5432/eghil_dev_only\n".to_string()
    }
}

/// The dev config a standalone project ships with.
///
/// `config_path` resolves `config/dev.toml` from the project root, and the
/// commands that read it (`serve`, `check`'s views lint, `openapi`, the
/// migration commands) refuse a named file that is not there — so a generated
/// project with no config is a project whose own gates cannot run. The layers
/// are framework defaults <- this file <- `.env` <- environment, which is why
/// nothing here repeats the `.env` URL and why no secret appears: the file is
/// committed, the credentials are not.
fn dev_config(name: &str) -> String {
    format!(
        r#"# config/dev.toml — written by `eghil new`; edit freely.
# Loaded as: framework defaults <- this file <- .env <- environment.
[app]
name = "{name}"
env = "dev"
listen = "127.0.0.1:8180"
# Dev-only: error responses carry redacted internal context. Never set in prod.
debug = true

[views]
# Project template roots, first hit wins. A root that does not exist warns at
# boot and at every `eghil view:*` run rather than serving an empty set.
paths = ["resources/views"]
"#
    )
}

/// The at-most-five-command ladder printed after `eghil new` (D3 gate).
fn print_ladder(name: &str, standalone: bool) {
    println!("next (5):");
    let mut step = 0;
    let mut next = |line: &str| {
        step += 1;
        println!("  {step}. {line}");
    };
    if standalone {
        next(&format!("cd {name}"));
        next("eghil up            # dev database in Docker (compose file included)");
        next("cargo check          # the module builds with its one dependency");
        next("cargo test");
        next("eghil doctor");
    } else {
        next("eghil up            # dev database + migrate + seed");
        next("eghil serve         # API + web shell");
        next("eghil test");
        next("eghil graph         # routes/capabilities from module.toml");
        next("eghil doctor");
    }
}

/// TOML-safe path: forward slashes work on every platform and avoid the
/// escaped-backslash mangling a Windows path would otherwise need.
///
/// The Windows verbatim prefix is stripped first. `Path::canonicalize` hands
/// back `\\?\C:\...`, and a manifest carrying that does not parse at all:
/// once the backslashes are swapped it reads `//?/C:/...`, which cargo treats
/// as a URL rather than a path. Left unstripped, every `--deps-root` run on
/// Windows produced a project that would not build. The UNC form
/// `\\?\UNC\server\share` keeps its leading double slash, because that is what
/// a share looks like once the prefix is gone.
fn toml_path(p: &Path) -> String {
    let raw = p.to_string_lossy();
    let unverbatimited = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    };
    unverbatimited.replace('\\', "/")
}

/// eghil make <kind> <name> [--module <m>]: scaffold one file (item 30).
fn make_kind(kind: &str, name: &str, module: Option<String>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let module = match kind {
        "migration" => {
            // Timestamped platform migration; same path eghil make:migration uses.
            return make_migration(name);
        }
        _ => module.ok_or_else(|| {
            anyhow::anyhow!("make:{kind} needs --module <name> (create one with make:module)")
        })?,
    };
    if !root.join("applications").join(&module).exists() {
        anyhow::bail!("module {module:?} not found under applications/ (create it with: eghil make:module {module})");
    }
    let (rel, content) = eghil_codegen::generators::generate(kind, &module, name)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let path = root.join(&rel);
    if path.exists() {
        anyhow::bail!("refusing to overwrite existing file: {}", path.display());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, content)?;
    let display = path.strip_prefix(&root).unwrap_or(&path);
    println!("  + {}", display.display());
    println!("{kind} {name} scaffolded. Wire it into the module mod tree to compile it.");
    Ok(ExitCode::SUCCESS)
}
// -------------------------------------------------- storage + testing (W5)

/// `eghil storage:link` paths: <root>/public/storage -> <root>/storage/local
/// (the local disk root the platform StorageProvider serves — see the
/// `StorageProvider` in eghil-demo's host).
fn storage_link_paths(root: &Path) -> (PathBuf, PathBuf) {
    (
        root.join("public").join("storage"),
        root.join("storage").join("local"),
    )
}

#[cfg(unix)]
fn make_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn make_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

/// Wave 5: create public/storage -> storage/local. Refuses to overwrite
/// (docs/19); `--force` replaces an existing link or file — a real
/// directory at the link path is never deleted automatically.
fn storage_link_at(root: &Path, force: bool) -> anyhow::Result<()> {
    let (link, target) = storage_link_paths(root);
    let link_disp = link.strip_prefix(root).unwrap_or(&link);
    match std::fs::symlink_metadata(&link) {
        // Fresh create.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => anyhow::bail!("cannot inspect {}: {e}", link_disp.display()),
        // A real directory at the link path may hold real files: never
        // delete it, even with --force (honest refusal beats data loss).
        Ok(meta) if meta.is_dir() => anyhow::bail!(
            "{} is a real directory, not a link — remove it manually if you are sure (never deleted automatically)",
            link_disp.display()
        ),
        // Existing link (including a dangling one) or plain file.
        Ok(_) => {
            if !force {
                anyhow::bail!(
                    "the {} link already exists (use --force to replace it)",
                    link_disp.display()
                );
            }
            std::fs::remove_file(&link)
                .map_err(|e| anyhow::anyhow!("cannot replace {}: {e}", link_disp.display()))?;
        }
    }
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| anyhow::anyhow!("cannot create {}: {e}", parent.display()))?;
    }
    // A dangling link is useless: make sure the disk root exists first
    // (LocalDisk::new would create it at boot anyway).
    std::fs::create_dir_all(&target)
        .map_err(|e| anyhow::anyhow!("cannot create storage root {}: {e}", target.display()))?;
    make_symlink(&target, &link).map_err(|e| {
        #[cfg(windows)]
        let msg = format!(
            "cannot create {}: {e} (Windows needs Developer Mode or an elevated shell for symlinks)",
            link_disp.display()
        );
        #[cfg(not(windows))]
        let msg = format!("cannot create {}: {e}", link_disp.display());
        anyhow::anyhow!(msg)
    })?;
    let target_disp = target.strip_prefix(root).unwrap_or(&target);
    println!("  + {} -> {}", link_disp.display(), target_disp.display());
    Ok(())
}

fn storage_link(force: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    storage_link_at(&root, force)?;
    Ok(ExitCode::SUCCESS)
}

/// Extract `(ok, passed, failed)` from a harness `test result:` line
/// (`test result: ok. 12 passed; 0 failed; ...` or `... FAILED. 12 passed;
/// 1 failed; ...`); unrelated lines report None.
fn parse_test_result(line: &str) -> Option<(bool, u64, u64)> {
    let rest = line.split("test result: ").nth(1)?;
    let mut fields = rest.split(';');
    let outcome = fields.next()?;
    let failed_field = fields.next().unwrap_or_default();
    let ok = outcome.starts_with("ok.");
    let passed = first_count(outcome)?;
    let failed = first_count(failed_field).unwrap_or(0);
    Some((ok, passed, failed))
}

/// First whitespace token that parses as a count (`"ok. 12 passed"` -> 12).
fn first_count(field: &str) -> Option<u64> {
    field.split_whitespace().find_map(|t| t.parse::<u64>().ok())
}

/// Wave 5: cargo-test wrapper — streams the harness output (test lines to
/// stdout, compile output straight through on stderr) and prints a pass/fail
/// summary. `--pg` adds `--features pg-tests` and requires the compose
/// database (DATABASE_URL in the environment or <root>/.env).
fn run_tests(pg: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    if pg && !has_database_url(&root) {
        anyhow::bail!(
            "eghil test --pg requires the compose database: set DATABASE_URL (environment or <root>/.env) — see docs/05-DATABASE.md"
        );
    }
    let mut command = std::process::Command::new("cargo");
    command.arg("test").args(["--workspace", "--locked"]);
    if pg {
        command.args(["--features", "pg-tests"]);
    }
    command
        .current_dir(&root)
        .stdout(std::process::Stdio::piped());
    println!("eghil test{} ...", if pg { " --pg" } else { "" });
    let mut child = command
        .spawn()
        .map_err(|e| anyhow::anyhow!("cannot start cargo: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("cannot capture cargo output"))?;
    let (mut ok_suites, mut failed_suites, mut passed, mut failed) = (0u64, 0u64, 0u64, 0u64);
    for line in std::io::BufRead::lines(std::io::BufReader::new(stdout)) {
        let line = line?;
        if let Some((ok, p, f)) = parse_test_result(&line) {
            if ok {
                ok_suites += 1;
            } else {
                failed_suites += 1;
            }
            passed += p;
            failed += f;
        }
        println!("{line}");
    }
    let status = child.wait()?;
    let verdict = if status.success() && failed == 0 && failed_suites == 0 {
        "PASS"
    } else {
        "FAIL"
    };
    println!(
        "eghil test: {verdict} — {passed} passed, {failed} failed ({ok_suites} ok / {failed_suites} failed suite result line(s))"
    );
    Ok(if verdict == "PASS" {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// DATABASE_URL from the environment, falling back to <root>/.env (the
/// compose database lands there in dev).
fn has_database_url(root: &Path) -> bool {
    if std::env::var_os("DATABASE_URL").is_some_and(|v| !v.is_empty()) {
        return true;
    }
    let Ok(text) = std::fs::read_to_string(root.join(".env")) else {
        return false;
    };
    text.lines().any(|line| {
        line.trim()
            .strip_prefix("DATABASE_URL=")
            .is_some_and(|value| {
                !value
                    .trim()
                    .trim_matches(|c: char| c == '"' || c == '\'')
                    .is_empty()
            })
    })
}

// ------------------------------------------------------------------- build

fn rustc_version() -> String {
    std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

/// Where a build put `name`, honoring a shared `--cache-dir`. The default is
/// exactly `eghil_deployment::artifact_path` — one layout, no second answer.
fn built_artifact_path(
    root: &Path,
    target_dir: Option<&Path>,
    name: &str,
    profile: eghil_deployment::BuildProfile,
) -> PathBuf {
    match target_dir {
        None => eghil_deployment::artifact_path(root, name, profile),
        Some(dir) => {
            let mut file = name.to_string();
            if cfg!(windows) {
                file.push_str(".exe");
            }
            dir.join(profile.target_dir()).join(file)
        }
    }
}

/// The two runtime binaries the D23 cache covers. `eghil-console` is
/// deliberately excluded: a running CLI cannot replace its own binary on
/// Windows, so its refresh is tolerated as skipped and can never be claimed
/// as a verified cache artifact.
const CACHE_PACKAGE_SET: &str = "eghil-demo,eghil-worker";

fn build(profile_raw: &str, use_cache: bool, cache_dir: Option<&str>) -> anyhow::Result<ExitCode> {
    use eghil_deployment::cache;

    let root = workspace_root()?;
    let profile =
        eghil_deployment::BuildProfile::parse(profile_raw).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!(
        "eghil build — profile {} (matrix: RELEASE.md)",
        profile.as_str()
    );
    let target_dir = cache_dir.map(|raw| {
        let path = PathBuf::from(raw);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    });
    if let Some(dir) = &target_dir {
        println!("  target dir   {}", dir.display());
    }

    // D23: the cache identity is every input this command can observe. The
    // source digest covers every watched input (kernel, tools, templates,
    // lockfile, toolchain file); the toolchain string covers the compiler.
    // A miss must always name its reason — a silent full build is not a hit.
    let cache_input = cache::CacheInput {
        version: EGHIL_DIST_VERSION.to_string(),
        profile,
        target: CACHE_PACKAGE_SET.to_string(),
        output_dir: target_dir
            .as_ref()
            .map(|dir| dir.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default(),
        features: Vec::new(),
        toolchain: rustc_version(),
        source_digest: eghil_analyzer::devloop::workspace_source_digest(&root),
    };
    let cache_key = cache::cache_key(&cache_input);
    println!(
        "  cache        {}… ({})",
        &cache_key[..12.min(cache_key.len())],
        if use_cache { "use-cache" } else { "record" }
    );

    let mut reused = false;
    if use_cache {
        match cache::read_cache(&root, &cache_key) {
            Ok(Some(record)) => {
                let verdict = match cache::validate_cache(&record, &cache_input) {
                    cache::CacheVerdict::Hit => cache::verify_artifacts(&root, &record),
                    miss => miss,
                };
                match verdict {
                    cache::CacheVerdict::Hit => {
                        reused = true;
                        println!(
                            "  cache hit    toolchain, source tree, profile, package set and {} \
                             artifact(s) verified; Cargo skipped for {}",
                            record.artifacts.len(),
                            CACHE_PACKAGE_SET
                        );
                    }
                    cache::CacheVerdict::Miss(reason) => {
                        println!("  cache miss   {reason}; building");
                    }
                }
            }
            Ok(None) => println!("  cache miss   no recorded build for this source tree; building"),
            Err(error) => println!("  cache miss   {error}; building"),
        }
    }

    let started = std::time::Instant::now();
    if !reused {
        let mut runtime = std::process::Command::new("cargo");
        runtime
            .arg("build")
            .args(profile.cargo_flag())
            .args(["-p", "eghil-host-demo", "-p", "eghil-host-worker"])
            .current_dir(&root);
        if let Some(dir) = &target_dir {
            runtime.env("CARGO_TARGET_DIR", dir);
        }
        let status = runtime.status()?;
        if !status.success() {
            anyhow::bail!("cargo build failed ({status})");
        }
    }
    // The running CLI cannot replace its own binary on Windows (file lock),
    // so build eghil-console separately and tolerate that one failure when
    // the running executable lives inside the target dir.
    let mut cli_build = std::process::Command::new("cargo");
    cli_build
        .arg("build")
        .args(profile.cargo_flag())
        .args(["-p", "eghil-console"])
        .current_dir(&root);
    if let Some(dir) = &target_dir {
        cli_build.env("CARGO_TARGET_DIR", dir);
    }
    let cli_status = cli_build.status()?;
    if !cli_status.success() {
        let running_from_target = std::env::current_exe()
            .map(|exe| exe.starts_with(root.join("target")))
            .unwrap_or(false);
        if running_from_target {
            println!("warning: eghil-console binary is locked while running; skipped its refresh");
        } else {
            anyhow::bail!("cargo build failed ({cli_status})");
        }
    }
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let (git_commit, git_dirty) = eghil_deployment::git_identity(&root);
    let workspace_version = EGHIL_DIST_VERSION.to_string();
    // Wave M4: content-address each binary as it is recorded. This fails the
    // build rather than recording a placeholder, for the reason `migrations`
    // below already fails — a manifest missing a digest cannot be verified
    // later, and silently reporting that later would be a false all-clear.
    let mut artifacts = Vec::with_capacity(eghil_deployment::RELEASE_BINARIES.len());
    let mut cached_artifacts = Vec::new();
    for name in eghil_deployment::RELEASE_BINARIES {
        let path = built_artifact_path(&root, target_dir.as_deref(), name, profile);
        let digest = eghil_deployment::artifact_digest(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("  digest {name}  {digest}");
        if CACHE_PACKAGE_SET.split(',').any(|package| package == *name) {
            cached_artifacts.push(eghil_deployment::cache::CachedArtifact {
                name: (*name).to_string(),
                path: eghil_deployment::cache::artifact_path_text(&root, &path),
                sha256: digest.clone(),
            });
        }
        artifacts.push(eghil_deployment::Artifact {
            name: (*name).to_string(),
            version: workspace_version.clone(),
            profile,
            sha256: Some(digest),
        });
    }
    let manifest = eghil_deployment::ReleaseManifest {
        version: workspace_version.clone(),
        profile,
        artifacts,
        git_commit,
        git_dirty,
        built_at: time::OffsetDateTime::now_utc(),
        rustc: rustc_version(),
        // Phase S: record the schema this release ships, so `eghil upgrade`
        // can diff it against `eghil_migrations` and tell an operator which
        // framework migrations they still owe. Failing here is deliberate — a
        // release built without its migration set would later report a false
        // all-clear.
        migrations: eghil_deployment::shipped_migrations(&root)
            .map_err(|e| anyhow::anyhow!("{e}"))?,
    };
    let path =
        eghil_deployment::write_manifest(&root, &manifest).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("release manifest: {}", path.display());
    println!(
        "artifacts: {}",
        manifest
            .artifacts
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if !reused {
        let record = eghil_deployment::cache::CacheManifest {
            schema: eghil_deployment::cache::CACHE_SCHEMA,
            key: cache_key,
            input: cache_input,
            artifacts: cached_artifacts,
            built_unix: time::OffsetDateTime::now_utc().unix_timestamp().max(0) as u64,
            duration_ms,
        };
        match eghil_deployment::cache::write_cache(&root, &record) {
            Ok(path) => println!(
                "build cache: {} ({} package(s), {} ms)",
                path.display(),
                CACHE_PACKAGE_SET.split(',').count(),
                duration_ms
            ),
            Err(error) => println!("warning: build cache not recorded: {error}"),
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn release_manifest(
    verify: bool,
    dist: Option<&str>,
    require_provenance: bool,
    trust: Option<&str>,
) -> anyhow::Result<ExitCode> {
    if let Some(dist) = dist {
        return release_evidence_verify(dist, require_provenance, trust);
    }
    let root = workspace_root()?;
    let Some(manifest) =
        eghil_deployment::read_manifest(&root).map_err(|e| anyhow::anyhow!("{e}"))?
    else {
        if verify {
            // "Nothing to check" is not "everything checked out", and a CI
            // job that reads exit codes only sees the difference in one of
            // these two branches.
            println!("[!!] no release manifest found - run `eghil build` first");
            return Ok(ExitCode::FAILURE);
        }
        println!("no release manifest found (run `eghil build` first).");
        return Ok(ExitCode::SUCCESS);
    };

    if verify {
        return release_verify(&root, &manifest);
    }

    let raw = serde_json::to_string_pretty(&manifest)?;
    println!("{raw}");
    Ok(ExitCode::SUCCESS)
}

/// Re-hash every artifact against the digest the build recorded. Read-only:
/// nothing is written, no binary is run, and the manifest is untouched.
fn release_verify(
    root: &std::path::Path,
    manifest: &eghil_deployment::ReleaseManifest,
) -> anyhow::Result<ExitCode> {
    println!("eghil release --verify - read-only; re-hashes artifacts, writes nothing");
    let verdicts = eghil_deployment::verify_artifacts(root, manifest);
    let mut failed = 0usize;
    for v in &verdicts {
        match v {
            eghil_deployment::ArtifactVerdict::Match { name } => {
                println!("  [ok] {name} - digest matches");
            }
            eghil_deployment::ArtifactVerdict::Mismatch {
                name,
                expected,
                actual,
            } => {
                failed += 1;
                println!("  [!!] {name} - digest MISMATCH (recorded {expected}, on disk {actual})");
            }
            eghil_deployment::ArtifactVerdict::Missing { name, path } => {
                failed += 1;
                println!(
                    "  [!!] {name} - not found at {} (rebuild with `eghil build`)",
                    path.display()
                );
            }
            eghil_deployment::ArtifactVerdict::Undigested { name } => {
                // Cannot tell, and reported as failure: the manifest predates
                // digests, so passing here would assert an integrity nobody
                // ever checked.
                failed += 1;
                println!(
                    "  [!!] {name} - manifest records no digest (cannot tell) - run `eghil build`"
                );
            }
        }
    }
    if failed == 0 {
        println!(
            "  {} artifact(s) verified against {}",
            verdicts.len(),
            eghil_deployment::manifest_path(root).display()
        );
    } else {
        println!("{failed} of {} artifact(s) did not verify", verdicts.len());
    }
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Verify a **published** release's evidence chain, read-only: the install
/// manifest, the SBOM it names, every archive, the capability notes they
/// carry, and the provenance statement that ties them together.
///
/// This is the deploy-side gate. A release that ships no statement is still
/// installable (the installers only require the SBOM), but a deploy that
/// demands provenance says so explicitly rather than quietly passing.
fn release_evidence_verify(
    dist: &str,
    require_provenance: bool,
    trust_path: Option<&str>,
) -> anyhow::Result<ExitCode> {
    use eghil_deployment::install::{
        read_install_manifest, verify_install_release, EvidenceStatus, INSTALL_MANIFEST_FILE,
    };
    use eghil_integrity::signature::TrustRoot;

    let dir = std::path::Path::new(dist);
    if !dir.is_dir() {
        anyhow::bail!("release --verify: {dist} is not a directory");
    }
    let manifest_path = dir.join(INSTALL_MANIFEST_FILE);
    let manifest = read_install_manifest(&manifest_path)
        .map_err(|e| anyhow::anyhow!("release --verify: {e}"))?;
    // ADR 0034: an explicit --trust always wins; otherwise the workspace
    // default (`trust/release-signing.toml`) turns signature checking on when
    // it exists, and its absence is reported rather than assumed.
    let trust = match trust_path {
        Some(path) => Some(
            TrustRoot::load(std::path::Path::new(path))
                .map_err(|e| anyhow::anyhow!("release --verify: {e}"))?,
        ),
        None => match workspace_root() {
            Ok(root) => TrustRoot::load_workspace(&root)
                .map_err(|e| anyhow::anyhow!("release --verify: {e}"))?,
            Err(_) => None,
        },
    };
    let evidence = verify_install_release(dir, &manifest_path, &manifest, trust.as_ref())
        .map_err(|e| anyhow::anyhow!("release --verify: {e}"))?;

    println!("eghil release --verify - read-only; verifies the release evidence chain");
    for subject in &evidence.subjects {
        match &subject.status {
            EvidenceStatus::Verified => {
                println!("  [ok] {} - {}", subject.kind.label(), subject.name)
            }
            EvidenceStatus::Missing => {
                println!(
                    "  [!!] {} - {} is not in the release",
                    subject.kind.label(),
                    subject.name
                )
            }
            EvidenceStatus::Mismatch { expected, actual } => {
                println!(
                    "  [!!] {} - {} does not match (expected {expected}, got {actual})",
                    subject.kind.label(),
                    subject.name
                )
            }
        }
    }
    let complete = evidence.is_complete(require_provenance);
    if !evidence.signature_checked {
        println!("  provenance signature: not checked (no trust root; pass --trust <file>)");
    }
    if complete {
        println!(
            "  release {} verified: {} subject(s), provenance {}",
            manifest.version,
            evidence.subjects.len(),
            if evidence.provenance_verified {
                "attested"
            } else {
                "not shipped (not required)"
            }
        );
    } else {
        println!(
            "  release {} did NOT verify: {} mismatch(es), {} missing",
            manifest.version,
            evidence.mismatches(),
            evidence.missing()
        );
    }
    Ok(if complete {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

// ------------------------------------------------------------ self-update

#[derive(Debug)]
enum ManifestEndpoint {
    File(PathBuf),
    Url(String),
}

/// Resolve `--manifest`/`EGHIL_RELEASE_BASE`/default into a concrete source.
/// A path that does not exist is an error, never a silent network fallback:
/// an offline or typo'd `--manifest` must not quietly check a different release.
fn manifest_endpoint(source: Option<&str>) -> anyhow::Result<(ManifestEndpoint, String)> {
    use eghil_deployment::install::{DEFAULT_RELEASE_BASE, INSTALL_MANIFEST_FILE};
    if let Some(raw) = source {
        let raw = raw.trim();
        if raw.is_empty() {
            anyhow::bail!("self-update: --manifest is empty");
        }
        if raw.starts_with("https://") || raw.starts_with("http://") {
            let url = if raw.ends_with(".json") {
                raw.to_string()
            } else {
                format!("{}/{INSTALL_MANIFEST_FILE}", raw.trim_end_matches('/'))
            };
            return Ok((ManifestEndpoint::Url(url.clone()), url));
        }
        if raw.contains("://") {
            anyhow::bail!(
                "self-update: only https:// and http:// manifest URLs are supported (got {raw})"
            );
        }
        let path = PathBuf::from(raw);
        if !path.is_file() {
            anyhow::bail!(
                "self-update: manifest file {} does not exist",
                path.display()
            );
        }
        let label = path.display().to_string();
        return Ok((ManifestEndpoint::File(path), label));
    }
    let base = std::env::var("EGHIL_RELEASE_BASE")
        .ok()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_RELEASE_BASE.to_string());
    let url = if base.ends_with(".json") {
        base
    } else {
        format!("{}/{INSTALL_MANIFEST_FILE}", base.trim_end_matches('/'))
    };
    Ok((
        ManifestEndpoint::Url(url.clone()),
        format!("{url} (release channel)"),
    ))
}

fn fetch_install_manifest(url: &str) -> anyhow::Result<eghil_deployment::install::InstallManifest> {
    const LIMIT: u64 = 1024 * 1024;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(format!("eghil/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| anyhow::anyhow!("self-update: cannot build the HTTP client: {e}"))?;
    let response = client
        .get(url)
        .send()
        .map_err(|e| anyhow::anyhow!("self-update: cannot reach {url}: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        anyhow::bail!("self-update: {url} answered HTTP {status}");
    }
    if response.content_length().is_some_and(|len| len > LIMIT) {
        anyhow::bail!("self-update: {url} declares a manifest larger than 1 MiB");
    }
    let body = response
        .text()
        .map_err(|e| anyhow::anyhow!("self-update: cannot read {url}: {e}"))?;
    if body.len() as u64 > LIMIT {
        anyhow::bail!("self-update: {url} returned a manifest larger than 1 MiB");
    }
    eghil_deployment::install::parse_install_manifest(&body)
        .map_err(|e| anyhow::anyhow!("self-update: {e}"))
}

fn load_install_manifest(
    source: Option<&str>,
) -> anyhow::Result<(eghil_deployment::install::InstallManifest, String)> {
    let (endpoint, label) = manifest_endpoint(source)?;
    let manifest = match endpoint {
        ManifestEndpoint::File(path) => eghil_deployment::install::read_install_manifest(&path)
            .map_err(|e| anyhow::anyhow!("self-update: {e}"))?,
        ManifestEndpoint::Url(url) => fetch_install_manifest(&url)?,
    };
    Ok((manifest, label))
}

fn host_install_target() -> anyhow::Result<&'static str> {
    if let Ok(raw) = std::env::var("EGHIL_TARGET") {
        let target = eghil_deployment::install::install_target(raw.trim()).ok_or_else(|| {
            anyhow::anyhow!(
                "self-update: EGHIL_TARGET {raw:?} is not a release target (one of {})",
                eghil_deployment::install::SUPPORTED_TARGETS
                    .iter()
                    .map(|t| t.triple)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        return Ok(target.triple);
    }
    let triple = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        (os, arch) => anyhow::bail!(
            "self-update: no release asset for {os}/{arch}; set EGHIL_TARGET to one of {}",
            eghil_deployment::install::SUPPORTED_TARGETS
                .iter()
                .map(|t| t.triple)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    Ok(triple)
}

fn render_self_update(
    current: &str,
    manifest: &eghil_deployment::install::InstallManifest,
    target: &str,
    asset: &eghil_deployment::install::InstallAsset,
    source: &str,
) -> (String, serde_json::Value) {
    use eghil_deployment::install::compare_versions;
    let relation = compare_versions(current, &manifest.version)
        .map(|o| match o {
            std::cmp::Ordering::Less => "newer_release",
            std::cmp::Ordering::Equal => "current",
            std::cmp::Ordering::Greater => "local_ahead",
        })
        .unwrap_or("unknown");
    let update_available = relation == "newer_release";
    let status = match relation {
        "newer_release" => "update available",
        "current" => "up to date",
        "local_ahead" => "this build is newer than the published release",
        _ => "cannot compare versions",
    };

    let installer = if target.contains("windows") {
        format!(
            "platform\\eghil-platform\\install\\install.ps1 -Version {}",
            manifest.version
        )
    } else {
        format!(
            "platform/eghil-platform/install/install.sh --version {}",
            manifest.version
        )
    };

    let mut text = String::from("eghil self-update --check (read-only)\n");
    text.push_str(&format!("  current   {current}\n"));
    text.push_str(&format!("  latest    {}\n", manifest.version));
    text.push_str(&format!("  status    {status}\n"));
    text.push_str(&format!("  tag       {}\n", manifest.tag));
    text.push_str(&format!("  channel   {}\n", manifest.channel));
    text.push_str(&format!("  target    {target}\n"));
    text.push_str(&format!("  min OS    {}\n", asset.min_os));
    text.push_str(&format!("  asset     {}\n", asset.url));
    text.push_str(&format!("  sha256    {}\n", asset.sha256));
    text.push_str(&format!("  manifest  {source}\n"));
    if update_available {
        text.push_str(&format!("  install   {installer}\n"));
    }
    text.push_str(
        "No binary was changed: applying an update belongs to the attested\n\
         installer, not to a silent self-replace.\n",
    );

    let json = serde_json::json!({
        "current": current,
        "latest": manifest.version,
        "relation": relation,
        "update_available": update_available,
        "tag": manifest.tag,
        "channel": manifest.channel,
        "target": target,
        "url": asset.url,
        "sha256": asset.sha256,
        "size": asset.size,
        "min_os": asset.min_os,
        "manifest_source": source,
    });
    (text, json)
}

fn self_update(check: bool, source: Option<&str>, json: bool) -> anyhow::Result<ExitCode> {
    if !check {
        println!(
            "self-update: applying an update is not implemented in this release \
             (W9: the attested installer owns replacement); use `eghil self-update --check`."
        );
        return Ok(ExitCode::FAILURE);
    }
    let (manifest, label) = load_install_manifest(source)?;
    let target = host_install_target()?;
    let asset = manifest.asset_for(target).ok_or_else(|| {
        anyhow::anyhow!(
            "self-update: release {} has no asset for {target} (it ships: {})",
            manifest.version,
            manifest
                .assets
                .iter()
                .map(|a| a.target.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let current = env!("CARGO_PKG_VERSION");
    let (text, value) = render_self_update(current, &manifest, target, asset, &label);
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        print!("{text}");
    }
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------------------- flags

fn flag_store(root: &std::path::Path) -> eghil_feature_flags::FileFlagStore {
    eghil_feature_flags::FileFlagStore::new(eghil_feature_flags::default_flags_path(root))
}

fn flag_list() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let registry = eghil_feature_flags::platform_registry();
    let store = flag_store(&root);
    let states = eghil_feature_flags::FlagStore::all(&store).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("platform flags ({}):", registry.definitions().len());
    for def in registry.definitions() {
        let state = states.iter().find(|st| st.name == def.name);
        let stage = state.map(|st| st.stage).unwrap_or(def.default_stage);
        println!(
            "  {:<20} {:<10} {}",
            def.name,
            stage.as_str(),
            def.description
        );
        if let Some(st) = state {
            for (tenant, tenant_stage) in &st.tenant_stages {
                println!("    tenant {tenant}: {}", tenant_stage.as_str());
            }
        }
    }
    println!(
        "state file: {}",
        eghil_feature_flags::default_flags_path(&root).display()
    );
    Ok(ExitCode::SUCCESS)
}

fn flag_set(name: &str, stage_raw: &str, tenant: Option<String>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let stage =
        eghil_feature_flags::RolloutStage::parse(stage_raw).map_err(|e| anyhow::anyhow!("{e}"))?;
    let service = eghil_feature_flags::FlagService::new(
        std::sync::Arc::new(eghil_feature_flags::platform_registry()),
        std::sync::Arc::new(flag_store(&root)),
    );
    let state = match tenant {
        Some(raw) => {
            let tenant_id = eghil_foundation::TenantId::from_uuid(
                uuid::Uuid::parse_str(&raw).map_err(|e| anyhow::anyhow!("bad tenant uuid: {e}"))?,
            );
            service
                .set_tenant_stage(name, tenant_id, stage)
                .map_err(|e| anyhow::anyhow!("{e}"))?
        }
        None => service
            .set_stage(name, stage)
            .map_err(|e| anyhow::anyhow!("{e}"))?,
    };
    let revision = eghil_feature_flags::FlagStore::revision(&*service.store)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!(
        "flag {} -> {} (feature revision {})",
        state.name,
        state.stage.as_str(),
        revision.0
    );
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------------------ prompts

fn stdin_interactive() -> bool {
    std::io::stdin().is_terminal()
}

/// Ask one question on stdin; `None` when not interactive (item 50, L56).
fn prompt_value(label: &str, default: Option<&str>) -> Option<String> {
    if !stdin_interactive() {
        return None;
    }
    use std::io::Write;
    match default {
        Some(d) => print!("{label} [{d}]: "),
        None => print!("{label}: "),
    }
    let _ = std::io::stdout().flush();
    let mut buf = String::new();
    let read = std::io::stdin().read_line(&mut buf).ok()?;
    if read == 0 {
        return None;
    }
    let trimmed = buf.trim();
    if trimmed.is_empty() {
        default.map(|s| s.to_string())
    } else {
        Some(trimmed.to_string())
    }
}

/// Yes/no confirmation; defaults to no and is always no off-terminal.
fn confirm(question: &str) -> bool {
    matches!(
        prompt_value(question, Some("y/N")).as_deref(),
        Some("y" | "yes" | "Y" | "YES" | "Yes")
    )
}

fn resolve_name_or_prompt(kind: &str, name: Option<String>) -> anyhow::Result<String> {
    if let Some(name) = name {
        return Ok(name);
    }
    match prompt_value(&format!("{kind} name ([a-z], digits, hyphens)"), None) {
        Some(name) if !name.trim().is_empty() => Ok(name),
        _ => anyhow::bail!(
            "{kind} name required (pass it as an argument or run in an interactive terminal)"
        ),
    }
}

fn make_module_cmd(
    name: Option<String>,
    plane: &str,
    description: &str,
) -> anyhow::Result<ExitCode> {
    let name = resolve_name_or_prompt("module", name)?;
    make_module(&name, plane, description)
}

fn new_project_cmd(
    name: Option<String>,
    options: NewProjectOptions<'_>,
) -> anyhow::Result<ExitCode> {
    let name = resolve_name_or_prompt("project", name)?;
    new_project(&name, &options)
}

// ------------------------------------------------------------------ inspect

fn trace_store(root: &Path) -> FileTraceStore {
    FileTraceStore::standard(root)
}

fn parse_execution_id(raw: &str) -> anyhow::Result<eghil_foundation::ExecutionId> {
    let uuid = uuid::Uuid::parse_str(raw)
        .map_err(|e| anyhow::anyhow!("invalid execution id {raw:?}: {e}"))?;
    Ok(eghil_foundation::ExecutionId::from_uuid(uuid))
}

fn truncate(raw: &str, max: usize) -> String {
    let count = raw.chars().count();
    if count <= max {
        raw.to_string()
    } else {
        let kept: String = raw.chars().take(max.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

fn rfc3339(when: time::OffsetDateTime) -> String {
    when.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "?".to_string())
}

/// `eghil inspect execution|delta|authorization|n-plus-one [id]` (item 45, L60).
fn inspect(
    what: &str,
    id: Option<&str>,
    limit: usize,
    threshold: usize,
) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let store = trace_store(&root);
    match what {
        "execution" => match id {
            Some(raw) => {
                match store
                    .get(parse_execution_id(raw)?)
                    .map_err(|e| anyhow::anyhow!("{e}"))?
                {
                    Some(trace) => {
                        println!("{}", eghil_execution::render_trace(&trace));
                        Ok(ExitCode::SUCCESS)
                    }
                    None => {
                        eprintln!("no trace for {raw} under storage/framework/traces");
                        Ok(ExitCode::FAILURE)
                    }
                }
            }
            None => inspect_recent(&store, limit),
        },
        "delta" | "authorization" => inspect_view(&store, id, what),
        "n-plus-one" => inspect_n_plus_one(&store, limit, threshold),
        other => anyhow::bail!(
            "unknown inspect target {other:?} (expected execution|delta|authorization|n-plus-one)"
        ),
    }
}

fn inspect_recent(store: &dyn TraceStore, limit: usize) -> anyhow::Result<ExitCode> {
    let traces = store.recent(limit).map_err(|e| anyhow::anyhow!("{e}"))?;
    if traces.is_empty() {
        println!("no recorded traces under storage/framework/traces");
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "{:<38} {:<25} {:<32} {:<8} {:>7} {:>9}",
        "execution", "started (utc)", "operation", "authz", "queries", "ms"
    );
    for trace in &traces {
        println!(
            "{:<38} {:<25} {:<32} {:<8} {:>7} {:>9.1}",
            trace.execution_id,
            rfc3339(trace.started_at),
            truncate(&trace.operation, 32),
            trace.authz,
            trace.query_count(),
            trace.duration_ms
        );
    }
    println!("inspect one with: eghil inspect execution <id>");
    Ok(ExitCode::SUCCESS)
}

fn inspect_view(store: &dyn TraceStore, id: Option<&str>, view: &str) -> anyhow::Result<ExitCode> {
    let Some(raw) = id else {
        anyhow::bail!("eghil inspect {view} needs an execution id");
    };
    let Some(trace) = store
        .get(parse_execution_id(raw)?)
        .map_err(|e| anyhow::anyhow!("{e}"))?
    else {
        eprintln!("no trace for {raw} under storage/framework/traces");
        return Ok(ExitCode::FAILURE);
    };
    println!("{view} — execution {}", trace.execution_id);
    println!("────────────────────────────");
    match view {
        "delta" => {
            println!("deltas written   {}", trace.deltas_written);
            println!("audit written    {}", trace.audit_written);
            println!("outbox queued    {}", trace.outbox_queued);
            println!(
                "replayed         {}",
                if trace.idempotent_replay {
                    "yes (idempotent replay)"
                } else {
                    "no"
                }
            );
            let input = serde_json::to_string(&trace.input).unwrap_or_default();
            println!("captured input   {}", truncate(&input, 120));
            if let Some(error) = &trace.error {
                println!("error            {error}");
            }
            println!("note: stone payloads live in the delta store; traces record counts + captured input only");
        }
        "authorization" => {
            println!("operation        {}", trace.operation);
            println!(
                "capability       {}",
                trace
                    .capability
                    .as_deref()
                    .unwrap_or("— (authenticated-only)")
            );
            println!("decision         {}", trace.authz);
            println!("plane            {}", trace.plane);
            println!("principal        {}", principal_label(&trace));
            println!("tenant           {}", tenant_label(&trace));
            println!(
                "scope            {}",
                if trace.scope_paths.is_empty() {
                    "—".to_string()
                } else {
                    trace.scope_paths.join(", ")
                }
            );
        }
        _ => unreachable!("inspect_view called with {view}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn inspect_n_plus_one(
    store: &dyn TraceStore,
    limit: usize,
    threshold: usize,
) -> anyhow::Result<ExitCode> {
    let traces = store
        .recent(limit.max(20))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if traces.is_empty() {
        println!("no recorded traces to scan");
        return Ok(ExitCode::SUCCESS);
    }
    let findings = eghil_execution::detect_n_plus_one(&traces, threshold);
    if findings.is_empty() {
        println!(
            "clean: no loop-shaped query patterns (threshold {} repeats/shape) across {} recent executions",
            threshold.max(2),
            traces.len()
        );
        return Ok(ExitCode::SUCCESS);
    }
    println!("N+1 candidates ({}):", findings.len());
    for finding in &findings {
        println!(
            "  {} · {} · shape {} × {}",
            finding.execution_id, finding.operation, finding.shape, finding.occurrences
        );
    }
    println!("inspect one with: eghil inspect execution <id>");
    Ok(ExitCode::FAILURE)
}

fn principal_label(trace: &ExecutionTrace) -> String {
    match &trace.principal_display {
        Some(display) => format!("{} ({display})", trace.principal),
        None => trace.principal.to_string(),
    }
}

fn tenant_label(trace: &ExecutionTrace) -> String {
    match (&trace.tenant, &trace.tenant_slug) {
        (Some(tenant), Some(slug)) => format!("{tenant} ({slug})"),
        (Some(tenant), None) => tenant.to_string(),
        (None, _) => "—".to_string(),
    }
}

// ------------------------------------------------------------------- replay

/// `eghil replay <execution-id> --dry-run` (item 46, L80): Original vs Replay.
fn replay(id: &str, dry_run: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let store = trace_store(&root);
    let Some(trace) = store
        .get(parse_execution_id(id)?)
        .map_err(|e| anyhow::anyhow!("{e}"))?
    else {
        eprintln!("no trace for {id} under storage/framework/traces");
        return Ok(ExitCode::FAILURE);
    };
    if !dry_run {
        eprintln!(
            "live replay re-executes the captured operation through the runtime's registered handlers (spec: REPLAY is a front door into one Execution); the CLI comparison runs with --dry-run"
        );
        return Ok(ExitCode::FAILURE);
    }
    let input = serde_json::to_string(&trace.input).unwrap_or_default();
    println!("Replay {} (dry run)", trace.execution_id);
    println!();
    let row = |label: &str, original: String, replay: &str| {
        format!("{label:<14} {original:<46} {replay}")
    };
    println!("{}", row("field", "Original".to_string(), "Replay"));
    println!("{}", row(&"─".repeat(13), "─".repeat(45), &"─".repeat(40)));
    println!(
        "{}",
        row(
            "context",
            truncate(
                &format!(
                    "{} · {} · {} · plane {}",
                    trace.profile,
                    principal_label(&trace),
                    tenant_label(&trace),
                    trace.plane
                ),
                46
            ),
            "rebuilt from trace (same principal/tenant/scope)"
        )
    );
    println!(
        "{}",
        row(
            "authorization",
            truncate(
                &format!(
                    "{} · capability {}",
                    trace.authz,
                    trace.capability.as_deref().unwrap_or("—")
                ),
                46
            ),
            "re-evaluated at replay time"
        )
    );
    println!(
        "{}",
        row(
            "sql",
            truncate(
                &format!(
                    "{} queries · {:.1} ms",
                    trace.query_count(),
                    trace.total_query_ms()
                ),
                46
            ),
            "re-executed at replay time"
        )
    );
    println!(
        "{}",
        row(
            "result",
            if trace.ok() {
                truncate(&format!("ok · {} bytes", trace.result_bytes), 46)
            } else {
                truncate(
                    &format!("error: {}", trace.error.as_deref().unwrap_or("?")),
                    46,
                )
            },
            "re-executed at replay time"
        )
    );
    println!(
        "{}",
        row(
            "delta",
            truncate(
                &format!(
                    "{} deltas · {} audit · {} outbox{}",
                    trace.deltas_written,
                    trace.audit_written,
                    trace.outbox_queued,
                    if trace.idempotent_replay {
                        " (idempotent replay)"
                    } else {
                        ""
                    }
                ),
                46
            ),
            "new stones; recorded idempotency preserved"
        )
    );
    println!();
    println!(
        "captured input: {} (sensitive — stays under storage/framework/traces)",
        truncate(&input, 140)
    );
    Ok(ExitCode::SUCCESS)
}
// ---------------------------------------------------------------- benchmark

struct BenchCommand {
    plan: eghil_execution::ExecutionPlan,
}

impl BenchCommand {
    fn new() -> Self {
        let intent = eghil_execution::PlanIntent::new(
            eghil_foundation::OperationId::from_static("bench.write"),
            eghil_foundation::ExecutionProfileKind::Command,
        )
        .with_capability("bench.write");
        Self {
            plan: eghil_execution::PlanCompiler::compile(&intent),
        }
    }
}

impl eghil_execution::OperationHandler for BenchCommand {
    fn plan(&self) -> &eghil_execution::ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        _ctx: Arc<eghil_context::ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn eghil_execution::ExecutionUnit,
    ) -> eghil_execution::BoxFuture<'static, Result<serde_json::Value, eghil_foundation::AppError>>
    {
        unit.record_mutation(eghil_execution::MutationRecord {
            resource_type: "bench.note".into(),
            resource_id: Some(uuid::Uuid::now_v7()),
            resource_version: 1,
            before: None,
            after: input,
            stream: None,
        });
        Box::pin(async move { Ok(serde_json::json!({ "ok": true })) })
    }
}

struct BenchRead {
    plan: eghil_execution::ExecutionPlan,
}

impl BenchRead {
    fn new() -> Self {
        let intent = eghil_execution::PlanIntent::new(
            eghil_foundation::OperationId::from_static("bench.read"),
            eghil_foundation::ExecutionProfileKind::Read,
        );
        Self {
            plan: eghil_execution::PlanCompiler::compile(&intent),
        }
    }
}

impl eghil_execution::OperationHandler for BenchRead {
    fn plan(&self) -> &eghil_execution::ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        _ctx: Arc<eghil_context::ExecutionContext>,
        _input: serde_json::Value,
        _unit: &mut dyn eghil_execution::ExecutionUnit,
    ) -> eghil_execution::BoxFuture<'static, Result<serde_json::Value, eghil_foundation::AppError>>
    {
        Box::pin(async move { Ok(serde_json::json!({ "items": [] })) })
    }
}

fn bench_policy(
    principal: eghil_foundation::PrincipalId,
    tenant: eghil_foundation::TenantId,
) -> Arc<eghil_policy::PolicyEngine> {
    let policies = Arc::new(eghil_policy::PolicyEngine::new());
    // S-001c: the bench grants its operator edge through the identity port
    // and derives the membership bit from the store - never a literal flag.
    let memberships = eghil_identity::InMemoryMembershipStore::new();
    eghil_identity::store::MembershipStore::grant(
        &memberships,
        eghil_identity::Membership {
            id: eghil_foundation::MembershipId::new(),
            principal_id: principal,
            tenant_id: tenant,
            status: eghil_identity::MembershipStatus::Active,
            joined_at: time::OffsetDateTime::now_utc(),
        },
    )
    .expect("the bench edge grants");
    let membership_active =
        eghil_identity::store::MembershipStore::active_for(&memberships, principal, tenant)
            .expect("the store answers")
            .is_some();
    policies.install_snapshot(eghil_policy::AccessSnapshot {
        principal_id: principal,
        tenant_id: tenant,
        membership_active,
        capabilities: ["bench.write".to_string()].into_iter().collect(),
        capability_condition_sets: std::collections::BTreeMap::new(),
        valid_until: None,
        scope_paths: ["/".to_string()].into_iter().collect(),
        authorization_revision: policies.revision(),
        feature_revision: eghil_foundation::FeatureRevision(1),
        module_revision: eghil_foundation::ModuleRevision(1),
        computed_at: time::OffsetDateTime::now_utc(),
    });
    policies
}

fn benchmark_context_attestor() -> anyhow::Result<(
    Arc<eghil_context::ContextIssuer>,
    Arc<eghil_context::ContextVerifier>,
)> {
    use eghil_context::{
        ContextReplayGuard, ContextTrustKey, ContextTrustRoot, InMemoryContextReplayGuard,
    };
    let mut pkcs8 = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    pkcs8.extend_from_slice(&[0x74; 32]);
    let issuer = Arc::new(eghil_context::ContextIssuer::from_pkcs8_der(
        "eghil-benchmark-issuer",
        "eghil-benchmark-key",
        "eghil-engine",
        30_000,
        &pkcs8,
    )?);
    let trust = ContextTrustRoot {
        schema_version: ContextTrustRoot::VERSION,
        keys: vec![ContextTrustKey {
            issuer_id: "eghil-benchmark-issuer".into(),
            key_id: "eghil-benchmark-key".into(),
            public_key_hex: issuer.public_key_hex(),
            audiences: vec!["eghil-engine".into()],
            max_ttl_ms: 30_000,
            revoked: false,
        }],
    };
    let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
    let verifier = Arc::new(eghil_context::ContextVerifier::new_local_for_development(
        trust,
        "eghil-engine",
        1_000,
        replay,
    )?);
    Ok((issuer, verifier))
}

fn bench_ctx(
    kind: eghil_foundation::ExecutionProfileKind,
    principal: eghil_foundation::PrincipalId,
    tenant: eghil_foundation::TenantId,
) -> Arc<eghil_context::ExecutionContext> {
    eghil_context::ExecutionContext::builder(kind, time::OffsetDateTime::now_utc())
        .principal(eghil_context::PrincipalContext {
            id: principal,
            display: None,
        })
        .tenant(eghil_context::TenantContext {
            id: tenant,
            slug: "bench".into(),
            plan: "standard".into(),
        })
        .scope(eghil_context::ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: eghil_foundation::AuthorizationRevision(1),
            computed_at: time::OffsetDateTime::now_utc(),
        })
        .build()
        .expect("bench context builds")
}

fn median_micros(iterations: usize, mut sample: impl FnMut() -> std::time::Duration) -> f64 {
    for _ in 0..3 {
        sample();
    }
    let mut samples: Vec<f64> = (0..iterations)
        .map(|_| sample().as_secs_f64() * 1_000_000.0)
        .collect();
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    samples[samples.len() / 2]
}

#[derive(serde::Serialize, serde::Deserialize)]
struct BenchmarkBaseline {
    version: u32,
    captured_at: String,
    rustc: String,
    iterations: usize,
    phases: std::collections::BTreeMap<String, f64>,
}

fn baseline_path(root: &Path) -> PathBuf {
    root.join("benchmarks/baseline.json")
}

fn load_baseline(root: &Path) -> Option<BenchmarkBaseline> {
    let raw = std::fs::read_to_string(baseline_path(root)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// `eghil benchmark` (item 47, L75, G15): fixed in-memory workload, median
/// timing per phase, compared against `benchmarks/baseline.json`. Regressions
/// beyond the budget fail the command so CI can reject them.
fn benchmark(save_baseline: bool, budget: f64, iterations: usize) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let baseline = load_baseline(&root);
    let iterations = if save_baseline {
        iterations.max(10)
    } else {
        match &baseline {
            Some(b) if b.iterations != iterations.max(10) => {
                println!(
                    "note: comparing at the baseline iteration count ({})",
                    b.iterations.max(10)
                );
                b.iterations.max(10)
            }
            _ => iterations.max(10),
        }
    };
    println!(
        "eghil benchmark — {iterations} timed iterations per phase (median, in-memory posture)"
    );

    let principal = eghil_foundation::PrincipalId::new();
    let tenant = eghil_foundation::TenantId::new();
    let policies = bench_policy(principal, tenant);
    let mut phases: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();

    // routing: intent -> fully-resolved ExecutionPlan (compiler fast path).
    let intent = eghil_execution::PlanIntent::new(
        eghil_foundation::OperationId::from_static("bench.write"),
        eghil_foundation::ExecutionProfileKind::Command,
    )
    .with_capability("bench.write");
    phases.insert(
        "routing".into(),
        median_micros(iterations, || {
            let start = std::time::Instant::now();
            let plan =
                eghil_execution::PlanCompiler::compile_checked(&intent).expect("plan compiles");
            std::hint::black_box(&plan);
            start.elapsed()
        }),
    );

    // authorization: pure decision path against a hydrated snapshot.
    let decision_input = eghil_policy::DecisionInput {
        principal,
        tenant,
        capability: "bench.write",
        resource_owner_path: None,
        resource_state: None,
        module_enabled: true,
        attributes: None,
        conditions: &[],
        // The console acts as the principal (no credential narrowing) ✓.
        credential_abilities: None,
    };
    phases.insert(
        "authorization".into(),
        median_micros(iterations, || {
            let start = std::time::Instant::now();
            let decision = policies.decide(&decision_input);
            std::hint::black_box(&decision);
            start.elapsed()
        }),
    );

    // serialization: representative payload round-trip.
    let payload = serde_json::json!({
        "id": "0190f3a5-0000-7000-8000-000000000000",
        "invoice_no": "INV-72",
        "tenant": "acme",
        "state": "posted",
        "lines": (0..8)
            .map(|i| serde_json::json!({ "sku": format!("SKU-{i}"), "qty": i + 1, "unit_price": 1200 + i }))
            .collect::<Vec<_>>(),
        "totals": { "net": 10800, "tax": 1944, "gross": 12744 },
        "meta": { "currency": "INR", "channel": "api", "revision": 7 },
    });
    phases.insert(
        "serialization".into(),
        median_micros(iterations, || {
            let start = std::time::Instant::now();
            let bytes = serde_json::to_vec(&payload).expect("serializes");
            let back: serde_json::Value = serde_json::from_slice(&bytes).expect("round-trips");
            std::hint::black_box(&back);
            start.elapsed()
        }),
    );

    // startup: config load (the file half of boot).
    let config_file = config_path(&root);
    phases.insert(
        "startup".into(),
        median_micros(iterations.min(100), || {
            let start = std::time::Instant::now();
            let cfg = eghil_config::PlatformConfig::load(Some(&config_file)).expect("config loads");
            std::hint::black_box(&cfg);
            start.elapsed()
        }),
    );

    // delta-write + read: the full engine pipeline on the in-memory backend.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let backend = Arc::new(eghil_execution::InMemoryBackend::new());
    let (bench_issuer, bench_verifier) = benchmark_context_attestor()?;
    let engine = eghil_execution::Engine::new(
        Arc::new(eghil_policy::PolicyAuthz {
            engine: policies.clone(),
        }),
        backend.clone(),
        Arc::new(eghil_execution::InMemoryIdempotency::new()),
    )
    .with_context_verifier(bench_verifier);

    let command = BenchCommand::new();
    let read = BenchRead::new();
    let command_ctx = bench_ctx(
        eghil_foundation::ExecutionProfileKind::Command,
        principal,
        tenant,
    );
    let read_ctx = bench_ctx(
        eghil_foundation::ExecutionProfileKind::Read,
        principal,
        tenant,
    );
    let command_verified =
        runtime.block_on(engine.verify_context(bench_issuer.sign_context(&command_ctx)?))?;
    let read_verified =
        runtime.block_on(engine.verify_context(bench_issuer.sign_context(&read_ctx)?))?;
    let counter = std::sync::atomic::AtomicUsize::new(0);

    phases.insert(
        "delta-write".into(),
        median_micros(iterations, || {
            let n = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let key = eghil_execution::IdempotencyKey(format!("bench-{n}"));
            let start = std::time::Instant::now();
            runtime
                .block_on(engine.execute_verified_context(
                    &command_verified,
                    &command,
                    serde_json::json!({ "i": n }),
                    Some(key),
                ))
                .expect("bench command succeeds");
            start.elapsed()
        }),
    );

    phases.insert(
        "read".into(),
        median_micros(iterations, || {
            let start = std::time::Instant::now();
            runtime
                .block_on(engine.execute_verified_context(
                    &read_verified,
                    &read,
                    serde_json::json!({}),
                    None,
                ))
                .expect("bench read succeeds");
            start.elapsed()
        }),
    );

    // telemetry-emit (Sentinel S5, STAGE-SENTINEL-SPEC §21 performance):
    // ingest overhead of the bounded bus against a live runtime with a real
    // file exporter + WAL. Inert constructs are cheap; only `start` spawns
    // the worker/poller threads, and they drain inside the shutdown deadline.
    let bench_telemetry_dir = root
        .join("target")
        .join("eghil-bench-telemetry")
        .join(uuid::Uuid::now_v7().to_string());
    std::fs::create_dir_all(&bench_telemetry_dir)?;
    let mut bench_tcfg = eghil_observability::TelemetryConfig::default();
    bench_tcfg.wal.dir = bench_telemetry_dir.join("wal");
    bench_tcfg.paths.incident_dir = bench_telemetry_dir.join("control");
    bench_tcfg.paths.cost_file = bench_telemetry_dir.join("cost.json");
    bench_tcfg.paths.health_dir = bench_telemetry_dir.join("exporters");
    bench_tcfg.exporters.insert(
        "file".into(),
        eghil_observability::ExporterConfig {
            kind: "file".into(),
            target: Some(
                bench_telemetry_dir
                    .join("bench.jsonl")
                    .to_string_lossy()
                    .into_owned(),
            ),
            format: None,
            critical: true,
            partition_by_tenant: false,
            retry: None,
            breaker: None,
        },
    );
    let bench_runtime = eghil_observability::ObservabilityRuntime::new(
        bench_tcfg,
        eghil_observability::ServiceIdentity::new("eghil-bench", "benchmark"),
        &[],
    )
    .expect("benchmark telemetry runtime constructs");
    bench_runtime
        .start()
        .expect("benchmark telemetry runtime starts");
    phases.insert(
        "telemetry-emit".into(),
        median_micros(iterations, || {
            let start = std::time::Instant::now();
            bench_runtime.info(
                "bench emit",
                eghil_observability::fields!("i" => 1, "kind" => "bench"),
            );
            start.elapsed()
        }),
    );
    bench_runtime.shutdown(std::time::Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&bench_telemetry_dir);

    // config-reload / config-rollback (Phase 5, §9 box 3): the §10 hot-swap
    // budget and the §5.4 process-local rollback, as measured distributions
    // rather than a single-shot assertion.
    //
    // The file edit is deliberately OUTSIDE the timed span — this measures
    // the reload itself (read → schema gate → hash → swap → subscriber
    // notify), which is what the < 50 ms budget governs.
    //
    // NOTE on scope: these are the CONFIG dimension's numbers. `rollback` in
    // the §9 box means DEPLOYMENT rollback across all five dimensions
    // (RollbackExecutor), whose < 30 s figure needs a live database and is
    // staged separately — see docs/13-OPERATIONS.md.
    {
        struct BenchReload;
        impl eghil_config::ConfigReloader for BenchReload {
            fn on_reload(&self, snapshot: &eghil_config::ConfigSnapshot) {
                // Route/flag subscribers re-derive their artifacts here.
                std::hint::black_box(format!("routes-{}", snapshot.version));
            }
        }

        let dir = std::env::temp_dir().join(format!("eghil-bench-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("bench config dir");
        let path = dir.join("config.toml");
        let write = |ops: u64| {
            std::fs::write(
                &path,
                format!(
                    "[app]\nname = \"eghil-bench\"\nenv = \"dev\"\n\n[limits]\n\
                     default_monthly_operations = {ops}\n"
                ),
            )
            .expect("bench config writes");
        };

        write(1);
        let runtime =
            eghil_config::ConfigRuntime::from_source(eghil_config::FileConfigSource::new(&path))
                .expect("bench config boots");
        runtime.subscribe(BenchReload);

        let mut ops = 1u64;
        phases.insert(
            "config-reload".into(),
            median_micros(iterations, || {
                ops += 1;
                write(ops); // changed content, so the reload really swaps
                let start = std::time::Instant::now();
                runtime.reload().expect("bench reload succeeds");
                start.elapsed()
            }),
        );

        // Rollback alternates between the two newest held revisions so every
        // call does real work (a self-rollback would time a no-op). The ring
        // holds ≥ 10 revisions by now, so both are held.
        let newest = runtime.get().version;
        let previous = newest.saturating_sub(1).max(1);
        let mut to_newest = false;
        phases.insert(
            "config-rollback".into(),
            median_micros(iterations, || {
                to_newest = !to_newest;
                let target = if to_newest { newest } else { previous };
                let start = std::time::Instant::now();
                runtime
                    .rollback(target)
                    .expect("bench rollback targets a held revision");
                start.elapsed()
            }),
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // memory: delta-state size after a fixed 500-command burst.
    let mem_backend = Arc::new(eghil_execution::InMemoryBackend::new());
    let (mem_issuer, mem_verifier) = benchmark_context_attestor()?;
    let mem_engine = eghil_execution::Engine::new(
        Arc::new(eghil_policy::PolicyAuthz {
            engine: policies.clone(),
        }),
        mem_backend.clone(),
        Arc::new(eghil_execution::InMemoryIdempotency::new()),
    )
    .with_context_verifier(mem_verifier);
    let mem_verified =
        runtime.block_on(mem_engine.verify_context(mem_issuer.sign_context(&command_ctx)?))?;
    for n in 0..500 {
        let key = eghil_execution::IdempotencyKey(format!("mem-{n}"));
        runtime
            .block_on(mem_engine.execute_verified_context(
                &mem_verified,
                &command,
                serde_json::json!({ "i": n }),
                Some(key),
            ))
            .expect("memory burst succeeds");
    }
    let stone_bytes = serde_json::to_vec(&mem_backend.stones())
        .unwrap_or_default()
        .len() as f64;
    phases.insert("memory".into(), stone_bytes);

    // Report against the baseline.
    println!();
    println!(
        "{:<14} {:>12} {:>12} {:>9}",
        "phase", "baseline", "current", "delta"
    );
    let mut violations: Vec<(String, f64)> = Vec::new();
    for (phase, current) in &phases {
        let unit = if phase == "memory" { "B" } else { "us" };
        match baseline.as_ref().and_then(|b| b.phases.get(phase)) {
            Some(base) if *base > 0.0 => {
                let delta_pct = (current - base) / base * 100.0;
                println!("{phase:<14} {base:>10.1} {unit:<1} {current:>10.1} {unit:<1} {delta_pct:>+7.1}%");
                // Noise floor for timing phases: scheduler jitter on small phases
                // (a few microseconds) must not trip the budget gate.
                let within_noise =
                    phase != "memory" && (current - base).abs() < 50.0_f64.max(base * 0.01);
                if delta_pct > budget && !within_noise {
                    violations.push((phase.clone(), delta_pct));
                }
            }
            _ => println!(
                "{phase:<14} {:>12} {current:>10.1} {unit:<1} {:>8}",
                "-", "-"
            ),
        }
    }
    println!();

    if save_baseline {
        let out = BenchmarkBaseline {
            version: 1,
            captured_at: rfc3339(time::OffsetDateTime::now_utc()),
            rustc: rustc_version(),
            iterations,
            phases,
        };
        std::fs::create_dir_all(root.join("benchmarks"))?;
        let path = baseline_path(&root);
        std::fs::write(&path, serde_json::to_string_pretty(&out)?)?;
        println!("baseline written: {}", path.display());
        return Ok(ExitCode::SUCCESS);
    }
    match &baseline {
        None => println!("no baseline yet — run `eghil benchmark --save-baseline` to persist these numbers (G15)."),
        Some(_) if violations.is_empty() => println!("budget ok: all phases within {budget}% of baseline"),
        Some(_) => {
            for (phase, delta_pct) in &violations {
                println!("budget exceeded: {phase} regressed {delta_pct:+.1}% (budget {budget}%)");
            }
            return Ok(ExitCode::FAILURE);
        }
    }
    Ok(ExitCode::SUCCESS)
}
// ----------------------------------------------------------------- upgrade

fn external_deps(root: &Path) -> Option<(usize, usize, Vec<String>)> {
    let raw = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let value: toml::Value = raw.parse().ok()?;
    let table = value.get("workspace")?.get("dependencies")?.as_table()?;
    let total = table.len();
    let mut git_deps: Vec<String> = Vec::new();
    let external = table
        .iter()
        .filter(|(name, v)| {
            let is_path = v.get("path").is_some();
            if v.get("git").is_some() {
                git_deps.push(name.to_string());
            }
            !is_path
        })
        .count();
    Some((external, total, git_deps))
}

fn lock_package_count(root: &Path) -> Option<usize> {
    let raw = std::fs::read_to_string(root.join("Cargo.lock")).ok()?;
    let value: toml::Value = raw.parse().ok()?;
    value.get("package")?.as_array().map(|a| a.len())
}

/// D20 CLI surface for `eghil upgrade`.
struct UpgradeCli {
    dry_run: bool,
    apply: bool,
    to: Option<String>,
    deps_root: Option<String>,
    watch: bool,
    live: bool,
    allow_breaking: bool,
    json: bool,
    no_verify: bool,
    promotion_plan: Option<String>,
}

fn upgrade_cmd(opts: UpgradeCli) -> anyhow::Result<ExitCode> {
    let root = upgrade::locate_project().map_err(anyhow::Error::msg)?;
    let modes = [opts.dry_run, opts.apply, opts.watch, opts.live]
        .iter()
        .filter(|mode| **mode)
        .count();
    if modes > 1 {
        anyhow::bail!("--dry-run, --apply, --watch and --live are mutually exclusive");
    }
    if opts.live && opts.no_verify {
        anyhow::bail!("--live always verifies: --no-verify would promote an unchecked upgrade");
    }
    if upgrade::is_framework_workspace(&root) {
        if modes > 0 || opts.to.is_some() || opts.deps_root.is_some() {
            anyhow::bail!(
                "{} is the framework checkout: its versions move with the workspace, not \
                 `eghil upgrade`. Run the upgrade inside a generated project.",
                root.display()
            );
        }
        return upgrade_report();
    }

    let plan = upgrade::plan(
        &root,
        &upgrade::UpgradeOptions {
            to: opts.to.clone(),
            deps_root: opts.deps_root.clone(),
            allow_breaking: opts.allow_breaking,
        },
    )
    .map_err(anyhow::Error::msg)?;

    if opts.watch {
        let pending = !plan.up_to_date;
        if opts.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "project": plan.project,
                    "from": plan.from.resolved,
                    "to": plan.to.resolved,
                    "change": plan.change,
                    "up_to_date": plan.up_to_date,
                    "pending_adaptations": plan.codemods.len(),
                    "requires_allow_breaking": plan.requires_allow_breaking,
                }))?
            );
        } else if pending {
            print!("{}", upgrade::render_plan_text(&plan));
            println!(
                "upgrade-watch: {} is behind {} — `eghil upgrade --apply`",
                plan.from.resolved.as_deref().unwrap_or("?"),
                plan.to.resolved.as_deref().unwrap_or("?")
            );
        } else {
            println!(
                "upgrade-watch: {} is current — no pending upgrade",
                plan.from.resolved.as_deref().unwrap_or("?")
            );
        }
        return Ok(if pending {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        });
    }

    if opts.live {
        return live_upgrade(&root, &plan, &opts);
    }

    if opts.apply {
        let verifier = upgrade::verifier(opts.no_verify);
        return match upgrade::apply(
            &root,
            &plan,
            &upgrade::ApplyOptions {
                fault_at: None,
                allow_breaking: opts.allow_breaking,
            },
            &*verifier,
        ) {
            Ok(report) => {
                if opts.json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    print!("{}", upgrade::render_report_text(&report));
                }
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => {
                if opts.json {
                    if let Some(report) = upgrade::read_report(&root) {
                        println!("{}", serde_json::to_string_pretty(&report)?);
                    }
                } else if let Some(report) = upgrade::read_report(&root) {
                    print!("{}", upgrade::render_report_text(&report));
                }
                Err(anyhow::anyhow!(e))
            }
        };
    }

    if opts.dry_run {
        upgrade::write_plan(&root, &plan).map_err(anyhow::Error::msg)?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&plan)?);
        } else {
            print!("{}", upgrade::render_plan_text(&plan));
            println!("  plan file {}", root.join(upgrade::PLAN_FILE).display());
        }
        return Ok(ExitCode::SUCCESS);
    }

    if opts.json {
        println!("{}", serde_json::to_string_pretty(&plan)?);
    } else {
        print!("{}", upgrade::render_plan_text(&plan));
    }
    Ok(ExitCode::SUCCESS)
}

struct FixCli {
    plan: bool,
    apply: bool,
    to: Option<String>,
    deps_root: Option<String>,
    json: bool,
    no_verify: bool,
}

/// `eghil fix` (D-100): the codemod-only surface. It shares `eghil
/// upgrade`'s engine end to end — the plan comes from the same registry and
/// version resolution, `--apply` runs the same backup → codemods → contract
/// gate → report transaction — but the plan holds the dependency pin and the
/// profile's framework line still, so a fix can only rewrite what a codemod
/// addresses.
fn fix_cmd(opts: FixCli) -> anyhow::Result<ExitCode> {
    if opts.plan && opts.apply {
        anyhow::bail!("--plan and --apply are mutually exclusive");
    }
    let root = upgrade::locate_project().map_err(anyhow::Error::msg)?;
    if upgrade::is_framework_workspace(&root) {
        anyhow::bail!(
            "{} is the framework checkout: its adaptations move with the workspace, not \
             `eghil fix`. Run the fix inside a generated project.",
            root.display()
        );
    }
    let plan = upgrade::fix_plan(
        &root,
        &upgrade::UpgradeOptions {
            to: opts.to.clone(),
            deps_root: opts.deps_root.clone(),
            allow_breaking: false,
        },
    )
    .map_err(anyhow::Error::msg)?;

    if opts.apply {
        let verifier = upgrade::verifier(opts.no_verify);
        return match upgrade::apply(
            &root,
            &plan,
            &upgrade::ApplyOptions {
                fault_at: None,
                allow_breaking: false,
            },
            &*verifier,
        ) {
            Ok(report) => {
                if opts.json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    print!("{}", upgrade::render_report_text(&report));
                }
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => {
                if opts.json {
                    if let Some(report) = upgrade::read_report(&root) {
                        println!("{}", serde_json::to_string_pretty(&report)?);
                    }
                } else if let Some(report) = upgrade::read_report(&root) {
                    print!("{}", upgrade::render_report_text(&report));
                }
                Err(anyhow::anyhow!(e))
            }
        };
    }

    if opts.plan {
        upgrade::write_plan(&root, &plan).map_err(anyhow::Error::msg)?;
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&plan)?);
    } else {
        print!("{}", render_fix_plan_text(&plan));
        if opts.plan {
            println!("  plan file {}", root.join(upgrade::PLAN_FILE).display());
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The codemod-only plan, stated as such: no manifest/profile lines, because
/// none move.
fn render_fix_plan_text(plan: &upgrade::UpgradePlan) -> String {
    let mut out = String::new();
    out.push_str(&format!("eghil fix — {} (codemods only)\n", plan.project));
    out.push_str(&format!(
        "  from      {}\n",
        plan.from.resolved.as_deref().unwrap_or("?")
    ));
    out.push_str(&format!(
        "  target    {}\n",
        plan.to.resolved.as_deref().unwrap_or("?")
    ));
    out.push_str(&format!("  codemods  {}\n", plan.codemods.len()));
    for codemod in &plan.codemods {
        out.push_str(&format!(
            "    {} {} — {} match(es) in {}{}\n",
            codemod.id,
            codemod.api,
            codemod.matches,
            codemod.file,
            codemod
                .dimension
                .as_deref()
                .map(|dimension| format!(", declares {dimension}"))
                .unwrap_or_default()
        ));
    }
    if plan.up_to_date {
        out.push_str("  no pending adaptations for this project\n");
    }
    out.push_str("  the dependency pin and eghil.toml framework line are not moved\n");
    out
}

/// `eghil upgrade --live`: apply behind the contract gate, then hand the
/// release to the existing promotion pipeline (which owns checkpointing,
/// migration, activation, canary and its own five-dimension rollback). A
/// failed promotion reverts the upgrade's files from the byte backup.
fn live_upgrade(
    root: &Path,
    plan: &upgrade::UpgradePlan,
    opts: &UpgradeCli,
) -> anyhow::Result<ExitCode> {
    let promotion_path =
        promotion::resolve(root, opts.promotion_plan.as_deref(), promotion::PLAN_PATH);
    upgrade::live_preflight(plan, &promotion_path).map_err(anyhow::Error::msg)?;
    if plan.up_to_date {
        println!(
            "upgrade --live: {} is current; nothing to apply or promote",
            plan.from.resolved.as_deref().unwrap_or("?")
        );
        return Ok(ExitCode::SUCCESS);
    }

    let verifier = upgrade::verifier(false);
    let mut report = match upgrade::apply(
        root,
        plan,
        &upgrade::ApplyOptions {
            fault_at: None,
            allow_breaking: opts.allow_breaking,
        },
        &*verifier,
    ) {
        Ok(report) => report,
        Err(e) => {
            if let Some(report) = upgrade::read_report(root) {
                print!("{}", upgrade::render_report_text(&report));
            }
            return Err(anyhow::anyhow!(e));
        }
    };
    println!(
        "upgrade --live: {} -> {} applied; promoting {}",
        report.from,
        report.to,
        promotion_path.display()
    );

    let promoted = rt(promote(Some(promotion_path.display().to_string()), false));
    match promoted {
        Ok(ExitCode::SUCCESS) => {
            upgrade::record_promotion(root, &mut report).map_err(anyhow::Error::msg)?;
            Ok(ExitCode::SUCCESS)
        }
        Ok(code) => {
            restore_live_files(root, &mut report)?;
            anyhow::bail!("promotion exited {code:?}; the upgrade was reverted")
        }
        Err(e) => {
            restore_live_files(root, &mut report)?;
            Err(anyhow::anyhow!(
                "promotion failed: {e:#}; the upgrade was reverted"
            ))
        }
    }
}

fn restore_live_files(root: &Path, report: &mut upgrade::UpgradeReport) -> anyhow::Result<()> {
    let backup = root.join(&report.backup);
    let restored = upgrade::restore_backup(root, &backup).map_err(anyhow::Error::msg)?;
    let reason = report.failure.clone().unwrap_or_else(|| {
        "promotion failed; the upgrade file transaction was reverted".to_string()
    });
    upgrade::record_live_rollback(root, report, &reason).map_err(anyhow::Error::msg)?;
    eprintln!(
        "restored {restored} upgraded file(s) byte-exact from {}",
        report.backup
    );
    Ok(())
}

/// `eghil update`: channel advisory for the project pin. Read-only.
fn update_cmd(
    check: bool,
    channel: &str,
    manifest_source: Option<&str>,
    json: bool,
) -> anyhow::Result<ExitCode> {
    if !check {
        println!("eghil update — channels");
        println!("  stable  lockstep with the published release (default)");
        println!("  edge    opt-in preview: may lag, break, or be withdrawn without notice");
        println!("  check   eghil update --check [--channel edge] [--manifest PATH|URL]");
        println!(
            "This command never changes a pin; `eghil upgrade` applies one behind the \
             contract gate."
        );
        return Ok(ExitCode::SUCCESS);
    }
    let (manifest, label) = load_install_manifest(manifest_source)?;
    let root = upgrade::locate_project().ok();
    let advisory = upgrade::update_advisory(root.as_deref(), &manifest, channel)
        .map_err(anyhow::Error::msg)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "manifest_source": label,
                "latest": advisory.latest,
                "channel": advisory.channel,
                "preview": advisory.preview,
                "project_pin": advisory.project_pin,
                "relation": advisory.relation,
                "update_available": advisory.update_available,
                "cli_version": advisory.cli_version,
                "cli_relation": advisory.cli_relation,
                "notes": advisory.notes,
            }))?
        );
        return Ok(ExitCode::SUCCESS);
    }
    println!("eghil update --check ({})", advisory.channel);
    println!("  manifest  {label}");
    println!(
        "  channel   {}{}",
        advisory.channel,
        if advisory.preview { " (preview)" } else { "" }
    );
    println!("  latest    {}", advisory.latest);
    println!(
        "  cli       {} ({})",
        advisory.cli_version,
        advisory.cli_relation.replace('_', " ")
    );
    match &advisory.project_pin {
        Some(pin) => println!(
            "  project   {pin} ({})",
            advisory.relation.replace('_', " ")
        ),
        None => println!("  project   no pin found (not inside a generated project)"),
    }
    if advisory.update_available {
        println!(
            "  status    update available — `eghil upgrade --to {}`",
            advisory.latest
        );
    } else if advisory.relation == "current" {
        println!("  status    up to date");
    } else {
        println!("  status    {}", advisory.relation.replace('_', " "));
    }
    for note in &advisory.notes {
        println!("  note      {note}");
    }
    Ok(ExitCode::SUCCESS)
}

fn doctor_cmd(capabilities: bool, json: bool, manifest: Option<&str>) -> anyhow::Result<ExitCode> {
    if !capabilities {
        if json {
            anyhow::bail!("--json applies to `eghil doctor --capabilities`");
        }
        return doctor();
    }
    let root = workspace_root()?;
    if let Some(manifest) = manifest {
        return attest::capability_diff(&root, manifest, json);
    }
    let graph = match compile_graph(&root) {
        Ok(graph) => graph,
        Err(code) => return Ok(code),
    };
    let mut inventory: Vec<serde_json::Value> = Vec::new();
    for m in &graph.modules {
        for (cap, spec) in &m.capabilities {
            inventory.push(serde_json::json!({
                "module": m.name(),
                "capability": cap,
                "profile": format!("{:?}", spec.profile),
                "inputs": spec.inputs,
            }));
        }
    }
    inventory.sort_by_key(|v| serde_json::to_string(v).unwrap_or_default());
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "capabilities": inventory }))?
        );
    } else {
        for entry in &inventory {
            println!(
                "  {}.{}  profile={}",
                entry["module"].as_str().unwrap_or("?"),
                entry["capability"].as_str().unwrap_or("?"),
                entry["profile"].as_str().unwrap_or("?")
            );
        }
        if inventory.is_empty() {
            println!("  (none)");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// D25: audit the compliance wiring the project claims against the compiled
/// graph. Read-only: it changes nothing and starts nothing.
fn compliance_audit_cmd(json: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let claims = attest::read_claims(&root);
    let graph = match compile_graph(&root) {
        Ok(graph) => graph,
        Err(code) => return Ok(code),
    };
    let findings = attest::compliance_audit(&graph, claims);
    if json {
        let report = serde_json::json!({
            "declared": claims.declared,
            "consent": claims.consent,
            "phi_read_audit": claims.phi_read_audit,
            "modules": graph.modules.len(),
            "findings": findings
                .iter()
                .map(|finding| serde_json::json!({
                    "code": finding.code,
                    "message": finding.message,
                }))
                .collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "compliance audit: {} module(s) in the compiled graph",
            graph.modules.len()
        );
        println!(
            "  consent capture:    {}",
            if !claims.declared {
                "not declared"
            } else if claims.consent {
                "claimed"
            } else {
                "not claimed"
            }
        );
        println!(
            "  phi read-audit:     {}",
            if !claims.declared {
                "not declared"
            } else if claims.phi_read_audit {
                "claimed"
            } else {
                "not claimed"
            }
        );
        for finding in &findings {
            println!("  [!!] {} - {}", finding.code, finding.message);
        }
        if findings.is_empty() {
            println!("  the claims match the wiring");
        }
    }
    Ok(if findings.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// `eghil upgrade` (item 48, L73): version / public APIs / deprecations /
/// config / migrations / dependencies / module contracts. Read-only analysis;
/// automated fixes are limited to the suggested commands.
fn upgrade_report() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    println!("Upgrade Report");
    println!("══════════════");

    // Framework version vs release manifest.
    let current = env!("CARGO_PKG_VERSION");
    let manifest = match eghil_deployment::read_manifest(&root) {
        Ok(manifest) => manifest,
        Err(e) => {
            println!("[!!] release manifest unreadable ({e}) — rebuild with `eghil build`");
            None
        }
    };
    match &manifest {
        Some(m) if m.version == current => {
            println!("[ok] framework version {current} — release manifest matches ({}{})",
                rfc3339(m.built_at),
                if m.git_dirty.unwrap_or(false) { ", dirty build" } else { "" })
        }
        Some(m) => println!("[!!] framework version {current} but release manifest is {} — rebuild with `eghil build`", m.version),
        None => println!("[!!] no release manifest — run `eghil build` (current version {current})"),
    }

    // Phase S: the migration set the release recorded at build time, versus
    // what the tree ships now. The live applied-vs-pending diff needs a
    // database and stays with `eghil migrate:status`; what can be answered
    // offline is whether the release you are running still matches the schema
    // it claimed to ship.
    if let Some(m) = &manifest {
        if !m.migrations.is_empty() {
            println!(
                "[ok] release manifest records {} shipped migration(s)",
                m.migrations.len()
            );
            let current_set =
                eghil_deployment::shipped_migrations(&root).map_err(|e| anyhow::anyhow!("{e}"))?;
            let drift = eghil_deployment::migration_drift(&m.migrations, &current_set);
            if drift.is_empty() {
                println!(
                    "[ok] {} matches the release manifest exactly",
                    eghil_deployment::PAIRS_DIR
                );
            }
            for name in drift.added {
                println!(
                    "[??] migration {name} is in the tree but was not in the release manifest — added after `eghil build`?"
                );
            }
            for name in drift.removed {
                println!(
                    "[!!] migration {name} was in the release manifest but is gone from the tree"
                );
            }
            for name in drift.changed {
                println!(
                    "[!!] migration {name} changed since the release was built. `eghil_migrations` \n     records only its name, so `eghil migrate` will NOT reapply it — the \n     database still holds the bytes that were originally applied."
                );
            }
            println!("     applied-vs-pending against the database: run `eghil migrate:status`");
        } else {
            println!(
                "[??] release manifest records no migrations (built before the migration \n     manifest was tracked) — rebuild with `eghil build`"
            );
        }
    }

    // Public API registry (blueprint 49): stability + deprecations.
    let entries = eghil_contracts::api_registry::load_registry();
    let stable = entries.iter().filter(|e| e.stability == "stable").count();
    let beta = entries
        .iter()
        .filter(|e| e.stability == "beta" || e.stability == "experimental")
        .count();
    let deprecated: Vec<_> = entries
        .iter()
        .filter(|e| e.stability == "deprecated")
        .collect();
    println!(
        "[ok] public API registry: {} entries ({} stable, {} beta/experimental, {} deprecated)",
        entries.len(),
        stable,
        beta,
        deprecated.len()
    );
    for entry in &deprecated {
        println!(
            "     action: {} ({}) deprecated since {} — replacement: {} (removable in {})",
            entry.id,
            entry.api,
            entry.deprecated.as_deref().unwrap_or("?"),
            entry.replacement.as_deref().unwrap_or("none"),
            entry.breaking_version.as_deref().unwrap_or("?")
        );
    }

    // Configuration.
    match load_config(&root) {
        Ok(cfg) => println!(
            "[ok] configuration loads ({}, {:?})",
            config_path(&root).display(),
            cfg.app.env
        ),
        Err(e) => println!("[!!] configuration broken: {e:#}"),
    }

    // Migrations (files; applied state needs the database).
    let migrator = migrator(&root)?;
    let migrations: Vec<_> = migrator.iter().collect();
    let latest = migrations.iter().map(|m| m.version).max().unwrap_or(0);
    println!(
        "[ok] migrations: {} files, latest v{latest} — run `eghil migrate:status` for applied state",
        migrations.len()
    );

    // Dependency governance (D-62). MVA-009: one cap — the analyzer's.
    match external_deps(&root) {
        Some((external, total, git_deps)) => {
            let cap = eghil_analyzer::external_cap(&root);
            if external > cap {
                println!("[!!] direct external dependencies: {external} (budget {cap}, D-62)");
            } else {
                println!("[ok] direct external dependencies: {external}/{cap} (D-62; {total} workspace entries incl. platform crates)");
            }
            for dep in &git_deps {
                println!("[!!] git dependency: {dep} (pin to a released version)");
            }
        }
        None => println!("[!!] could not parse workspace Cargo.toml dependency table"),
    }
    if let Some(packages) = lock_package_count(&root) {
        println!("[ok] transitive packages in Cargo.lock: {packages}");
    }

    // Module contracts + platform graph.
    match discover_manifests(&root) {
        Ok(manifests) => println!("[ok] module contracts: {} manifests", manifests.len()),
        Err(e) => println!("[!!] module manifests: {e:#}"),
    }
    match compile_graph(&root) {
        Ok(_) => println!("[ok] platform graph compiles (no duplicate routes/caps/events)"),
        Err(_) => println!("[!!] platform graph gate fails — run `eghil check` for details"),
    }

    println!("no automated fixes applied (read-only analysis); act on [!!] lines with the suggested commands");
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------- security

fn split_kv(line: &str) -> Option<(&str, &str)> {
    let eq = line.find('=')?;
    let key = line[..eq].trim();
    let value = line[eq + 1..].trim();
    if key.is_empty() || value.is_empty() {
        return None;
    }
    Some((key, value))
}

fn git_tracked(path: &Path) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    let Some(name) = path.file_name() else {
        return false;
    };
    std::process::Command::new("git")
        .args(["-C"])
        .arg(dir)
        .args(["ls-files", "--error-unmatch", "--"])
        .arg(name)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn scan_secret_file(path: &Path, failures: &mut Vec<String>, notes: &mut Vec<String>) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    if raw.contains("PRIVATE KEY") {
        failures.push(format!(
            "{}: private key material in the repo (G12)",
            path.display()
        ));
        return;
    }
    let prod_like = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.contains("prod") || n.contains("staging"))
        .unwrap_or(false);
    for (lineno, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = split_kv(trimmed) else {
            continue;
        };
        let lower_key = key.to_lowercase();
        let secret_key = lower_key.contains("secret")
            || lower_key.contains("password")
            || lower_key.contains("app_key")
            || lower_key.contains("api_key")
            || lower_key.contains("token");
        if !secret_key {
            continue;
        }
        let v = value.trim_matches('"').trim();
        if v.is_empty() || v.starts_with("${") || v.starts_with("{{") || v == "null" {
            continue;
        }
        let lower_v = v.to_lowercase();
        if (lower_v.contains("dev-only") || lower_v.contains("dev_only")) && !prod_like {
            notes.push(format!(
                "{}:{}: dev-only literal ({key}) — fine in dev, never in prod/staging",
                path.display(),
                lineno + 1
            ));
            continue;
        }
        if prod_like {
            failures.push(format!(
                "{}:{}: literal secret ({key}) in a prod/staging config file (G12)",
                path.display(),
                lineno + 1
            ));
            continue;
        }
        if git_tracked(path) {
            failures.push(format!(
                "{}:{}: literal secret ({key}) is tracked by git (G12)",
                path.display(),
                lineno + 1
            ));
        } else {
            notes.push(format!(
                "{}:{}: literal secret ({key}) kept local — keep it out of version control",
                path.display(),
                lineno + 1
            ));
        }
    }
}

fn gitignore_covers(root: &Path, pattern: &str) -> bool {
    let Ok(raw) = std::fs::read_to_string(root.join(".gitignore")) else {
        return false;
    };
    raw.lines().any(|l| {
        // Normalize: a leading `/` anchors the rule to the workspace root —
        // exactly what this check means — and a trailing `/` marks a
        // directory (both spellings must count as coverage).
        let t = l.trim().trim_start_matches('/');
        t == pattern || t == format!("{pattern}/")
    })
}

/// `eghil security` (item 51, L74): secrets hygiene (G12), dependency policy
/// (D-62), trace locality (captured inputs never leave the environment).
fn security_check() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let mut failures: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    println!(
        "eghil security — secrets hygiene (G12) · dependency policy (D-62) · trace locality (L74)"
    );

    // 1. Secrets hygiene: scan config files + .env for literal key material.
    let mut files: Vec<PathBuf> = Vec::new();
    let config_dir = root.join("config");
    if config_dir.is_dir() {
        for entry in std::fs::read_dir(&config_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".toml") || name == ".env" || name.ends_with(".env") {
                files.push(entry.path());
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == ".env" || name.ends_with(".env") {
                files.push(entry.path());
            }
        }
    }
    let scanned = files.len();
    for file in &files {
        scan_secret_file(file, &mut failures, &mut notes);
    }
    println!("[ok] scanned {scanned} config/env files for key material");

    // 2. gitignore coverage for secret-bearing paths.
    if gitignore_covers(&root, ".env") {
        println!("[ok] .gitignore covers .env files");
    } else {
        failures.push(".gitignore does not cover .env (G12)".into());
    }

    // 3. Trace locality: captured inputs live under storage/framework/traces.
    let traces_dir = root.join("storage/framework/traces");
    if traces_dir.is_dir() {
        let count = std::fs::read_dir(&traces_dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
                    .count()
            })
            .unwrap_or(0);
        if gitignore_covers(&root, "storage") {
            println!("[ok] trace store: {count} traces, storage/ git-ignored (captured inputs stay local)");
        } else {
            failures.push(format!("storage/ is not git-ignored — {count} traces contain captured inputs and must never be committed"));
        }
    } else {
        println!("[ok] no execution traces recorded yet");
    }

    // 4. Dependency governance (D-62, blueprint 51). MVA-009: one cap.
    match external_deps(&root) {
        Some((external, _total, git_deps)) => {
            let cap = eghil_analyzer::external_cap(&root);
            if external > cap {
                failures.push(format!(
                    "direct external dependencies {external} exceed the {cap} budget (D-62)"
                ));
            } else {
                println!("[ok] direct external dependencies: {external}/{cap} (D-62)");
            }
            for dep in &git_deps {
                failures.push(format!(
                    "git dependency {dep}: pin to a released version before shipping"
                ));
            }
        }
        None => notes.push("could not parse workspace dependency table".into()),
    }
    if let Some(packages) = lock_package_count(&root) {
        println!("[ok] transitive packages in Cargo.lock: {packages}");
    }

    // 5. Production posture (if a prod/staging config exists).
    for env_file in ["prod.toml", "staging.toml"] {
        let path = config_dir.join(env_file);
        if !path.exists() {
            continue;
        }
        match eghil_config::PlatformConfig::load(Some(&path)) {
            Ok(cfg) => {
                if let Some(db) = &cfg.database {
                    if db.url.contains("sslmode=disable") {
                        failures.push(format!("{env_file}: database url disables TLS"));
                    }
                }
            }
            Err(e) => failures.push(format!("{env_file}: rejected at load: {e}")),
        }
    }

    for note in &notes {
        println!("note: {note}");
    }
    if failures.is_empty() {
        println!("security: clean ({} notes)", notes.len());
        Ok(ExitCode::SUCCESS)
    } else {
        for failure in &failures {
            println!("[!!] {failure}");
        }
        println!("security: {} findings", failures.len());
        Ok(ExitCode::FAILURE)
    }
}
// ------------------------------------------------------------------ pending
// Every command on the surface now dispatches for real; the gate-pending
// fallback retired with `eghil dev` (D21), the last variant it covered.

// ---------------------------------------------------------------- profile

/// B-27: `eghil profile <api|worker>` — an out-of-process samply wrapper.
/// The presence probe asks `samply --version`; everything else lives in
/// `run_profile` so the missing-samply path is deterministically testable.
fn profile(target: ProfileTarget) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let available = std::process::Command::new("samply")
        .arg("--version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    run_profile(&root, &target, available)
}

/// Testable core of `eghil profile`. When samply is missing we print the
/// install line + the documented manual workflow and fail closed — never a
/// silent no-op. When present: build the target package, then hand the
/// fresh binary to `samply record` (out-of-process, zero new dependencies).
fn run_profile(
    root: &Path,
    target: &ProfileTarget,
    samply_available: bool,
) -> anyhow::Result<ExitCode> {
    if !samply_available {
        eprint!("{}", profile_guidance(target));
        return Ok(ExitCode::FAILURE);
    }
    let package = target.package();
    println!("eghil profile: building {package}");
    let build = std::process::Command::new("cargo")
        .arg("build")
        .arg("-p")
        .arg(package)
        .current_dir(root)
        .status()
        .map_err(|e| anyhow::anyhow!("cannot run cargo build: {e}"))?;
    if !build.success() {
        anyhow::bail!("cargo build -p {package} failed");
    }
    let binary = root.join("target").join("debug").join(target.binary());
    let (program, args) = profile_invocation(&binary);
    println!(
        "eghil profile: {} {} (stop the recording to open the flamegraph)",
        program,
        args.join(" ")
    );
    let status = std::process::Command::new(&program)
        .args(&args)
        .current_dir(root)
        .status()
        .map_err(|e| anyhow::anyhow!("cannot spawn {program}: {e}"))?;
    Ok(ExitCode::from(
        status.code().unwrap_or(1).clamp(0, 255) as u8
    ))
}

/// Pure samply command line: `samply record <path-to-built-binary>`.
fn profile_invocation(binary: &Path) -> (String, Vec<String>) {
    (
        "samply".to_string(),
        vec!["record".to_string(), binary.display().to_string()],
    )
}

/// The missing-samply guidance (stderr), pointed at the documented manual
/// flamegraph workflow in docs/13-OPERATIONS.md.
fn profile_guidance(target: &ProfileTarget) -> String {
    format!(
        "eghil profile: samply not found on PATH (target: {})\n  install: cargo install samply\n  manual workflow: docs/13-OPERATIONS.md (flamegraph profiling)\n",
        target.binary()
    )
}

// ------------------------------------------------------------------ serve

/// Cargo arguments for spawning the local `eghil-demo` harness.
///
/// The harness carries no demo cargo feature: Stage C.2 moved the application
/// modules behind the ADR 0020 seam, so they reach the kernel only through
/// their artifacts at boot and the old `--features demo` no longer exists in
/// the manifest. Passing a removed feature made cargo refuse the spawn
/// outright ("none of the selected packages contains this feature"),
/// taking `serve`, `call`, `shell`, `model:prune` and `dev` down with it.
/// Callers append `--` before any binary arguments. The `-p` selector is the
/// post-W8 package name, not the `eghil-demo` binary it builds.
fn demo_run_args() -> Vec<&'static str> {
    vec!["run", "--quiet", "-p", "eghil-host-demo"]
}

/// eghil serve (S7 B-08): one-command local loop. Spawns `cargo run -p
/// eghil-host-demo` (and optionally `eghil-host-worker`) with the workspace
/// config and streams their output. Ctrl+C reaches the children through the
/// console; if the API exits first we tear the worker down with it.
fn serve(worker: bool) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let config = config_path(&root);
    println!(
        "eghil serve: eghil-demo{} (config: {})",
        if worker { " + eghil-worker" } else { "" },
        config.display()
    );
    let mut api = std::process::Command::new("cargo")
        .args(demo_run_args())
        .current_dir(&root)
        .env("EGHIL_CONFIG", &config)
        .spawn()
        .map_err(|e| anyhow::anyhow!("cannot spawn eghil-demo: {e}"))?;
    let mut worker_child = if worker {
        Some(
            std::process::Command::new("cargo")
                .arg("run")
                .arg("--quiet")
                .arg("-p")
                .arg("eghil-host-worker")
                .current_dir(&root)
                .env("EGHIL_CONFIG", &config)
                .spawn()
                .map_err(|e| anyhow::anyhow!("cannot spawn eghil-worker: {e}"))?,
        )
    } else {
        None
    };
    let status = api.wait()?;
    if let Some(mut child) = worker_child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let code = status.code().unwrap_or(1);
    if code == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("eghil-demo exited with status {code}");
        Ok(ExitCode::from(code.clamp(0, 255) as u8))
    }
}

// ------------------------------------------------------------------ shell

// --------------------------------------------- console routes (`eghil call`)

/// `routes/console.toml` commands (the CLI-invokable surface, docs/19). An
/// absent file means no commands — `eghil call` then fails with the
/// declaration hint. eghil-demo re-resolves against the compiled graph whose
/// GRAPH-ROUTEFILE-OP gate refuses unknown operations at boot.
fn console_route_commands(root: &Path) -> anyhow::Result<Vec<eghil_registry::ConsoleCommandSpec>> {
    let path = root.join("routes").join("console.toml");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path)?;
    let manifest = eghil_registry::RouteFileManifest::from_toml(&raw, "routes/console.toml", None)
        .map_err(|v| anyhow::anyhow!("routes/console.toml: {}", v.message))?;
    Ok(manifest.commands)
}

/// Fast pre-flight name lookup — fails before the eghil-demo boot, listing
/// what routes/console.toml actually declares.
fn resolve_console_route<'a>(
    commands: &'a [eghil_registry::ConsoleCommandSpec],
    name: &str,
) -> anyhow::Result<&'a eghil_registry::ConsoleCommandSpec> {
    commands.iter().find(|c| c.name == name).ok_or_else(|| {
        let known = commands
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        if known.is_empty() {
            anyhow::anyhow!("no commands declared — add a [[command]] entry to routes/console.toml")
        } else {
            anyhow::anyhow!("unknown console command {name:?} — declared: {known}")
        }
    })
}

/// Early payload validation (bad JSON fails before the eghil-demo boot).
fn parse_call_input(input: Option<&str>) -> anyhow::Result<serde_json::Value> {
    match input {
        None | Some("") => Ok(serde_json::json!({})),
        Some(raw) => {
            serde_json::from_str(raw).map_err(|e| anyhow::anyhow!("invalid JSON input: {e}"))
        }
    }
}

/// The default operator exists in dev/test only (docs/19); staging and
/// production must pass --principal (eghil-demo re-checks authoritatively).
fn default_operator_allowed(env: &Environment) -> bool {
    matches!(env, Environment::Dev | Environment::Test)
}

/// Wave 5: `eghil call <name> [json]` — pre-flight the route, payload and
/// env gate, then spawn `eghil-demo --call` (same posture as `eghil shell`:
/// Tools-class console, stdio inherited so the JSON result streams straight
/// through) and propagate the exit code so capability denial is scriptable.
fn call_command(
    name: &str,
    input: Option<&str>,
    principal: Option<&str>,
    tenant: Option<&str>,
) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let commands = console_route_commands(&root)?;
    resolve_console_route(&commands, name)?;
    parse_call_input(input)?;
    if principal.is_none() {
        let cfg = load_config(&root)?;
        if !default_operator_allowed(&cfg.app.env) {
            anyhow::bail!(
                "eghil call refuses the default operator outside dev/test (env: {}) — pass --principal <uuid>",
                cfg.app.env.as_str()
            );
        }
    }
    let config = config_path(&root);
    let mut command = std::process::Command::new("cargo");
    command
        .args(demo_run_args())
        .arg("--")
        .arg("--call")
        .arg(name);
    if let Some(raw) = input {
        if !raw.is_empty() {
            command.args(["--input", raw]);
        }
    }
    if let Some(raw) = principal {
        command.args(["--principal", raw]);
    }
    if let Some(raw) = tenant {
        command.args(["--tenant", raw]);
    }
    let status = command
        .current_dir(&root)
        .env("EGHIL_CONFIG", &config)
        .status()
        .map_err(|e| anyhow::anyhow!("cannot spawn eghil-demo --call: {e}"))?;
    let code = status.code().unwrap_or(1);
    Ok(if code == 0 {
        ExitCode::SUCCESS
    } else {
        // eghil-demo already printed the failure to stderr — just propagate.
        ExitCode::from(code.clamp(0, 255) as u8)
    })
}

/// B-29: interactive platform console. eghil-console is a Tools-class crate and
/// the dep-rules matrix keeps tools from linking runtime crates, so the REPL
/// itself runs inside eghil-demo behind `--shell`; this spawns it exactly like
/// `serve` (same config, stdio inherited so the prompt is interactive).
fn shell_console() -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let config = config_path(&root);
    println!(
        "eghil shell: booting the engine (config: {})",
        config.display()
    );
    let status = std::process::Command::new("cargo")
        .args(demo_run_args())
        .arg("--")
        .arg("--shell")
        .current_dir(&root)
        .env("EGHIL_CONFIG", &config)
        .status()
        .map_err(|e| anyhow::anyhow!("cannot spawn eghil-demo --shell: {e}"))?;
    let code = status.code().unwrap_or(1);
    if code == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("eghil shell exited with status {code}");
        Ok(ExitCode::from(code.clamp(0, 255) as u8))
    }
}

// ------------------------------------------------------------------ prune

/// Wave 3 Phase 6: `eghil model:prune`. eghil-console is Tools-class and
/// dep-rules keeps it from linking runtime crates, so the sweep runs inside
/// eghil-demo behind `--prune` (same spawn pattern as `eghil shell`): boots the
/// graph, purges `chunk` rows per store pass across every registered
/// prunable model, prints per-model counts and exits — no server, no REPL.
fn model_prune(chunk: u32, tenant: Option<String>) -> anyhow::Result<ExitCode> {
    let root = workspace_root()?;
    let config = config_path(&root);
    println!(
        "eghil model:prune: booting (chunk: {chunk}, config: {})",
        config.display()
    );
    let mut command = std::process::Command::new("cargo");
    command
        .args(demo_run_args())
        .arg("--")
        .arg("--prune")
        .arg("--chunk")
        .arg(chunk.to_string());
    if let Some(tenant) = tenant.as_deref() {
        command.arg("--tenant").arg(tenant);
    }
    let status = command
        .current_dir(&root)
        .env("EGHIL_CONFIG", &config)
        .status()
        .map_err(|e| anyhow::anyhow!("cannot spawn eghil-demo --prune: {e}"))?;
    let code = status.code().unwrap_or(1);
    if code == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("eghil model:prune exited with status {code}");
        Ok(ExitCode::from(code.clamp(0, 255) as u8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **LF-081**: the **destructive** commands refuse outside dev/test — the
    /// schema-dropping migrations and the queue purge, each naming itself in
    /// the refusal. This is the atlas's "destructive commands require
    /// safeguards" case; the gate is unit-testable because it is a pure
    /// function of the environment.
    #[test]
    fn the_destructive_commands_refuse_outside_dev_and_test() {
        for command in [
            "migrate:fresh",
            "migrate:reset",
            "migrate:refresh",
            "queue:clear",
        ] {
            assert!(
                refuse_destructive_outside_dev_test(command, Environment::Dev).is_ok(),
                "{command} runs in dev"
            );
            assert!(
                refuse_destructive_outside_dev_test(command, Environment::Test).is_ok(),
                "{command} runs in test"
            );
            for env in [Environment::Staging, Environment::Prod] {
                let err = refuse_destructive_outside_dev_test(command, env)
                    .expect_err("{command} refuses outside dev/test");
                let message = err.to_string();
                assert!(
                    message.contains(command) && message.contains("outside dev/test"),
                    "the refusal names the command and the rule: {message}"
                );
            }
        }
    }

    /// **LF-081**: the **non-interactive** posture — a name given on the
    /// command line is used as-is (no prompt), and with no name and no
    /// terminal the console refuses with an actionable message instead of
    /// hanging on a prompt nobody can answer.
    #[test]
    fn the_noninteractive_path_never_waits_on_a_prompt() {
        assert_eq!(
            resolve_name_or_prompt("module", Some("acme".into())).expect("the name is used"),
            "acme"
        );
        if stdin_interactive() {
            eprintln!("console: stdin is a terminal; skipping the non-interactive assertion");
            return;
        }
        let err = resolve_name_or_prompt("module", None)
            .expect_err("no terminal and no name is an explicit refusal");
        let message = err.to_string();
        assert!(
            message.contains("name required"),
            "the refusal says what to do: {message}"
        );
    }

    /// **LF-081**: the **args quoting** — a value with spaces, quotes and
    /// braces survives the shell and reaches the command intact, and the
    /// JSON payload of `call` is not re-split.
    #[test]
    fn the_args_quoting_keeps_a_value_intact() {
        let payload = r#"{"note":"a b \"c\" {d}"}"#;
        let cli = Cli::try_parse_from(["eghil", "call", "demo.command", payload])
            .expect("a quoted payload parses");
        match cli.cmd {
            Cmd::Call { name, input, .. } => {
                assert_eq!(name, "demo.command");
                assert_eq!(
                    input.as_deref(),
                    Some(payload),
                    "the payload is not re-split"
                );
            }
            _ => panic!("expected call"),
        }
        // A value with spaces survives as one argument ✓.
        let cli = Cli::try_parse_from(["eghil", "config:show", "app settings"])
            .expect("a spaced value parses");
        match cli.cmd {
            Cmd::ConfigShow { key, .. } => assert_eq!(key, "app settings"),
            _ => panic!("expected config:show"),
        }
    }

    /// Wave 3 Phase 6: `eghil model:prune` parses with the default chunk
    /// cap and honors `--chunk`/`--tenant`.
    #[test]
    fn model_prune_cli_parses() {
        let cli = Cli::try_parse_from(["eghil", "model:prune"]).expect("parses");
        match cli.cmd {
            Cmd::ModelPrune { chunk, tenant } => {
                assert_eq!(chunk, 200);
                assert!(tenant.is_none());
            }
            _ => panic!("expected model:prune"),
        }
        let cli = Cli::try_parse_from([
            "eghil",
            "model:prune",
            "--chunk",
            "50",
            "--tenant",
            "01900000-0000-7000-8000-000000000001",
        ])
        .expect("parses");
        match cli.cmd {
            Cmd::ModelPrune { chunk, tenant } => {
                assert_eq!(chunk, 50);
                assert_eq!(
                    tenant.as_deref(),
                    Some("01900000-0000-7000-8000-000000000001")
                );
            }
            _ => panic!("expected model:prune"),
        }
    }

    /// Starter-template contract (S9 B-15/B-20 smoke): the template renders
    /// fully substituted, its manifest parses, the graph compiles, and named
    /// routes resolve URLs. The generated module mirrors appointments'
    /// ModelStore wiring, which the workspace suite keeps compile-proven.
    /// The default starter is compliance-enabled (D19): consent capture and a
    /// PHI read-audit trail ship as part of the seven-operation surface.
    #[test]
    fn starter_template_renders_parses_and_compiles() {
        let root = workspace_root().expect("workspace root resolves");
        let template = root
            .join("tooling")
            .join("eghil-templates")
            .join("starter-template");
        let files = [
            "Cargo.toml",
            "module.toml",
            "README.md",
            "src/lib.rs",
            "web/index.html",
            "web/app.js",
        ];
        let name = "starterprobe";
        let crate_name = "eghil-starterprobe";
        let description = "Probe starter";
        let mut lib = String::new();
        let mut manifest_raw = String::new();
        for rel in files {
            let raw = std::fs::read_to_string(template.join(rel))
                .unwrap_or_else(|e| panic!("starter file {rel} readable: {e}"));
            let rendered = raw
                .replace("__PROJECT_NAME__", name)
                .replace("__PROJECT_CRATE__", crate_name)
                .replace("__PROJECT_DESCRIPTION__", description);
            assert!(
                !rendered.contains("__PROJECT_NAME__"),
                "unsubstituted name in {rel}"
            );
            assert!(
                !rendered.contains("__PROJECT_CRATE__"),
                "unsubstituted crate in {rel}"
            );
            match rel {
                "src/lib.rs" => lib = rendered,
                "module.toml" => manifest_raw = rendered,
                _ => {}
            }
        }

        let manifest =
            eghil_registry::ModuleManifest::from_toml(&manifest_raw).expect("manifest parses");
        let graph = eghil_registry::PlatformGraph::compile(vec![manifest]).expect("graph compiles");
        // Full CRUD (Phase Q) + compliance (D19): create + list + read +
        // update + delete + consent.record + consent.status.
        assert_eq!(
            graph.operations.len(),
            7,
            "five CRUD operations plus the two consent operations"
        );
        assert_eq!(graph.modules[0].routes.len(), 7);

        let list_url = graph
            .resolve_url(name, "notes.list", &std::collections::BTreeMap::new())
            .expect("named list route resolves");
        assert_eq!(list_url, format!("/api/v1/{name}/notes"));
        let create = graph
            .route_named(name, "notes.create")
            .expect("named create route exists");
        assert_eq!(create.method, "POST");
        // The three by-id verbs share the /notes/{id} address.
        for (route, method) in [
            ("notes.read", "GET"),
            ("notes.update", "PUT"),
            ("notes.delete", "DELETE"),
        ] {
            let r = graph
                .route_named(name, route)
                .unwrap_or_else(|| panic!("named {route} route exists"));
            assert_eq!(r.method, method, "{route} verb");
            assert!(
                r.path.ends_with("/notes/{id}"),
                "{route} addresses the by-id path, got {}",
                r.path
            );
        }

        // Compliance routes are real, named routes, not documentation.
        let consent_record = graph
            .route_named(name, "consent.record")
            .expect("named consent.record route exists");
        assert_eq!(consent_record.method, "POST");
        assert_eq!(consent_record.path, format!("/api/v1/{name}/consent"));
        let consent_status = graph
            .route_named(name, "consent.status")
            .expect("named consent.status route exists");
        assert_eq!(consent_status.method, "GET");
        let consent_url = graph
            .resolve_url(name, "consent.status", &std::collections::BTreeMap::new())
            .expect("named consent route resolves");
        assert_eq!(consent_url, format!("/api/v1/{name}/consent"));

        // Compile-contract markers: the module uses the S8 persistence port and
        // the D19 audit surface.
        assert!(
            lib.contains("ModelStoreRef"),
            "module consumes the store port"
        );
        assert!(lib.contains("pub struct ModuleProvider"));
        assert!(
            lib.contains("InMemoryModelStore"),
            "TestKit/degraded backend"
        );
        assert!(
            lib.contains("AuditRecord") && lib.contains("phi.read"),
            "reads leave a PHI audit trail by default"
        );
        assert!(
            lib.contains("ConsentRecordHandler"),
            "consent capture ships with the default starter"
        );
    }

    /// `eghil new --bare` strips every compliance block (markers included)
    /// before the files reach disk, so a non-healthcare project starts from
    /// the five CRUD operations and no audit/consent machinery.
    #[test]
    fn bare_starter_strips_compliance_blocks_cleanly() {
        let root = workspace_root().expect("workspace root resolves");
        let template = root
            .join("tooling")
            .join("eghil-templates")
            .join("starter-template");
        let name = "bareprobe";
        let strip = |raw: &str| {
            strip_compliance_blocks(
                &raw.replace("__PROJECT_NAME__", name)
                    .replace("__PROJECT_CRATE__", "eghil-bareprobe")
                    .replace("__PROJECT_DESCRIPTION__", "Probe bare"),
            )
        };

        let manifest_raw = strip(
            &std::fs::read_to_string(template.join("module.toml")).expect("module.toml readable"),
        );
        assert!(
            !manifest_raw.contains("eghil:compliance"),
            "markers do not survive --bare"
        );
        let manifest =
            eghil_registry::ModuleManifest::from_toml(&manifest_raw).expect("bare manifest parses");
        let graph =
            eghil_registry::PlatformGraph::compile(vec![manifest]).expect("bare graph compiles");
        assert_eq!(graph.operations.len(), 5, "CRUD only");
        assert_eq!(graph.modules[0].routes.len(), 5);
        assert!(
            graph.route_named(name, "consent.record").is_none(),
            "no consent route in a bare project"
        );

        let lib = strip(
            &std::fs::read_to_string(template.join("src/lib.rs")).expect("src/lib.rs readable"),
        );
        assert!(
            !lib.contains("eghil:compliance"),
            "markers do not survive --bare"
        );
        for absent in [
            "ConsentStore",
            "ConsentRecordHandler",
            "consent_model",
            "EVENT_CONSENT_RECORDED",
        ] {
            assert!(
                !lib.contains(absent),
                "{absent} must not ship in a bare starter"
            );
        }
        assert!(lib.contains("NotesStore"), "the CRUD core stays");
        assert!(lib.contains("pub struct ModuleProvider"));
    }

    #[test]
    fn classic_project_template_still_substitutes() {
        let root = workspace_root().expect("workspace root resolves");
        let template = root
            .join("tooling")
            .join("eghil-templates")
            .join("project-template");
        for rel in ["Cargo.toml", "module.toml", "README.md", "src/lib.rs"] {
            let raw = std::fs::read_to_string(template.join(rel)).expect("template file");
            let rendered = raw
                .replace("__PROJECT_NAME__", "probe")
                .replace("__PROJECT_CRATE__", "eghil-probe")
                .replace("__PROJECT_DESCRIPTION__", "Probe");
            assert!(
                !rendered.contains("__PROJECT_"),
                "unsubstituted marker in {rel}"
            );
        }
        let manifest = std::fs::read_to_string(template.join("Cargo.toml")).expect("manifest");
        assert!(
            manifest.contains(EGHIL_DEP_MARKER),
            "the classic template carries the same one-dependency marker as the starter"
        );
    }

    /// D19 one-dep contract: an installed binary emits a manifest pinned to
    /// the console's own version, with no checkout path, and a standalone
    /// project carries its own `[workspace]` table so it builds anywhere.
    #[test]
    fn version_pinned_manifests_are_one_dependency_and_pathless() {
        let raw = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[dependencies]\n__KELSON_DEPENDENCY__\n";
        let layout = ProjectLayout::Standalone {
            dep: EghilDep::Version,
        };
        let rendered = render_manifest(raw, &layout, &[]).expect("renders");
        assert!(
            rendered.contains(&format!(
                "eghil = {{ version = \"={EGHIL_DIST_VERSION}\" }}"
            )),
            "pinned to the console's version:\n{rendered}"
        );
        assert!(
            !rendered.contains("path ="),
            "no checkout path:\n{rendered}"
        );
        assert!(
            rendered.contains("[workspace]"),
            "a standalone project needs its own workspace table:\n{rendered}"
        );
        assert_eq!(
            rendered.matches("eghil = {").count(),
            1,
            "exactly one eghil dependency:\n{rendered}"
        );
        assert!(
            rendered.matches("[dependencies]").count() == 1,
            "no duplicate dependency tables:\n{rendered}"
        );

        let with_feature = render_manifest(raw, &layout, &["realtime".to_string()])
            .expect("renders with features");
        assert!(
            with_feature.contains("features = [\"realtime\"]"),
            "the stable realtime alias is emitted:\n{with_feature}"
        );
        assert!(
            !with_feature.contains("views-live-transport"),
            "generated manifests name the stable alias, not the member prefix"
        );
    }

    /// A contributor checkout (or a fused package) is expressed as one path
    /// dependency. In-workspace projects point at the umbrella and must not
    /// declare a nested `[workspace]`; standalone ones may.
    #[test]
    fn contributor_manifests_point_at_the_umbrella_once() {
        let raw = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[dependencies]\n__KELSON_DEPENDENCY__\n";
        let umbrella = PathBuf::from("../framework/eghil");
        let workspace_layout = ProjectLayout::Workspace {
            umbrella: umbrella.clone(),
        };
        let rendered = render_manifest(raw, &workspace_layout, &[]).expect("renders");
        assert!(rendered.contains("package = \"eghil\""));
        assert!(rendered.contains("path = \"../framework/eghil\""));
        assert!(
            !rendered.contains("[workspace]"),
            "an applications/ member must inherit the root workspace:\n{rendered}"
        );

        let standalone = ProjectLayout::Standalone {
            dep: EghilDep::UmbrellaPath(umbrella),
        };
        let rendered = render_manifest(raw, &standalone, &[]).expect("renders");
        assert!(rendered.contains("path = \"../framework/eghil\""));
        assert!(rendered.contains("[workspace]"));

        let fused = ProjectLayout::Standalone {
            dep: EghilDep::FusedPath(PathBuf::from("C:/dist/eghil")),
        };
        let rendered = render_manifest(raw, &fused, &[]).expect("renders");
        assert!(rendered.contains("eghil = { path = \"C:/dist/eghil\" }"));
        assert!(!rendered.contains("package ="), "a fused package IS eghil");
    }

    /// The one-dep invariant is enforced, not assumed: a template that grows
    /// a second dependency (or loses the marker) fails generation instead of
    /// writing a manifest that contradicts the distribution promise.
    #[test]
    fn render_manifest_refuses_templates_that_break_the_one_dep_invariant() {
        let layout = ProjectLayout::Standalone {
            dep: EghilDep::Version,
        };
        let two_deps =
            "[package]\nname = \"probe\"\n\n[dependencies]\nserde = \"1\"\n__KELSON_DEPENDENCY__\n";
        let err = render_manifest(two_deps, &layout, &[]).expect_err("two deps refuse");
        assert!(err.to_string().contains("exactly one dependency"), "{err}");
        let missing = "[package]\nname = \"probe\"\n\n[dependencies]\n";
        let err = render_manifest(missing, &layout, &[]).expect_err("missing marker refuses");
        assert!(err.to_string().contains(EGHIL_DEP_MARKER), "{err}");
    }

    /// `--bare` removes marked regions in both comment styles and nothing
    /// else; a marker never survives to disk.
    #[test]
    fn strip_compliance_blocks_removes_only_marked_regions() {
        let raw = "a\n// >>> eghil:compliance >>>\nsecret\n// <<< eghil:compliance <<<\nb\n\
                   # >>> eghil:compliance >>>\nhidden\n# <<< eghil:compliance <<<\nc\n";
        assert_eq!(strip_compliance_blocks(raw), "a\nb\nc\n");
        assert_eq!(
            strip_compliance_blocks("no markers\n"),
            "no markers\n",
            "a file without blocks is untouched"
        );
    }

    /// `--deps-root` names one of the three distribution shapes explicitly.
    /// Anything else is refused with a message that says what was expected.
    #[test]
    fn deps_root_classifies_fused_umbrella_and_checkout() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "eghil-console-deps-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));

        // The fused package carries the fusion marker; the in-tree umbrella does
        // not. That marker is what tells the two eghil packages apart now that
        // the rename gave them the same name.
        let fused = base.join("fused");
        std::fs::create_dir_all(&fused).unwrap();
        std::fs::write(
            fused.join("Cargo.toml"),
            "[package]\nname = \"eghil\"\nversion = \"0.1.0\"\n\n[package.metadata.eghil]\nfused = true\n",
        )
        .unwrap();
        match classify_deps_root(fused.to_str().unwrap()).expect("fused package classifies") {
            EghilDep::FusedPath(path) => {
                assert_eq!(path, std::fs::canonicalize(&fused).unwrap())
            }
            other => panic!("expected FusedPath, got {other:?}"),
        }

        let umbrella = base.join("umbrella");
        std::fs::create_dir_all(&umbrella).unwrap();
        std::fs::write(
            umbrella.join("Cargo.toml"),
            "[package]\nname = \"eghil\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert!(matches!(
            classify_deps_root(umbrella.to_str().unwrap()).expect("umbrella classifies"),
            EghilDep::UmbrellaPath(_)
        ));

        let checkout = base.join("checkout");
        let framework = checkout.join("framework").join("eghil");
        std::fs::create_dir_all(&framework).unwrap();
        std::fs::write(
            checkout.join("Cargo.toml"),
            "[workspace]\n\n[package]\nname = \"checkout\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            framework.join("Cargo.toml"),
            "[package]\nname = \"eghil\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        match classify_deps_root(checkout.to_str().unwrap()).expect("checkout classifies") {
            EghilDep::UmbrellaPath(path) => {
                assert_eq!(path, std::fs::canonicalize(&framework).unwrap())
            }
            other => panic!("expected UmbrellaPath, got {other:?}"),
        }

        let empty = base.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let err = classify_deps_root(empty.to_str().unwrap()).expect_err("empty dir refuses");
        assert!(
            err.to_string().contains("no Cargo.toml"),
            "the refusal says what is missing: {err}"
        );
        std::fs::write(
            empty.join("Cargo.toml"),
            "[package]\nname = \"unrelated\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let err = classify_deps_root(empty.to_str().unwrap()).expect_err("unrelated crate refuses");
        assert!(
            err.to_string().contains("neither a fused"),
            "the refusal describes the accepted shapes: {err}"
        );
        let missing = base.join("does-not-exist");
        assert!(
            classify_deps_root(missing.to_str().unwrap()).is_err(),
            "an unreadable directory refuses"
        );

        std::fs::remove_dir_all(&base).ok();
    }

    /// `eghil up --dry-run` prints the plan that would run. The plan reads
    /// `eghil.toml` (written by `eghil new`), so a generated standalone
    /// project names its own database port and skips migrations honestly.
    #[test]
    fn up_plan_reads_the_project_profile_and_names_every_step() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-up-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("eghil.toml"),
            "[project]\nname = \"probe\"\ntemplate = \"starter-compliance\"\nframework = \"0.1.0\"\n\n[database]\ndriver = \"mysql\"\nport = 3307\n",
        )
        .unwrap();
        std::fs::write(dir.join("docker-compose.yml"), "services: {}\n").unwrap();

        let plan = plan_up(&dir, false).expect("plans");
        assert_eq!(plan.label, "project probe");
        assert_eq!(
            plan.endpoint,
            Some(("127.0.0.1".to_string(), 3307)),
            "the profile's mysql port is what the plan waits for"
        );
        assert!(
            plan.database_url.starts_with("mysql://"),
            "the dev URL follows the profile driver: {}",
            plan.database_url
        );
        assert_eq!(plan.steps.len(), 4, "compose, wait, .env, maintenance");
        assert!(
            plan.steps[0].contains("docker compose") && plan.steps[0].contains("up -d"),
            "{}",
            plan.steps[0]
        );
        assert!(
            plan.notes.iter().any(|n| n.contains("no migrations")),
            "a generative project states its missing migrations: {:?}",
            plan.notes
        );

        let plan = plan_up(&dir, true).expect("plans without docker");
        assert!(plan.steps[0].contains("--no-docker"), "{}", plan.steps[0]);

        // No profile: a framework workspace plans migrate + seed instead.
        let bare_dir = dir.join("workspace");
        std::fs::create_dir_all(&bare_dir).unwrap();
        let plan = plan_up(&bare_dir, true).expect("plans a workspace");
        assert_eq!(plan.label, "workspace");
        assert_eq!(
            plan.steps.len(),
            5,
            "compose skip, wait, migrate, seed, maintenance"
        );
        assert!(plan.steps.iter().any(|s| s.contains("eghil migrate")));
        assert!(plan.steps.iter().any(|s| s.contains("eghil seed")));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// A module scaffolded inside a generated project inherits the root's
    /// exact `eghil` dependency. Pinning the console's version there would
    /// silently break path-resolved (fused/checkout) projects - the module
    /// would look for a registry crate the project never used.
    #[test]
    fn a_module_in_a_generated_project_inherits_the_root_dependency() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-modtarget-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let profile = "[project]\nname = \"probe\"\nframework = \"0.4.2\"\n";
        std::fs::write(dir.join("eghil.toml"), profile).unwrap();
        let write_manifest = |dependency: &str| {
            std::fs::write(
                dir.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[workspace]\n\n[dependencies]\n{dependency}\n"
                ),
            )
            .unwrap();
        };
        let standalone = |dir: &Path| match module_target(dir, "billing").expect("target") {
            eghil_codegen::ModuleTarget::Standalone { eghil_dependency } => eghil_dependency,
            other => panic!("expected standalone target, got {other:?}"),
        };

        write_manifest("eghil = { path = \"C:/dist/eghil\", features = [\"realtime\"] }");
        assert_eq!(
            standalone(&dir),
            "{ path = \"C:/dist/eghil\", features = [\"realtime\"] }",
            "a fused-path project stays fused-path, features included"
        );

        write_manifest("eghil = { package = \"eghil\", path = \"../framework/eghil\" }");
        assert_eq!(
            standalone(&dir),
            "{ package = \"eghil\", path = \"../framework/eghil\" }"
        );

        write_manifest("eghil = { version = \"=9.9.9\" }");
        assert_eq!(
            standalone(&dir),
            "{ version = \"=9.9.9\" }",
            "the project's pin wins over the console's version"
        );

        // A hand-written project with a profile but no dependency line falls
        // back to the profile's framework version, not the console's.
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[workspace]\n",
        )
        .unwrap();
        assert_eq!(standalone(&dir), "{ version = \"=0.4.2\" }");

        // No profile: the framework workspace layout, with the umbrella by
        // relative path.
        std::fs::remove_file(dir.join("eghil.toml")).unwrap();
        match module_target(&dir, "billing").expect("workspace target") {
            eghil_codegen::ModuleTarget::Workspace { umbrella_path } => assert_eq!(
                umbrella_path, "../../framework/eghil",
                "applications/billing reaches the umbrella through the workspace root"
            ),
            other => panic!("expected workspace target, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    /// The compiled-in templates must be exactly the ones on disk, or a
    /// stranger holding an installed `eghil` would generate a different
    /// project from a contributor holding a checkout of the same version and
    /// commit. This is the invariant the whole embedding change rests on, so
    /// it is checked rather than assumed.
    #[test]
    fn the_embedded_templates_match_the_ones_on_disk() {
        let root = workspace_root().expect("workspace root resolves");
        for with_starter in [false, true] {
            let disk = template_source(Some(&root), with_starter)
                .files()
                .expect("disk template reads");
            let embedded = template_source(None, with_starter)
                .files()
                .expect("embedded template reads");
            assert!(
                !disk.is_empty(),
                "{} template would generate nothing",
                if with_starter { "starter" } else { "project" }
            );
            assert_eq!(
                disk,
                embedded,
                "{} template differs between disk and the compiled-in copy",
                if with_starter { "starter" } else { "project" }
            );
        }
    }

    /// A checkout must win over the compiled-in copy, so editing a template
    /// takes effect on the next `eghil new` without a rebuild.
    #[test]
    fn a_checkout_is_preferred_over_the_embedded_copy() {
        let root = workspace_root().expect("workspace root resolves");
        for with_starter in [false, true] {
            assert!(
                matches!(
                    template_source(Some(&root), with_starter),
                    TemplateSource::Disk(_)
                ),
                "a checkout's templates must be read from disk"
            );
        }
    }

    /// With no workspace above the cwd there is nothing to read from, which is
    /// the normal case for an installed console. It must fall back rather than
    /// fail - falling back is the entire reason the templates are embedded.
    #[test]
    fn no_workspace_falls_back_to_the_embedded_templates() {
        for with_starter in [false, true] {
            assert!(matches!(
                template_source(None, with_starter),
                TemplateSource::Embedded(_)
            ));
        }
    }

    /// autocrlf decides the line endings of the work-tree files, and on a
    /// Windows build of the binaries too. Normalising is what keeps two builds
    /// of one commit generating byte-identical projects, so no body may carry
    /// a carriage return by the time it reaches the disk.
    #[test]
    fn generated_template_bodies_carry_no_carriage_returns() {
        let root = workspace_root().expect("workspace root resolves");
        for source in [
            template_source(Some(&root), false),
            template_source(Some(&root), true),
            template_source(None, false),
            template_source(None, true),
        ] {
            for (rel, body) in source.files().expect("template reads") {
                assert!(
                    !body.contains('\r'),
                    "{rel} still carries a carriage return"
                );
            }
        }
    }

    /// The standalone fabric the scaffold writes is read back by every
    /// config-reading command through `config/dev.toml`, and those commands
    /// refuse a named file that is not there (D-103) — so the generated config
    /// must load for real, not merely look like TOML. Unknown keys would abort
    /// the boot with `GRAPH-CONFIG-SCHEMA`, and a CR would break the
    /// byte-identical generation the test above guards.
    #[test]
    fn the_standalone_dev_config_loads_and_names_only_known_keys() {
        let text = dev_config("demo");
        let violations = eghil_config::schema_violations(&text);
        assert!(
            violations.is_empty(),
            "unknown config key(s): {violations:?}"
        );
        assert!(!text.contains('\r'), "the scaffold config carries a CR");
        assert!(
            !text.contains("eghil_dev_only"),
            "credentials belong in the git-ignored .env, never in the committed config"
        );
        let dir = std::env::temp_dir().join(format!("eghil-dev-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp config dir");
        let path = dir.join("dev.toml");
        std::fs::write(&path, &text).expect("config writes");
        let cfg = PlatformConfig::load(Some(&path)).expect("the scaffold config loads");
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(cfg.app.name, "demo");
        assert_eq!(cfg.app.env, Environment::Dev);
        assert_eq!(cfg.views.paths, vec!["resources/views".to_string()]);
    }

    /// `Path::canonicalize` on Windows returns a verbatim path, and a manifest
    /// carrying it does not parse at all: with the slashes swapped cargo reads
    /// `//?/C:/...` as a URL and refuses the file. This is the `--deps-root`
    /// route, which is the only way to generate a standalone project until the
    /// eghil crates are on crates.io, so the prefix must never reach the
    /// manifest.
    #[test]
    fn toml_paths_never_carry_the_windows_verbatim_prefix() {
        assert_eq!(toml_path(Path::new(r"C:\src\eghil")), "C:/src/eghil");
        assert_eq!(
            toml_path(Path::new(r"\\?\C:\src\eghil")),
            "C:/src/eghil",
            "the verbatim prefix must be stripped, not slash-swapped"
        );
        assert_eq!(
            toml_path(Path::new(r"\\?\UNC\fileserver\eghil")),
            "//fileserver/eghil",
            "a verbatim UNC path keeps the leading double slash once stripped"
        );
        assert_eq!(
            toml_path(Path::new(r"\\server\share\x")),
            "//server/share/x"
        );
        assert_eq!(
            toml_path(Path::new("/posix/src/eghil")),
            "/posix/src/eghil"
        );
    }

    /// Wave 1 route-cache cycle: route:cache writes the pinned artifact
    /// (resolved chains + manifest hash), route:clear removes it. The boot
    /// side (hash-mismatch-refuse) is proven by the eghil-demo
    /// route_cache_pin test; this covers the CLI half of the cycle.
    #[test]
    fn route_cache_cycle_writes_and_clears_the_artifact() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-routecache-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let app_dir = dir.join("applications").join("alpha");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/x"
operation = "index"
"#,
        )
        .unwrap();

        // route:cache -> artifact present with one resolved plan.
        assert_eq!(
            route_cache_at(&dir).expect("route cache runs"),
            ExitCode::SUCCESS
        );
        let path = eghil_registry::route_cache_path(&dir);
        assert!(path.exists(), "artifact written");
        let artifact = eghil_registry::RouteCacheArtifact::load(&path)
            .expect("artifact loads")
            .expect("artifact present");
        assert_eq!(artifact.module_abi, eghil_registry::MODULE_ABI);
        assert_eq!(artifact.plans.len(), 1);
        assert!(artifact.matches(&dir).expect("hash check runs"));

        // Unknown middleware entries fail the cache (GRAPH-MW-UNKNOWN,
        // fail-closed) instead of writing a broken artifact.
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/x"
operation = "index"
middleware = ["ghost"]
"#,
        )
        .unwrap();
        let err = route_cache_at(&dir).expect_err("unknown middleware refuses the cache");
        assert!(err.to_string().contains("GRAPH-MW-UNKNOWN"), "{err}");

        // route:clear -> artifact gone (boot falls back to live resolution).
        assert_eq!(
            route_clear_at(&dir).expect("route clear runs"),
            ExitCode::SUCCESS
        );
        assert!(!path.exists(), "artifact removed");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// W13 (ADR 0027) plan-cache cycle: plan:cache writes the canonical
    /// document, a manifest change moves it, and plan:clear removes it. The
    /// boot side (drift-refuse) is proven by the eghil-demo
    /// plan_pin_check test; this covers the CLI half of the cycle.
    #[test]
    fn plan_cache_cycle_writes_and_clears_the_artifact() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-plancache-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let app_dir = dir.join("applications").join("alpha");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/x"
operation = "index"
"#,
        )
        .unwrap();

        // plan:cache -> canonical document present.
        assert_eq!(
            plan_cache_at(&dir).expect("plan cache runs"),
            ExitCode::SUCCESS
        );
        let path = eghil_registry::application_plan_path(&dir);
        let plan = eghil_registry::ApplicationPlan::read_pin(&path)
            .expect("plan pin parses")
            .expect("plan pin present");
        assert_eq!(plan.modules.len(), 1);
        assert_eq!(plan.routes.len(), 1);
        assert_eq!(plan.services.len(), 1);
        assert_eq!(
            std::fs::read(&path).expect("pin reads"),
            plan.canonical_bytes(),
            "the file IS the canonical bytes"
        );

        // A manifest change (route path) moves the pin's hash.
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/y"
operation = "index"
"#,
        )
        .unwrap();
        assert_eq!(
            plan_cache_at(&dir).expect("plan cache rewrites"),
            ExitCode::SUCCESS
        );
        let moved = eghil_registry::ApplicationPlan::read_pin(&path)
            .expect("plan pin parses")
            .expect("plan pin present");
        assert_ne!(moved.hash(), plan.hash(), "drift moves the plan hash");

        // Unknown middleware fails the cache instead of writing a plan whose
        // chain no runtime could serve (GRAPH-MW-UNKNOWN).
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/y"
operation = "index"
middleware = ["ghost"]
"#,
        )
        .unwrap();
        let err = plan_cache_at(&dir).expect_err("unknown middleware refuses the plan");
        assert!(err.to_string().contains("GRAPH-MW-UNKNOWN"), "{err}");

        // plan:clear -> artifact gone (boot derives the plan live).
        assert_eq!(
            plan_clear_at(&dir).expect("plan clear runs"),
            ExitCode::SUCCESS
        );
        assert!(!path.exists(), "artifact removed");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 5 Phase 1: optimize warms route + plan + config + view artifacts
    /// in order and aborts on the first failure (a broken graph never reaches
    /// the plan or config step); optimize:clear drops all four so boot falls
    /// back to live compilation everywhere.
    #[test]
    fn optimize_cycle_warms_and_clears_all_four_artifacts() {
        let dir = phase5_root("optimize");
        let app_dir = dir.join("applications").join("alpha");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/x"
operation = "index"
"#,
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("resources").join("views")).unwrap();
        std::fs::write(
            dir.join("resources").join("views").join("hello.html"),
            "<p>hello</p>",
        )
        .unwrap();

        // optimize -> all four artifacts warm.
        assert_eq!(optimize_at(&dir).expect("optimize runs"), ExitCode::SUCCESS);
        assert!(
            eghil_registry::route_cache_path(&dir).exists(),
            "route artifact warm"
        );
        let plan =
            eghil_registry::ApplicationPlan::read_pin(&eghil_registry::application_plan_path(&dir))
                .expect("plan pin parses")
                .expect("plan artifact warm");
        assert_eq!(plan.routes.len(), 1, "plan artifact carries the route");
        assert!(
            eghil_registry::config_cache_path(&dir).exists(),
            "config artifact warm"
        );
        let view_dir = dir.join("storage").join("framework").join("views");
        let compiled = std::fs::read_dir(&view_dir).map(|d| d.count()).unwrap_or(0);
        assert!(compiled > 0, "view cache warm ({compiled} entries)");

        // Abort-on-first-failure: drop the plan and config artifacts, break
        // the graph (GRAPH-MW-UNKNOWN at the route step), and prove optimize
        // stops there — the plan and config artifacts stay absent.
        std::fs::remove_file(eghil_registry::application_plan_path(&dir)).unwrap();
        std::fs::remove_file(eghil_registry::config_cache_path(&dir)).unwrap();
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/x"
operation = "index"
middleware = ["ghost"]
"#,
        )
        .unwrap();
        let err = optimize_at(&dir).expect_err("broken graph aborts optimize");
        assert!(err.to_string().contains("route:cache"), "{err}");
        assert!(
            !eghil_registry::application_plan_path(&dir).exists(),
            "abort never reached the plan step"
        );
        assert!(
            !eghil_registry::config_cache_path(&dir).exists(),
            "abort never reached the config step"
        );

        // optimize:clear -> every remaining artifact gone (clears do not
        // recompile the graph, so they succeed even on a broken manifest).
        assert_eq!(
            optimize_clear_at(&dir).expect("optimize:clear runs"),
            ExitCode::SUCCESS
        );
        assert!(
            !eghil_registry::route_cache_path(&dir).exists(),
            "route cold"
        );
        assert!(
            !eghil_registry::application_plan_path(&dir).exists(),
            "plan cold"
        );
        assert!(
            !eghil_registry::config_cache_path(&dir).exists(),
            "config cold"
        );
        let remaining = std::fs::read_dir(&view_dir).map(|d| d.count()).unwrap_or(0);
        assert_eq!(remaining, 0, "view cache cold");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 5 Phase 2: the migration-pair commands parse with their
    /// documented flags — `--step` defaults to 1 (the last batch only).
    #[test]
    fn migrate_pair_commands_parse_with_documented_defaults() {
        let cli = Cli::try_parse_from(["eghil", "migrate:rollback"]).expect("rollback parses");
        match cli.cmd {
            Cmd::MigrateRollback { step } => assert_eq!(step, 1, "default step is 1"),
            _ => panic!("migrate:rollback maps to MigrateRollback"),
        }
        let cli = Cli::try_parse_from(["eghil", "migrate:rollback", "--step", "3"])
            .expect("explicit step parses");
        match cli.cmd {
            Cmd::MigrateRollback { step } => assert_eq!(step, 3),
            _ => panic!("--step maps to MigrateRollback"),
        }
        let cli = Cli::try_parse_from(["eghil", "migrate:refresh", "--step", "2"])
            .expect("refresh parses");
        match cli.cmd {
            Cmd::MigrateRefresh { step } => assert_eq!(step, 2),
            _ => panic!("migrate:refresh maps to MigrateRefresh"),
        }
        assert!(
            matches!(
                Cli::try_parse_from(["eghil", "migrate:reset"])
                    .expect("reset parses")
                    .cmd,
                Cmd::MigrateReset
            ),
            "migrate:reset maps to MigrateReset"
        );
        assert!(
            matches!(
                Cli::try_parse_from(["eghil", "migrate:install"])
                    .expect("install parses")
                    .cmd,
                Cmd::MigrateInstall
            ),
            "migrate:install maps to MigrateInstall"
        );
        assert!(
            matches!(
                Cli::try_parse_from(["eghil", "migrate:plan"])
                    .expect("plan parses")
                    .cmd,
                Cmd::MigratePlan
            ),
            "migrate:plan maps to MigratePlan"
        );
    }

    /// Wave M3: the expand-and-contract scan reports exactly what the rule in
    /// `docs/rust/10-STRUCTURE-AND-GUIDELINES.md` forbids — and stays quiet on
    /// the forms it permits. The last case is the one that would otherwise be
    /// a false positive: an inline `CHECK (x IS NOT NULL)` naming another
    /// column is not a missing default.
    #[test]
    fn plan_scan_enforces_the_documented_expand_contract_rule() {
        // The permitted forms are silent.
        assert!(
            plan_scan("ALTER TABLE t ADD COLUMN a int;", true).is_empty(),
            "nullable is the documented form"
        );
        assert!(
            plan_scan("ALTER TABLE t ADD COLUMN a int NOT NULL DEFAULT 0;", true).is_empty(),
            "with-default is the documented form"
        );

        // EAC-001 — expand and contract in one file is fatal.
        let f = plan_scan(
            "ALTER TABLE t ADD COLUMN a int; ALTER TABLE t DROP COLUMN b;",
            true,
        );
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].code, "EAC-001");
        assert!(!f[0].advisory, "both halves in one release is fatal");
        // A drop-only migration is the contract release and is allowed.
        assert!(
            plan_scan("ALTER TABLE t DROP COLUMN b;", true).is_empty(),
            "a contract-only release is the rule working as written"
        );

        // EAC-002 — CONCURRENTLY outside the sqlx no-transaction header.
        let f = plan_scan("CREATE INDEX CONCURRENTLY i ON t (a);", true);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].code, "EAC-002");
        assert!(!f[0].advisory, "it errors at apply time, so it is fatal");
        assert!(
            plan_scan(
                "-- no-transaction\nCREATE INDEX CONCURRENTLY i ON t (a);",
                true
            )
            .is_empty(),
            "sqlx keys on that exact first line"
        );

        // EAC-003 — advisory, and PostgreSQL only.
        let f = plan_scan("CREATE INDEX i ON t (a);", true);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].code, "EAC-003");
        assert!(
            f[0].advisory,
            "every shipped migration builds its indexes this way, so it cannot be fatal"
        );
        assert!(
            plan_scan("CREATE INDEX i ON t (a);", false).is_empty(),
            "MySQL has no CONCURRENTLY, so the advice would be wrong there"
        );

        // EAC-004 — NOT NULL with no DEFAULT, and the false positive it invites.
        let f = plan_scan("ALTER TABLE t ADD COLUMN a int NOT NULL;", true);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].code, "EAC-004");
        assert!(
            plan_scan(
                "ALTER TABLE t ADD COLUMN a int, CHECK (b IS NOT NULL);",
                true
            )
            .is_empty(),
            "an inline CHECK naming another column is not the column's declaration"
        );
    }

    /// Wave M3: `migrate:plan` promises to apply nothing, and that promise is
    /// the whole reason it is safe to run against a live database. Pinning it
    /// by inspection would let a later edit quietly add a migration runner; the
    /// banned names are the concrete call sites that mutate, not bare SQL words
    /// (the command's own output text says "drops nothing").
    #[test]
    fn migrate_plan_reaches_for_no_mutation_path() {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let src =
            std::fs::read_to_string(manifest.join("src").join("main.rs")).expect("read own source");
        let start = src
            .find("async fn migrate_plan()")
            .expect("migrate_plan is present");
        let rest = &src[start..];
        let body = match rest.find("\nasync fn ") {
            Some(i) => &rest[..i],
            None => rest,
        };
        for banned in [
            "run_migrations",
            "apply_pending",
            "migrate_fresh(",
            "migrate_rollback(",
            ".execute(",
            ".execute_batch(",
        ] {
            assert!(
                !body.contains(banned),
                "migrate:plan must stay read-only, but its body mentions {banned:?}"
            );
        }
        // It may only reach the read helpers it shares with migrate:status.
        assert!(
            body.contains("applied_versions") && body.contains("applied_pair_names"),
            "plan and status must read through the same queries"
        );
    }

    /// Wave M4: `--verify` is an opt-in flag on the existing command, not a new
    /// subcommand, so plain `eghil release` keeps printing exactly what it
    /// printed before and no script's argument list changes meaning.
    #[test]
    fn release_verify_is_an_opt_in_flag() {
        match Cli::try_parse_from(["eghil", "release"])
            .expect("release parses")
            .cmd
        {
            Cmd::Release { verify, dist, .. } => {
                assert!(!verify, "verify is opt-in");
                assert!(dist.is_none(), "the local build manifest is the default");
            }
            _ => panic!("release maps to Release"),
        }
        match Cli::try_parse_from(["eghil", "release", "--verify"])
            .expect("--verify parses")
            .cmd
        {
            Cmd::Release { verify, .. } => assert!(verify, "--verify sets the flag"),
            _ => panic!("--verify still maps to Release"),
        }
        match Cli::try_parse_from(["eghil", "release", "--verify", "--dist", "/tmp/release"])
            .expect("--dist parses")
            .cmd
        {
            Cmd::Release {
                verify,
                dist,
                require_provenance,
                trust,
            } => {
                assert!(verify);
                assert_eq!(dist.as_deref(), Some("/tmp/release"));
                assert!(!require_provenance);
                assert!(trust.is_none());
            }
            _ => panic!("--dist still maps to Release"),
        }
        match Cli::try_parse_from([
            "eghil",
            "release",
            "--verify",
            "--dist",
            "/tmp/release",
            "--trust",
            "trust/release-signing.toml",
        ])
        .expect("--trust parses")
        .cmd
        {
            Cmd::Release { trust, .. } => {
                assert_eq!(trust.as_deref(), Some("trust/release-signing.toml"))
            }
            _ => panic!("--trust still maps to Release"),
        }
        assert!(
            Cli::try_parse_from(["eghil", "release", "--require-provenance"]).is_err(),
            "--require-provenance needs a release to verify"
        );
        assert!(
            Cli::try_parse_from(["eghil", "release", "--trust", "root.toml"]).is_err(),
            "--trust needs a release to verify"
        );
    }

    fn fixture_install_manifest(version: &str) -> eghil_deployment::install::InstallManifest {
        use eghil_deployment::install::{InstallAsset, InstallManifest, SUPPORTED_TARGETS};
        let asset = |target: &str, kind: eghil_deployment::install::ArchiveKind| InstallAsset {
            target: target.to_string(),
            kind,
            url: format!(
                "https://example.test/eghil-{version}-{target}.{}",
                kind.extension()
            ),
            sha256: "ab".repeat(32),
            size: 42,
            min_os: "test".into(),
            binary: kind.binary().to_string(),
            capabilities: vec![],
        };
        InstallManifest {
            schema: 1,
            version: version.into(),
            tag: format!("eghil/platform-v{version}"),
            channel: "stable".into(),
            features: vec![],
            capabilities: Default::default(),
            external_budget: None,
            sbom: None,
            // `InstallManifest::validate` requires every declared support target
            // to be present. Hand-listing two of the seven made these fixtures
            // fail at load, so the tests never reached the behaviour they name.
            // Deriving the list from the canonical matrix keeps the fixture
            // honest when a target is added or retired.
            assets: SUPPORTED_TARGETS
                .iter()
                .map(|target| asset(target.triple, target.kind))
                .collect(),
        }
    }

    /// D24: the deploy-side gate. A release directory whose archives are
    /// missing is not a pass, and a path that is not a release is an error,
    /// never a quiet success.
    #[test]
    fn release_evidence_verify_refuses_an_unverifiable_release() {
        let dir = std::env::temp_dir().join(format!(
            "eghil-release-evidence-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = fixture_install_manifest("9.9.9");
        std::fs::write(
            dir.join("install-manifest.json"),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
        let code = release_evidence_verify(dir.to_str().unwrap(), false, None).unwrap();
        assert_eq!(
            code,
            ExitCode::FAILURE,
            "a release with no archives is not verified"
        );
        let err = release_evidence_verify("/nonexistent/eghil-release", false, None).unwrap_err();
        assert!(err.to_string().contains("not a directory"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn self_update_is_check_only_and_has_no_apply_flag() {
        match Cli::try_parse_from(["eghil", "self-update", "--check"])
            .expect("self-update parses")
            .cmd
        {
            Cmd::SelfUpdate {
                check,
                manifest,
                json,
            } => {
                assert!(check);
                assert!(manifest.is_none());
                assert!(!json);
            }
            _ => panic!("self-update maps to SelfUpdate"),
        }
        // Parses without --check so the command can explain the refusal
        // rather than clap printing a bare usage error.
        assert!(Cli::try_parse_from(["eghil", "self-update"]).is_ok());
        // There is deliberately no self-replace flag in this release.
        assert!(Cli::try_parse_from(["eghil", "self-update", "--check", "--apply"]).is_err());
    }

    #[test]
    fn self_update_renders_update_available_and_local_ahead_honestly() {
        use eghil_deployment::install::InstallManifest;
        let manifest = fixture_install_manifest("0.2.0");
        let asset = manifest.asset_for("x86_64-pc-windows-msvc").unwrap();
        let (text, json) = render_self_update(
            "0.1.0",
            &manifest,
            "x86_64-pc-windows-msvc",
            asset,
            "fixture",
        );
        assert!(text.contains("update available"), "{text}");
        assert!(
            text.contains("eghil-0.2.0-x86_64-pc-windows-msvc"),
            "{text}"
        );
        assert!(text.contains("install.ps1 -Version 0.2.0"), "{text}");
        assert_eq!(json["update_available"], true);
        assert_eq!(json["relation"], "newer_release");

        let newer_local = InstallManifest {
            version: "0.1.0".into(),
            ..manifest
        };
        let asset = newer_local.asset_for("x86_64-unknown-linux-gnu").unwrap();
        let (text, json) = render_self_update(
            "0.2.0",
            &newer_local,
            "x86_64-unknown-linux-gnu",
            asset,
            "fixture",
        );
        assert!(
            text.contains("this build is newer than the published release"),
            "{text}"
        );
        assert!(!text.contains("  install "), "{text}");
        assert_eq!(json["update_available"], false);
        assert_eq!(json["relation"], "local_ahead");
    }

    #[test]
    fn a_local_manifest_is_read_and_a_missing_one_never_falls_back_to_the_network() {
        let manifest = fixture_install_manifest("9.9.9");
        let path =
            std::env::temp_dir().join(format!("eghil-self-update-{}.json", std::process::id()));
        std::fs::write(&path, serde_json::to_string(&manifest).unwrap()).unwrap();
        let (loaded, label) = load_install_manifest(Some(path.to_str().unwrap())).unwrap();
        assert_eq!(loaded.version, "9.9.9");
        assert_eq!(label, path.display().to_string());
        assert_eq!(
            loaded.asset_for("x86_64-unknown-linux-gnu").unwrap().kind,
            eghil_deployment::install::ArchiveKind::TarGz
        );
        std::fs::remove_file(&path).unwrap();

        let err = load_install_manifest(Some(path.to_str().unwrap())).unwrap_err();
        assert!(err.to_string().contains("does not exist"), "{err}");
    }

    #[test]
    fn a_release_base_url_resolves_to_its_install_manifest() {
        match manifest_endpoint(Some("https://example.test/releases/latest/download")).unwrap() {
            (ManifestEndpoint::Url(url), _) => {
                assert_eq!(
                    url,
                    "https://example.test/releases/latest/download/install-manifest.json"
                );
            }
            _ => panic!("a URL remains a URL"),
        }
        match manifest_endpoint(Some("https://example.test/install-manifest.json")).unwrap() {
            (ManifestEndpoint::Url(url), _) => {
                assert_eq!(url, "https://example.test/install-manifest.json");
            }
            _ => panic!("a full manifest URL is not appended twice"),
        }
        let err = manifest_endpoint(Some("ftp://example.test/manifest.json")).unwrap_err();
        assert!(
            err.to_string().contains("only https:// and http://"),
            "{err}"
        );
    }

    /// §7 (Phase 4): the promotion commands parse under their documented
    /// names and flags — `promote` defaults to the plan artifact, `rollback`
    /// to the saved checkpoint, both with `--dry-run` available.
    #[test]
    fn upgrade_update_and_doctor_parse_with_documented_flags() {
        let cli = Cli::try_parse_from(["eghil", "upgrade"]).expect("bare upgrade parses");
        match cli.cmd {
            Cmd::Upgrade {
                dry_run,
                apply,
                watch,
                live,
                json,
                no_verify,
                ..
            } => {
                assert!(
                    !dry_run && !apply && !watch && !live,
                    "bare upgrade is a preview"
                );
                assert!(!json && !no_verify);
            }
            _ => panic!("upgrade maps to Upgrade"),
        }

        let cli = Cli::try_parse_from([
            "eghil",
            "upgrade",
            "--apply",
            "--to",
            "0.2.0",
            "--allow-breaking",
            "--json",
        ])
        .expect("apply flags parse");
        match cli.cmd {
            Cmd::Upgrade {
                apply,
                to,
                allow_breaking,
                json,
                ..
            } => {
                assert!(apply);
                assert_eq!(to.as_deref(), Some("0.2.0"));
                assert!(allow_breaking);
                assert!(json);
            }
            _ => panic!("--apply maps to Upgrade"),
        }

        assert!(
            Cli::try_parse_from(["eghil", "upgrade", "--apply", "--dry-run"]).is_ok(),
            "mutual exclusion is enforced at dispatch, with a clear message"
        );

        let cli = Cli::try_parse_from(["eghil", "fix"]).expect("bare fix parses");
        match cli.cmd {
            Cmd::Fix {
                plan,
                apply,
                to,
                deps_root,
                json,
                no_verify,
            } => {
                assert!(
                    !plan && !apply,
                    "bare fix is a preview; --plan writes the plan file, --apply applies"
                );
                assert!(to.is_none() && deps_root.is_none());
                assert!(!json && !no_verify);
            }
            _ => panic!("fix maps to Fix"),
        }

        let cli = Cli::try_parse_from([
            "eghil",
            "fix",
            "--apply",
            "--to",
            "0.2.0",
            "--deps-root",
            "vendor/eghil",
            "--no-verify",
        ])
        .expect("fix apply flags parse");
        match cli.cmd {
            Cmd::Fix {
                apply,
                to,
                deps_root,
                no_verify,
                ..
            } => {
                assert!(apply);
                assert_eq!(to.as_deref(), Some("0.2.0"));
                assert_eq!(deps_root.as_deref(), Some("vendor/eghil"));
                assert!(no_verify);
            }
            _ => panic!("fix --apply maps to Fix"),
        }

        let cli = Cli::try_parse_from([
            "eghil",
            "update",
            "--check",
            "--channel",
            "edge",
            "--manifest",
            "release.json",
        ])
        .expect("update flags parse");
        match cli.cmd {
            Cmd::Update {
                check,
                channel,
                manifest,
                json,
            } => {
                assert!(check);
                assert_eq!(channel, "edge");
                assert_eq!(manifest.as_deref(), Some("release.json"));
                assert!(!json);
            }
            _ => panic!("update maps to Update"),
        }

        let cli = Cli::try_parse_from(["eghil", "update"]).expect("bare update parses");
        match cli.cmd {
            Cmd::Update { check, channel, .. } => {
                assert!(!check, "the channel policy is printed without --check");
                assert_eq!(channel, "stable");
            }
            _ => panic!("update maps to Update"),
        }

        let cli = Cli::try_parse_from(["eghil", "doctor", "--capabilities", "--json"])
            .expect("capability inventory parses");
        match cli.cmd {
            Cmd::Doctor {
                capabilities,
                json,
                manifest,
            } => {
                assert!(capabilities);
                assert!(json);
                assert!(manifest.is_none(), "the diff is opt-in");
            }
            _ => panic!("--capabilities maps to Doctor"),
        }

        let cli = Cli::try_parse_from([
            "eghil",
            "doctor",
            "--capabilities",
            "--manifest",
            "/tmp/install-manifest.json",
        ])
        .expect("the capability diff parses");
        match cli.cmd {
            Cmd::Doctor { manifest, .. } => {
                assert_eq!(manifest.as_deref(), Some("/tmp/install-manifest.json"));
            }
            _ => panic!("--manifest still maps to Doctor"),
        }
        assert!(
            Cli::try_parse_from(["eghil", "doctor", "--manifest", "/tmp/m.json"]).is_err(),
            "--manifest needs --capabilities"
        );

        let cli =
            Cli::try_parse_from(["eghil", "compliance:audit"]).expect("compliance:audit parses");
        match cli.cmd {
            Cmd::ComplianceAudit { json } => assert!(!json, "json is opt-in"),
            _ => panic!("compliance:audit maps to ComplianceAudit"),
        }
    }

    #[test]
    fn dev_parses_the_supervisor_and_once_surfaces() {
        let cli = Cli::try_parse_from(["eghil", "dev"]).expect("bare dev parses");
        match cli.cmd {
            Cmd::Dev {
                once,
                paths,
                json,
                debounce,
                status_url,
                no_host,
            } => {
                assert!(!once, "bare dev watches the workspace");
                assert!(paths.is_empty());
                assert!(!json && !no_host);
                assert_eq!(debounce, 300);
                assert_eq!(status_url, "http://127.0.0.1:8180/__runtime/status");
            }
            _ => panic!("dev maps to Dev"),
        }

        let cli = Cli::try_parse_from([
            "eghil",
            "dev",
            "--once",
            "--paths",
            "config/dev.toml",
            "--paths",
            "runtime/eghil-demo/src/lib.rs",
            "--json",
        ])
        .expect("once flags parse");
        match cli.cmd {
            Cmd::Dev {
                once, paths, json, ..
            } => {
                assert!(once);
                assert_eq!(paths.len(), 2);
                assert_eq!(paths[0], "config/dev.toml");
                assert!(json);
            }
            _ => panic!("--once maps to Dev"),
        }
    }

    #[test]
    fn promote_and_rollback_parse_with_documented_flags() {
        let cli = Cli::try_parse_from(["eghil", "promote"]).expect("promote parses");
        match cli.cmd {
            Cmd::Promote { plan, dry_run } => {
                assert_eq!(
                    plan, None,
                    "plan defaults to storage/framework/promotion.json"
                );
                assert!(!dry_run, "--dry-run defaults to off");
            }
            _ => panic!("promote maps to Promote"),
        }

        let cli = Cli::try_parse_from(["eghil", "promote", "--plan", "release.json", "--dry-run"])
            .expect("explicit plan parses");
        match cli.cmd {
            Cmd::Promote { plan, dry_run } => {
                assert_eq!(plan.as_deref(), Some("release.json"));
                assert!(dry_run, "--dry-run is honored");
            }
            _ => panic!("--plan maps to Promote"),
        }

        let cli = Cli::try_parse_from(["eghil", "rollback"]).expect("rollback parses");
        match cli.cmd {
            Cmd::Rollback {
                checkpoint,
                dry_run,
            } => {
                assert_eq!(
                    checkpoint, None,
                    "checkpoint defaults to storage/framework/promotion.checkpoint.json"
                );
                assert!(!dry_run, "--dry-run defaults to off");
            }
            _ => panic!("rollback maps to Rollback"),
        }

        let cli =
            Cli::try_parse_from(["eghil", "rollback", "--checkpoint", "cp.json", "--dry-run"])
                .expect("explicit checkpoint parses");
        match cli.cmd {
            Cmd::Rollback {
                checkpoint,
                dry_run,
            } => {
                assert_eq!(checkpoint.as_deref(), Some("cp.json"));
                assert!(dry_run, "--dry-run is honored");
            }
            _ => panic!("--checkpoint maps to Rollback"),
        }
    }

    /// §7.2: the two artifacts on disk are the plan (`ReleaseArtifact`) and
    /// the checkpoint (`PromotionTarget`) — both round-trip byte-for-byte
    /// through the helpers `promote`/`rollback` actually call, so a promote
    /// written by one invocation is restorable by the next.
    #[test]
    fn promotion_plan_and_checkpoint_round_trip_on_disk() {
        let dir = std::env::temp_dir().join(format!("eghil-promotion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");

        let target = eghil_deployment::rollback::PromotionTarget {
            config_version: 7,
            db_version: Some(5),
            module_versions: std::collections::BTreeMap::from([(
                "echo".to_string(),
                "v2".to_string(),
            )]),
            job_schema_versions: std::collections::BTreeMap::from([(
                "mail.send".to_string(),
                3u32,
            )]),
        };
        let artifact = eghil_deployment::promote::ReleaseArtifact::new("1.4.0", target.clone());

        let plan_path = dir.join("promotion.json");
        let raw = serde_json::to_string_pretty(&artifact).expect("plan serializes");
        std::fs::write(&plan_path, raw).expect("plan written");
        let loaded = promotion::load_plan(&plan_path).expect("plan parses");
        assert_eq!(loaded, artifact, "the plan round-trips");

        let cp_path = dir.join("promotion.checkpoint.json");
        promotion::save_checkpoint(&cp_path, &target).expect("checkpoint written");
        let restored = promotion::load_checkpoint(&cp_path).expect("checkpoint parses");
        assert_eq!(restored, target, "the checkpoint round-trips");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// B-31 Phase F: `wire_promotion` builds on EITHER driver — the
    /// `pg_only_on_mysql` refusal at this seam is deleted (the last pg-only
    /// code path in the console). The pools are LAZY (syntactically valid
    /// URLs, never connected): wiring construction is I/O-free by design —
    /// config boot, the five adapters and the executor constructor only
    /// build — so both dispatch arms assert in every workspace gate with no
    /// database attached. The live prove-out (promote + rollback against
    /// MySQL 8.0.44) is the operator transcript recorded in the Phase F
    /// CHANGELOG entry.
    #[test]
    fn promotion_wiring_builds_on_both_drivers() {
        // sqlx's `connect_lazy` asks for a Tokio context (the pool holds a
        // lazy initialization task); a throwaway runtime supplies it. The
        // wiring build itself never awaits — no query ever runs.
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let _guard = rt.enter();

        let root = workspace_root().expect("workspace root resolves");

        let mysql = DbPool::MySql(
            adapters::database::mysql::MySqlPoolOptions::new()
                .connect_lazy("mysql://user:pass@127.0.0.1:3306/eghil")
                .expect("mysql url parses"),
        );
        let wiring = wire_promotion(&root, &mysql).expect("wiring builds on mysql");
        assert_eq!(wiring.pool.driver_name(), "mysql");

        let pg = DbPool::Postgres(
            sqlx::postgres::PgPoolOptions::new()
                .connect_lazy("postgres://user:pass@127.0.0.1:5432/eghil")
                .expect("postgres url parses"),
        );
        let wiring = wire_promotion(&root, &pg).expect("wiring builds on postgres");
        assert_eq!(wiring.pool.driver_name(), "postgres");
    }

    /// Wave 5 Phase 3: the advisory-lock key matches the program spec
    /// (docs/19: `pg_advisory_lock(7259)`) and the fail-closed deadline is
    /// actually bounded.
    #[test]
    fn migration_lock_key_matches_the_program_spec() {
        assert_eq!(adapters::database::postgres::MIGRATION_LOCK_KEY, 7259);
        assert!(
            !adapters::database::postgres::MIGRATION_LOCK_TIMEOUT.is_zero(),
            "acquisition deadline is bounded (fail-closed, never a hang)"
        );
    }

    /// Wave 5 Phase 4: the db commands parse under their documented names.
    #[test]
    fn db_commands_parse_with_documented_names() {
        assert!(
            matches!(
                Cli::try_parse_from(["eghil", "db:show"])
                    .expect("db:show parses")
                    .cmd,
                Cmd::DbShow
            ),
            "db:show maps to DbShow"
        );
        assert!(
            matches!(
                Cli::try_parse_from(["eghil", "db:schema:dump"])
                    .expect("db:schema:dump parses")
                    .cmd,
                Cmd::DbSchemaDump
            ),
            "db:schema:dump maps to DbSchemaDump"
        );
    }

    /// Wave 5 Phase 4: db:show renders driver, server, database and the
    /// table inventory with row counts (pure render, no database needed).
    #[test]
    fn db_show_renders_server_metadata_and_inventory() {
        let summary = DbSummary {
            driver: "postgres".into(),
            server: "PostgreSQL 16.4 on x86_64-pc-windows-msvc".into(),
            database: "eghil".into(),
            tables: vec![("appointments".into(), 42), ("patients".into(), 7)],
        };
        let out = render_db_show(&summary);
        assert!(out.contains("driver:   postgres"), "{out}");
        assert!(out.contains("PostgreSQL 16.4"), "{out}");
        assert!(out.contains("database: eghil"), "{out}");
        assert!(out.contains("tables:   2"), "{out}");
        assert!(out.contains("appointments"), "{out}");
        assert!(out.contains("42"), "row count rendered: {out}");
        assert!(out.contains("patients"), "{out}");
    }

    /// Wave 5 Phase 4: the schema snapshot is normalized — tables sorted by
    /// name, PK inline (including composite keys), NOT NULL/DEFAULT in a
    /// fixed column order, secondary indexes terminated — and carries the
    /// never-executed banner.
    #[test]
    fn schema_dump_renders_normalized_sorted_ddl() {
        let tables = vec![
            SchemaTable {
                name: "zebras".into(),
                columns: vec![
                    SchemaColumn {
                        name: "id".into(),
                        data_type: "uuid".into(),
                        not_null: true,
                        default_expr: None,
                    },
                    SchemaColumn {
                        name: "label".into(),
                        data_type: "text".into(),
                        not_null: false,
                        default_expr: Some("'anon'::text".into()),
                    },
                ],
                primary_key: vec!["id".into()],
                indexes: vec![
                    "CREATE UNIQUE INDEX zebras_label_idx ON public.zebras USING btree (label)"
                        .into(),
                ],
            },
            SchemaTable {
                name: "apples".into(),
                columns: vec![
                    SchemaColumn {
                        name: "id".into(),
                        data_type: "integer".into(),
                        not_null: true,
                        default_expr: None,
                    },
                    SchemaColumn {
                        name: "sku".into(),
                        data_type: "text".into(),
                        not_null: true,
                        default_expr: None,
                    },
                ],
                primary_key: vec!["id".into(), "sku".into()],
                indexes: vec![],
            },
        ];
        let out = render_schema_snapshot(&tables);
        // Banner: generated artifact, never executed by migrate.
        assert!(
            out.contains("eghil normalized schema snapshot")
                && out.contains("never executes this file"),
            "{out}"
        );
        // Tables sorted by name regardless of input order.
        let apples = out.find("CREATE TABLE \"apples\"").expect("apples present");
        let zebras = out.find("CREATE TABLE \"zebras\"").expect("zebras present");
        assert!(apples < zebras, "sorted output:\n{out}");
        // Column clauses: NOT NULL fixed before DEFAULT; nullable stays bare.
        assert!(out.contains("\"id\" uuid NOT NULL"), "{out}");
        assert!(out.contains("\"label\" text DEFAULT 'anon'::text"), "{out}");
        // Composite PK rendered inline at the table level.
        assert!(out.contains("PRIMARY KEY (\"id\", \"sku\")"), "{out}");
        // Secondary index emitted as a terminated statement after its table.
        assert!(
            out.contains(
                "CREATE UNIQUE INDEX zebras_label_idx ON public.zebras USING btree (label);"
            ),
            "{out}"
        );
    }

    /// Wave 5 Phase 4: an empty schema still produces a valid, honest
    /// snapshot (banner + marker) instead of a blank file.
    #[test]
    fn schema_dump_renders_an_empty_marker_for_an_empty_schema() {
        let out = render_schema_snapshot(&[]);
        assert!(out.contains("(no tables in schema public)"), "{out}");
        assert!(out.contains("never executes this file"), "{out}");
    }

    /// B-31 Phase E: the MySQL snapshot is the server's SHOW CREATE TABLE
    /// output — statements sorted by name regardless of input order,
    /// verbatim column bytes, `;`-terminated with a blank line after each
    /// table, the data-dependent AUTO_INCREMENT counter stripped, and
    /// banner + dialect provenance recorded.
    #[test]
    fn mysql_schema_dump_renders_normalized_sorted_ddl() {
        let tables = vec![
            MySqlSchemaTable {
                name: "zebras".into(),
                create_sql: "CREATE TABLE `zebras` (\n  `id` bigint NOT NULL,\n  `label` varchar(191) DEFAULT NULL\n) ENGINE=InnoDB AUTO_INCREMENT=42 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci".into(),
            },
            MySqlSchemaTable {
                name: "apples".into(),
                create_sql: "CREATE TABLE `apples` (\n  `id` binary(16) NOT NULL,\n  `sku` varchar(64) NOT NULL,\n  PRIMARY KEY (`id`,`sku`)\n) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci".into(),
            },
        ];
        let out = render_mysql_schema_snapshot("eghil", &tables);
        // Banner + dialect provenance (this snapshot is MySQL DDL).
        assert!(
            out.contains("eghil normalized schema snapshot")
                && out.contains("never executes this file"),
            "{out}"
        );
        assert!(
            out.contains("mysql dialect: SHOW CREATE TABLE per table"),
            "{out}"
        );
        // Tables sorted by name regardless of input order.
        let apples = out.find("CREATE TABLE `apples`").expect("apples present");
        let zebras = out.find("CREATE TABLE `zebras`").expect("zebras present");
        assert!(apples < zebras, "sorted output:\n{out}");
        // The last table's block is byte-exact: server columns verbatim,
        // AUTO_INCREMENT counter stripped, `;`-terminated + blank line.
        let tail = &out[zebras..];
        assert_eq!(
            tail,
            "CREATE TABLE `zebras` (\n  `id` bigint NOT NULL,\n  `label` varchar(191) DEFAULT NULL\n) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\n\n"
        );
        // The counter value is gone; the dialect line still names the rule.
        assert!(
            !out.contains("AUTO_INCREMENT=42"),
            "counter stripped:\n{out}"
        );
    }

    /// B-31 Phase E: an empty database still produces a valid, honest
    /// snapshot (banner + marker naming the database) — the MySQL twin of
    /// the empty-schema marker.
    #[test]
    fn mysql_schema_dump_renders_an_empty_marker_for_an_empty_database() {
        let out = render_mysql_schema_snapshot("eghil", &[]);
        assert!(out.contains("(no tables in database `eghil`)"), "{out}");
        assert!(out.contains("never executes this file"), "{out}");
    }

    /// B-31 Phase E: the AUTO_INCREMENT stripper removes only the digit
    /// counter it knows; any other continuation after `=` passes through
    /// byte-for-byte (never guess at unrecognized DDL).
    #[test]
    fn mysql_schema_dump_strips_only_the_auto_increment_counter() {
        assert_eq!(
            strip_auto_increment(") ENGINE=InnoDB AUTO_INCREMENT=12 DEFAULT CHARSET=utf8mb4"),
            ") ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        );
        let unknown = ") ENGINE=InnoDB AUTO_INCREMENT=DEFAULT)";
        assert_eq!(strip_auto_increment(unknown), unknown);
    }

    /// B-31 Phase E: column COLLATE/CHARACTER SET clauses that merely
    /// repeat the statement's own table options are stripped (the inherited
    /// form the server renders back byte-identically); a collation
    /// differing from the table's and the options line stay verbatim.
    #[test]
    fn mysql_schema_dump_strips_table_redundant_column_collation() {
        let tables = vec![MySqlSchemaTable {
            name: "_sqlx_migrations".into(),
            create_sql: "CREATE TABLE `_sqlx_migrations` (\n  `version` bigint NOT NULL,\n  `description` text COLLATE utf8mb4_unicode_ci NOT NULL,\n  `applied` varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,\n  `other` varchar(64) COLLATE utf8mb4_0900_ai_ci NOT NULL,\n  `kind2` varchar(32) COLLATE utf8mb4_unicode_ci2 NOT NULL,\n  PRIMARY KEY (`version`)\n) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci"
                .into(),
        }];
        let out = render_mysql_schema_snapshot("eghil", &tables);
        // Redundant (== table's) COLLATE removed, with its CHARACTER SET when present.
        assert!(out.contains("`description` text NOT NULL,"), "{out}");
        assert!(out.contains("`applied` varchar(255) NOT NULL,"), "{out}");
        // Collations differing from the table's — including a longer name the
        // table's collation is only a prefix of — stay verbatim.
        assert!(
            out.contains("`other` varchar(64) COLLATE utf8mb4_0900_ai_ci NOT NULL,"),
            "{out}"
        );
        assert!(
            out.contains("`kind2` varchar(32) COLLATE utf8mb4_unicode_ci2 NOT NULL,"),
            "{out}"
        );
        // Non-column lines (options, PK) stay verbatim.
        assert!(
            out.contains(") ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;\n"),
            "{out}"
        );
        assert!(out.contains("PRIMARY KEY (`version`)"), "{out}");
    }

    /// Wave 5 Phase 5: queue:monitor renders every depth counter plus the
    /// oldest pending age in compact form (pure render, no store needed).
    #[test]
    fn queue_monitor_renders_depth_and_oldest_age() {
        let now = time::OffsetDateTime::now_utc();
        let snap = eghil_jobs::QueueSnapshot {
            pending: 12,
            running: 2,
            dead: 1,
            succeeded: 55,
            oldest_pending: Some(now - time::Duration::seconds(200)),
        };
        let out = render_queue_monitor(&snap, now);
        assert!(out.contains("queue depth:"), "{out}");
        assert!(out.contains("pending:   12"), "{out}");
        assert!(out.contains("(oldest 3m20s)"), "age: {out}");
        assert!(out.contains("running:   2"), "{out}");
        assert!(out.contains("dead:      1"), "{out}");
        assert!(out.contains("succeeded: 55"), "{out}");

        // No pending jobs -> no age clause; ages compose h/m/s compactly.
        let empty = eghil_jobs::QueueSnapshot {
            oldest_pending: None,
            ..snap
        };
        let out = render_queue_monitor(&empty, now);
        assert!(!out.contains("oldest"), "{out}");
        assert_eq!(format_age(time::Duration::seconds(45)), "45s");
        assert_eq!(
            format_age(time::Duration::minutes(3) + time::Duration::seconds(20)),
            "3m20s"
        );
        assert_eq!(
            format_age(time::Duration::hours(2) + time::Duration::minutes(5)),
            "2h5m"
        );
    }

    /// Wave 5 Phase 5: the queue admin commands parse under their documented
    /// names with the documented cutoff defaults (72h batches / 168h failed).
    #[test]
    fn queue_admin_commands_parse_with_documented_defaults() {
        let cli = Cli::try_parse_from(["eghil", "queue:prune-failed"]).expect("parses");
        match cli.cmd {
            Cmd::QueuePruneFailed { hours } => assert_eq!(hours, 168, "default 168h"),
            _ => panic!("queue:prune-failed maps to QueuePruneFailed"),
        }
        let cli =
            Cli::try_parse_from(["eghil", "queue:prune-failed", "--hours", "24"]).expect("parses");
        match cli.cmd {
            Cmd::QueuePruneFailed { hours } => assert_eq!(hours, 24),
            _ => panic!("--hours maps to QueuePruneFailed"),
        }
        let cli = Cli::try_parse_from(["eghil", "queue:prune-batches"]).expect("parses");
        match cli.cmd {
            Cmd::QueuePruneBatches { hours } => assert_eq!(hours, 72, "default 72h"),
            _ => panic!("queue:prune-batches maps to QueuePruneBatches"),
        }
        let cli = Cli::try_parse_from(["eghil", "queue:forget", "abc"]).expect("parses");
        match cli.cmd {
            Cmd::QueueForget { id } => assert_eq!(id, "abc"),
            _ => panic!("queue:forget maps to QueueForget"),
        }
        let cli = Cli::try_parse_from(["eghil", "queue:retry-batch", "b-1"]).expect("parses");
        match cli.cmd {
            Cmd::QueueRetryBatch { id } => assert_eq!(id, "b-1"),
            _ => panic!("queue:retry-batch maps to QueueRetryBatch"),
        }
        // The flag-less commands parse under their documented names.
        let cli = Cli::try_parse_from(["eghil", "queue:clear"]).expect("parses");
        assert!(matches!(cli.cmd, Cmd::QueueClear), "queue:clear");
        let cli = Cli::try_parse_from(["eghil", "queue:flush"]).expect("parses");
        assert!(matches!(cli.cmd, Cmd::QueueFlush), "queue:flush");
        let cli = Cli::try_parse_from(["eghil", "queue:monitor"]).expect("parses");
        assert!(matches!(cli.cmd, Cmd::QueueMonitor), "queue:monitor");
        let cli = Cli::try_parse_from(["eghil", "queue:restart"]).expect("parses");
        assert!(matches!(cli.cmd, Cmd::QueueRestart), "queue:restart");
        let cli = Cli::try_parse_from(["eghil", "queue:listen"]).expect("parses");
        assert!(matches!(cli.cmd, Cmd::QueueListen), "queue:listen");
    }

    /// Wave 6 P9: the batch commands validate BEFORE touching a database —
    /// a malformed id and a non-positive cutoff refuse with actionable
    /// errors whether or not DATABASE_URL is set (the id parse runs first).
    #[tokio::test]
    async fn batch_commands_validate_before_connecting() {
        let err = queue_retry_batch("not-a-uuid")
            .await
            .expect_err("malformed batch id refuses");
        assert!(err.to_string().contains("invalid batch id"), "{err}");

        let err = queue_prune_batches(0)
            .await
            .expect_err("zero cutoff refuses");
        assert!(err.to_string().contains("--hours"), "{err}");
    }

    /// Unique temp root per test (Windows-safe: no forward-slash asserts).
    fn fresh_temp(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("temp root");
        dir
    }

    /// P0 finding F3 acceptance gate (fixed by the shared discovery in
    /// `eghil-registry`): an indexed module the layout walk already read is
    /// ONE declaration, and the graph gate that `eghil graph` / `route:cache`
    /// runs accepts it. This console used to keep its own copy of the
    /// discovery loop, which is how it missed 26a653a's byte-identical
    /// collapse and refused `graph` / `check` / `route:cache` / `optimize` on
    /// the shipped workspace. The drift half below pins the other direction: a
    /// name the index resolves to different content is a real second
    /// declaration, so deduplication can never hide drift.
    #[test]
    fn discovery_does_not_declare_an_indexed_module_twice() {
        let root = fresh_temp("pkg-dup-discovery");
        let app = root.join("applications").join("alpha");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            app.join("module.toml"),
            "[module]\nname = \"alpha\"\nversion = \"0.1.0\"\napi = 1\n",
        )
        .unwrap();
        // The normal `eghil pkg:add applications/alpha` shape: the index
        // points at the file the layout walk just read.
        std::fs::write(
            root.join("packages.toml"),
            "[[package]]\nname = \"alpha\"\nversion = \"0.1.0\"\npath = \"applications/alpha\"\n",
        )
        .unwrap();

        let manifests = discover_manifests(&root).expect("discovers");
        let names: Vec<&str> = manifests.iter().map(|m| m.name()).collect();
        assert_eq!(
            names,
            vec!["alpha"],
            "one file read twice is one declaration: {names:?}"
        );

        // The acceptance gate `eghil graph` / `route:cache` runs: a clean graph.
        eghil_registry::PlatformGraph::compile(manifests).expect("one declaration compiles");

        // Dedupe must not become a way to hide drift: an index that resolves
        // the same NAME to different content is a real second declaration and
        // must still reach the gate.
        let drifted = root.join("packages").join("alpha");
        std::fs::create_dir_all(&drifted).unwrap();
        std::fs::write(
            drifted.join("module.toml"),
            "[module]\nname = \"alpha\"\nversion = \"9.9.9\"\napi = 1\n",
        )
        .unwrap();
        std::fs::write(
            root.join("packages.toml"),
            "[[package]]\nname = \"alpha\"\nversion = \"9.9.9\"\npath = \"packages/alpha\"\n",
        )
        .unwrap();
        let drifted_manifests = discover_manifests(&root).expect("discovers drifted");
        assert_eq!(
            drifted_manifests
                .iter()
                .filter(|m| m.name() == "alpha")
                .count(),
            2,
            "the same name from different content survives as two declarations"
        );
        let violations = eghil_registry::PlatformGraph::compile(drifted_manifests)
            .expect_err("the gate reports the drift");
        assert!(
            format!("{violations:?}").contains("GRAPH-DUP-MODULE"),
            "{violations:?}"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 8 B-24: pkg:add validates the package's module.toml (the
    /// package v1 contract) and appends a root-relative entry; duplicates
    /// are refused by name; pkg:list reports ABI compatibility fail-closed
    /// (any unusable entry exits non-zero).
    #[test]
    fn wave8_pkg_add_and_list_validate_the_index() {
        let root = fresh_temp("pkg");

        // No manifest -> refused (a package v1 ships a manifest).
        std::fs::create_dir_all(root.join("vendor").join("nope")).unwrap();
        let err = pkg_add_at(&root, "vendor/nope").expect_err("manifest required");
        assert!(err.to_string().contains("module.toml"), "{err}");

        // Malformed manifest -> refused with the file in the message.
        let broken = root.join("vendor").join("broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("module.toml"), "[module\nname = ").unwrap();
        let err = pkg_add_at(&root, "vendor/broken").expect_err("parse fails");
        assert!(err.to_string().contains("module.toml"), "{err}");

        // Valid package -> appended, version taken from the manifest, and
        // the stored path resolves back to the package directory.
        let pkg = root.join("vendor").join("billing");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(
            pkg.join("module.toml"),
            "[module]\nname = \"billing\"\nversion = \"0.3.0\"\napi = 1\n",
        )
        .unwrap();
        pkg_add_at(&root, "vendor/billing").expect("adds");
        let index = eghil_registry::PackageIndex::load(&root).expect("index written");
        assert_eq!(index.package.len(), 1);
        assert_eq!(index.package[0].name, "billing");
        assert_eq!(index.package[0].version, "0.3.0");
        assert_eq!(
            eghil_registry::PackageIndex::entry_dir(&root, &index.package[0])
                .expect("stored path resolves"),
            pkg,
            "stored path resolves back to the package directory"
        );

        // Duplicate name (a second directory declaring the same package)
        // -> refused.
        let twin = root.join("vendor").join("twin");
        std::fs::create_dir_all(&twin).unwrap();
        std::fs::write(
            twin.join("module.toml"),
            "[module]\nname = \"billing\"\nversion = \"0.3.1\"\napi = 1\n",
        )
        .unwrap();
        let err = pkg_add_at(&root, "vendor/twin").expect_err("duplicate name");
        assert!(err.to_string().contains("already indexed"), "{err}");

        // Compatible index -> graph-ready (SUCCESS).
        assert_eq!(pkg_list_at(&root).unwrap(), ExitCode::SUCCESS);

        // ABI mismatch (manifest api 2 vs host MODULE_ABI 1) -> NOT
        // graph-ready (FAILURE) while the entry still lists.
        std::fs::write(
            pkg.join("module.toml"),
            "[module]\nname = \"billing\"\nversion = \"0.3.0\"\napi = 2\n",
        )
        .unwrap();
        assert_eq!(pkg_list_at(&root).unwrap(), ExitCode::FAILURE);

        // Missing manifest -> invalid entry, still fail-closed.
        std::fs::remove_file(pkg.join("module.toml")).unwrap();
        assert_eq!(pkg_list_at(&root).unwrap(), ExitCode::FAILURE);

        // Empty index lists cleanly.
        let empty = fresh_temp("pkg-empty");
        assert_eq!(pkg_list_at(&empty).unwrap(), ExitCode::SUCCESS);

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&empty).ok();
    }

    /// Wave 22 (EXT-005, ADR 0034): `pkg:add` refuses a package whose
    /// attestation diverges from its manifest — declared without a trust
    /// root, missing where one requires it, or attesting a capability set
    /// the reviewed manifest never declared — and indexes the attested one.
    #[test]
    fn wave22_pkg_add_refuses_a_divergent_attestation() {
        use eghil_integrity::signature::{
            signature_path, ModuleAttestation, SigningKey, TRUST_ROOT_FILE,
        };

        let root = fresh_temp("pkg-attest");
        let pkg = root.join("vendor").join("billing");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(
            pkg.join("module.toml"),
            "[module]\nname = \"billing\"\nversion = \"0.3.0\"\napi = 1\n\n\
             [capabilities.invoice]\nprofile = \"READ\"\n",
        )
        .unwrap();

        // Declared attestation, no trust root -> unverifiable, refused.
        let attestation = pkg.join(eghil_registry::PACKAGE_ATTESTATION_FILE);
        std::fs::write(&attestation, "{}").unwrap();
        let err = pkg_add_at(&root, "vendor/billing").expect_err("unverifiable attestation");
        assert!(
            err.to_string().contains("KSN_ATTESTATION_NO_TRUST_ROOT"),
            "{err}"
        );

        // With a trust root, an unattested package is refused.
        let key = SigningKey::from_seed(&[7u8; 32]).unwrap();
        std::fs::create_dir_all(root.join("trust")).unwrap();
        std::fs::write(
            root.join(TRUST_ROOT_FILE),
            format!(
                "[[key]]\nid = \"release-test\"\npublic_key = \"{}\"\n",
                key.public_key_hex()
            ),
        )
        .unwrap();
        std::fs::remove_file(&attestation).unwrap();
        let err = pkg_add_at(&root, "vendor/billing").expect_err("missing attestation");
        assert!(err.to_string().contains("KSN_ATTESTATION_MISSING"), "{err}");

        // A signed statement binding the manifest's digest and capability
        // set is accepted.
        let attested_file = |dir: &Path, name: &str, version: &str, capabilities: &[String]| {
            let manifest = dir.join("module.toml");
            let digest = eghil_integrity::signature::sha256_hex(&std::fs::read(&manifest).unwrap());
            let statement =
                ModuleAttestation::new("module.toml", &digest, name, version, capabilities, None);
            let statement_path = dir.join(eghil_registry::PACKAGE_ATTESTATION_FILE);
            std::fs::write(&statement_path, statement.to_json_pretty()).unwrap();
            let envelope = key.sign("release-test", statement.to_json_pretty().as_bytes());
            std::fs::write(signature_path(&statement_path), envelope.to_json_pretty()).unwrap();
            statement_path
        };
        attested_file(&pkg, "billing", "0.3.0", &["invoice".to_string()]);
        pkg_add_at(&root, "vendor/billing").expect("the attested package indexes");
        assert_eq!(
            eghil_registry::PackageIndex::load(&root)
                .unwrap()
                .package
                .len(),
            1
        );

        // A package whose attestation claims a capability the reviewed
        // manifest never declared is refused before indexing.
        let ledger = root.join("vendor").join("ledger");
        std::fs::create_dir_all(&ledger).unwrap();
        std::fs::write(
            ledger.join("module.toml"),
            "[module]\nname = \"ledger\"\nversion = \"1.0.0\"\napi = 1\n\n\
             [capabilities.invoice]\nprofile = \"READ\"\n",
        )
        .unwrap();
        let divergent = attested_file(
            &ledger,
            "ledger",
            "1.0.0",
            &["invoice".to_string(), "refund".to_string()],
        );
        assert!(divergent.is_file());
        let err = pkg_add_at(&root, "vendor/ledger").expect_err("divergent capabilities");
        assert!(
            err.to_string()
                .contains("KSN_ATTESTATION_CAPABILITY_MISMATCH"),
            "{err}"
        );
        assert_eq!(
            eghil_registry::PackageIndex::load(&root)
                .unwrap()
                .package
                .len(),
            1,
            "the divergent package is not indexed"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 8 sample package fixture (docs/19 "tested against a sample
    /// package"): billing ships a stamped migration, a [config] table, a
    /// nested asset and a view - the four publish surfaces.
    fn seed_publish_package(root: &Path) -> PathBuf {
        let pkg = root.join("packages").join("billing");
        std::fs::create_dir_all(pkg.join("database").join("migrations")).unwrap();
        std::fs::create_dir_all(pkg.join("public").join("img")).unwrap();
        std::fs::create_dir_all(pkg.join("views")).unwrap();
        std::fs::write(
            pkg.join("module.toml"),
            "[module]\nname = \"billing\"\nversion = \"0.3.0\"\napi = 1\n\n\
             [config.limits]\ndefault_monthly_operations = 11\n",
        )
        .unwrap();
        std::fs::write(
            pkg.join("database")
                .join("migrations")
                .join("20260901000001_create_invoices.sql"),
            "-- create invoices\n",
        )
        .unwrap();
        std::fs::write(pkg.join("public").join("img").join("logo.svg"), "<svg/>\n").unwrap();
        std::fs::write(pkg.join("views").join("welcome.html"), "pkg says hi").unwrap();
        pkg_add_at(root, "packages/billing").expect("indexes the sample package");
        pkg
    }

    /// Wave 8 B-25: publish materializes the sample package's migration
    /// (version prefix kept, package name namespacing the description),
    /// config copy and assets; views register (no copy); a second run is a
    /// byte-identical no-op; both commands parse with --force.
    #[test]
    fn wave8_publish_materializes_a_sample_package_and_is_idempotent() {
        let root = fresh_temp("publish");
        seed_publish_package(&root);

        let outcome = publish_at(&root, "billing", false, PublishScope::All).expect("publishes");
        assert!(
            root.join("database/migrations/20260901000001_billing_create_invoices.sql")
                .is_file(),
            "migration lands name-prefixed after the sqlx integer version"
        );
        let cfg = root.join("config").join("packages").join("billing.toml");
        assert!(cfg.is_file(), "config materializes");
        let cfg_raw = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            cfg_raw.contains("default_monthly_operations = 11"),
            "{cfg_raw}"
        );
        assert!(
            root.join("public/vendor/billing/img/logo.svg").is_file(),
            "assets land under public/vendor/<name>/"
        );
        assert_eq!(
            outcome.view_namespaces,
            vec!["billing".to_string()],
            "views are reported, never copied"
        );
        assert!(
            !root.join("views").exists(),
            "no views directory is written"
        );
        assert!(outcome.conflicts.is_empty());
        let written = outcome.written.len();
        assert_eq!(written, 3, "migration + config + asset: {outcome:?}");
        assert_eq!(outcome.exit_code(), ExitCode::SUCCESS);

        // Second run: every target byte-identical (idempotent no-op).
        let again = publish_at(&root, "billing", false, PublishScope::All).expect("republishes");
        assert!(again.written.is_empty());
        assert_eq!(again.unchanged, written);
        assert!(again.conflicts.is_empty());
        assert_eq!(again.exit_code(), ExitCode::SUCCESS);

        // CLI surface: both names parse; --force defaults off.
        let cli = Cli::try_parse_from(["eghil", "publish", "billing", "--force"]).expect("parses");
        match cli.cmd {
            Cmd::Publish { ref package, force } => {
                assert_eq!(package, "billing");
                assert!(force, "--force sets it");
            }
            _ => panic!("publish maps to Publish"),
        }
        let cli = Cli::try_parse_from(["eghil", "publish", "billing"]).expect("parses");
        match cli.cmd {
            Cmd::Publish { force, .. } => assert!(!force, "force defaults off"),
            _ => panic!("publish maps to Publish"),
        }
        let cli = Cli::try_parse_from(["eghil", "config:publish", "billing"]).expect("parses");
        match cli.cmd {
            Cmd::ConfigPublish { ref package, force } => {
                assert_eq!(package, "billing");
                assert!(!force, "force defaults off");
            }
            _ => panic!("config:publish maps to ConfigPublish"),
        }

        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 8 B-25: an edited target is a reported conflict (skipped,
    /// FAILURE) until --force overwrites it; unindexed names, drifted
    /// entries, malformed migration sources and colliding versions all
    /// refuse fail-closed.
    #[test]
    fn wave8_publish_conflicts_force_and_refusals() {
        let root = fresh_temp("publish-conflict");
        let pkg = seed_publish_package(&root);
        publish_at(&root, "billing", false, PublishScope::All).expect("publishes");

        // Drift one published artifact -> conflict, skipped, FAILURE.
        let mig = root.join("database/migrations/20260901000001_billing_create_invoices.sql");
        std::fs::write(&mig, "-- edited by the operator\n").unwrap();
        let outcome = publish_at(&root, "billing", false, PublishScope::All).expect("runs");
        assert_eq!(outcome.conflicts.len(), 1, "{outcome:?}");
        assert_eq!(outcome.unchanged, 2, "config + asset untouched");
        assert_eq!(outcome.exit_code(), ExitCode::FAILURE);
        assert_eq!(
            std::fs::read_to_string(&mig).unwrap(),
            "-- edited by the operator\n",
            "a conflict never overwrites"
        );

        // --force overwrites and clears the conflict.
        let outcome = publish_at(&root, "billing", true, PublishScope::All).expect("runs");
        assert!(outcome.conflicts.is_empty());
        assert_eq!(outcome.exit_code(), ExitCode::SUCCESS);
        assert_ne!(
            std::fs::read_to_string(&mig).unwrap(),
            "-- edited by the operator\n"
        );

        // Unindexed package -> refused with a pointer at the index.
        let err = publish_at(&root, "ghost", false, PublishScope::All).expect_err("refuses");
        assert!(err.to_string().contains("not indexed"), "{err}");

        // Migration source without an integer version prefix -> refused.
        std::fs::write(pkg.join("database/migrations/create_extra.sql"), "-- x\n").unwrap();
        let err = publish_at(&root, "billing", false, PublishScope::All).expect_err("refuses");
        assert!(err.to_string().contains("integer version prefix"), "{err}");
        std::fs::remove_file(pkg.join("database/migrations/create_extra.sql")).unwrap();

        // A file already owns that version -> refused (sqlx keys applied
        // migrations by version, so a duplicate would break eghil migrate).
        let platform = root.join("database/migrations/20260901000001_platform.sql");
        std::fs::write(&platform, "-- platform\n").unwrap();
        let err = publish_at(&root, "billing", false, PublishScope::All).expect_err("refuses");
        assert!(err.to_string().contains("collides"), "{err}");
        std::fs::remove_file(&platform).unwrap();

        // Index entry drifted from its manifest name -> refused.
        std::fs::write(
            root.join("packages.toml"),
            "[[package]]\nname = \"billings\"\nversion = \"0.3.0\"\npath = \"packages/billing\"\n",
        )
        .unwrap();
        let err = publish_at(&root, "billings", false, PublishScope::All).expect_err("refuses");
        assert!(err.to_string().contains("drifted"), "{err}");

        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 8 B-25: config:publish materializes ONLY the editable config
    /// copy - no migrations, no assets, no view report - through the same
    /// idempotence / conflict / --force cycle; a package without [config]
    /// refuses.
    #[test]
    fn wave8_config_publish_materializes_config_only() {
        let root = fresh_temp("config-publish");
        seed_publish_package(&root);

        let outcome =
            publish_at(&root, "billing", false, PublishScope::ConfigOnly).expect("publishes");
        assert_eq!(outcome.written.len(), 1, "{outcome:?}");
        assert!(root.join("config/packages/billing.toml").is_file());
        assert!(!root.join("database").exists(), "no migrations published");
        assert!(!root.join("public/vendor").exists(), "no assets published");
        assert!(outcome.view_namespaces.is_empty(), "no view report");
        assert_eq!(outcome.exit_code(), ExitCode::SUCCESS);

        // Idempotent no-op.
        let again = publish_at(&root, "billing", false, PublishScope::ConfigOnly).expect("reruns");
        assert!(again.written.is_empty());
        assert_eq!(again.unchanged, 1);

        // Conflict + --force on the published copy.
        let cfg = root.join("config/packages/billing.toml");
        std::fs::write(&cfg, "[limits]\ndefault_monthly_operations = 99\n").unwrap();
        let outcome = publish_at(&root, "billing", false, PublishScope::ConfigOnly).expect("runs");
        assert_eq!(outcome.conflicts.len(), 1, "{outcome:?}");
        assert_eq!(outcome.exit_code(), ExitCode::FAILURE);
        assert!(
            std::fs::read_to_string(&cfg).unwrap().contains("99"),
            "conflict never overwrites"
        );
        let outcome = publish_at(&root, "billing", true, PublishScope::ConfigOnly).expect("runs");
        assert!(outcome.conflicts.is_empty());
        assert!(std::fs::read_to_string(&cfg)
            .unwrap()
            .contains("default_monthly_operations = 11"));

        // A package without [config] refuses config-only publish.
        let tax = root.join("packages").join("tax");
        std::fs::create_dir_all(&tax).unwrap();
        std::fs::write(
            tax.join("module.toml"),
            "[module]\nname = \"tax\"\nversion = \"0.1.0\"\napi = 1\n",
        )
        .unwrap();
        pkg_add_at(&root, "packages/tax").expect("indexes");
        let err = publish_at(&root, "tax", false, PublishScope::ConfigOnly).expect_err("refuses");
        assert!(err.to_string().contains("[config]"), "{err}");

        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 5 Phase 6: storage:link points public/storage at the local disk
    /// root (storage/local - the host's StorageProvider), whatever the OS
    /// path separator.
    #[test]
    fn storage_link_paths_point_at_the_local_disk_root() {
        let root = fresh_temp("link-paths");
        let (link, target) = storage_link_paths(&root);
        assert_eq!(link, root.join("public").join("storage"));
        assert_eq!(target, root.join("storage").join("local"));
        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 5 Phase 6: refuses to overwrite without --force; --force replaces
    /// an existing file with the link (skips the symlink assertion where the
    /// environment cannot create symlinks — no Developer Mode on Windows).
    #[test]
    fn storage_link_refuses_to_overwrite_without_force() {
        let root = fresh_temp("link-refuse");
        let (link, target) = storage_link_paths(&root);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::write(&link, b"occupied").unwrap();

        let err = storage_link_at(&root, false).expect_err("refuses without --force");
        assert!(err.to_string().contains("--force"), "{err}");
        assert_eq!(std::fs::read(&link).unwrap(), b"occupied", "untouched");

        match storage_link_at(&root, true) {
            Ok(()) => {
                let meta = std::fs::symlink_metadata(&link).expect("link exists");
                assert!(
                    meta.file_type().is_symlink(),
                    "--force replaces with a link"
                );
                assert_eq!(std::fs::read_link(&link).unwrap(), target);
            }
            Err(e) => eprintln!("skipping symlink assertion: {e}"),
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// F-7: seeders write real rows, so they run only in dev/test. Staging
    /// and production are refused (the atlas requires seeders to be explicitly
    /// gated for production).
    #[test]
    fn seed_refuses_outside_dev_test() {
        assert!(
            refuse_seed_outside_dev_test(Environment::Dev).is_ok(),
            "dev may seed"
        );
        assert!(
            refuse_seed_outside_dev_test(Environment::Test).is_ok(),
            "test may seed"
        );
        let staging =
            refuse_seed_outside_dev_test(Environment::Staging).expect_err("staging refuses");
        assert!(
            staging.to_string().contains("outside dev/test"),
            "{staging}"
        );
        let prod = refuse_seed_outside_dev_test(Environment::Prod).expect_err("production refuses");
        assert!(prod.to_string().contains("outside dev/test"), "{prod}");
    }

    /// Wave 5 Phase 6: a real directory at the link path is refused even
    /// with --force (data-loss guard) and survives the attempt.
    #[test]
    fn storage_link_never_deletes_a_real_directory() {
        let root = fresh_temp("link-dir");
        let (link, _) = storage_link_paths(&root);
        std::fs::create_dir_all(&link).unwrap();
        std::fs::write(link.join("keep.txt"), b"precious").unwrap();

        let err = storage_link_at(&root, true).expect_err("real dir refused even with --force");
        assert!(err.to_string().contains("real directory"), "{err}");
        assert!(link.is_dir(), "directory untouched");
        assert!(link.join("keep.txt").exists(), "contents untouched");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 5 Phase 6: creates public/storage -> storage/local when missing
    /// (creates the target too); skips where symlinks are not permitted.
    #[test]
    fn storage_link_creates_a_missing_link() {
        let root = fresh_temp("link-create");
        let (link, target) = storage_link_paths(&root);
        match storage_link_at(&root, false) {
            Ok(()) => {
                let meta = std::fs::symlink_metadata(&link).expect("link exists");
                assert!(meta.file_type().is_symlink(), "created as a symlink");
                assert_eq!(std::fs::read_link(&link).unwrap(), target);
                assert!(target.is_dir(), "target disk root created");
            }
            Err(e) => eprintln!("skipping: this environment cannot create symlinks: {e}"),
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 5 Phase 6: the test wrapper's line parser counts harness results
    /// (plain, doc-test and FAILED shapes) and ignores unrelated lines.
    #[test]
    fn test_result_lines_parse_pass_and_fail() {
        let (ok, passed, failed) = parse_test_result(
            "test result: ok. 1038 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 123.45s",
        )
        .expect("ok line parses");
        assert!((ok, passed, failed) == (true, 1038, 0));

        let (ok, passed, failed) = parse_test_result(
            "test result: FAILED. 12 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
        )
        .expect("failed line parses");
        assert!((ok, passed, failed) == (false, 12, 1));

        let (ok, passed, failed) =
            parse_test_result("test result: ok. 3 passed; 0 failed; 0 ignored; ...").expect("doc");
        assert!((ok, passed, failed) == (true, 3, 0));

        assert!(parse_test_result("running 42 tests").is_none(), "unrelated");
        assert!(parse_test_result("").is_none(), "empty");
    }

    /// Wave 5 Phase 6: the DATABASE_URL fallback reads <root>/.env (the env
    /// branch is skipped when the variable is already set).
    #[test]
    fn database_url_falls_back_to_dotenv() {
        if std::env::var_os("DATABASE_URL").is_some() {
            eprintln!("skipping: DATABASE_URL already set in the environment");
            return;
        }
        let root = fresh_temp("dburl");
        assert!(!has_database_url(&root), "no env, no .env -> missing");
        std::fs::write(root.join(".env"), "# comment\nOTHER=x\n").unwrap();
        assert!(!has_database_url(&root), "no DATABASE_URL line -> missing");
        std::fs::write(
            root.join(".env"),
            "OTHER=x\nDATABASE_URL=postgres://user:pw@localhost/eghil\n",
        )
        .unwrap();
        assert!(has_database_url(&root), "plain value");
        std::fs::write(root.join(".env"), "DATABASE_URL=\"\"\n").unwrap();
        assert!(!has_database_url(&root), "empty value is not a URL");
        std::fs::write(root.join(".env"), "DATABASE_URL='postgres://x/y'\n").unwrap();
        assert!(has_database_url(&root), "quoted value");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 5 Phase 6: storage:link and test parse under their documented
    /// names with the --force / --pg flags (both default off).
    #[test]
    fn storage_link_and_test_commands_parse() {
        let cli = Cli::try_parse_from(["eghil", "storage:link"]).expect("parses");
        match cli.cmd {
            Cmd::StorageLink { force } => assert!(!force, "force defaults off"),
            _ => panic!("storage:link maps to StorageLink"),
        }
        let cli = Cli::try_parse_from(["eghil", "storage:link", "--force"]).expect("parses");
        match cli.cmd {
            Cmd::StorageLink { force } => assert!(force, "--force sets it"),
            _ => panic!("--force maps to StorageLink"),
        }
        let cli = Cli::try_parse_from(["eghil", "test"]).expect("parses");
        match cli.cmd {
            Cmd::Test { pg } => assert!(!pg, "pg defaults off"),
            _ => panic!("test maps to Test"),
        }
        let cli = Cli::try_parse_from(["eghil", "test", "--pg"]).expect("parses");
        match cli.cmd {
            Cmd::Test { pg } => assert!(pg, "--pg sets it"),
            _ => panic!("--pg maps to Test"),
        }
    }

    /// Wave 5 Phase 7: `eghil call` parses under its documented syntax — name,
    /// optional JSON payload and the --principal/--tenant flags.
    #[test]
    fn call_command_parses_with_documented_flags() {
        let cli = Cli::try_parse_from(["eghil", "call", "book"]).expect("parses");
        match cli.cmd {
            Cmd::Call {
                name,
                input,
                principal,
                tenant,
            } => {
                assert_eq!(name, "book");
                assert!(input.is_none() && principal.is_none() && tenant.is_none());
            }
            _ => panic!("call maps to Call"),
        }
        let cli = Cli::try_parse_from([
            "eghil",
            "call",
            "list",
            "{\"page\":2}",
            "--principal",
            "2f2f2f2f-2f2f-2f2f-2f2f-2f2f2f2f2f2f",
            "--tenant",
            "1f1f1f1f-1f1f-1f1f-1f1f-1f1f1f1f1f1f",
        ])
        .expect("parses");
        match cli.cmd {
            Cmd::Call {
                name,
                input,
                principal,
                tenant,
            } => {
                assert_eq!(name, "list");
                assert_eq!(input.as_deref(), Some("{\"page\":2}"));
                assert!(principal.is_some(), "principal flag");
                assert!(tenant.is_some(), "tenant flag");
            }
            _ => panic!("call with flags maps to Call"),
        }
    }

    /// Wave 5 Phase 7: route/payload pre-flight and the dev/test-only
    /// default-operator gate (docs/19) — all pure, no eghil-demo spawn.
    #[test]
    fn call_pre_flight_resolves_routes_payloads_and_env_gate() {
        let raw = "[[command]]\nname = \"book\"\noperation = \"appointments.book\"\n\n[[command]]\nname = \"list\"\noperation = \"appointments.list\"\n";
        let manifest =
            eghil_registry::RouteFileManifest::from_toml(raw, "routes/console.toml", None)
                .expect("route file parses");
        let commands = manifest.commands;
        let spec = resolve_console_route(&commands, "book").expect("resolves");
        assert_eq!(spec.operation, "appointments.book");
        let err = resolve_console_route(&commands, "boo").expect_err("refuses");
        assert!(err.to_string().contains("book"), "{err}");
        let err = resolve_console_route(&[], "book").expect_err("refuses");
        assert!(err.to_string().contains("routes/console.toml"), "{err}");

        assert_eq!(parse_call_input(None).unwrap(), serde_json::json!({}));
        assert_eq!(parse_call_input(Some("")).unwrap(), serde_json::json!({}));
        assert_eq!(
            parse_call_input(Some("{\"page\":2}")).unwrap(),
            serde_json::json!({ "page": 2 })
        );
        let err = parse_call_input(Some("{bad")).expect_err("refuses");
        assert!(err.to_string().contains("JSON"), "{err}");

        assert!(default_operator_allowed(&Environment::Dev));
        assert!(default_operator_allowed(&Environment::Test));
        assert!(!default_operator_allowed(&Environment::Staging));
        assert!(!default_operator_allowed(&Environment::Prod));
    }

    /// Wave 5 Phase 8: schedule:work/test parse under their documented names —
    /// work defaults to the spec's 60s tick, test takes no flags.
    #[test]
    fn schedule_work_and_test_commands_parse() {
        let cli = Cli::try_parse_from(["eghil", "schedule:work"]).expect("parses");
        match cli.cmd {
            Cmd::ScheduleWork { every } => assert_eq!(every, 60, "spec default tick"),
            _ => panic!("schedule:work maps to ScheduleWork"),
        }
        let cli =
            Cli::try_parse_from(["eghil", "schedule:work", "--every", "15"]).expect("parses");
        match cli.cmd {
            Cmd::ScheduleWork { every } => assert_eq!(every, 15, "--every overrides"),
            _ => panic!("--every maps to ScheduleWork"),
        }
        let cli = Cli::try_parse_from(["eghil", "schedule:test"]).expect("parses");
        assert!(
            matches!(cli.cmd, Cmd::ScheduleTest),
            "schedule:test maps to ScheduleTest"
        );
    }

    /// Wave 5 Phase 8: the dry-run plan is pure — due items come from
    /// (registry, last-fired, now) with no execution and no state write, and
    /// disabled items never enter the due set.
    #[test]
    fn schedule_test_plan_is_pure_and_skips_disabled() {
        let registry = eghil_scheduling::ScheduleRegistry::new();
        for (name, enabled) in [
            ("due-interval", true),
            ("recently-fired", true),
            ("disabled", false),
        ] {
            registry
                .register(eghil_scheduling::ScheduleItem {
                    name: name.to_string(),
                    operation: "demo.echo".to_string(),
                    spec: eghil_scheduling::ScheduleSpec::Interval { secs: 60 },
                    payload: serde_json::json!({}),
                    enabled,
                    ..Default::default()
                })
                .expect("registers");
        }
        let now = time::macros::datetime!(2026-03-01 12:00:00 UTC);
        let state = vec![(
            "recently-fired".to_string(),
            now - time::Duration::seconds(5),
        )];
        let plan = schedule_test_plan(&registry, &state, now).expect("plans");
        assert_eq!(
            plan.registered,
            ["due-interval", "recently-fired", "disabled"],
            "registry lists every item"
        );
        assert_eq!(plan.due.len(), 1, "only the never-fired enabled item");
        assert_eq!(plan.due[0].0, "due-interval");

        let lines = schedule_test_lines(&plan);
        assert!(lines[0].contains("3 registered, 1 due now"), "{:?}", lines);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("would fire: due-interval -> demo.echo")),
            "{:?}",
            lines
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("not due: recently-fired, disabled")),
            "{:?}",
            lines
        );
    }

    /// Wave 5 Phase 8: an empty registry reports the documented "none"
    /// posture (the schedule:list / model:prune shape).
    #[test]
    fn schedule_test_lines_report_the_empty_posture() {
        let registry = eghil_scheduling::ScheduleRegistry::new();
        let plan =
            schedule_test_plan(&registry, &[], time::OffsetDateTime::now_utc()).expect("plans");
        let lines = schedule_test_lines(&plan);
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].contains("no schedules registered yet"),
            "{}",
            lines[0]
        );
    }

    /// Wave 5 Phase 8: one daemon pass fires due schedules as durable jobs,
    /// persists last-fired state (so neither a re-tick nor a fresh runner
    /// seeded from disk re-fires), and skips items whose interval has not
    /// elapsed.
    #[test]
    fn schedule_tick_fires_due_items_and_persists_state() {
        use eghil_jobs::JobStore;
        fn registry() -> eghil_scheduling::ScheduleRegistry {
            let registry = eghil_scheduling::ScheduleRegistry::new();
            registry
                .register(eghil_scheduling::ScheduleItem {
                    name: "due-interval".to_string(),
                    operation: "demo.echo".to_string(),
                    spec: eghil_scheduling::ScheduleSpec::Interval { secs: 60 },
                    payload: serde_json::json!({"n": 1}),
                    enabled: true,
                    ..Default::default()
                })
                .expect("registers");
            registry
        }
        let root = phase5_root("schedule-tick");
        let runner = eghil_scheduling::SchedulerRunner::with_state(Arc::new(registry()), Vec::new());
        let store = eghil_jobs::InMemoryJobStore::new();
        // Anchor the schedule clock to real time. A hard-coded instant in the
        // past produced jobs whose `deadline` (now + the definition timeout) had
        // already elapsed by the time the store's own wall clock swept the
        // queue, so the enqueue succeeded and the very next claim reaped the job
        // as dead. The tick's `now` must be consistent with the clock the store
        // reads.
        let now = time::OffsetDateTime::now_utc();

        let fired = schedule_tick(&runner, &store, &root, now).expect("tick fires");
        assert_eq!(fired, ["due-interval"]);
        // The firing is a real durable job named after the operation.
        let claimed = store
            .claim("schedule-tick-worker")
            .expect("claim works")
            .expect("job enqueued");
        assert_eq!(claimed.name, "demo.echo");

        // Same runner, interval not elapsed: nothing fires.
        let second =
            schedule_tick(&runner, &store, &root, now + time::Duration::seconds(1)).expect("tick");
        assert!(second.is_empty(), "interval not elapsed");

        // State was persisted: a fresh runner seeded from disk does not
        // re-fire either.
        let state = eghil_scheduling::load_state(&root).expect("state loads");
        assert_eq!(state.len(), 1);
        assert_eq!(state[0].0, "due-interval");
        let fresh = eghil_scheduling::SchedulerRunner::with_state(Arc::new(registry()), state);
        let third =
            schedule_tick(&fresh, &store, &root, now + time::Duration::seconds(10)).expect("tick");
        assert!(third.is_empty(), "persisted state prevents re-fire");
    }

    /// Wave 5 Phase 8: with the (always-empty today) registry both commands
    /// report the none posture and exit successfully — schedule:work does so
    /// BEFORE touching the database, schedule:test writes nothing.
    #[test]
    fn schedule_commands_exit_cleanly_when_nothing_is_registered() {
        assert!(schedule_work(60).is_ok(), "work: none posture, no database");
        assert!(schedule_test().is_ok(), "test: none posture, read-only");
    }

    /// Wave 4 Phase 5: temp workspace with a schema-clean config (secrets,
    /// database URL password, views roots) for the config/env/cache tests.
    fn phase5_root(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::write(
            dir.join("config").join("dev.toml"),
            r#"[app]
name = "eghil"
env = "dev"

[auth]
jwt_secret = "unit-test-secret-value"

[database]
url = "postgres://user:db-password@localhost:5432/eghil"

[views]
paths = ["resources/views"]
cache_dir = "storage/framework/views"
"#,
        )
        .unwrap();
        dir
    }

    /// Wave 4 Phase 5: config:cache pins the frozen effective config; boot
    /// hash-check accepts the pin and refuses drift (identical semantics to
    /// route:cache); config:clear drops the artifact.
    #[test]
    fn config_cache_cycle_pins_and_clears_the_artifact() {
        let dir = phase5_root("configcache");
        assert_eq!(
            config_cache_at(&dir).expect("config cache runs"),
            ExitCode::SUCCESS
        );
        let path = eghil_registry::config_cache_path(&dir);
        assert!(path.exists(), "artifact written");
        let artifact = eghil_registry::ConfigCacheArtifact::load(&path)
            .expect("artifact loads")
            .expect("artifact present");
        assert_eq!(artifact.abi, eghil_registry::CONFIG_CACHE_ABI);
        assert_eq!(artifact.config["app"]["env"], "dev");
        assert_eq!(
            artifact.config_hash,
            eghil_registry::config_hash(&artifact.config),
            "stored hash matches the stored config"
        );

        // Boot gate: matching pin accepted, drift refused with a pointer.
        eghil_registry::config_cache_check(&dir, &artifact.config_hash).expect("pin accepted");
        let stale = eghil_registry::config_hash(&serde_json::json!({"app": {}}));
        let err =
            eghil_registry::config_cache_check(&dir, &stale).expect_err("stale pin refuses boot");
        assert!(
            err.contains(eghil_registry::CONFIG_CACHE_CODE) && err.contains("config:cache"),
            "{err}"
        );

        // Config file edit -> re-derived hash differs -> the old pin goes
        // stale (the live drift path, end to end).
        let cfg_path = dir.join("config").join("dev.toml");
        let raw = std::fs::read_to_string(&cfg_path).unwrap();
        std::fs::write(
            &cfg_path,
            raw.replace(r#"name = "eghil""#, r#"name = "renamed""#),
        )
        .unwrap();
        let fresh = load_config(&dir)
            .expect("edited config loads")
            .freeze()
            .cache_json();
        let fresh_hash = eghil_registry::config_hash(&fresh);
        assert_ne!(fresh_hash, artifact.config_hash, "edit changes the hash");
        eghil_registry::config_cache_check(&dir, &fresh_hash)
            .expect_err("the old pin refuses the edited config");

        // config:clear -> artifact gone (boot reads the live config again).
        assert_eq!(
            config_clear_at(&dir).expect("config clear runs"),
            ExitCode::SUCCESS
        );
        assert!(!path.exists(), "artifact removed");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Phase 3 §4.1: config:reload validates (schema gate), prints the
    /// effective hash, and diffs it against the pinned artifact — match,
    /// stale, and absent-pin states.
    #[test]
    fn config_reload_reports_pin_state() {
        let dir = phase5_root("configreload");
        // Absent pin: valid config, live path.
        assert_eq!(
            config_reload_at(&dir).expect("reload runs without a pin"),
            ExitCode::SUCCESS
        );

        // Pinned + matching: reload reports the match.
        assert_eq!(
            config_cache_at(&dir).expect("config cache runs"),
            ExitCode::SUCCESS
        );
        assert_eq!(
            config_reload_at(&dir).expect("reload runs with a pin"),
            ExitCode::SUCCESS
        );

        // Edited config: the pin is stale (reload still succeeds — the
        // report is advisory; the refusal lives in the boot gate).
        let cfg_path = dir.join("config").join("dev.toml");
        let raw = std::fs::read_to_string(&cfg_path).unwrap();
        std::fs::write(
            &cfg_path,
            raw.replace(r#"name = "eghil""#, r#"name = "renamed""#),
        )
        .unwrap();
        assert_eq!(
            config_reload_at(&dir).expect("reload runs on drift"),
            ExitCode::SUCCESS
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 4 Phase 5: config:show prints exactly one section with every
    /// secret redacted (TOML by default, `--json` for JSON) and fails
    /// closed on unknown or unconfigured sections.
    #[test]
    fn config_show_renders_one_redacted_section() {
        let dir = phase5_root("configshow");

        let toml_view = config_show_text(&dir, "auth", false).expect("auth renders");
        assert!(toml_view.contains("[REDACTED]"), "{toml_view}");
        assert!(
            !toml_view.contains("unit-test-secret-value"),
            "secret never rendered"
        );

        let json_view = config_show_text(&dir, "auth", true).expect("json renders");
        let parsed: serde_json::Value =
            serde_json::from_str(&json_view).expect("valid json section");
        assert_eq!(parsed["jwt_secret"], "[REDACTED]");

        let db = config_show_text(&dir, "database", true).expect("database renders");
        assert!(
            db.contains("[REDACTED]") && !db.contains("db-password"),
            "{db}"
        );

        let err = config_show_text(&dir, "nope", false).expect_err("unknown section");
        assert!(err.to_string().contains("known sections"), "{err}");

        // An unconfigured section (null in the redacted view) is reported
        // as such, not as an unknown key.
        let dir2 = phase5_root("configshow-empty");
        let raw = std::fs::read_to_string(dir2.join("config").join("dev.toml")).unwrap();
        std::fs::write(
            dir2.join("config").join("dev.toml"),
            raw.split("[database]").next().unwrap(),
        )
        .unwrap();
        let err = config_show_text(&dir2, "database", false).expect_err("not configured");
        assert!(err.to_string().contains("not configured"), "{err}");

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dir2).ok();
    }

    /// Wave 4 Phase 5: `eghil env` summarizes the environment with secrets
    /// and the database URL masked, and reflects the config-cache state.
    #[test]
    fn env_summary_reports_environment_secrets_and_cache_state() {
        let dir = phase5_root("env");
        let text = env_summary_text(&dir).expect("summary renders");
        assert!(text.contains("environment: dev"), "{text}");
        assert!(text.contains("config file:"), "{text}");
        assert!(
            text.contains("secrets: app.key=empty auth.jwt_secret=set"),
            "{text}"
        );
        assert!(text.contains("config cache: not cached"), "{text}");
        assert!(!text.contains("db-password"), "database URL masked: {text}");
        // Wave 6 P2: the disk registry surface (`storage.default`, disk names).
        assert!(
            text.contains("storage: endpoint=") && text.contains("default=local"),
            "{text}"
        );
        assert!(text.contains("disks=(none)"), "{text}");
        // The cache driver the deployment selects is reported: the operator
        // can see which infrastructure the instance uses.
        assert!(text.contains("cache: driver=memory"), "{text}");
        // The effective profile is reported (none when the deployment
        // selects no preset).
        assert!(text.contains("profile: (none)"), "{text}");
        // Wave 6 P3: the i18n surface (default locale + message roots).
        assert!(text.contains("i18n: default=en paths=lang"), "{text}");

        config_cache_at(&dir).expect("config cache runs");
        let text = env_summary_text(&dir).expect("summary renders");
        assert!(text.contains("config cache: present"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 4 Phase 5: cache:forget removes exactly one key; a missing key
    /// or an unknown namespace fails closed with the known-key list.
    #[test]
    fn cache_forget_removes_exactly_one_key() {
        let dir = phase5_root("cacheforget");
        config_cache_at(&dir).expect("config cache runs");
        let routes = eghil_registry::route_cache_path(&dir);
        std::fs::create_dir_all(routes.parent().unwrap()).unwrap();
        std::fs::write(&routes, "{}").unwrap();

        assert_eq!(
            cache_forget_at(&dir, "routes").expect("forget runs"),
            ExitCode::SUCCESS
        );
        assert!(!routes.exists(), "routes key gone");
        assert!(
            eghil_registry::config_cache_path(&dir).exists(),
            "the config key survives"
        );

        let err = cache_forget_at(&dir, "routes").expect_err("missing key fails");
        assert!(err.to_string().contains("not found"), "{err}");
        let err = cache_forget_at(&dir, "ghost").expect_err("unknown key fails");
        assert!(err.to_string().contains("views:<template>"), "{err}");

        cache_forget_at(&dir, "config").expect("forget config");
        assert!(!eghil_registry::config_cache_path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 4 Phase 5: `cache:forget views:<template>` drops one compiled
    /// view entry — the sibling entry survives.
    #[test]
    fn cache_forget_views_drops_one_compiled_entry() {
        let dir = phase5_root("viewforget");
        let views_dir = dir.join("resources").join("views");
        std::fs::create_dir_all(&views_dir).unwrap();
        std::fs::write(views_dir.join("alpha.html"), "<p>a</p>").unwrap();
        std::fs::write(views_dir.join("beta.html"), "<p>b</p>").unwrap();
        assert_eq!(
            view_cache_at(&dir).expect("view cache runs"),
            ExitCode::SUCCESS
        );
        let cache_dir = dir.join("storage").join("framework").join("views");
        let count = || std::fs::read_dir(&cache_dir).unwrap().count();
        assert_eq!(count(), 2, "both templates compiled");

        assert_eq!(
            cache_forget_at(&dir, "views:alpha").expect("forget runs"),
            ExitCode::SUCCESS
        );
        assert_eq!(count(), 1, "exactly one compiled entry removed");

        let err = cache_forget_at(&dir, "views:alpha").expect_err("gone key fails");
        assert!(err.to_string().contains("not found"), "{err}");
        let err = cache_forget_at(&dir, "views:").expect_err("bare namespace fails");
        assert!(err.to_string().contains("template name"), "{err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 2 route:list filters (19-PARITY): `--plane` is a validated
    /// exact match, `--name`/`--path` are case-insensitive substrings, and
    /// every row carries plane/group/version/deprecation — after the group
    /// prefix and plane have been merged into the spec at parse time.
    #[test]
    fn route_list_filters_carry_the_parity_columns() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-routelist-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let app_dir = dir.join("applications").join("alpha");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(
            app_dir.join("module.toml"),
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[route_groups]]
name = "web-pages"
prefix = "admin"
plane = "web"

[[routes]]
method = "GET"
path = "/notes"
operation = "index"
capability = "index"
name = "notes.index"

[[routes]]
method = "POST"
path = "/notes"
operation = "index"
capability = "index"
name = "notes.create"
group = "web-pages"
deprecated = true
sunset = "Wed, 11 Nov 2026 00:00:00 GMT"

[[routes]]
method = "GET"
path = "/health"
operation = "index"
capability = "index"
"#,
        )
        .unwrap();

        let graph = compile_graph(&dir).expect("fixture graph compiles");

        // No filters: every route, with the parity columns populated.
        let all = route_rows(&graph, None, None, None).expect("rows build");
        assert_eq!(all.len(), 3);
        let web = route_rows(&graph, None, None, Some("web")).expect("web plane filter");
        assert_eq!(web.len(), 1);
        assert_eq!(
            web[0].path, "/admin/notes",
            "group prefix merged into the row"
        );
        assert_eq!(web[0].plane, "web", "group plane inherited at parse time");
        assert_eq!(web[0].group, "web-pages");
        assert_eq!(web[0].method, "POST");
        assert!(
            web[0].deprecated,
            "deprecation column reflects the manifest"
        );
        let api = route_rows(&graph, None, None, Some("api")).expect("api plane filter");
        assert_eq!(api.len(), 2);
        assert!(api.iter().all(|r| !r.deprecated));
        assert_eq!(api[0].group, "", "ungrouped routes keep an empty group");

        // Name/path filters are case-insensitive substrings.
        let named = route_rows(&graph, Some("NOTES."), None, None).expect("name filter");
        assert_eq!(named.len(), 2);
        let health = route_rows(&graph, None, Some("/HEALTH"), None).expect("path filter");
        assert_eq!(health.len(), 1);
        assert_eq!(health[0].path, "/health");
        let empty = route_rows(&graph, Some("nope"), None, None).expect("no match is empty");
        assert!(empty.is_empty());

        // A typo'd plane refuses instead of silently listing nothing.
        route_rows(&graph, None, None, Some("graphql")).expect_err("unknown plane refuses");

        // Both printers accept the filtered row set end to end.
        assert_eq!(
            route_list_at(&dir, "json", None, None, Some("web")).expect("json listing runs"),
            ExitCode::SUCCESS
        );
        assert_eq!(
            route_list_at(&dir, "table", None, Some("notes"), None).expect("table listing runs"),
            ExitCode::SUCCESS
        );
        route_list_at(&dir, "yaml", None, None, None).expect_err("unknown format refuses");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 4 Phase 8 (docs/19 L222): `eghil about` golden fields — every
    /// section the Laravel-style report promises, built from config + the
    /// compiled graph + the workspace dependency table. The database line
    /// reports the driver from the DSN scheme and degrades (the server
    /// version ping is absent here) instead of failing; secrets are never
    /// rendered.
    #[test]
    fn about_report_carries_the_golden_fields() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-about-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::create_dir_all(dir.join("applications").join("alpha")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            r#"[workspace]
members = ["tools/eghil-console"]

[workspace.package]
version = "9.9.9"

[workspace.dependencies]
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("config").join("dev.toml"),
            r#"[app]
name = "golden-clinic"
env = "dev"
debug = true

[database]
url = "postgres://user:db-password@localhost:5432/eghil"
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("applications").join("alpha").join("module.toml"),
            r#"[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
"index" = { profile = "READ" }

[[routes]]
method = "GET"
path = "/api/v1/notes"
operation = "index"
capability = "index"

[[routes]]
method = "POST"
path = "/api/v1/notes"
operation = "index"
capability = "index"
deprecated = true
sunset = "Wed, 11 Nov 2026 00:00:00 GMT"
"#,
        )
        .unwrap();

        let text = about_report(&dir, None).expect("report builds");
        assert!(text.contains("eghil about"), "{text}");
        assert!(text.contains("Framework"), "{text}");
        assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
        assert!(text.contains("golden-clinic"), "{text}");
        assert!(
            text.contains("Application version 9.9.9"),
            "workspace.package version: {text}"
        );
        assert!(text.contains("Environment         dev"), "{text}");
        assert!(text.contains("Debug               true"), "{text}");
        // Driver from the DSN scheme; without a ping the server version
        // degrades to a note instead of failing the report.
        assert!(
            text.contains("Database            postgres - server version unreachable"),
            "{text}"
        );
        assert!(text.contains("Cache driver"), "{text}");
        assert!(text.contains("Queue driver"), "{text}");
        assert!(text.contains("Session driver"), "{text}");
        let registered = eghil_feature_flags::platform_registry().definitions().len();
        assert!(text.contains(&format!("{registered} registered")), "{text}");
        assert!(
            text.contains("Graph               1 modules, 2 routes, 1 operations"),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "0/{} direct external (within budget)",
                eghil_analyzer::EXTERNAL_CAP
            )),
            "{text}"
        );
        assert!(!text.contains("db-password"), "secrets never rendered");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The spawn line must name only features `eghil-demo` actually
    /// declares. Stage C.2 removed the `demo` feature with the linked-in
    /// module handlers, but the args kept passing it, so cargo refused every
    /// `serve`/`call`/`shell`/`model:prune`/`dev` spawn before the harness
    /// ever booted. Pinned exactly: package selected and no stale features —
    /// each caller appends its own binary arguments after `--`.
    #[test]
    fn demo_run_args_match_the_harness_manifest() {
        assert_eq!(
            demo_run_args(),
            ["run", "--quiet", "-p", ProfileTarget::Api.package()],
            "the spawn selects the harness package, and eghil-demo declares no demo feature: passing one makes cargo refuse the spawn"
        );
        assert_eq!(ProfileTarget::Api.package(), "eghil-host-demo");
    }

    /// Wave 4 Phase 9 (B-27): `eghil profile` parses per target, the samply
    /// command line records the built binary, and a missing samply fails
    /// closed with the install line + the docs/13 workflow pointer (never
    /// a silent no-op).
    #[test]
    fn profile_cli_parses_and_missing_samply_fails_closed() {
        let cli = Cli::try_parse_from(["eghil", "profile", "api"]).expect("api parses");
        let Cmd::Profile { target: api } = cli.cmd else {
            panic!("profile api parses");
        };
        // The package cargo selects and the binary samply records differ since
        // the W8 rename; recording the package name found nothing to profile.
        assert_eq!(api.package(), "eghil-host-demo");
        assert_eq!(api.binary(), "eghil-demo");
        let cli = Cli::try_parse_from(["eghil", "profile", "worker"]).expect("worker parses");
        let Cmd::Profile { target: worker } = cli.cmd else {
            panic!("profile worker parses");
        };
        assert_eq!(worker.package(), "eghil-host-worker");
        assert_eq!(worker.binary(), "eghil-worker");

        // samply command line: `samply record <root>/target/debug/<bin>`.
        let root = std::path::Path::new(".");
        let binary = root.join("target").join("debug").join("eghil-demo");
        let (program, args) = profile_invocation(&binary);
        assert_eq!(program, "samply");
        assert_eq!(args.len(), 2, "{args:?}");
        assert_eq!(args[0], "record");
        assert!(args[1].ends_with("eghil-demo"), "{args:?}");
        assert!(args[1].contains("target"), "{args:?}");

        // Missing samply: guidance carries install + docs pointer, and the
        // run fails closed.
        let guidance = profile_guidance(&ProfileTarget::Api);
        assert!(guidance.contains("samply not found"), "{guidance}");
        assert!(guidance.contains("cargo install samply"), "{guidance}");
        assert!(guidance.contains("docs/13-OPERATIONS.md"), "{guidance}");
        assert!(guidance.contains("eghil-demo"), "{guidance}");
        let dir =
            std::env::temp_dir().join(format!("eghil-console-profile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            run_profile(&dir, &ProfileTarget::Worker, false).expect("missing samply runs"),
            ExitCode::FAILURE
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Wave 2 view-cache cycle: view:cache precompiles every template into
    /// the cache dir derived from the same `[views]` section the boot reads
    /// (section defaults apply when the config has no `[views]` table),
    /// re-runs overwrite in place, and view:clear removes the artifacts so
    /// boot recompiles on demand.
    #[test]
    fn view_cache_cycle_compiles_and_clears() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-console-viewcache-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::write(
            dir.join("config").join("dev.toml"),
            "[app]\nname = \"viewcache\"\nenv = \"test\"\n",
        )
        .unwrap();
        let views = dir.join("resources").join("views");
        std::fs::create_dir_all(views.join("pages")).unwrap();
        std::fs::create_dir_all(views.join("errors")).unwrap();
        std::fs::write(
            views.join("pages").join("hello.html"),
            "<p>hello {{ name }}</p>",
        )
        .unwrap();
        std::fs::write(views.join("errors").join("404.html"), "<h1>404</h1>").unwrap();

        assert_eq!(
            view_cache_at(&dir).expect("view cache runs"),
            ExitCode::SUCCESS
        );
        let cache_dir = dir.join("storage").join("framework").join("views");
        let count = |label: &str| {
            std::fs::read_dir(&cache_dir)
                .unwrap_or_else(|e| panic!("{label}: cache dir readable: {e}"))
                .count()
        };
        assert_eq!(
            count("after cache"),
            2,
            "one compiled artifact per template"
        );

        // Idempotent: drift overwrites the same entry instead of piling up.
        assert_eq!(
            view_cache_at(&dir).expect("view cache reruns"),
            ExitCode::SUCCESS
        );
        assert_eq!(count("after rerun"), 2, "no duplicate artifacts");

        assert_eq!(
            view_clear_at(&dir).expect("view clear runs"),
            ExitCode::SUCCESS
        );
        assert_eq!(count("after clear"), 0, "compiled artifacts removed");
        std::fs::remove_dir_all(&dir).ok();
    }
}
