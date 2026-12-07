# CLI — every `kelson` subcommand

The product CLI lives in `tooling/kelson-cli` (binary `kelson`). A **separate**
console, `tooling/keel-console`, provides deeper operator commands and is built
as its own binary. This page covers the `kelson` product CLI; the console's
surface is noted at the end.

## Invocation

```bash
kelson <command> [--dry-run] [--force] [--json]
```

Ephemeral commands print JSON. `--json` is accepted for consistency; most
commands are already JSON.

## Project generation

| Command | Produces |
|---|---|
| `new` | A complete new project from the embedded templates |
| `make:controller` | A controller |
| `make:model` | A data model |
| `make:migration` | A migration |
| `make:module` | A module scaffold, including `module.toml` |
| `make:job` | A durable job |
| `make:event` | An event declaration |
| `make:policy` | A policy |
| `make:form` | A request form / validation set |
| `make:test` | A test scaffold |
| `make:contract` | A contract |
| `make:agent` | An AI agent definition |
| `make:tool` | An AI tool bound to an operation |
| `make:mcp` | An MCP tool manifest |
| `make:middleware` | A middleware |
| `make:seeder` | A seeder |

All generators accept `--dry-run` (show without writing) and `--force`
(overwrite an existing target).

## Diagnostics

| Command | Reports |
|---|---|
| `doctor` | Toolchain, configuration, environment health |
| `check` | Project-level diagnostics |
| `explain <id>` | Explanation of a diagnostic or decision by id |
| `dev` | The execution classes this build supports |
| `about` | Build/version information |
| `config:show` | The effective configuration |

## Runtime and operations

| Command | Effect |
|---|---|
| `serve` | Start the application server |
| `queue:work` | Run a queue worker |
| `worker:drain` | Drain a named worker |
| `migrate:status` | Applied vs pending migrations |
| `migrate:rollback` | Roll back the last batch |
| `route:list` | Every declared route |
| `event:replay` | Replay events for a tenant (accepts `--dry-run`) |
| `workflow:list` | Declared workflows |
| `tool:list` | Registered AI tools |
| `agent:list` | Registered agents |

## Inspection

| Command | Shows |
|---|---|
| `generation:list` | Runtime generations |
| `rollout:status` / `rollout:rollback` | Rollout state; roll back an environment |
| `release:inspect <manifest>` | Inspect a release manifest |
| `release verify <install-manifest.json>` | Verify a release's integrity (the only `verify`) |
| `infra:providers` / `infra:inventory` | Infrastructure providers and inventory |
| `placement:explain <workload>` | Why a workload is placed where it is |
| `edge:list` | Edge routes |
| `data:catalog` / `data:products` | Data catalog and products |
| `query:explain <name>` | Explain a named query |
| `lineage:trace <artifact>` | Trace an artifact's lineage |
| `extension:list` | Installed extensions |
| `extension:inspect <id>` / `extension:permissions <id>` | One extension's shape and permissions |

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `FAILURE` (1) | The command ran and reported a failure — details are JSON on stderr |

Errors are structured (`CliDiagnostic`) rather than plain text, so a script can
branch on the code and category.

## The deeper console

`tooling/keel-console` is the operator CLI and is not the same binary. It
carries the maintenance, keys, queues, and parity surface used by operators.
See [`03-operate/`](../03-operate/README.md).

## Common `just` wrappers

The repository's `justfile` wraps the most-used combinations:

| Recipe | Does |
|---|---|
| `just dev` | `docker compose up -d` + run the demo host |
| `just check` | Workspace check, cache-size, tests, dep-rules |
| `just verify` | Full gate bundle incl. gates + graph-coverage |
| `just test` | `cargo nextest` over the workspace, into the test target dir |
| `just lint` | `cargo clippy --workspace -- -D warnings` |
| `just fmt` | `cargo fmt --all` |
| `just cache-size` | The build-cache budget gate |
