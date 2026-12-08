---
doc_id: KELSON-GOV-001
title: Documentation Governance Index
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - security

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
  - docs/documentation-audit/audit-summary.md
related_releases: []

review_cycle: on-change
---

# Documentation Governance Index

This directory defines **how KELSON documentation is written, identified,
owned, reviewed, published and retired.** It is the rule set every other
document in `docs/` is measured against.

## Status of this governance set

**`DRAFT`.** Nothing here is ratified. Every owner field reads `UNASSIGNED`
because assigning an accountable owner is a human decision that this programme
is not authorized to make on someone's behalf. A governance document becomes
`APPROVED` only when a named person accepts the accountability recorded in its
`owner` field.

Read this before treating any other page in `docs/` as authoritative.

## The documents

| ID | Document | What it decides |
|---|---|---|
| [KELSON-GOV-001](README.md) | This index | Which rule applies where |
| [KELSON-GOV-002](documentation-standard.md) | Documentation standard | Structure, headings, voice, code examples |
| [KELSON-GOV-003](document-metadata-schema.md) | Metadata schema | Required frontmatter and its permitted values |
| [KELSON-GOV-004](document-id-registry.md) | Identifier registry | How `doc_id` values are allocated and never reused |
| [KELSON-GOV-005](document-lifecycle.md) | Document lifecycle | `DRAFT` → … → `ARCHIVED` and who may move a document |
| [KELSON-GOV-006](engineering-maturity.md) | Engineering maturity | The separate axis for implementation status |
| [KELSON-GOV-007](evidence-vocabulary.md) | Evidence vocabulary | What each evidence term does and does not prove |
| [KELSON-GOV-008](ownership-and-raci.md) | Ownership and RACI | Who is accountable, responsible, consulted, informed |
| [KELSON-GOV-009](source-authority-register.md) | Source authority | One canonical source per subject |
| [KELSON-GOV-010](traceability-model.md) | Traceability model | Requirement → release evidence chain |

## The two axes that must never be merged

The single most important rule in this governance set:

> **Document lifecycle status and engineering maturity status are independent.**
> A document may be `PUBLISHED` while the capability it describes is only
> `PROPOSED`. A `PUBLISHED` document is not a certification, an approval to
> deploy, or evidence that anything works.

This separation exists because the repository already contains an artifact that
violates it: `conformance/acceptance-matrix.csv` reports 69 of 69 gates as
`PASSED` with no commit binding, no signer, no timestamp and six of its named
evidence artifacts absent. That is precisely the failure mode
[KELSON-GOV-006](engineering-maturity.md) is written to prevent.

See `docs/documentation-audit/implementation-status-conflicts.csv`, finding
`CONFLICT-001`.

## Authority hierarchy

When two documents disagree, the higher entry wins:

1. **Executable source and manifests** — `Cargo.toml`, `deps-policy.toml`,
   Rust source, `specs/release/*.schema.json`. What compiles is what is true.
2. **Machine registries** — `platform/keel-contracts/api-registry.toml`,
   `claims.toml`, `conformance/unsafe-inventory.toml`.
3. **Ratified architecture decisions** — an ADR with recorded approval.
4. **This governance set** — rules about documents themselves.
5. **Domain documentation** — `docs/architecture/`, `docs/subsystems/`, and so on.
6. **Narrative and historical material** — `docs/handbook/`, `docs/engineering/`,
   `docs/refactor/`, `docs/audits/`.

Level 6 material is **retained, not authoritative**. It contains real
engineering evidence and is therefore never deleted; it is superseded through
an explicit record, not by silent removal. See
[KELSON-GOV-009](source-authority-register.md).

## Known gap: the missing ADR corpus

`specs/ADR/` does not exist. Twenty-eight distinct ADR identifiers
(`0007`–`0053`) are cited across `Cargo.toml`, `deps-policy.toml`,
`platform/keel-contracts/api-registry.toml` and Rust source, but **no ADR
document is present for any of them.**

`tools/ci/adr-index.sh` gates on `specs/ADR/README.md` and would fail
immediately if it ran in CI, which it does not.

This programme does not fabricate the missing ADRs. Fabricating a decision
record and marking it approved would be the most damaging thing this
documentation set could do. Instead:

- `docs/architecture/adr-register.md` lists all 28 identifiers with status
  `MISSING_DOCUMENT` and the exact files that cite each one.
- `docs/documentation-audit/implementation-status-conflicts.csv` records the
  conflict as `CONFLICT-002` at severity `BLOCKER`.
- Reconstructing or re-ratifying an ADR requires an authorized owner and the
  original text; see [KELSON-GOV-005](document-lifecycle.md) § Reconstructing
  a missing decision record.

## How a document moves through this system

```mermaid
flowchart LR
    A[Author writes<br/>DRAFT] --> B{Metadata<br/>valid?}
    B -- no --> A
    B -- yes --> C[IN_REVIEW]
    C --> D{Reviewer<br/>accepts?}
    D -- no --> A
    D -- yes --> E[APPROVED]
    E --> F[PUBLISHED]
    F --> G[SUPERSEDED]
    G --> H[ARCHIVED]
    H -.retained as evidence.-> H
```

Capability maturity is tracked on a **separate** line and never influences this
flow. A `DRAFT` document about a `QUALIFIED` capability is legal; so is a
`PUBLISHED` document about a `PROPOSED` one.

## Validation

Every document in `docs/` is checked by the toolchain in `tools/docs/`:

```bash
python tools/docs/doc_audit.py        # regenerate the inventory
python tools/docs/validate_metadata.py # frontmatter, ids, enums, unresolved markers
python tools/docs/check_links.py       # relative links and anchors
python tools/docs/check_registry.py    # registry schema + cross-references
python tools/docs/check_duplicate_ids.py
python tools/docs/check_traceability.py
python tools/docs/check_coverage.py
python tools/docs/report_health.py
```

These are **documentation checks only.** They do not compile, test or qualify
any Rust code. No CI workflow invokes them yet — wiring them is a separate,
reviewed change to `.github/workflows/`.

## What this governance set does not do

- It does not assign owners.
- It does not approve anything.
- It does not restore the missing ADR corpus.
- It does not fix the acceptance matrix.
- It does not prove any implementation claim.

It defines the rules under which those things can be done honestly.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial governance set authored at commit `7bf91e3`, based on the Phase Zero audit |
