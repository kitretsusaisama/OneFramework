//! The command catalogue: one row per command, the single authority for
//! `implementation_status`, synopsis, flags and exit codes.
//!
//! Three consumers read this table:
//!
//! * `src/main.rs` stamps the status onto every emitted document, so a command
//!   cannot quietly claim to be implemented by returning a document;
//! * `tests/cli_tests.rs` asserts the table covers every clap subcommand and that
//!   every status is drawn from the documented vocabulary;
//! * `CLI-REFERENCE.md` is generated from it and a test asserts the checked-in
//!   file still matches, so the documented statuses cannot drift from the code.
//!
//! Keeping the status here rather than in each handler is deliberate. The
//! previous code had no status at all and 28 commands emitted hardcoded JSON
//! indistinguishable from a measurement; a reader had no way to tell.

use crate::status::ImplementationStatus;

/// One command row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// The exact invocation spelling, including colons and spaces.
    pub name: &'static str,
    /// One line: what it is for.
    pub summary: &'static str,
    /// Synopsis with placeholders.
    pub synopsis: &'static str,
    /// Flags this command accepts beyond the global ones, comma-separated.
    pub flags: &'static str,
    /// What it really does today.
    pub status: ImplementationStatus,
}

impl CommandSpec {
    /// The exit code this command returns on success, derived from its status.
    ///
    /// A `STATIC_DEMO` or `NOT_IMPLEMENTED` command does not return `0`: its
    /// output is not an answer, and a script must not treat it as one.
    pub fn success_exit(&self) -> u8 {
        match self.status {
            ImplementationStatus::NotImplemented | ImplementationStatus::StaticDemo => {
                crate::exit::NOT_IMPLEMENTED_OR_NOT_FOUND
            }
            _ => crate::exit::OK,
        }
    }
}

/// Global flags every command accepts. Documented once, in the reference.
pub const GLOBAL_FLAGS: &[(&str, &str)] = &[
    ("--json", "Emit machine-readable JSON (the default)"),
    ("--no-interaction", "Never prompt; fail instead of asking"),
    ("--dry-run", "Plan only; write zero bytes"),
    ("--help", "Print help and exit 0"),
    ("--version", "Print the CLI version and exit 0"),
];

/// The documented exit codes.
pub const EXIT_CODES: &[(u8, &str, &str)] = &[
    (0, "OK", "The command completed and measured what it reported."),
    (2, "USAGE", "Bad command line: unknown command, missing argument, bad flag."),
    (
        3,
        "NOT_IMPLEMENTED_OR_NOT_FOUND",
        "Recognised command with no behaviour behind it, or the named thing does not exist.",
    ),
    (
        4,
        "REFUSED",
        "Refused to act: unsafe name, destination escaping the parent, or a non-empty destination without --force.",
    ),
    (
        5,
        "DEPENDENCY_MISSING",
        "A prerequisite is absent or malformed: toolchain, wasm target, application.toml, DATABASE_URL, APP_KEY.",
    ),
    (
        6,
        "VERIFICATION_FAILED",
        "Verification ran and failed: signature, digest, or trust root.",
    ),
];

/// Every command, in the order the help groups them.
///
/// "Measured" means the command reads something real from disk or from the
/// toolchain and reports it. "Static demo" means the body is a fixed example.
pub const COMMANDS: &[CommandSpec] = &[
    // ---- project creation -------------------------------------------------
    CommandSpec {
        name: "new",
        summary: "Create a new KELSON application from a starter profile.",
        synopsis: "kelson new <name> [--profile <p>] [--starter <s@channel>] [--force] [--dry-run]",
        flags: "--profile, --starter, --force, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    // ---- code generation (real: each writes a file) ------------------------
    CommandSpec {
        name: "make:controller",
        summary: "Generate a controller.",
        synopsis: "kelson make:controller <Name> [--resource] [--dry-run]",
        flags: "--resource, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:model",
        summary: "Generate a model and optional migration.",
        synopsis: "kelson make:model <Name> [--migration|-m] [--dry-run]",
        flags: "--migration, -m, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:module",
        summary: "Generate a module crate tree.",
        synopsis: "kelson make:module <Name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:migration",
        summary: "Generate a SQL migration pair.",
        synopsis: "kelson make:migration <name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:job",
        summary: "Generate a queue job.",
        synopsis: "kelson make:job <Name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:event",
        summary: "Generate a domain event.",
        synopsis: "kelson make:event <Name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:policy",
        summary: "Generate an authorization policy.",
        synopsis: "kelson make:policy <Name> [--model <M>] [--resource <r>] [--dry-run]",
        flags: "--model, --resource, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:form",
        summary: "Generate a form.",
        synopsis: "kelson make:form <Name> [--model <M>] [--api] [--dry-run]",
        flags: "--model, --api, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:test",
        summary: "Generate a test in the unit/integration/e2e suite.",
        synopsis: "kelson make:test <Name> [--type unit|integration|e2e] [--dry-run]",
        flags: "--type, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:contract",
        summary: "Generate a synchronised Rust + TypeScript contract.",
        synopsis: "kelson make:contract <Name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:agent",
        summary: "Generate an autonomous agent.",
        synopsis: "kelson make:agent <Name> [--model <M>] [--force] [--dry-run]",
        flags: "--model, --force, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:tool",
        summary: "Generate an agent tool.",
        synopsis:
            "kelson make:tool <Name> [--operation <o>] [--capability <c>] [--force] [--dry-run]",
        flags: "--operation, --capability, --force, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:mcp",
        summary: "Generate an MCP server manifest.",
        synopsis: "kelson make:mcp <Name> [--force] [--dry-run]",
        flags: "--force, --dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:middleware",
        summary: "Generate an HTTP middleware.",
        synopsis: "kelson make:middleware <Name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "make:seeder",
        summary: "Generate a database seeder.",
        synopsis: "kelson make:seeder <Name> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::ImplementedUnverified,
    },
    // ---- measurement commands (read real files) ---------------------------
    CommandSpec {
        name: "check",
        summary: "Validate application.toml and resolve its capability graph.",
        synopsis: "kelson check",
        flags: "",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "doctor",
        summary: "Check the toolchain, wasm target, application.toml and env shape.",
        synopsis: "kelson doctor",
        flags: "",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "explain",
        summary: "Look up an ADR or gate by id across every ADR directory.",
        synopsis: "kelson explain <id>",
        flags: "",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "config:show",
        summary: "Read application.toml and print it with secrets redacted.",
        synopsis: "kelson config:show",
        flags: "",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "release verify",
        summary: "Verify an install manifest's signatures against the trust root.",
        synopsis: "kelson release verify <install-manifest.json>",
        flags: "",
        status: ImplementationStatus::ImplementedUnverified,
    },
    CommandSpec {
        name: "release:inspect",
        summary: "Open a release manifest and report what is actually in it.",
        synopsis: "kelson release:inspect <manifest.json>",
        flags: "",
        status: ImplementationStatus::ImplementedUnverified,
    },
    // ---- static demos: fixed illustrative output --------------------------
    CommandSpec {
        name: "about",
        summary: "Report the framework version from Cargo.toml and the declared driver surface.",
        synopsis: "kelson about",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "dev",
        summary: "Report which classes are hot-reloadable.",
        synopsis: "kelson dev",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "route:list",
        summary: "List application routes (example table; no router is introspected).",
        synopsis: "kelson route:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "migrate:status",
        summary: "Show migration state (example batch; no database is queried).",
        synopsis: "kelson migrate:status",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "agent:list",
        summary: "List registered agents (example registry).",
        synopsis: "kelson agent:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "tool:list",
        summary: "List registered tools (example registry).",
        synopsis: "kelson tool:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "workflow:list",
        summary: "List durable workflows (example registry).",
        synopsis: "kelson workflow:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "generation:list",
        summary: "List runtime generations (example fleet).",
        synopsis: "kelson generation:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "rollout:status",
        summary: "Show rollout status (example environment).",
        synopsis: "kelson rollout:status",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "infra:providers",
        summary: "List qualified infrastructure providers (declared capability matrix).",
        synopsis: "kelson infra:providers",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "infra:inventory",
        summary: "Summarise infrastructure inventory (example snapshot).",
        synopsis: "kelson infra:inventory",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "placement:explain",
        summary: "Explain a placement decision (example decision).",
        synopsis: "kelson placement:explain <workload>",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "edge:list",
        summary: "List edge nodes (example fleet).",
        synopsis: "kelson edge:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "data:catalog",
        summary: "List registered datasets (example catalog).",
        synopsis: "kelson data:catalog",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "data:products",
        summary: "List data products (example catalog).",
        synopsis: "kelson data:products",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "query:explain",
        summary: "Explain a federated query plan (example plan).",
        synopsis: "kelson query:explain <name>",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "lineage:trace",
        summary: "Trace lineage for an artifact (example trace).",
        synopsis: "kelson lineage:trace <artifact>",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "extension:list",
        summary: "List installed extensions (example registry).",
        synopsis: "kelson extension:list",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "extension:inspect",
        summary: "Inspect an extension manifest (example manifest).",
        synopsis: "kelson extension:inspect <id>",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    CommandSpec {
        name: "extension:permissions",
        summary: "Show extension permission grants (example grants).",
        synopsis: "kelson extension:permissions <id>",
        flags: "",
        status: ImplementationStatus::StaticDemo,
    },
    // ---- not implemented: the command reads an intent and acts on nothing --
    CommandSpec {
        name: "serve",
        summary: "Start the application HTTP server. Binds no socket; not implemented.",
        synopsis: "kelson serve [--host <h>] [--port <p>] [--dry-run]",
        flags: "--host, --port, --dry-run",
        status: ImplementationStatus::NotImplemented,
    },
    CommandSpec {
        name: "queue:work",
        summary: "Run a queue worker. Starts no worker; not implemented.",
        synopsis: "kelson queue:work [--queue <name>] [--dry-run]",
        flags: "--queue, --dry-run",
        status: ImplementationStatus::NotImplemented,
    },
    CommandSpec {
        name: "migrate:rollback",
        summary: "Roll back migrations. Touches no database; not implemented.",
        synopsis: "kelson migrate:rollback [--step <n>] [--dry-run]",
        flags: "--step, --dry-run",
        status: ImplementationStatus::NotImplemented,
    },
    CommandSpec {
        name: "event:replay",
        summary: "Replay historical events. Replays nothing; not implemented.",
        synopsis: "kelson event:replay [--mode <m>] [--tenant <t>] [--dry-run]",
        flags: "--mode, --tenant, --dry-run",
        status: ImplementationStatus::NotImplemented,
    },
    CommandSpec {
        name: "worker:drain",
        summary: "Drain a worker under lease fencing. Contacts nothing; not implemented.",
        synopsis: "kelson worker:drain [--worker <id>] [--dry-run]",
        flags: "--worker, --dry-run",
        status: ImplementationStatus::NotImplemented,
    },
    CommandSpec {
        name: "rollout:rollback",
        summary: "Roll back a fleet environment. Reaches no control plane; not implemented.",
        synopsis: "kelson rollout:rollback <environment> [--dry-run]",
        flags: "--dry-run",
        status: ImplementationStatus::NotImplemented,
    },
];

/// Look up a command by its invocation spelling.
pub fn find(name: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|spec| spec.name == name)
}

/// The status for a command, or `NOT_IMPLEMENTED` when it is not in the table.
///
/// Failing closed here matters: a command that is dispatched but missing from the
/// catalogue must not inherit an "implemented" label.
pub fn status_for(name: &str) -> ImplementationStatus {
    find(name)
        .map(|spec| spec.status)
        .unwrap_or(ImplementationStatus::NotImplemented)
}

/// Distribution of statuses, for the reference doc and the report.
pub fn distribution() -> Vec<(ImplementationStatus, usize)> {
    let mut out: Vec<(ImplementationStatus, usize)> = Vec::new();
    for status in ImplementationStatus::ALL {
        let count = COMMANDS.iter().filter(|c| c.status == *status).count();
        if count > 0 {
            out.push((*status, count));
        }
    }
    out.sort_by_key(|(status, _)| *status);
    out
}

/// Render `CLI-REFERENCE.md`. A test asserts the checked-in copy matches.
pub fn render_reference() -> String {
    let mut out = String::new();
    out.push_str("# `kelson` CLI reference\n\n");
    out.push_str(
        "<!-- Generated from tooling/kelson-cli/src/catalog.rs by\n     \
         `cargo test -p kelson-cli reference_document_matches_the_catalogue -- --nocapture`.\n     \
         Edit the catalogue, not this file. -->\n\n",
    );
    out.push_str(
        "This is the CLI reference RFC §9.6 asks for. Every command is listed with\n\
         its synopsis, its flags, the exit codes it can return, and its\n\
         `implementation_status`.\n\n",
    );
    out.push_str(
        "> `implementation_status` is emitted in every JSON body. `STATIC_DEMO`\n\
         > means the payload is a fixed illustrative example, not a measurement.\n\
         > `NOT_IMPLEMENTED` means the command is recognised and routed but does\n\
         > nothing. Both exit `3`, so a script cannot mistake either for an answer.\n\n",
    );

    out.push_str("## Global flags\n\n| Flag | Meaning |\n|---|---|\n");
    for (flag, meaning) in GLOBAL_FLAGS {
        out.push_str(&format!("| `{flag}` | {meaning} |\n"));
    }

    out.push_str("\n## Exit codes\n\n| Code | Name | Meaning |\n|---:|---|---|\n");
    for (code, name, meaning) in EXIT_CODES {
        out.push_str(&format!("| {code} | `{name}` | {meaning} |\n"));
    }

    out.push_str("\n## `implementation_status` vocabulary\n\n| Status | Meaning |\n|---|---|\n");
    for (token, meaning) in [
        (
            "MISSING",
            "no implementation symbol found anywhere in source",
        ),
        (
            "DESIGNED_ONLY",
            "a schema or spec exists but no implementation",
        ),
        ("PROTOTYPE", "implementation exists, zero test functions"),
        (
            "IMPLEMENTED_UNVERIFIED",
            "implementation and tests exist, no recorded run",
        ),
        (
            "IMPLEMENTED_VERIFIED",
            "implementation, tests, and a recorded passing run",
        ),
        (
            "BLOCKED",
            "implementation exists but a known gate prevents use",
        ),
        (
            "STATIC_DEMO",
            "output is a fixed illustrative example, not a measurement",
        ),
        (
            "NOT_IMPLEMENTED",
            "recognised command, no behaviour behind it",
        ),
    ] {
        out.push_str(&format!("| `{token}` | {meaning} |\n"));
    }

    out.push_str("\n## Status distribution\n\n| Status | Commands |\n|---|---:|\n");
    for (status, count) in distribution() {
        out.push_str(&format!("| `{}` | {count} |\n", status.as_str()));
    }
    out.push_str(&format!("| **total** | **{}** |\n", COMMANDS.len()));

    out.push_str("\n## Commands\n\n");
    for spec in COMMANDS {
        out.push_str(&format!("### `{}`\n\n", spec.name));
        out.push_str(&format!("{}\n\n", spec.summary));
        out.push_str(&format!("```\n{}\n```\n\n", spec.synopsis));
        out.push_str(&format!(
            "- **Flags:** {}\n",
            if spec.flags.is_empty() {
                "global flags only"
            } else {
                spec.flags
            }
        ));
        out.push_str(&format!(
            "- **`implementation_status`:** `{}`\n",
            spec.status.as_str()
        ));
        let mut codes = vec![spec.success_exit(), crate::exit::USAGE];
        if spec.status == ImplementationStatus::NotImplemented
            || spec.status == ImplementationStatus::StaticDemo
        {
            codes.push(crate::exit::NOT_IMPLEMENTED_OR_NOT_FOUND);
        }
        codes.sort_unstable();
        codes.dedup();
        out.push_str(&format!(
            "- **Exit codes:** {}\n\n",
            codes
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_has_no_duplicate_names() {
        let mut seen = std::collections::BTreeSet::new();
        for spec in COMMANDS {
            assert!(seen.insert(spec.name), "duplicate command {:?}", spec.name);
        }
    }

    #[test]
    fn every_status_is_in_the_documented_vocabulary() {
        for spec in COMMANDS {
            let token = spec.status.as_str();
            assert!(
                [
                    "MISSING",
                    "DESIGNED_ONLY",
                    "PROTOTYPE",
                    "IMPLEMENTED_UNVERIFIED",
                    "IMPLEMENTED_VERIFIED",
                    "BLOCKED",
                    "STATIC_DEMO",
                    "NOT_IMPLEMENTED"
                ]
                .contains(&token),
                "{} has undocumented status {token}",
                spec.name
            );
        }
    }

    #[test]
    fn unimplemented_commands_do_not_exit_zero() {
        for spec in COMMANDS {
            if spec.status == ImplementationStatus::NotImplemented
                || spec.status == ImplementationStatus::StaticDemo
            {
                assert_eq!(
                    spec.success_exit(),
                    crate::exit::NOT_IMPLEMENTED_OR_NOT_FOUND,
                    "{} is {} but would exit 0",
                    spec.name,
                    spec.status.as_str()
                );
            }
        }
    }

    #[test]
    fn no_command_claims_to_be_verified() {
        // The only recorded run is a local `cargo test`; nothing in this CLI has
        // been run against a real dependency, so `IMPLEMENTED_VERIFIED` would be
        // a claim the repository cannot back.
        for spec in COMMANDS {
            assert_ne!(
                spec.status,
                ImplementationStatus::ImplementedVerified,
                "{} claims IMPLEMENTED_VERIFIED",
                spec.name
            );
        }
    }
}
