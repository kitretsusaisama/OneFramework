---
doc_id: KELSON-DX-005
title: "DX-001 05 — Developer Journey Gap Analysis"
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
  - keel
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - docs/engineering/17-developer-journey-audit.md
  - docs/engineering/dx-001/03-cli-capability-matrix.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 05 — Developer Journey Gap Analysis

RFC §2 states the product promise: a developer unfamiliar with the framework's
internals must be able to install, generate, configure, build, connect a
database, migrate, implement, authenticate, test, run, package, deploy, diagnose
and upgrade — without understanding the kernel.

This page walks that journey and records where it stops. It supersedes the
November reading in `17-developer-journey-audit.md`, which found `kelson new`
wrote two files and nothing else; that has since been fixed.

## The journey, step by step

| # | Step | Command | Status | Evidence |
|---:|---|---|---|---|
| 1 | Install | — | **BLOCKED** | No published distribution. No installer has ever been produced. `install/*.ps1|sh` exist and have never run. |
| 2 | Check environment | `kelson doctor` | **PARTIAL** | Two `Path::exists()` probes. Detects no toolchain, no required tools, does not parse config. |
| 3 | Create application | `kelson new` | **PASS with caveats** | Writes 10 compiling files. No name validation, no overwrite protection, `../` escapes. |
| 4 | Understand the structure | `README.md` in the generated app | **PARTIAL** | Accurate about the files it writes; its "next steps" reference `kelson db:migrate`, which does not exist. |
| 5 | Configure | `config/`, `application.toml` | **FAIL** | No `config/` directory is generated. Nothing validates configuration. |
| 6 | Build an HTTP endpoint | edit `src/routes.rs` | **PASS** | Plain Axum. Works — but through Axum, not through KELSON. |
| 7 | Connect a database | `kelson migrate:*`, adapters | **BLOCKED** | `migrate:status`/`migrate:rollback` return constants. No adapter is reachable from a generated project. |
| 8 | Create and execute a migration | `make:migration`, `migrate run` | **PARTIAL** | `make:migration` writes a real SQL file. `migrate run` does not exist. |
| 9 | Implement a business feature | `make:module`, `make:model`, … | **PARTIAL** | Generators write files whose imports do not resolve (`kernel::`, `keel_views::`, `kelson_framework::`). |
| 10 | Add authentication / authorization | — | **NOT_IMPLEMENTED** | Identity and policy crates exist; nothing in the CLI or scaffold exposes them. |
| 11 | Execute automated tests | `cargo test` | **PASS** | One smoke test that builds the router. |
| 12 | Run locally | `cargo run` / `kelson serve` | **DIVERGENT** | `cargo run` works. `kelson serve` binds nothing and reports `"status": "running"`. |
| 13 | Production build | `kelson build --release` | **NOT_IMPLEMENTED** | Command does not exist. |
| 14 | Diagnose failures | `kelson doctor`, `kelson explain` | **PARTIAL** | `explain` genuinely searches ADR directories. `doctor` does not diagnose. |
| 15 | Package and deploy | `kelson deploy` | **NOT_IMPLEMENTED** | Command does not exist. |
| 16 | Upgrade | `kelson upgrade check|plan|apply|verify` | **NOT_IMPLEMENTED** | None of the four exist. |

## Where the journey actually breaks

The first five minutes now work better than they did: **install → create →
build → run → test succeeds**, and the result is a real, serving application.
That is genuine progress and it should be said.

The journey then breaks at step 5 and never recovers. There are two distinct
breaks, and they are worth separating:

**Break 1 — the application is not a KELSON application.** Steps 6–10 are all
reachable only through crates the generated project does not depend on. The
developer is on their own from the moment they need anything the framework
exists to provide.

**Break 2 — the operations are not operations.** Steps 12–16 are commands that
return plausible JSON describing work that did not happen. `kelson serve` is the
clearest case: it prints `"status": "running"` and exits, leaving nothing
listening. A developer who runs it and then finds no server has been misled by
the product, not by the documentation.

## What an external developer would conclude today

Following only what the repository documents, honestly:

1. `kelson new` produces something that compiles and runs — encouraging.
2. Nothing in it is KELSON — deflating.
3. Several more commands print confident JSON — misleading, and the most damaging
   of the three, because it costs trust rather than time.

## Minimal path to an honest journey

Ordered by dependency, not by ambition. Each item names the command that proves
it done.

| # | Work | Proof |
|---:|---|---|
| 1 | Generated app depends on the facade | generated `Cargo.toml` names `keel`; the app builds and boots a `PreparedKeelApplication` |
| 2 | `new` validates name, destination, overwrite, traversal | negative tests: existing dir, `../evil`, reserved name |
| 3 | Configuration is generated and validated | generated `config/app.toml` parsed; a bad config refuses boot |
| 4 | 28 fabricated commands stop claiming success | each returns `implementation_status: NOT_IMPLEMENTED` and a non-zero exit |
| 5 | `doctor` detects the real prerequisites | positive test on a generated app, negative on an empty dir |
| 6 | `build`, `test`, `migrate run` implemented for real | exit codes reflect the subprocess's |
| 7 | External consumer fixture proves the facade is sufficient | `qualification/external-consumer` green |

Items 1–5 and 7 are in flight under this programme. Item 6 depends on them.

## Status

`SOURCE_PRESENT`. Steps 1–5 and 11 of the journey were executed this session;
the rest are read from source. Nothing downstream of step 7 has been verified
because no database exists in this environment.
