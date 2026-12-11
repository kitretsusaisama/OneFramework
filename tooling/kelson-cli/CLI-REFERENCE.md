# `kelson` CLI reference

<!-- Generated from tooling/kelson-cli/src/catalog.rs by
     `cargo test -p kelson-cli reference_document_matches_the_catalogue -- --nocapture`.
     Edit the catalogue, not this file. -->

This is the CLI reference RFC §9.6 asks for. Every command is listed with
its synopsis, its flags, the exit codes it can return, and its
`implementation_status`.

> `implementation_status` is emitted in every JSON body. `STATIC_DEMO`
> means the payload is a fixed illustrative example, not a measurement.
> `NOT_IMPLEMENTED` means the command is recognised and routed but does
> nothing. Both exit `3`, so a script cannot mistake either for an answer.

## Global flags

| Flag | Meaning |
|---|---|
| `--json` | Emit machine-readable JSON (the default) |
| `--no-interaction` | Never prompt; fail instead of asking |
| `--dry-run` | Plan only; write zero bytes |
| `--help` | Print help and exit 0 |
| `--version` | Print the CLI version and exit 0 |

## Exit codes

| Code | Name | Meaning |
|---:|---|---|
| 0 | `OK` | The command completed and measured what it reported. |
| 2 | `USAGE` | Bad command line: unknown command, missing argument, bad flag. |
| 3 | `NOT_IMPLEMENTED_OR_NOT_FOUND` | Recognised command with no behaviour behind it, or the named thing does not exist. |
| 4 | `REFUSED` | Refused to act: unsafe name, destination escaping the parent, or a non-empty destination without --force. |
| 5 | `DEPENDENCY_MISSING` | A prerequisite is absent or malformed: toolchain, wasm target, application.toml, DATABASE_URL, APP_KEY. |
| 6 | `VERIFICATION_FAILED` | Verification ran and failed: signature, digest, or trust root. |

## `implementation_status` vocabulary

| Status | Meaning |
|---|---|
| `MISSING` | no implementation symbol found anywhere in source |
| `DESIGNED_ONLY` | a schema or spec exists but no implementation |
| `PROTOTYPE` | implementation exists, zero test functions |
| `IMPLEMENTED_UNVERIFIED` | implementation and tests exist, no recorded run |
| `IMPLEMENTED_VERIFIED` | implementation, tests, and a recorded passing run |
| `BLOCKED` | implementation exists but a known gate prevents use |
| `STATIC_DEMO` | output is a fixed illustrative example, not a measurement |
| `NOT_IMPLEMENTED` | recognised command, no behaviour behind it |

## Status distribution

| Status | Commands |
|---|---:|
| `IMPLEMENTED_UNVERIFIED` | 22 |
| `STATIC_DEMO` | 20 |
| `NOT_IMPLEMENTED` | 6 |
| **total** | **48** |

## Commands

### `new`

Create a new KELSON application from a starter profile.

```
kelson new <name> [--profile <p>] [--starter <s@channel>] [--force] [--dry-run]
```

- **Flags:** --profile, --starter, --force, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:controller`

Generate a controller.

```
kelson make:controller <Name> [--resource] [--dry-run]
```

- **Flags:** --resource, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:model`

Generate a model and optional migration.

```
kelson make:model <Name> [--migration|-m] [--dry-run]
```

- **Flags:** --migration, -m, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:module`

Generate a module crate tree.

```
kelson make:module <Name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:migration`

Generate a SQL migration pair.

```
kelson make:migration <name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:job`

Generate a queue job.

```
kelson make:job <Name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:event`

Generate a domain event.

```
kelson make:event <Name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:policy`

Generate an authorization policy.

```
kelson make:policy <Name> [--model <M>] [--resource <r>] [--dry-run]
```

- **Flags:** --model, --resource, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:form`

Generate a form.

```
kelson make:form <Name> [--model <M>] [--api] [--dry-run]
```

- **Flags:** --model, --api, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:test`

Generate a test in the unit/integration/e2e suite.

```
kelson make:test <Name> [--type unit|integration|e2e] [--dry-run]
```

- **Flags:** --type, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:contract`

Generate a synchronised Rust + TypeScript contract.

```
kelson make:contract <Name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:agent`

Generate an autonomous agent.

```
kelson make:agent <Name> [--model <M>] [--force] [--dry-run]
```

- **Flags:** --model, --force, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:tool`

Generate an agent tool.

```
kelson make:tool <Name> [--operation <o>] [--capability <c>] [--force] [--dry-run]
```

- **Flags:** --operation, --capability, --force, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:mcp`

Generate an MCP server manifest.

```
kelson make:mcp <Name> [--force] [--dry-run]
```

- **Flags:** --force, --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:middleware`

Generate an HTTP middleware.

```
kelson make:middleware <Name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `make:seeder`

Generate a database seeder.

```
kelson make:seeder <Name> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `check`

Validate application.toml and resolve its capability graph.

```
kelson check
```

- **Flags:** global flags only
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `doctor`

Check the toolchain, wasm target, application.toml and env shape.

```
kelson doctor
```

- **Flags:** global flags only
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `explain`

Look up an ADR or gate by id across every ADR directory.

```
kelson explain <id>
```

- **Flags:** global flags only
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `config:show`

Read application.toml and print it with secrets redacted.

```
kelson config:show
```

- **Flags:** global flags only
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `release verify`

Verify an install manifest's signatures against the trust root.

```
kelson release verify <install-manifest.json>
```

- **Flags:** global flags only
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `release:inspect`

Open a release manifest and report what is actually in it.

```
kelson release:inspect <manifest.json>
```

- **Flags:** global flags only
- **`implementation_status`:** `IMPLEMENTED_UNVERIFIED`
- **Exit codes:** 0, 2

### `about`

Report the framework version from Cargo.toml and the declared driver surface.

```
kelson about
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `dev`

Report which classes are hot-reloadable.

```
kelson dev
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `route:list`

List application routes (example table; no router is introspected).

```
kelson route:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `migrate:status`

Show migration state (example batch; no database is queried).

```
kelson migrate:status
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `agent:list`

List registered agents (example registry).

```
kelson agent:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `tool:list`

List registered tools (example registry).

```
kelson tool:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `workflow:list`

List durable workflows (example registry).

```
kelson workflow:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `generation:list`

List runtime generations (example fleet).

```
kelson generation:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `rollout:status`

Show rollout status (example environment).

```
kelson rollout:status
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `infra:providers`

List qualified infrastructure providers (declared capability matrix).

```
kelson infra:providers
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `infra:inventory`

Summarise infrastructure inventory (example snapshot).

```
kelson infra:inventory
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `placement:explain`

Explain a placement decision (example decision).

```
kelson placement:explain <workload>
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `edge:list`

List edge nodes (example fleet).

```
kelson edge:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `data:catalog`

List registered datasets (example catalog).

```
kelson data:catalog
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `data:products`

List data products (example catalog).

```
kelson data:products
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `query:explain`

Explain a federated query plan (example plan).

```
kelson query:explain <name>
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `lineage:trace`

Trace lineage for an artifact (example trace).

```
kelson lineage:trace <artifact>
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `extension:list`

List installed extensions (example registry).

```
kelson extension:list
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `extension:inspect`

Inspect an extension manifest (example manifest).

```
kelson extension:inspect <id>
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `extension:permissions`

Show extension permission grants (example grants).

```
kelson extension:permissions <id>
```

- **Flags:** global flags only
- **`implementation_status`:** `STATIC_DEMO`
- **Exit codes:** 2, 3

### `serve`

Start the application HTTP server. Binds no socket; not implemented.

```
kelson serve [--host <h>] [--port <p>] [--dry-run]
```

- **Flags:** --host, --port, --dry-run
- **`implementation_status`:** `NOT_IMPLEMENTED`
- **Exit codes:** 2, 3

### `queue:work`

Run a queue worker. Starts no worker; not implemented.

```
kelson queue:work [--queue <name>] [--dry-run]
```

- **Flags:** --queue, --dry-run
- **`implementation_status`:** `NOT_IMPLEMENTED`
- **Exit codes:** 2, 3

### `migrate:rollback`

Roll back migrations. Touches no database; not implemented.

```
kelson migrate:rollback [--step <n>] [--dry-run]
```

- **Flags:** --step, --dry-run
- **`implementation_status`:** `NOT_IMPLEMENTED`
- **Exit codes:** 2, 3

### `event:replay`

Replay historical events. Replays nothing; not implemented.

```
kelson event:replay [--mode <m>] [--tenant <t>] [--dry-run]
```

- **Flags:** --mode, --tenant, --dry-run
- **`implementation_status`:** `NOT_IMPLEMENTED`
- **Exit codes:** 2, 3

### `worker:drain`

Drain a worker under lease fencing. Contacts nothing; not implemented.

```
kelson worker:drain [--worker <id>] [--dry-run]
```

- **Flags:** --worker, --dry-run
- **`implementation_status`:** `NOT_IMPLEMENTED`
- **Exit codes:** 2, 3

### `rollout:rollback`

Roll back a fleet environment. Reaches no control plane; not implemented.

```
kelson rollout:rollback <environment> [--dry-run]
```

- **Flags:** --dry-run
- **`implementation_status`:** `NOT_IMPLEMENTED`
- **Exit codes:** 2, 3

