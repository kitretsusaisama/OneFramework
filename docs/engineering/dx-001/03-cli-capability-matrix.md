---
doc_id: KELSON-DX-003
title: "DX-001 03 — CLI Capability Matrix"
document_type: audit-report
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - product
  - external-developer

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0001
related_specs: []
related_packages:
  - kelson-cli
related_requirements:
  - RFC-DX-001
related_tests:
  - tooling/kelson-cli/tests/cli_tests.rs
related_evidence:
  - tools/dx001/cli_audit.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 03 — CLI Capability Matrix

RFC §4.2 requires every CLI command to be classified as fully implemented,
partially implemented, metadata-only, a demonstration handler, unsupported, or
missing integration tests — and forbids advertising one as production-ready
because it appears in help output.

This is that classification. The machine-readable form is
`tools/dx001/cli_audit.json`, which
`tools/dx001/capability_inventory.py` consumes; this page is the readable twin.

## Method

Read `tooling/kelson-cli/src/{main,lib,generator,scaffold}.rs`, then execute each
command against a scratch directory. "Real work" means the handler opens, parses
or writes something whose content depends on input. A handler that returns a
fixed `serde_json::json!({...})` literal regardless of arguments is a
demonstration, however convincing the JSON looks.

## Summary

| Classification | Count |
|---|---:|
| `IMPLEMENTED` — real work, with a test | 16 |
| `IMPLEMENTED_UNVERIFIED` — real work, no test | 3 |
| `PARTIAL` — real work plus fabricated fallback | 2 |
| `STATIC_DEMO` — fixed output regardless of input | 27 |
| `NOT_IMPLEMENTED` — RFC §9.4/§9.5 commands that do not exist | 10 |

## The honest line

**The generator half of the CLI is real. The operational half is fabricated.**

`kelson new` and the fifteen `make:*` generators write bytes to disk, honour
`--dry-run`, and carry 13 of the crate's 14 integration tests. Everything that
would describe a *running system* — `serve`, `migrate:*`, `queue:work`,
`rollout:*`, `infra:*`, `data:*`, `extension:*`, `release:inspect` — returns a
constant.

This matters more than a missing feature. A missing command is a known gap; a
command that answers `"APPROVED"` is a false statement from the product.

## Commands with real behaviour

| Command | Handler | Test | Note |
|---|---|---|---|
| `new` | `cmd_new` | yes | Real writes. **No name validation, no destination check, silent overwrite; `new ../EVIL` escapes the target directory.** |
| `make:controller` … `make:contract` (10) | `generate_*` | yes | Real writes, `--dry-run` honoured |
| `make:agent`, `make:tool`, `make:mcp` | `generate_*` | yes | Real writes with `write_artifact_safe` traversal guard |
| `make:middleware`, `make:seeder` | `generate_*` | **no** | Real writes, untested |
| `check` | `cmd_check` | yes | Reads and resolves `application.toml` |
| `explain` | `cmd_explain` | yes | Reads ADR directories; fixed a lookup that only consulted an empty path |
| `release verify` | `cmd_release_verify` | **no** | Real trust-root load, manifest parse, signature verify |

## Commands returning fixed output

| Command | What it returns | Why it is wrong |
|---|---|---|
| `serve` | `"status": "running"` | Binds no socket; exits immediately |
| `migrate:status` | 3 migrations, all `ran: true` | No database is consulted |
| `migrate:rollback` | 1 migration `rolled_back: true` | Nothing is rolled back; `steps` only echoed |
| `release:inspect` | `"status": "APPROVED"`, `verified_signatures: 2`, `trust_root_valid: true` | **Never opens the file.** Any filename, including one that does not exist, is "APPROVED" |
| `queue:work`, `worker:drain` | `"workers": 4`, `"target_state": "Draining"` | No worker exists |
| `route:list` | 4 routes | `_app_dir` is unused |
| `about` | `"version": "0.1.0"`, `"debug_mode": true` | Hardcoded, not read from the workspace |
| `usage`, `about`, `dev`, `config:show` (fallback) | various | See `tools/dx001/cli_audit.json` |
| `rollout:*`, `infra:*`, `data:*`, `extension:*`, `edge:list`, `placement:explain`, `query:explain`, `lineage:trace`, `generation:list`, `agent:list`, `tool:list`, `workflow:list`, `event:replay` | fixed documents | No backing capability is reachable from the CLI |

Twenty-seven commands in total. Their tests, where they exist, assert the
hardcoded literals back to themselves — for example
`assert_eq!(inspect.data["status"], "APPROVED")` — so green tests certify the
constants, not the capability. That is worth stating plainly: twenty passing
tests did not detect twenty-eight fabricated commands.

## CLI contract defects

RFC §9.6 requires stable exit codes, `--json`, `--no-interaction`, `--help` for
every command, and no silent destructive behaviour. Measured:

| Requirement | Status | Evidence |
|---|---|---|
| `--json` | **Advertised, never parsed** | appears only in the usage string; output is unconditionally pretty JSON |
| `--no-interaction` | **Absent** | no occurrence in the crate |
| `--help` | **Absent** | falls through to the usage arm, exits 0 |
| `--version` | **Absent** | not dispatched |
| Stable exit codes | **Two codes only** | `ExitCode::SUCCESS` / `ExitCode::FAILURE`; usage errors exit 0 |
| `--dry-run` | Present, honoured by `new` and `make:*` | verified: creates no directory |
| Safe path handling in `new` | **Absent** | `new ../EVIL` writes outside the target; only the Cargo name is sanitised |
| Existing-path handling in `new` | **Absent** | `fs::write` truncates an existing project |
| No silent destructive change | **Violated** | re-running `kelson new` overwrote a modified `README.md` |

`arg_value()` is:

```rust
args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str())
```

so `--model --resource` yields `model = "--resource"`. There is no parser.

## RFC §9.4 / §9.5 commands that do not exist

`build`, `build --release`, `test`, `migrate run`, `release check`,
`release build`, `deploy`, `doctor --production`, and the whole
`upgrade check|plan|apply|verify` flow from §33.2. `kelson --version` — the first
command in RFC §9.1 — is also missing.

## Status

`SOURCE_PRESENT`. The findings are from reading and executing the crate at
`4f97196`. The corrections are in progress under T2 and are **not** reflected in
this page until they land and their tests run.
