//! `kelson` — standalone KELSON product CLI (L-11, RFC §9.2, RFC §9.6).
//!
//! This is a `clap` derive front end. It replaced a hand-rolled
//! `match args.first()` over 48 string literals that had three problems worth
//! naming, because each one is a regression test in `tests/cli_tests.rs`:
//!
//! 1. **Usage errors exited 0.** `--help` and every unknown command fell into a
//!    `_` arm that printed the usage line and returned `SUCCESS`. `kelson bogus`
//!    therefore passed any CI step that only checks the exit code.
//! 2. **`--json` was a lie.** It appeared in the usage string and was never
//!    parsed, so output was unconditionally pretty JSON.
//! 3. **`--no-interaction` did not exist**, although the RFC requires it.
//!
//! Exit codes now come from [`kelson_cli::exit`] and are documented in
//! `CLI-REFERENCE.md`. Command `implementation_status` comes from
//! [`kelson_cli::catalog`], which is also the source the reference doc is
//! generated from.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use kelson_cli::appname::validate_app_id;
use kelson_cli::catalog;
use kelson_cli::exit as codes;
use kelson_cli::status::ImplementationStatus;
use kelson_cli::{
    cmd_about, cmd_agent_list, cmd_check, cmd_config_show, cmd_data_catalog, cmd_data_products,
    cmd_dev_classes, cmd_doctor, cmd_edge_list, cmd_event_replay, cmd_explain,
    cmd_extension_inspect, cmd_extension_list, cmd_extension_permissions, cmd_generation_list,
    cmd_infra_inventory, cmd_infra_providers, cmd_lineage_trace, cmd_migrate_rollback,
    cmd_migrate_status, cmd_new_with, cmd_placement_explain, cmd_query_explain, cmd_queue_work,
    cmd_release_inspect, cmd_release_verify, cmd_rollout_rollback, cmd_rollout_status,
    cmd_route_list, cmd_serve, cmd_tool_list, cmd_worker_drain, cmd_workflow_list, doctor_report,
    generate_agent, generate_contract, generate_controller, generate_event, generate_form,
    generate_job, generate_mcp, generate_middleware, generate_migration, generate_model,
    generate_module, generate_policy, generate_seeder, generate_test, generate_tool, CliDiagnostic,
    CliOutput, NewOptions,
};

const ABOUT: &str = "\
Standalone KELSON product CLI.

Commands marked STATIC_DEMO emit a fixed illustrative example, and commands marked
NOT_IMPLEMENTED are recognised but do nothing. Both exit 3, so a script cannot
mistake either for a measurement. Run `kelson <command> --help` for one command.";

const AFTER_HELP: &str = "\
Exit codes:
  0  success
  2  usage error (unknown command, missing argument, bad flag)
  3  not implemented, or the named thing was not found
  4  refused (unsafe name, destination escaping the parent, would clobber)
  5  a required dependency is missing (toolchain, wasm target, config, env)
  6  verification failed (signature, digest, trust root)

Every JSON body carries `implementation_status`; see CLI-REFERENCE.md.";

/// Global flags accepted before or after the subcommand.
#[derive(Debug, Args)]
pub struct GlobalArgs {
    /// Emit machine-readable JSON (this is the default).
    ///
    /// Accepted for compatibility and to make the intent explicit; human output
    /// is not yet implemented, so both forms print the same JSON document.
    #[arg(long, global = true)]
    pub json: bool,

    /// Never prompt for confirmation. Fail instead.
    ///
    /// No command prompts today, so this is currently a no-op that is accepted
    /// so scripts written against the documented interface keep working. It
    /// becomes meaningful the moment a command gains a prompt, and it must then
    /// make the prompt a refusal rather than a default.
    #[arg(long, global = true)]
    pub no_interaction: bool,

    /// Plan only: report what would be done and write zero bytes.
    #[arg(long, global = true)]
    pub dry_run: bool,
}

#[derive(Debug, Parser)]
#[command(
    name = "kelson",
    bin_name = "kelson",
    version,
    about = ABOUT,
    after_help = AFTER_HELP,
    disable_help_subcommand = true,
    propagate_version = true
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(subcommand)]
    pub command: Command,
}

// Subcommands whose names contain a colon.
//
// `clap` accepts `#[command(name = "make:module")]`, which keeps every existing
// spelling working. The names are written out rather than derived so that a
// rename cannot silently change the documented interface: a test asserts this
// enum matches `catalog::COMMANDS` in both directions.
//
// This is a `//` comment, not a `///` doc comment, on purpose: clap derives the
// command's long about from the enum's doc comment, which would replace the
// curated ABOUT text below.
#[derive(Debug, Subcommand)]
pub enum Command {
    // ---- project creation -------------------------------------------------
    /// Create a new KELSON application from a starter profile.
    New(NewArgs),

    // ---- code generation --------------------------------------------------
    /// Generate a controller, optionally a resource controller.
    #[command(name = "make:controller", about = "Generate a controller.")]
    MakeController(MakeArgs),
    /// Generate a model and, with --migration, its migration.
    #[command(name = "make:model", about = "Generate a model.")]
    MakeModel(MakeModelArgs),
    /// Generate a module crate tree.
    #[command(name = "make:module", about = "Generate a module crate tree.")]
    MakeModule(MakeArgs),
    /// Generate a SQL migration pair.
    #[command(name = "make:migration", about = "Generate a SQL migration pair.")]
    MakeMigration(MakeArgs),
    /// Generate a queue job.
    #[command(name = "make:job", about = "Generate a queue job.")]
    MakeJob(MakeArgs),
    /// Generate a domain event.
    #[command(name = "make:event", about = "Generate a domain event.")]
    MakeEvent(MakeArgs),
    /// Generate an authorization policy.
    #[command(name = "make:policy", about = "Generate an authorization policy.")]
    MakePolicy(MakePolicyArgs),
    /// Generate a form.
    #[command(name = "make:form", about = "Generate a form.")]
    MakeForm(MakeFormArgs),
    /// Generate a test.
    #[command(name = "make:test", about = "Generate a test.")]
    MakeTest(MakeTestArgs),
    /// Generate a synchronised Rust + TypeScript contract.
    #[command(
        name = "make:contract",
        about = "Generate a Rust + TypeScript contract."
    )]
    MakeContract(MakeArgs),
    /// Generate an autonomous agent.
    #[command(name = "make:agent", about = "Generate an autonomous agent.")]
    MakeAgent(MakeAgentArgs),
    /// Generate an agent tool.
    #[command(name = "make:tool", about = "Generate an agent tool.")]
    MakeTool(MakeToolArgs),
    /// Generate an MCP server manifest.
    #[command(name = "make:mcp", about = "Generate an MCP server manifest.")]
    MakeMcp(MakeForceArgs),
    /// Generate an HTTP middleware.
    #[command(name = "make:middleware", about = "Generate an HTTP middleware.")]
    MakeMiddleware(MakeArgs),
    /// Generate a database seeder.
    #[command(name = "make:seeder", about = "Generate a database seeder.")]
    MakeSeeder(MakeArgs),

    // ---- measurement ------------------------------------------------------
    /// Validate application.toml and resolve its capability graph.
    Check,
    /// Check the toolchain, wasm target, application.toml and env shape.
    Doctor,
    /// Look up an ADR or gate by id.
    Explain(ExplainArgs),
    /// Read application.toml with secrets redacted.
    #[command(
        name = "config:show",
        about = "Read application.toml with secrets redacted."
    )]
    ConfigShow,
    /// Verify an install manifest's signatures against the trust root.
    Release(ReleaseArgs),

    // ---- static demos -----------------------------------------------------
    /// Report the framework version from Cargo.toml and the declared drivers.
    About,
    /// Report which classes are hot-reloadable.
    Dev,
    /// List application routes (example table).
    #[command(
        name = "route:list",
        about = "List application routes (example table)."
    )]
    RouteList,
    /// Show migration state (example batch).
    #[command(
        name = "migrate:status",
        about = "Show migration state (example batch)."
    )]
    MigrateStatus,
    /// List registered agents (example registry).
    #[command(
        name = "agent:list",
        about = "List registered agents (example registry)."
    )]
    AgentList,
    /// List registered tools (example registry).
    #[command(
        name = "tool:list",
        about = "List registered tools (example registry)."
    )]
    ToolList,
    /// List durable workflows (example registry).
    #[command(
        name = "workflow:list",
        about = "List durable workflows (example registry)."
    )]
    WorkflowList,
    /// List runtime generations (example fleet).
    #[command(
        name = "generation:list",
        about = "List runtime generations (example fleet)."
    )]
    GenerationList,
    /// Show rollout status (example environment).
    #[command(
        name = "rollout:status",
        about = "Show rollout status (example environment)."
    )]
    RolloutStatus,
    /// List qualified infrastructure providers.
    #[command(
        name = "infra:providers",
        about = "List qualified infrastructure providers."
    )]
    InfraProviders,
    /// Summarise infrastructure inventory (example snapshot).
    #[command(
        name = "infra:inventory",
        about = "Summarise infrastructure inventory (example)."
    )]
    InfraInventory,
    /// Explain a placement decision (example decision).
    #[command(
        name = "placement:explain",
        about = "Explain a placement decision (example)."
    )]
    PlacementExplain(PositionalArg),
    /// List edge nodes (example fleet).
    #[command(name = "edge:list", about = "List edge nodes (example fleet).")]
    EdgeList,
    /// List registered datasets (example catalog).
    #[command(
        name = "data:catalog",
        about = "List registered datasets (example catalog)."
    )]
    DataCatalog,
    /// List data products (example catalog).
    #[command(
        name = "data:products",
        about = "List data products (example catalog)."
    )]
    DataProducts,
    /// Explain a federated query plan (example plan).
    #[command(
        name = "query:explain",
        about = "Explain a federated query plan (example)."
    )]
    QueryExplain(PositionalArg),
    /// Trace lineage for an artifact (example trace).
    #[command(
        name = "lineage:trace",
        about = "Trace lineage for an artifact (example)."
    )]
    LineageTrace(PositionalArg),
    /// List installed extensions (example registry).
    #[command(
        name = "extension:list",
        about = "List installed extensions (example registry)."
    )]
    ExtensionList,
    /// Inspect an extension manifest (example manifest).
    #[command(
        name = "extension:inspect",
        about = "Inspect an extension manifest (example)."
    )]
    ExtensionInspect(PositionalArg),
    /// Show extension permission grants (example grants).
    #[command(
        name = "extension:permissions",
        about = "Show extension permission grants (example)."
    )]
    ExtensionPermissions(PositionalArg),

    // ---- not implemented --------------------------------------------------
    /// Start the application HTTP server. Binds no socket.
    Serve(ServeArgs),
    /// Run a queue worker. Starts no worker.
    #[command(name = "queue:work", about = "Run a queue worker. Starts no worker.")]
    QueueWork(QueueArgs),
    /// Roll back migrations. Touches no database.
    #[command(
        name = "migrate:rollback",
        about = "Roll back migrations. Touches no database."
    )]
    MigrateRollback(RollbackArgs),
    /// Replay historical events. Replays nothing.
    #[command(
        name = "event:replay",
        about = "Replay historical events. Replays nothing."
    )]
    EventReplay(EventReplayArgs),
    /// Drain a worker under lease fencing. Contacts nothing.
    #[command(name = "worker:drain", about = "Drain a worker under lease fencing.")]
    WorkerDrain(WorkerDrainArgs),
    /// Roll back a fleet environment. Reaches no control plane.
    #[command(name = "rollout:rollback", about = "Roll back a fleet environment.")]
    RolloutRollback(RolloutRollbackArgs),

    /// Open a release manifest and report what is actually in it.
    #[command(name = "release:inspect", about = "Inspect a release manifest.")]
    ReleaseInspect(ReleaseInspectArgs),
}

/// A required positional name, defaulted so `kelson make:controller` alone works
/// exactly as it did before.
#[derive(Debug, Args)]
pub struct MakeArgs {
    /// Artifact name. Defaults to the generator's historical default.
    pub name: Option<String>,
}

#[derive(Debug, Args)]
pub struct NewArgs {
    /// Application name: lowercase letters, digits and hyphens.
    pub name: Option<String>,
    /// Composition profile.
    ///
    /// RFC-DX-001 §10 names `minimal / modular / enterprise / worker / api-only`;
    /// this CLI shipped `starter / saas / business / enterprise` first, so both
    /// spellings are accepted. The closed `value_parser` list that used to sit
    /// here rejected the RFC names *at the parser*, before any of the command's
    /// own validation could see them or explain the choice — a `--profile minimal`
    /// exited 2 with a clap usage error rather than an `ERR_UNKNOWN_PROFILE`
    /// diagnostic with remediation. Validation now lives in `starter::Profile::parse`,
    /// which accepts both families and refuses everything else with a diagnostic.
    #[arg(long, default_value = "starter")]
    pub profile: String,
    /// Starter reference, `name@channel`.
    #[arg(long, default_value = "minimal@stable")]
    pub starter: String,
    /// Overwrite the destination when it is the same application.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct MakeModelArgs {
    pub name: Option<String>,
    /// Also generate the migration.
    #[arg(long, short = 'm')]
    pub migration: bool,
}

#[derive(Debug, Args)]
pub struct MakePolicyArgs {
    pub name: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub resource: Option<String>,
}

#[derive(Debug, Args)]
pub struct MakeFormArgs {
    pub name: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub api: bool,
}

#[derive(Debug, Args)]
pub struct MakeTestArgs {
    pub name: Option<String>,
    #[arg(long = "type", default_value = "unit")]
    pub test_type: String,
}

#[derive(Debug, Args)]
pub struct MakeAgentArgs {
    pub name: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct MakeToolArgs {
    pub name: Option<String>,
    #[arg(long)]
    pub operation: Option<String>,
    #[arg(long)]
    pub capability: Option<String>,
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct MakeForceArgs {
    pub name: Option<String>,
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct ExplainArgs {
    pub id: Option<String>,
}

#[derive(Debug, Args)]
pub struct ReleaseArgs {
    #[command(subcommand)]
    pub action: ReleaseAction,
}

#[derive(Debug, Subcommand)]
pub enum ReleaseAction {
    /// Verify an install manifest's signatures against the trust root.
    Verify(ReleaseVerifyArgs),
}

#[derive(Debug, Args)]
pub struct ReleaseVerifyArgs {
    pub manifest: PathBuf,
}

#[derive(Debug, Args)]
pub struct ServeArgs {
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    #[arg(long, default_value_t = 8000)]
    pub port: u16,
}

#[derive(Debug, Args)]
pub struct QueueArgs {
    #[arg(long, default_value = "default")]
    pub queue: String,
}

#[derive(Debug, Args)]
pub struct RollbackArgs {
    #[arg(long, default_value_t = 1)]
    pub step: u32,
}

#[derive(Debug, Args)]
pub struct EventReplayArgs {
    #[arg(long, default_value = "rebuild")]
    pub mode: String,
    #[arg(long)]
    pub tenant: Option<String>,
}

#[derive(Debug, Args)]
pub struct WorkerDrainArgs {
    #[arg(long, default_value = "relay-worker-1")]
    pub worker: String,
}

#[derive(Debug, Args)]
pub struct RolloutRollbackArgs {
    #[arg(long, default_value = "production")]
    pub environment: String,
}

#[derive(Debug, Args)]
pub struct ReleaseInspectArgs {
    pub manifest: Option<String>,
}

/// A command that takes one optional positional and uses a historical default.
#[derive(Debug, Args)]
pub struct PositionalArg {
    pub value: Option<String>,
}

fn main() -> ExitCode {
    // `clap` handles `--help`, `--version` and every usage error, exiting 0 for
    // help/version and 2 for a usage error. Parsing therefore never returns a
    // code we have to invent.
    let cli = Cli::parse();

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let dry_run = cli.global.dry_run;

    match cli.command {
        Command::New(args) => {
            let name = args.name.as_deref().unwrap_or("my-app");
            // Validate before doing anything: clap only knows the argument is
            // present, not that it is a safe single path component.
            if let Err(diag) = validate_app_id(name) {
                return fail(diag);
            }
            let options = NewOptions {
                profile: &args.profile,
                starter_ref: &args.starter,
                dry_run,
                force: args.force,
            };
            emit(cmd_new_with(&cwd, name, options))
        }

        Command::MakeController(args) => {
            let name = args.name.as_deref().unwrap_or("AppController");
            emit(generate_controller(&cwd, name, false, dry_run))
        }
        Command::MakeModel(args) => {
            let name = args.name.as_deref().unwrap_or("Item");
            emit(generate_model(&cwd, name, args.migration, dry_run))
        }
        Command::MakeModule(args) => {
            let name = args.name.as_deref().unwrap_or("Orders");
            emit(generate_module(&cwd, name, dry_run))
        }
        Command::MakeMigration(args) => {
            let name = args.name.as_deref().unwrap_or("create_table");
            emit(generate_migration(&cwd, name, dry_run))
        }
        Command::MakeJob(args) => {
            let name = args.name.as_deref().unwrap_or("SendNotificationJob");
            emit(generate_job(&cwd, name, dry_run))
        }
        Command::MakeEvent(args) => {
            let name = args.name.as_deref().unwrap_or("UserRegisteredEvent");
            emit(generate_event(&cwd, name, dry_run))
        }
        Command::MakePolicy(args) => {
            let name = args.name.as_deref().unwrap_or("PostPolicy");
            emit(generate_policy(
                &cwd,
                name,
                args.model.as_deref(),
                args.resource.as_deref(),
                dry_run,
            ))
        }
        Command::MakeForm(args) => {
            let name = args.name.as_deref().unwrap_or("CreatePostForm");
            emit(generate_form(
                &cwd,
                name,
                args.model.as_deref(),
                args.api,
                dry_run,
            ))
        }
        Command::MakeTest(args) => {
            let name = args.name.as_deref().unwrap_or("PostServiceTest");
            emit(generate_test(&cwd, name, &args.test_type, dry_run))
        }
        Command::MakeContract(args) => {
            let name = args.name.as_deref().unwrap_or("Order");
            emit(generate_contract(&cwd, name, dry_run))
        }
        Command::MakeAgent(args) => {
            let name = args.name.as_deref().unwrap_or("AssistantAgent");
            emit(generate_agent(
                &cwd,
                name,
                args.model.as_deref(),
                &[],
                dry_run,
                args.force,
            ))
        }
        Command::MakeTool(args) => {
            let name = args.name.as_deref().unwrap_or("LookupPatientTool");
            emit(generate_tool(
                &cwd,
                name,
                args.operation.as_deref(),
                args.capability.as_deref(),
                dry_run,
                args.force,
            ))
        }
        Command::MakeMcp(args) => {
            let name = args.name.as_deref().unwrap_or("ClinicMcpServer");
            emit(generate_mcp(&cwd, name, dry_run, args.force))
        }
        Command::MakeMiddleware(args) => {
            let name = args.name.as_deref().unwrap_or("Authenticate");
            emit(generate_middleware(&cwd, name, dry_run))
        }
        Command::MakeSeeder(args) => {
            let name = args.name.as_deref().unwrap_or("DatabaseSeeder");
            emit(generate_seeder(&cwd, name, dry_run))
        }

        Command::Check => emit(cmd_check(&cwd, &cwd)),
        Command::Doctor => {
            // `doctor` is the one command whose exit code depends on what it
            // found: 5 when a required dependency is missing, 0 when not.
            let report = doctor_report(&cwd);
            let out = cmd_doctor(&cwd);
            println!("{}", pretty(&out));
            if report.is_ok() {
                codes::code(codes::OK)
            } else {
                eprintln!(
                    "{}",
                    pretty(&serde_json::json!({
                        "schema": kelson_cli::CLI_OUTPUT_SCHEMA,
                        "ok": false,
                        "failures": report.failures(),
                    }))
                );
                codes::code(codes::DEPENDENCY_MISSING)
            }
        }
        Command::Explain(args) => {
            let id = args.id.as_deref().unwrap_or("0034");
            emit(cmd_explain(&cwd, id))
        }
        Command::ConfigShow => emit(cmd_config_show(&cwd)),
        Command::Release(args) => match args.action {
            ReleaseAction::Verify(args) => emit(cmd_release_verify(&cwd, &args.manifest)),
        },

        // ---- static demos: report the payload, exit 3 --------------------
        Command::About => emit(cmd_about(&cwd)),
        Command::Dev => emit_ok(cmd_dev_classes()),
        Command::RouteList => emit_ok(cmd_route_list(&cwd)),
        Command::MigrateStatus => emit_ok(cmd_migrate_status(&cwd)),
        Command::AgentList => emit_ok(cmd_agent_list(&cwd)),
        Command::ToolList => emit_ok(cmd_tool_list(&cwd)),
        Command::WorkflowList => emit_ok(cmd_workflow_list(&cwd)),
        Command::GenerationList => emit_ok(cmd_generation_list(&cwd)),
        Command::RolloutStatus => emit_ok(cmd_rollout_status(&cwd)),
        Command::InfraProviders => emit_ok(cmd_infra_providers(&cwd)),
        Command::InfraInventory => emit_ok(cmd_infra_inventory(&cwd)),
        Command::PlacementExplain(args) => emit_ok(cmd_placement_explain(
            &cwd,
            args.value.as_deref().unwrap_or("app-workload"),
        )),
        Command::EdgeList => emit_ok(cmd_edge_list(&cwd)),
        Command::DataCatalog => emit_ok(cmd_data_catalog(&cwd)),
        Command::DataProducts => emit_ok(cmd_data_products(&cwd)),
        Command::QueryExplain(args) => emit_ok(cmd_query_explain(
            &cwd,
            args.value.as_deref().unwrap_or("federated_analytics_query"),
        )),
        Command::LineageTrace(args) => emit_ok(cmd_lineage_trace(
            &cwd,
            args.value.as_deref().unwrap_or("core_dataset"),
        )),
        Command::ExtensionList => emit_ok(cmd_extension_list(&cwd)),
        Command::ExtensionInspect(args) => emit_ok(cmd_extension_inspect(
            &cwd,
            args.value.as_deref().unwrap_or("kelson.auth.saml"),
        )),
        Command::ExtensionPermissions(args) => emit_ok(cmd_extension_permissions(
            &cwd,
            args.value.as_deref().unwrap_or("kelson.auth.saml"),
        )),

        // ---- not implemented: report the refused intent, exit 3 ----------
        Command::Serve(args) => emit_ok(cmd_serve(&args.host, args.port, dry_run)),
        Command::QueueWork(args) => emit_ok(cmd_queue_work(&args.queue, dry_run)),
        Command::MigrateRollback(args) => emit_ok(cmd_migrate_rollback(&cwd, args.step, dry_run)),
        Command::EventReplay(args) => emit_ok(cmd_event_replay(
            &args.mode,
            args.tenant.as_deref(),
            dry_run,
        )),
        Command::WorkerDrain(args) => emit_ok(cmd_worker_drain(&args.worker, dry_run)),
        Command::RolloutRollback(args) => emit_ok(cmd_rollout_rollback(&args.environment, dry_run)),
        Command::ReleaseInspect(args) => emit(cmd_release_inspect(
            &cwd,
            args.manifest.as_deref().unwrap_or("release-manifest.json"),
        )),
    }
}

/// Serialize a document. The schema writer is in one place so pretty output and
/// the `--json` claim cannot diverge.
fn pretty<T: serde::Serialize>(out: &T) -> String {
    serde_json::to_string_pretty(out).unwrap_or_else(|_| "{}".to_string())
}

/// Print a successful document and choose the exit code from the command's
/// `implementation_status`, not from the fact that a document was produced.
fn emit_ok<T: serde::Serialize>(out: CliOutput<T>) -> ExitCode {
    let status = out.implementation_status;
    println!("{}", pretty(&out));
    if status.implies_not_implemented() || status == ImplementationStatus::StaticDemo {
        // Tell the operator on stderr too, so an interactive user is not left
        // reading a fixture as if it were an answer.
        if let Some(spec) = catalog::find(&out.command) {
            eprintln!(
                "kelson: {} is {} — this output is not a measurement",
                spec.name,
                status.as_str()
            );
        }
        return codes::code(codes::NOT_IMPLEMENTED_OR_NOT_FOUND);
    }
    codes::code(codes::OK)
}

/// Print a result, mapping the diagnostic's evidence code to a documented exit
/// code so a script can branch on *why* a command failed.
fn emit<T: serde::Serialize>(res: Result<CliOutput<T>, CliDiagnostic>) -> ExitCode {
    match res {
        Ok(out) => emit_ok(out),
        Err(diag) => fail(diag),
    }
}

/// Print a structured diagnostic on stderr and return the exit code its evidence
/// code maps to.
fn fail(diag: CliDiagnostic) -> ExitCode {
    let code = code_for_evidence(&diag.evidence);
    eprintln!("{}", pretty(&diag));
    codes::code(code)
}

/// Map an evidence code to the documented exit code.
///
/// Keeping the map here rather than at each call site means a new diagnostic
/// cannot silently default to "usage error": unknown codes are treated as
/// dependency-missing, which is the safe reading of "something it needed was not
/// there".
pub fn code_for_evidence(evidence: &str) -> u8 {
    match evidence {
        // Bad input from the user.
        "ERR_INVALID_NAME" | "ERR_UNKNOWN_PROFILE" | "ERR_INVALID_MANIFEST" => codes::USAGE,
        // Refusals: the command would destroy or escape something.
        "ERR_UNSAFE_NAME"
        | "ERR_PATH_TRAVERSAL"
        | "ERR_UNSAFE_DESTINATION"
        | "ERR_FILE_EXISTS"
        | "ERR_FOREIGN_MANIFEST"
        | "ERR_RESERVED_NAME" => codes::REFUSED,
        // The thing named was not found.
        "ERR_NOT_FOUND" | "ERR_UNRESOLVABLE_CWD" => codes::NOT_IMPLEMENTED_OR_NOT_FOUND,
        // Verification ran and failed.
        "ERR_SIGNATURE" | "ERR_TRUST_ROOT" | "ERR_DIGEST_MISMATCH" => codes::VERIFICATION_FAILED,
        // Everything else is a missing prerequisite.
        _ => codes::DEPENDENCY_MISSING,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn every_catalog_command_is_a_clap_subcommand() {
        let clap_names = leaf_subcommand_names();
        for spec in catalog::COMMANDS {
            assert!(
                clap_names.iter().any(|n| n == spec.name),
                "catalog lists {:?} but clap has no such subcommand; clap knows {clap_names:?}",
                spec.name
            );
        }
    }

    #[test]
    fn no_clap_subcommand_is_missing_from_the_catalog() {
        for name in leaf_subcommand_names() {
            assert!(
                catalog::find(&name).is_some(),
                "clap has subcommand {name:?} that the catalog does not list, so its status and \
                 exit code would be undefined"
            );
        }
    }

    /// The invocable spellings, one per leaf command.
    ///
    /// A subcommand with children (`release`) is a namespace, not something a
    /// user can run, so it is not a catalogue row. Its leaves (`release verify`)
    /// are. Namespaces are therefore descended into and never reported.
    fn leaf_subcommand_names() -> Vec<String> {
        fn walk(cmd: &clap::Command, prefix: Option<String>, out: &mut Vec<String>) {
            for sub in cmd.get_subcommands() {
                let name = match &prefix {
                    Some(parent) => format!("{parent} {}", sub.get_name()),
                    None => sub.get_name().to_string(),
                };
                if sub.get_subcommands().next().is_some() {
                    walk(sub, Some(name), out);
                } else {
                    out.push(name);
                }
            }
        }
        let cmd = Cli::command();
        let mut out = Vec::new();
        walk(&cmd, None, &mut out);
        out
    }

    #[test]
    fn colons_survive_into_the_subcommand_names() {
        // This is the whole reason clap was chosen over a hand-rolled parser:
        // `make:module` and `route:list` must keep working verbatim.
        let cmd = Cli::command();
        let names: Vec<&str> = cmd.get_subcommands().map(|s| s.get_name()).collect();
        for required in [
            "make:module",
            "route:list",
            "config:show",
            "release:inspect",
        ] {
            assert!(
                names.contains(&required),
                "subcommand {required:?} missing; clap has {names:?}"
            );
        }
    }

    #[test]
    fn release_verify_keeps_its_two_word_spelling() {
        let cmd = Cli::command();
        let release = cmd
            .get_subcommands()
            .find(|s| s.get_name() == "release")
            .expect("release subcommand");
        let names: Vec<&str> = release.get_subcommands().map(|s| s.get_name()).collect();
        assert!(names.contains(&"verify"), "release has {names:?}");
    }

    #[test]
    fn an_unknown_command_is_a_usage_error() {
        // `try_parse_from` is what the real parser runs; assert the error kind
        // rather than only that it failed, because "failed" is not the contract.
        let err = Cli::try_parse_from(["kelson", "bogus"]).expect_err("bogus must not parse");
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidSubcommand);
        assert_eq!(err.exit_code(), i32::from(codes::USAGE));
    }

    #[test]
    fn missing_required_value_is_a_usage_error() {
        let err = Cli::try_parse_from(["kelson", "release"]).expect_err("release needs a verb");
        assert_eq!(err.exit_code(), i32::from(codes::USAGE));
    }

    #[test]
    fn global_flags_parse_before_and_after_the_subcommand() {
        for argv in [
            vec!["kelson", "--json", "--dry-run", "about"],
            vec!["kelson", "about", "--json", "--dry-run"],
        ] {
            let cli = Cli::try_parse_from(&argv).expect("global flags are global");
            assert!(cli.global.json);
            assert!(cli.global.dry_run);
        }
    }

    #[test]
    fn help_and_version_are_success() {
        for argv in [vec!["kelson", "--help"], vec!["kelson", "--version"]] {
            let err = Cli::try_parse_from(&argv).expect_err("help/version stop parsing");
            assert!(
                matches!(
                    err.kind(),
                    clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
                ),
                "{} produced {:?}",
                argv.join(" "),
                err.kind()
            );
            assert_eq!(err.exit_code(), 0, "help/version must exit 0");
        }
    }

    #[test]
    fn evidence_codes_map_to_distinct_documented_exits() {
        assert_eq!(code_for_evidence("ERR_INVALID_NAME"), codes::USAGE);
        assert_eq!(code_for_evidence("ERR_FILE_EXISTS"), codes::REFUSED);
        assert_eq!(code_for_evidence("ERR_PATH_TRAVERSAL"), codes::REFUSED);
        assert_eq!(
            code_for_evidence("ERR_NOT_FOUND"),
            codes::NOT_IMPLEMENTED_OR_NOT_FOUND
        );
        assert_eq!(
            code_for_evidence("ERR_TRUST_ROOT"),
            codes::VERIFICATION_FAILED
        );
        assert_eq!(
            code_for_evidence("something-else"),
            codes::DEPENDENCY_MISSING
        );
    }
}
