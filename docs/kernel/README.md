---
doc_id: EGHIL-KRN-001
title: Kernel Layer Index
document_type: index
domain: kernel

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0051
related_specs: []
related_packages:
  - kernel
  - eghil-core
related_requirements:
  - REQ-0001
related_tests: []
related_evidence:
  - docs/architecture/foundation/v1/TYPE_OWNERSHIP.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Kernel Layer Index

Where kernel knowledge lives, and why the layer count is not invented here.

## 1. The authoritative page

The kernel is specified in
[`docs/subsystems/kernel-and-foundation.md`](../subsystems/kernel-and-foundation.md).
That page is the canonical kernel document: component model, dependency
boundaries, error contract, time and deadline semantics, cancellation, limits,
unsafe posture, testing and acceptance criteria.

This page exists so the `kernel` documentation domain resolves to a real
document. It does not duplicate the subsystem specification.

## 2. What the kernel actually is

Measured from source at `7bf91e3`:

| Fact | Value |
|---|---|
| Package | `crates/kernel` |
| Files | 56 |
| Lines | 4,023 |
| `#[test]` functions | 75 |
| Public modules | 14 |
| External dependencies | `serde`, `thiserror`, `time`, `uuid` |
| Workspace dependencies | none (`deps-policy.toml` `platform = []`) |

## 3. The layer count is not invented

The programme brief asks for a detailed specification of every kernel layer, and
states that "the authoritative number and boundaries of layers must be
determined by the actual approved architecture, not invented."

The actual architecture in this tree has:

- **One crate**, `crates/kernel`, with fourteen public modules (see the
  subsystem page §5).
- **A draft constitution** at
  `docs/architecture/constitution/v2/ARCHITECTURE_CONSTITUTION.md`, whose status
  in `architecture-policy.toml` is `DRAFT_NOT_RATIFIED`.

So there are two candidate answers, and neither is approved:

1. **Fourteen modules** — the source structure.
2. **A layer model from the unratified constitution** — a proposal.

This index does **not** choose. Selecting a layer model is an architectural
decision requiring an owner, and inventing one would be exactly the failure this
documentation set is written to avoid. The gap is recorded in
`docs/documentation-audit/documentation-gap-register.csv`.

## 4. The one kernel constraint that is stated but not enforced

`ADR-0051` (no document) says `crates/kernel` stays async-free, and the
`deps-policy.toml` comment for `crates/application` records that the engine is
"the lowest layer allowed to await".

**No check enforces that the kernel contains no `async fn`.** The dependency
matrix enforces what the kernel depends on; it does not inspect function
colouring. So the constraint is `PROPOSED` — a comment, not a control.

## 5. Foundation registers

`docs/architecture/foundation/` holds five pre-standard registers:

| File | Subject |
|---|---|
| `v1/TYPE_OWNERSHIP.md` | Which type belongs to which layer |
| `v1/ERROR_CONTRACT.md` | The error taxonomy contract |
| `v1/error-code-registry.csv` | Error codes |
| `v1/CLOCK_DEADLINE_BUDGET.md` | Time and deadline semantics |
| `v1/CONTEXT_TRUST_BOUNDARY.md` | Context and trust |
| `v2/HOST-CONTEXT-ATTESTATION.md` | Host context attestation |

They predate this documentation standard, carry no metadata and have no owner.
They remain the most detailed kernel material in the repository; read them, but
treat them as evidence of intent rather than ratified specification.

## 6. Open gaps

| Gap | Acceptance criterion |
|---|---|
| No approved layer model | An owner ratifies either the 14-module structure or a named layer model |
| Kernel async-free claim unenforced | A check fails on an `async fn` in `crates/kernel` |
| Foundation registers unowned | Each register either adopted into this standard or marked superseded |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Index created at `7bf91e3`; layer model deliberately not chosen |
