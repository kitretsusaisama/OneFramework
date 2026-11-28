# 17. CLI and engineering workflows

## 17.1 Two command-line surfaces

The repository contains a standalone `kelson-cli` (`tooling/kelson-cli`) and an operator/developer console package (`tooling/keel-console`). Their functions overlap in places but they are not interchangeable. `tooling/kelson-cli/src/main.rs` is the current dispatch authority for the standalone CLI; package/source behavior should be checked before documenting exact output or operational side effects.

## 17.2 Standalone `kelson` command families

The current dispatcher contains the following command names:

| Command family | Examples | Purpose |
|---|---|---|
| Project creation | `kelson new <app> [--profile] [--starter]` | Generate a project from an embedded starter template |
| Code generation | `make:controller`, `make:model`, `make:module`, `make:migration`, `make:job`, `make:event`, `make:policy`, `make:form`, `make:test`, `make:contract`, `make:agent`, `make:tool`, `make:mcp`, `make:middleware`, `make:seeder` | Generate source scaffolding |
| Local inspection | `about`, `config:show`, `route:list`, `dev`, `check`, `doctor`, `explain <id>` | Inspect application/config/environment and declared platform capability |
| App and worker | `serve`, `queue:work [--queue]`, `worker:drain [--worker]` | Start serving or worker-related operations |
| Database | `migrate:status`, `migrate:rollback [--step]` | Inspect migration state and request rollback |
| Events and workflows | `event:replay [--mode] [--tenant]`, `workflow:list`, `agent:list`, `tool:list` | Inspect/replay event or discover registered work |
| Runtime and rollout | `generation:list`, `rollout:status`, `rollout:rollback <env>` | Inspect generations/rollouts and request rollback |
| Release | `release:inspect <manifest>`, `release verify <install-manifest>` | Inspect or verify release/install metadata |
| Infrastructure | `infra:providers`, `infra:inventory`, `placement:explain`, `edge:list` | Inspect provider/infrastructure/placement/edge concepts |
| Data | `data:catalog`, `data:products`, `query:explain`, `lineage:trace` | Inspect data catalog/product/query/lineage metadata |
| Extension | `extension:list`, `extension:inspect <id>`, `extension:permissions <id>` | Inspect extension metadata and permission declarations |

The current dispatcher recognizes `--dry-run` generically for commands whose handlers receive it. Do not assume every command performs a real deployment or database mutation: inspect its command implementation. Some commands are metadata output or examples and may not be fully integrated with every backend.

## 17.3 Useful project workflows

### Create a starter project

```bash
kelson new clinic-platform --profile starter --starter minimal@stable
```

Then inspect the generated manifest, Cargo workspace and config. Do not add production credentials to the generated files.

### Generate a module

```bash
kelson make:module appointments
```

Inspect the emitted module tree and manifest before implementation. The generated file content and current module-loading limitations should be verified against `automation/keel-codegen` and the current host composition.

### Inspect application health and routes

```bash
kelson doctor
kelson about
kelson route:list
kelson config:show
```

Ensure output redacts secrets before using these commands in incident tickets.

### Inspect a release

```bash
kelson release:inspect release-manifest.json
kelson release verify install-manifest.json
```

A successful inspection is not necessarily signature verification; use `release verify` and the underlying verifier's trust policy for integrity checks.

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
