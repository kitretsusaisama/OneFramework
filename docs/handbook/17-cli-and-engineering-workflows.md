# 17. CLI and engineering workflows

## 17.1 Two command-line surfaces

The repository contains a standalone `kelson-cli` (`tooling/kelson-cli`) and an operator/developer console package (`tooling/keel-console`). Their functions overlap in places but they are not interchangeable. `tooling/kelson-cli/src/main.rs` is the current dispatch authority for the standalone CLI; package/source behavior should be checked before documenting exact output or operational side effects.

## 17.2 Standalone `kelson` command families

The current dispatcher contains the following command names. They are listed by
family only. **The right-hand column states what the handler did at the DX-0
baseline commit `4f97196`**, where `docs/engineering/dx-001/03-cli-capability-matrix.md`
and `tools/dx001/cli_audit.json` classified 27 of the 48 commands `STATIC_DEMO`:
they emitted a fixed JSON document regardless of their arguments. (The audit's
summary line says 28 and counts `IMPLEMENTED` as 15; its per-command
enumeration, which re-counts to 48 rows with no duplicates, lists 27 and 16.
The enumeration is the authority; the discrepancy is in the summary roll-up.)

**That correction is in flight** under the DX-0 programme (T2). The CLI source
is being rewritten to a `clap` front end with real exit codes and an
`implementation_status` field on every command, so a specific row below may
already be out of date. Do not read a command's presence in this table, in the
usage string, or in `--help` as a working capability: check the handler or
`kelson <command>` and read its exit code. What has *not* changed is the rule —
a command that prints plausible JSON is not evidence that the work happened.

| Command family | Examples | What it did at `4f97196` |
|---|---|---|
| Project creation | `kelson new <app> [--profile] [--starter]` | **Real writes.** Writes 10 files and the result compiles — as a plain Axum app with no KELSON dependency. No name validation, no destination check, silent overwrite; `--starter` is parsed and discarded. |
| Code generation | `make:controller`, `make:model`, `make:module`, `make:migration`, `make:job`, `make:event`, `make:policy`, `make:form`, `make:test`, `make:contract`, `make:agent`, `make:tool`, `make:mcp`, `make:middleware`, `make:seeder` | **Real writes**, `--dry-run` honoured. The emitted modules name crates the generated project does not depend on, so they do not compile in place. |
| Local inspection | `about`, `config:show`, `route:list`, `dev`, `check`, `doctor`, `explain <id>` | `check` and `explain` did real reads. `doctor` was two `Path::exists()` probes. `route:list` returned 4 hardcoded routes; `about` returned a hardcoded `"0.1.0"`; `config:show` fabricated a document when no `application.toml` was present; `dev` was a static demo. |
| App and worker | `serve`, `queue:work [--queue]`, `worker:drain [--worker]` | **`STATIC_DEMO`, all three.** `serve` bound no socket and exited after printing `"status": "running"`. No worker existed. |
| Database | `migrate:status`, `migrate:rollback [--step]` | **`STATIC_DEMO`.** `migrate:status` reported 3 migrations all `ran: true`; no database was consulted. Nothing was rolled back. |
| Events and workflows | `event:replay [--mode] [--tenant]`, `workflow:list`, `agent:list`, `tool:list` | **`STATIC_DEMO`.** Fixed documents. |
| Runtime and rollout | `generation:list`, `rollout:status`, `rollout:rollback <env>` | **`STATIC_DEMO`.** Fixed documents; no rollout was requested or observed. |
| Release | `release:inspect <manifest>`, `release verify <install-manifest>` | `release verify` did a real trust-root load and signature check (untested). **`release:inspect` was `STATIC_DEMO` and the most dangerous command in the crate: it answered `"status": "APPROVED"`, `"verified_signatures": 2`, `"trust_root_valid": true` for any filename, including one that does not exist.** |
| Infrastructure | `infra:providers`, `infra:inventory`, `placement:explain`, `edge:list` | **`STATIC_DEMO`.** Fixed documents. |
| Data | `data:catalog`, `data:products`, `query:explain`, `lineage:trace` | **`STATIC_DEMO`.** Fixed documents. |
| Extension | `extension:list`, `extension:inspect <id>`, `extension:permissions <id>` | **`STATIC_DEMO`.** Fixed documents. |

At `4f97196` the dispatcher recognized `--dry-run` only for the handlers that
received it (`new` and the generators). It did **not** parse `--json`
(advertised in the usage string, never parsed), did not implement
`--no-interaction`, and did not dispatch `--help` or `--version` — unknown
commands and `--help` fell through to the usage arm and **exited 0**. Exit codes
were exactly `{0, 1}`, so a usage error was indistinguishable from success.
RFC §9.4/§9.5 commands that did not exist at all included `build`, `test`,
`migrate run`, `deploy`, `doctor --production` and the whole
`upgrade check|plan|apply|verify` flow.

The correction of this surface is in flight under T2 in the DX-0 programme.
Until it lands **and its tests run**, the table above is the last measured
description of the CLI — and a rewritten command is not a verified one until a
test proves the new behaviour.

## 17.3 Useful project workflows

### Create a starter project

```bash
kelson new clinic-platform --profile starter --starter minimal@stable
```

At `4f97196` this wrote a project that compiles and serves `/` and `/health` —
but as a plain Axum application: its `Cargo.toml` depended on `tokio`, `axum`,
`serde` and `serde_json` and on **no KELSON crate**, so none of the framework's
capabilities were reachable from it. That gap is the DX-0 baseline's headline
finding and is being closed under T4; verify the generated `Cargo.toml` yourself
rather than assuming either state. `--starter minimal@stable` was accepted and
then discarded (the identity written into `.kelson/starter.lock` was a constant),
and `--profile` here is the CLI's own `starter/saas/business/enterprise`
vocabulary, not RFC §10's `minimal/modular/enterprise/worker/api-only`. Inspect
the generated manifest and config before adding anything, and do not add
production credentials to the generated files.

### Generate a module

```bash
kelson make:module appointments
```

The file writes are real and `--dry-run` writes nothing. Inspect the emitted
module tree before implementation: at `4f97196` the generated imports named
crates (`kernel::`, `keel_views::`, `kelson_framework::`) that the generated
project did not declare, so a generated module did not compile in place. Check
the emitted imports against the target project's manifest before adopting them.

### Inspect application health and routes

```bash
kelson doctor
kelson about
kelson route:list
kelson config:show
```

Do not read these four as measurements of the application. At `4f97196`
`doctor` probed two paths and detected no toolchain and no configuration, while
`about`, `route:list` and the fallback `config:show` returned fixed documents —
the only real reads in the inspection family were `check` and `explain`. Do not
paste their output into an incident ticket as evidence of its own claims.

### Inspect a release

```bash
kelson release:inspect release-manifest.json
kelson release verify install-manifest.json
```

**At `4f97196` `release:inspect` did not open the file.** It answered
`APPROVED` for any filename, so a successful inspection was not a verification of
anything. `release verify` did load a trust root and check a signature, but it
carried no test in this tree. Use `release verify`, and the underlying verifier's
trust policy, for integrity checks — never `release:inspect`.

## 17.4 Repository task runner

`xtask/` and the root `justfile` provide repository-level automation. The root README documents `cargo xtask surface` and `cargo xtask wasm-sync` / `cargo xtask wasm-sync --check` as relevant workflows. Confirm `cargo xtask --help` and the checked-in task implementation for exact current tasks.

## 17.5 Engineering workflow for a safe change

1. Reproduce the issue and identify the owning package.
2. Run KF-00 and KF-01 preflights.
3. Read the relevant ADR/spec and threat/acceptance matrix.
4. Make the smallest change at the owning boundary.
5. Add tests for both success and negative/error paths.
6. Update DB migration pairs, feature gates, package/dep policy and docs if affected.
7. Run Python, package, integration, fuzz and Cargo gates as appropriate.
8. Review the diff for secret leaks, debug output and privilege widening.
9. Attach raw command output and artifact digests.
10. Update implementation status with what is implemented, not run and still blocked.

## 17.6 Command safety

- Run migration and destructive commands only against the intended environment.
- Use dry-run when supported; verify what dry-run does in the handler.
- Require approvals for production rollback, key revocation, tenant deletion and data erasure.
- Never put secrets in command-line arguments where process listings or shell history can expose them.
- Use dedicated operator identity and record the correlation/operation ID.
