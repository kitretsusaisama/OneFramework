---
doc_id: EGHIL-PROJ-001
title: Project Charter
document_type: charter
domain: project

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - executive
  - engineering
  - architecture

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/documentation-audit/audit-summary.md
related_releases: []

review_cycle: quarterly
---

# Project Charter

What EGHIL is, what state it is actually in, and what this documentation
programme is authorized to change. Written at commit `7bf91e3`.

## 1. What this project is

EGHIL (the application framework) and EGHIL (its Rust crate namespace) are a
Rust application-framework and enterprise-platform workspace. The repository
contains, at the same time and not yet fully reconciled:

| Layer | Contents |
|---|---|
| Public facade | `framework/eghil` — the one crate an adopter names |
| Umbrella crates | `crates/{kernel,runtime,application,platform-services,adapters,control,release,build,testkit}` |
| Granular platform | 58-odd `platform/eghil-*` packages |
| Adapter and data | `adapters/`, `database/`, `platform/eghil-entities` |
| Tooling | `tooling/eghil-cli`, `tooling/eghil-console`, `automation/eghil-{analyzer,codegen}`, `xtask` |
| Conformance | `conformance/` — gates, matrices, fixtures, evidence |
| Governance | `docs/architecture/constitution/`, `deps-policy.toml`, `claims.toml` |

Seventy-nine workspace members, 1,163 Rust source files, 363,438 lines and
3,715 `#[test]` functions are present. **`SOURCE_PRESENT`** for all of it: no
build or test run is recorded in this repository at this commit.

## 2. The platform in one paragraph

A EGHIL application composes a kernel (types, context, errors, lifecycle),
an engine (command/query/transaction execution), a host (boot, drain, shutdown),
transport (HTTP, views, realtime), security (identity, scope, policy, tenancy),
durable execution (jobs, events, scheduler, workflows, sagas), and adapters
(PostgreSQL, MySQL, Redis, SMTP, S3, search). A control plane activates immutable
runtime generations; a release pipeline signs and attests artefacts. Extension
happens through WASM modules that cross an ABI seam rather than linking into the
host binary.

That paragraph is the *intended* architecture. Whether each seam is wired is a
per-subsystem question answered in `docs/subsystems/`, with evidence.

## 3. Current engineering state — the honest baseline

| Dimension | Measured state |
|---|---|
| Workspace builds | **`STATIC_PASS`** — `cargo check --workspace` passed at `dfddd20` (first recorded build) |
| Test suite passes | **3,166 pass / 233 fail / 93.1%** at `dfddd20`; 107 failures are disk-caused |
| Live database qualification | `NOT_RUN` — no PostgreSQL/MySQL run recorded |
| Release produced | None — `docs/registry/releases.json` is empty by design |
| Public API registry | 58 entries in `platform/eghil-contracts/api-registry.toml` |
| Package ownership | **0 of 79 assigned** |
| Architecture decisions | **0 of 33 cited ADR documents exist** |
| Acceptance gates | 69 rows marked `PASSED`, 6 evidence artefacts absent → `NOT_RUN` |
| Documents | 253 at baseline, 0 with metadata, 0 with an owner |
| Documentation CI | None — no workflow invokes any doc check |

The three that matter most to a decision-maker: **ownership is unassigned**,
**the ADR corpus is missing**, and **the acceptance matrix is not backed by
evidence**.

## 4. What this programme is authorized to do

Established by explicit user decision before work began:

1. Work on branch `docs/engineering-programme`, with incremental commits.
2. Author documentation under `docs/` and validation tooling under `tools/docs/`.
3. Record findings; **never** resolve them by guessing.
4. Produce an evidence-backed core set, not a complete library of pages.

## 5. What this programme is explicitly NOT authorized to do

- Assign owners or reviewers. Every `owner` stays `UNASSIGNED`.
- Create or ratify ADRs. The missing 33 are recorded, not reconstructed.
- Edit `conformance/acceptance-matrix.csv`. Another team's gate register is
  documented as contradicted, not rewritten.
- Modify Rust source, `Cargo.toml`, `.github/**`, or any behavior. The only
  pre-existing uncommitted source change
  (`platform/eghil-integrity/src/signature.rs`) was preserved untouched.
- Claim production readiness of anything.

## 6. Success criteria for this increment

| Criterion | Measure |
|---|---|
| Every document discoverable and classified | `docs/documentation-audit/inventory.csv`, no `unclassified` domain |
| Claims are evidence-tagged | Every implementation statement carries an evidence term |
| Conflicts recorded, not hidden | 6 conflicts in `implementation-status-conflicts.csv` |
| Automation exists and runs | 8 validators, all green on the authored set |
| Nothing fabricated | 0 owners, 0 approvals, 0 ADR documents invented |
| Baseline preserved | `git status` shows the 4 pre-existing paths unchanged |

## 7. Known risks

| Risk | Severity | Why it matters |
|---|---|---|
| No accountable owner for any capability | High | Governance principle A-01 is unmet; nothing can be ratified |
| 33 ADR citations with no documents | **Blocker** | Every architectural constraint rests on uncited authority |
| Acceptance matrix unbacked | **Critical** | Release decisions may rest on it |
| Documentation CI absent | High | Every gate in this programme is unenforced until wired |
| `target/` is 1.76 GB of `release` build output | Low | Build provenance unknown; artifacts may not match source |

## 8. Related

- Architecture: `docs/architecture/README.md`
- The missing decisions: `docs/architecture/adr-register.md`
- Evidence rules: `docs/governance/engineering-maturity.md`
- Full measured baseline: `docs/documentation-audit/audit-summary.md`

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Charter authored at commit `7bf91e3` from the Phase Zero audit |
