---
doc_id: KELSON-TPL-010
title: Kernel Layer Specification Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - architecture
  - engineering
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
related_evidence: []
related_releases: []
review_cycle: on-change
---

# Kernel Layer Specification Template

A kernel layer specification defines one layer of the foundation: what it owns,
what it refuses to own, the exact surface it exposes, the dependency directions
it may and may not use, and how it behaves under concurrency, failure and
shutdown. Layer specifications are the documents that make layer-dependency
rules enforceable rather than aspirational.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Purpose and position in the layer model

| Field | Value |
|---|---|
| Layer | {{PLACEHOLDER}} |
| Packages in the layer | {{PLACEHOLDER}} |
| Layer above | {{PLACEHOLDER}} |
| Layer below | {{PLACEHOLDER}} |
| Accountable owner | {{PLACEHOLDER}} |

### Purpose

{{PLACEHOLDER}}

## 2. Responsibilities and non-responsibilities

| This layer is responsible for | This layer is explicitly not responsible for |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

The right-hand column is the load-bearing one: almost every layer violation is
the result of a responsibility silently migrating upward because nobody wrote
down that it belonged lower.

## 3. Components

| Component | Package | Responsibility | Public | Owner |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `{{package}}` | {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} |

```mermaid
flowchart TD
    subgraph layer["{{layer name}}"]
        c1["{{component}}"]
    end
    above["{{layer above}}"] --> layer
    layer --> below["{{layer below}}"]
```

## 4. Public interfaces

| Item | Kind | Signature | Guarantee | Stability |
|---|---|---|---|---|
| {{PLACEHOLDER}} | fn / type / trait / macro / const | `{{signature}}` | {{PLACEHOLDER}} | stable / experimental |

State the compatibility promise for each item explicitly. A public item with no
declared stability is treated as internal by consumers who guess, and guessed
wrong.

## 5. Internal types

| Type | Visibility | Meaning | Invariants | May be stored across awaits |
|---|---|---|---|---|
| {{PLACEHOLDER}} | crate / module | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

## 6. Data structures

| Structure | Ownership | Sharing | Lifetime | Mutable after construction |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | exclusive / shared | {{PLACEHOLDER}} | yes / no |

## 7. Dependency boundaries

| Dependency | Direction | Permitted | Enforcement | Reason if not permitted |
|---|---|---|---|---|
| `{{package}}` | inbound / outbound | yes / no | `cargo xtask dep-rules` | {{PLACEHOLDER}} |

Record every current violation in this table rather than omitting the row. A
boundary table that shows only the intended state is a wish list; one that shows
intended and actual lets a reviewer see the gap.

## 8. Execution behaviour

| Property | Value |
|---|---|
| Execution model | sync / async / caller-agnostic |
| Blocking operations | {{PLACEHOLDER}} |
| Reentrancy | {{PLACEHOLDER}} |
| Ordering guarantees | {{PLACEHOLDER}} |
| Cancellation points | {{PLACEHOLDER}} |

## 9. State transitions and lifecycle

| Phase | Entered by | State established | Failure behaviour |
|---|---|---|---|
| construction | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| activation | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| shutdown | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Lifecycle guarantees

- **Constructors do not block on {{PLACEHOLDER}}:** {{PLACEHOLDER}}
- **After shutdown, calls {{PLACEHOLDER}}:** {{PLACEHOLDER}}

## 10. Error semantics

| Error class | Meaning | Returned as | Caller must | Panics |
|---|---|---|---|---|
| programming error | caller violated a precondition | {{PLACEHOLDER}} | fix the caller | yes / no |
| environmental error | dependency or resource unavailable | {{PLACEHOLDER}} | retry or degrade | no |
| exhaustion | a documented bound was hit | {{PLACEHOLDER}} | {{PLACEHOLDER}} | no |

State whether the layer may panic at all, and if it may, in which conditions. A
library layer that panics on environmental failure forces a policy decision onto
every caller.

## 11. Concurrency model

| Concern | Guarantee | Mechanism | Verified by |
|---|---|---|---|
| Shared access | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` |
| Send / Sync bounds | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Lock ordering | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Poisoning | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 12. Security assumptions

| Assumption | Whose obligation | If violated |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

| Unsafe surface | Location | Invariant relied on | Review record |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{path}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An `unsafe` block whose invariant is not written down is unreviewable. Name the
invariant and the record that checked it.

## 13. Performance characteristics

| Operation | Complexity | Target | Measured | Method |
|---|---|---|---|---|
| {{PLACEHOLDER}} | O({{PLACEHOLDER}}) | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} |

State the layer's allocation policy: whether public operations allocate, and
whether callers may rely on that.

## 14. Failure modes and recovery

| Failure mode | Symptom | Isolated to | Recovery | Runbook |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `OPS-NNNN` |

## 15. Test requirements

| Requirement | Level | Identifier | Evidence term |
|---|---|---|---|
| Every public item has a documented guarantee under test | unit | `TEST-NNNN` | `UNIT_PASS` |
| Layer dependency rules hold | static | {{PLACEHOLDER}} | `STATIC_PASS` |
| Concurrency guarantees hold | integration | `TEST-NNNN` | `INTEGRATION_PASS` |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` | `{{evidence_term}}` |

## 16. Integration requirements

| Consumer | What it may assume | What it must not assume | Contract |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SPEC-NNNN` |

## 17. Implementation evidence

| Claim | Evidence | Term | Commit |
|---|---|---|---|
| The public surface is as specified | `{{path}}` | `SOURCE_PRESENT` | {{PLACEHOLDER}} |
| The layer builds | `{{command}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |
| Dependency rules hold | `cargo xtask dep-rules` | `{{evidence_term}}` | {{PLACEHOLDER}} |

Evidence is defined in
[the evidence vocabulary](../governance/evidence-vocabulary.md) and is valid only
for the commit it was recorded on.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
