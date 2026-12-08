---
doc_id: KELSON-DX-001
title: Developer Guide
document_type: tutorial
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - external-developer
  - engineering

classification: public

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0031
related_specs: []
related_packages:
  - keel
  - kelson-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - justfile
  - README.md
related_releases: []

implementation_status: NOT_RUN
review_cycle: on-change
---

# Developer Guide

How to build, run and test a KELSON application. Every command below is copied
from a checked-in file — `justfile`, `README.md`, `docker-compose.yml` — and
none has been executed as part of writing this guide.

**Read §2 before following anything here.** The repository has never recorded a
successful build, so the honest state of every command in this page is
`NOT_RUN`.

## 1. Prerequisites

| Requirement | Version | Source |
|---|---|---|
| Rust | `1.92.0` | `rust-toolchain.toml` |
| Targets | `wasm32-wasip1` | `rust-toolchain.toml` |
| Components | `rustfmt`, `clippy` | `rust-toolchain.toml` |
| Python | 3.11+ (stdlib `tomllib`) | `README.md` |
| Docker | For PostgreSQL, MySQL, Redis | `docker-compose.yml` |
| `just` | Optional command runner | `justfile` |
| `cargo-nextest` | Optional, for `just test` | `justfile` |
| `cargo-deny` | For `just deny` | `justfile` |

`rustup` installs the pinned toolchain automatically because
`rust-toolchain.toml` declares it.

## 2. Before you start: the honest state

The repository contains 363,438 lines of Rust and 4,022 test functions. It
contains **no record of a successful build, test run, or database qualification
at any commit.**

That means your first `cargo check` is genuinely the first. It may surface
failures. That is not you doing it wrong; it is the baseline.

Consequences for you as a developer:

1. **Do not trust `target/release`.** It is 1.76 GB with no provenance. Delete
   it if you want a clean state.
2. **Do not trust `conformance/acceptance-matrix.csv`.** All 69 rows say
   `PASSED` with no evidence. Treat them as `NOT_RUN`.
3. **Do not trust the 33 ADR citations.** The documents do not exist.
4. **Expect the pre-Cargo guards to be informative.** Run them first; they are
   pure Python and need no toolchain.

## 3. Pre-Cargo checks

These diagnose a broken workspace *before* Cargo tries to resolve it:

```bash
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
python scripts/kf01_architecture_guard.py --report target/kf01/architecture-report.json --dot target/kf01/dependency-graph.dot
```

`README.md` warns: a non-zero exit is a repository-integrity failure. Do not
bypass it by deleting a missing package reference unless the package has been
deliberately retired, its consumers migrated, the decision updated, and the
registries regenerated.

The documentation toolchain is also pure Python and safe to run first:

```bash
python tools/docs/doc_audit.py
python tools/docs/validate_metadata.py
python tools/docs/check_links.py
python tools/docs/check_registry.py
```

## 4. Build

```bash
cargo metadata --locked --format-version 1
cargo check --workspace --all-targets
```

`cargo metadata --offline --no-deps` was verified to work in this environment
(79 members). A full dependency resolution requires network or a warm registry
cache.

## 5. Test

```bash
cargo test --workspace --all-features
# or, if cargo-nextest is installed:
just test
```

`just verify` runs the fuller sequence:

```bash
cargo check --workspace
cargo test --workspace --exclude xtask
cargo run -p xtask -- dep-rules
cargo run -p xtask -- gates
cargo run -p xtask -- graph-coverage
```

`cargo run -p xtask -- dep-rules` is the most valuable single command: it
exercises the dependency posture, the SQL tautology scan, the env-var lint and
the claims register in one run.

## 6. Database

```bash
docker compose up -d          # or: just db-up
cargo run -p keel-host-demo -- --migrate-only   # or: just migrate
```

`docker-compose.test.yml` defines the test dependency set.

**Both engines are unqualified.** Bringing up PostgreSQL and applying the 62
migrations from empty is the single highest-value thing a developer can do for
this project right now.

## 7. Run the demo host

```bash
just dev
```

which is:

```bash
docker compose up -d
cargo run -p keel-host-demo
```

**Known blockers before it will serve anything useful:**

- Authorization is **default-deny** — without provisioned grants, every request
  is denied.
- A fresh clone has **no app key**; `config/.env` is gitignored because it holds
  a real one.
- Some tenant routes return **501** until trusted ingress supplies a verified
  tenant storage handle. That is designed fail-closed behaviour, not a bug.

## 8. Create a project

```bash
cargo run -p kelson-cli -- new <name>
```

`kelson` supports `new`, `dev`, `check`, `doctor`, `explain`, `outdated`,
`upgrade`, `release` (from `tooling/kelson-cli`). Templates live in
`tooling/keel-templates/`.

**`NOT_RUN`** — neither the CLI nor the templates have been executed.

## 9. Authoring a WASM module

1. Implement `guest_entry!` so the declared manifest normalises to the reviewed
   sidecar.
2. Build for `wasm32-wasip1`.
3. Add a `[[wasm]]` entry to `packages.toml` with `name`, `version`, `path`,
   `manifest`.
4. Run:

```bash
cargo xtask wasm-sync
cargo xtask wasm-sync --check
```

If the check refuses with `WasmError::Drift`, fix the manifest — not the guard.
See `docs/subsystems/wasm-modules.md`.

## 10. Documentation examples must be classified

If you write a Rust block in `README.md`, `docs/APP-AUTHORING.md` or
`docs/API-STABILITY.md`, it must be marked:

| Fence | Meaning |
|---|---|
| ```` ```rust,doc-test ```` | Compiles and runs against the fused package |
| ```` ```rust,ignore ```` | Illustrative fragment |
| ```` ```rust ```` | **Refused** |

Note: `cargo xtask docs-test` currently fails because two of its three declared
corpus documents do not exist. See `docs/quality/README.md` §3.

## 11. Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| Every request denied | Default-deny authorization | Provision grants |
| Process will not start | Missing secret or config key | See `docs/subsystems/configuration.md` §4 |
| 501 on tenant routes | Trusted ingress not configured | Expected; configure ingress |
| Worker does nothing | `JobClaimBroker` not bootstrapped | Worker fails closed by design |
| `docs-test` refuses before compiling | Missing corpus documents | `CONFLICT-003` |
| `adr-index.sh` fails | `specs/ADR/` absent | `CONFLICT-002` |

## 12. Where to go next

| You want | Read |
|---|---|
| To understand the architecture | `docs/architecture/README.md` |
| A specific subsystem | `docs/subsystems/` |
| How identity and tenancy work | `docs/subsystems/identity-and-tenancy.md` |
| To deploy something | `docs/operations/README.md` |
| To know what is actually proven | `docs/governance/engineering-maturity.md` |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from `justfile` and `README.md` at `7bf91e3`; commands NOT_RUN |
