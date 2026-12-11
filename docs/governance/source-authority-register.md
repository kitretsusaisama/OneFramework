---
doc_id: EGHIL-GOV-009
title: Source Authority Register
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - auditor

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/documentation-audit/source-of-truth-register.csv
  - docs/architecture/constitution/v2/architecture-policy.toml
related_releases: []

review_cycle: on-change
---

# Source Authority Register

The repository has thirteen separate places that describe the same system. This
page says, for each subject, which one is authoritative and what every other one
is.

## 1. The rule

> One canonical source per subject. Everything else is a *derived view*, a
> *narrative summary*, or *historical evidence* — and says so.

A derived view that drifts is regenerated. A narrative summary that drifts is
corrected. Historical evidence that drifts is left alone and labelled.

## 2. Register

| Subject | Authoritative source | Role of every other occurrence |
|---|---|---|
| Workspace membership | `Cargo.toml` `[workspace].members` | `docs/handbook/20-workspace-package-catalogue.md` regenerates from it |
| Dependency allowlists | `deps-policy.toml` | `automation/eghil-analyzer` enforces; `scripts/kf01_architecture_guard.py` supplements |
| Topology class matrix | `automation/eghil-analyzer/src/lib.rs` | — |
| Public API metadata | `platform/eghil-contracts/api-registry.toml` | `cargo xtask surface --write` regenerates the facade block |
| Documentation claims | `claims.toml` | `cargo xtask claims` enforces |
| Unsafe inventory | `conformance/unsafe-inventory.toml` | `cargo xtask unsafe-inventory` checks |
| Package ownership | `docs/architecture/constitution/v2/package-ownership.csv` | All owners `UNASSIGNED` |
| Architecture policy | `docs/architecture/constitution/v2/architecture-policy.toml` | `ARCHITECTURE_CONSTITUTION.md` is the prose form, **status DRAFT_NOT_RATIFIED** |
| Acceptance gates | `conformance/acceptance-matrix.csv` | **Contradicted** — see §4 |
| Release schemas | `specs/release/*.schema.json` | — |
| Document metadata | `docs/governance/document-metadata-schema.md` | `docs/registry/schema/document-metadata.schema.json` is the machine form |
| Document index | `docs/registry/documents.json` | Generated from frontmatter — never hand-edited |
| Phase Zero audit | `docs/documentation-audit/` | Generated — never hand-edited |

## 3. The retained material

Five document families are **retained but not authoritative**. None is deleted:
each holds evidence that exists nowhere else.

| Location | Files | Role | Why retained |
|---|---|---|---|
| `docs/engineering/` | 78 | KF00–KF15 implementation records and verification notes | The only record of what was checked during those milestones |
| `docs/refactor/P0/` | 32 | RF01–RF18 source audit, constitution draft, ADRs | Records the reasoning behind the current architecture |
| `docs/refactor/P1/` | 44 | Execution plans R0–R8, deep plans, traceability | The authoritative *execution plan*; supersedes P0 where they conflict |
| `docs/handbook/` | 26 | Narrative overview of the whole workspace | The best single description of the system as built |
| `docs/audits/` | 76 | Laravel forensic audits, P00/P02–P09 baselines | Historical comparison and prior findings |

### Precedence between them

`docs/refactor/README.md` states the rule and this register adopts it:

> P0 defines **what must be true**. P1 defines **how it will be executed and
> proven**. P1 is the authoritative execution plan; P0 static claims are
> superseded where they conflict with the P1 baseline re-run.

## 4. The one authority that is contradicted

`conformance/acceptance-matrix.csv` is named as the acceptance-gate authority.
At `7bf91e3` it cannot serve that role:

- 69 of 69 rows read `PASSED`.
- No row records a commit, command, timestamp, toolchain or signer.
- 6 of the evidence artifacts it names do not exist
  (`activation.json`, `http.json`, `observability.json`, `plan.json`,
  `rls-tenancy.json`, `wasm-ext.json`).

It is retained unchanged. `docs/documentation-audit/evidence-reference-matrix.csv`
resolves each named artifact and shows which are present.

**Correcting it requires an owner**, because rewriting another team's gate
register to say `NOT_RUN` is a substantive engineering act with consequences for
release decisions. This programme records the defect as `CONFLICT-001` and stops
there.

## 5. Duplication that already exists

The audit found no byte-identical documents, but it did find 30 basename
collisions (`basename-collision-register.csv`) — mostly unrelated `README.md`
files, plus four genuine overlaps worth naming:

| Overlap | Documents | Assessment |
|---|---|---|
| Architecture description | `docs/handbook/02-architecture-and-data-flow.md` and `docs/refactor/P1/*ARCHITECTURE*` | Different purposes: narrative vs. execution plan. Retain both. |
| Package inventory | `docs/handbook/20-workspace-package-catalogue.md` and `docs/refactor/P0/RF03/PACKAGE-DISPOSITION-PROPOSAL.csv` | Catalogue is generated from manifests; proposal is a decision draft. Retain both. |
| Milestone status | `docs/handbook/18-engineering-milestones.md`, `KF23-IMPLEMENTATION-STATUS.md`, `docs/refactor/P1/*STEP-LEDGER*` | **Three sources for one subject.** Flagged in `implementation-status-conflicts.csv`. |
| Test evidence | `docs/refactor/P0/TEST-MATRIX.csv` and `conformance/acceptance-matrix.csv` | The latter is gated; the former is a plan artifact. The gated one wins, subject to §4. |

Consolidating the milestone-status triad requires an owner; it is recorded as a
gap, not merged here.

## 6. What a reader should do

1. Ask what subject you need.
2. Find it in §2. Read that.
3. If it is in §3, read it as **evidence about the past**, not as current truth.
4. If it is in §4, treat the number as `NOT_RUN` until an owner re-runs it.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial register at commit `7bf91e3` |
