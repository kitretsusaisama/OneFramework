---
doc_id: KELSON-DX-004
title: "DX-001 04 — Template Audit"
document_type: audit-report
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - product

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0001
related_specs: []
related_packages:
  - kelson-cli
  - keel-templates
related_requirements:
  - RFC-DX-001
related_tests:
  - tooling/kelson-cli/src/scaffold.rs
related_evidence:
  - tooling/keel-templates/
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 04 — Template Audit

RFC §9.2 and §10 require a generated application that compiles, runs, exposes a
health endpoint, has a test, validates its configuration and contains no
hardcoded secrets. This page records what `kelson new` actually produces.

## What exists

| Template | Path | Wired to the CLI | Size |
|---|---|---|---|
| Scaffold (in-code) | `tooling/kelson-cli/src/scaffold.rs` | **yes** — this is what `kelson new` writes | 305 lines |
| `project-template` | `tooling/keel-templates/project-template/` | **no** | 5 files |
| `starter-template` | `tooling/keel-templates/starter-template/` | **no** | 20 files incl. e2e, views, web assets |

Two maintained templates sit in the tree and `kelson new` uses neither. The
`--starter name@channel` flag is parsed and then **discarded**: the starter
identity that lands in `.kelson/starter.lock` is a constant, not the selected
template.

## What `kelson new` produces

Executed: `kelson new clinic-probe --profile starter` → exit 0, 10 files:

```
clinic-probe/
├── Cargo.toml
├── application.toml
├── .kelson/starter.lock
├── .env.example
├── .gitignore
├── README.md
├── src/{main.rs, routes.rs, lib.rs}
└── tests/smoke.rs
```

Against RFC §10.1's ten guarantees:

| # | Guarantee | Status | Note |
|---|---|---|---|
| 1 | Compiles | **PASS** | `cargo build --offline` → exit 0 |
| 2 | Runs | **PASS** | binds a listener, serves `GET /` |
| 3 | Functional health endpoint | **PASS** | `GET /health` → `{"status":"healthy"}` |
| 4 | Sample route | **PASS** | `GET /` |
| 5 | At least one executable test | **PASS** | `tests/smoke.rs` builds the router |
| 6 | Configuration validation | **FAIL** | No `config/` directory is written; nothing is parsed or validated |
| 7 | No hardcoded secrets | **PASS** | `.env.example` carries placeholders only |
| 8 | Lockfile / locking strategy | **PARTIAL** | No `Cargo.lock` is generated; `.kelson/starter.lock` records a digest but not dependencies |
| 9 | Explains how to add a feature | **PARTIAL** | README has next steps; they reference `kelson db:migrate`, which does not exist |
| 10 | Production warning for unconfigured infrastructure | **FAIL** | None. The app will boot happily with no database |

## The finding that matters

The generated `Cargo.toml`:

```toml
[dependencies]
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net"] }
axum = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

**There is no KELSON dependency.** The generated application is a plain Axum
application. It compiles and runs — which is why it looked like progress — but
every framework capability (modules, identity, tenancy, jobs, events, the
execution context, the policy engine) is unreachable from it. A developer who
follows the getting-started path ends up with an application the framework has no
relationship with.

This is the DX-0 baseline's most consequential finding, and it is why the
"Application Vertical Slice" phase of the RFC is not merely unstarted but
blocked: there is no scaffold to carry it.

## Secondary defects

**`make:*` generators emit uncompilable imports.** Generated modules contain
`use kernel::error::AppError;`, `use keel_views::...` and
`use kelson_framework::...` — crates the generated project never declares. The
generators write files that cannot build.

**`--profile` does not match RFC §10.** The RFC names
`minimal / modular / enterprise / worker / api-only`. The CLI accepts
`starter / saas / business / enterprise` (`lib.rs:81-96`), mapped to the four
composition manifests in `platform/keel-composition/src/profiles.rs`. There is no
`minimal`, no `worker`, no `api-only`, and nothing maps an RFC name to a
manifest.

**`kelson new` is unsafe.** No name validation, no destination check, silent
overwrite, and `../` escapes the target directory. Recorded in
`03-cli-capability-matrix.md` and being corrected under T2.

## Status

`SOURCE_PRESENT`. Guarantees 1–5 were **executed** and pass. 6, 10 fail. 8, 9 are
partial. The corrections are in progress under T4 and are not reflected here
until they land and the generated-app test runs.
