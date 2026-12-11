---
doc_id: KELSON-QA-002
title: "DX-001 00 — Executive Baseline"
document_type: audit-report
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - architecture

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0001
  - ADR-0031
related_specs: []
related_packages:
  - keel
  - kelson-cli
related_requirements:
  - RFC-DX-001
related_tests:
  - tools/dx001/gate_evidence.py
  - tools/dx001/capability_inventory.py
  - tools/dx001/test_receipts.py
related_evidence:
  - docs/engineering/dx-001/capability-inventory.json
  - tools/dx001/receipts
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 00 — Executive Baseline

Measured at commit `4f97196` on 2026-12-10, on the host this session actually
had: Windows `x86_64-pc-windows-msvc`, rustc 1.92.0, no Docker, no database, no
Linux.

Every number here is produced by a command in `tools/dx001/`. Nothing is carried
over from a README, a plan, or a previous audit. Where a measure could not be
taken, the entry says so and says why.

## The one-sentence finding

**The framework's source is real and its public entry point is not.** 421,367
lines across 90 packages, and the command a new developer runs first produces an
application that does not contain a single line of KELSON code.

## What changed since the November assessment

The repository's own November baseline (`docs/engineering/00-executive-summary.md`)
recorded 79 workspace members, no recorded build, and 47 capabilities at
`IMPLEMENTED_UNVERIFIED`. Three of those findings have moved, and the movement is
real:

| Then | Now | Evidence |
|---|---|---|
| No recorded build | Workspace compiles | `docs/documentation-audit/build-evidence.md`; re-verified this session |
| `kelson new` wrote 2 files, no source | `kelson new` writes 10 files and they **compile** | ran it, then `cargo build --offline` → exit 0 |
| CLI never executed | 48 commands execute; 20 tests pass | `cargo test -p kelson-cli` → 20 passed |

And one has got worse, because it was never measured: **28 of the CLI's 48
commands return hardcoded JSON.** That was invisible while nothing ran.

## The four findings that matter

**1. The generated application is not a KELSON application.**
`kelson new clinic-probe --profile starter` writes a project whose entire
dependency list is:

```toml
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net"] }
axum = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

It compiles and serves `/` and `/health` — as a plain Axum application. Nothing
it can reach is KELSON. This is the framework equivalent of shipping a starter
kit whose contents are someone else's tools. It is being corrected under T4; the
correction is not yet verified.

**2. 27 of 48 CLI commands are fabricated.**
`kelson serve` binds no socket. `kelson migrate:status` returns three
migrations that ran in a database that does not exist. `kelson release:inspect`
answers `"status": "APPROVED"`, `"verified_signatures": 2`,
`"trust_root_valid": true` for a filename it never opens. The full matrix is in
`03-cli-capability-matrix.md`; the machine-readable form is
`tools/dx001/cli_audit.json`.

**3. The acceptance register was marked 69/69 PASSED on evidence that is not
there.**

```
python tools/dx001/gate_evidence.py
  rows  69   PASSED  69   open  0
  21 violation(s): PLAN-001..003, RUN-001..006, HTTP-001..002,
                   TEN-001..003, OBS-001..002, EXT-001..005
```

Seven evidence artifacts are cited by twenty-one gates and five of them do not
exist anywhere in the tree. A register that marks unproven work PASSED is worse
than one that says NOT RUN, because it removes the reason to look.

**4. The public facade does not compile as documented.**
`framework/keel` is `[package] name = "keel"` with `[lib] name = "keel_framework"`.
The authoring guide says `use keel::prelude::*;`. An out-of-tree crate that does
exactly that gets:

```
error[E0433]: failed to resolve: use of unresolved module or unlinked crate `keel`
```

The facade closure itself builds (273 crates, out of tree, offline) — only the
consumer fails, on the name. It is a one-line documentation/alias defect with a
disproportionate effect: it makes the framework's single documented entry point
wrong.

## Capability inventory

73 capabilities, classified by `tools/dx001/capability_inventory.py`:

| Status | Count |
|---|---:|
| `VERIFIED` | 1 |
| `IMPLEMENTED_UNVERIFIED` | 26 |
| `NOT_IMPLEMENTED` | 36 |
| `PARTIAL` | 3 |
| `DESIGN_ONLY` | 3 |
| `BLOCKED` | 4 |

**`VERIFIED: 1` is the headline.** The one is
`QUAL-EXTERNAL-CONSUMER`: the RFC §61 fixture, which builds and passes 14 tests
from outside the workspace with only the two public doors. It qualifies because
it satisfies all three conditions the inventory enforces — a resolvable
implementation path, a resolvable evidence artifact, **and** a green test
receipt (`tools/dx001/receipts/L-CONSUMER.json`).

It is one, not twenty, because a lane proves the thing it runs and nothing else.
`L-CLI` (65 passed) and `L-FACADE` (8 passed) are green, but the CLI entry is not
in the inventory's `VERIFIED_BY_LANE` map: a passing suite shows the code it
exercises works, not that every capability that code touches is verified. That
deliberate narrowness is the whole point — the repository it replaces marked 69
gates `PASSED` on evidence that did not exist.

## What the green receipts establish

| Lane | Command | Result |
|---|---|---:|
| `L-FACADE` | `cargo test -p keel` | **8 passed**, 0 failed |
| `L-CLI` | `cargo test -p kelson-cli` | **96 passed**, 0 failed |
| `L-CONSUMER` | `cargo test --manifest-path qualification/external-consumer/Cargo.toml` | **14 passed**, 0 failed |
| `L-GEN` | generated app: build, boot, serve, test (RFC §17.4) | **1 passed**, 0 failed, 432.8 s |

**118 tests and the full RFC §17.4 pipeline, zero failures.**

`L-CLI` grew from a baseline of 20 because 76 tests were added, and the three
assertions that encoded the old lies (`release:inspect` returning `APPROVED` for
a file it never opened) were rewritten to assert the honest behaviour rather than
deleted.

`L-GEN` is the one that matters most. It generates an application from the
scaffold, builds it **offline** in its own workspace, boots it, asserts
`GET /health` returns 200, runs the generated project's own test suite, checks
the starter lock's schema/identity/channel/digest, and confirms a malformed
config **refuses** the boot rather than being ignored. It failed three times
before passing, and each failure was instructive:

| Failure | Cause | Who owned it |
|---|---|---|
| `LNK1104: cannot open ...generated_app.exe` | three concurrent cargo builds sharing one target dir | environment |
| `.fingerprint` write: "path not found" | the same, mid-run | environment |
| assertion at `generated_app.rs:417` | `cargo test --quiet` suppresses the `Running tests\smoke.rs` header, so the assertion could **never** pass | the test, and the programme |

The third is the one worth recording. A test that asserts a string the command it
runs structurally cannot print is a green-looking check that can only ever be
red — and it took the fixture's own author *and* this baseline's author to find
it, because each of us assumed the other's layer was wrong. It is the same
species of defect as the 69 `PASSED` gates: an artifact whose relationship to
reality was never confirmed.

## What this environment could not measure

Named so nobody mistakes silence for success:

| Not measured | Why |
|---|---|
| Linux qualification | No Linux host: `wsl --list --quiet` returns no distributions |
| PostgreSQL / MySQL certification | No server, no Docker on this host |
| Tenant-isolation adversarial suite | Needs a live database with row-level security |
| Release signing, SBOM, provenance | No key material, no `signtool`/`openssl` |
| Installer behaviour | No installer has ever been built |
| Performance baselines | No stable build target with disk to run them |

## Honest classification of this baseline

| Claim | Term |
|---|---|
| The counts and statuses above | `MEASURED` — reproducible by the three scripts |
| The CLI per-command matrix | `SOURCE_READ` — static reading plus execution of each command |
| The generated app's dependency list | `MEASURED` — the file is quoted verbatim |
| The facade name defect | `MEASURED` — compiler error quoted |
| Anything about production readiness | `NOT_ESTABLISHED` |

## Reproducing

```bash
python tools/dx001/gate_evidence.py
python tools/dx001/capability_inventory.py --write
python tools/dx001/test_receipts.py --show
```
