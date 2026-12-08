---
doc_id: KELSON-TPL-008
title: Low-Level Design Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - architecture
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

# Low-Level Design Template

A low-level design specifies one component precisely enough to implement without
further architectural decisions: its types, its state, its algorithms, its error
handling and its edge cases. It sits below the
[high-level design](high-level-design.md), which fixes the boundaries this
document works inside.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Component under design

| Field | Value |
|---|---|
| Component | {{PLACEHOLDER}} |
| Package | `{{package}}` |
| Module or file | `{{path}}` |
| Parent high-level design | `SPEC-NNNN` |
| Requirements served | `REQ-NNNN` |

## 2. Scope and boundaries

- **In scope:** {{PLACEHOLDER}}
- **Out of scope:** {{PLACEHOLDER}}
- **Callers assumed:** {{PLACEHOLDER}}
- **Concurrency context:** single-threaded / multi-threaded / async runtime / process-isolated

## 3. Responsibilities

| The component must | The component must not |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 4. Interfaces

### Public interface

| Item | Kind | Signature | Preconditions | Postconditions | Errors |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | fn / type / trait / const | `{{signature}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Internal interface

| Item | Consumers | Stability |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | internal — may change |

## 5. Data structures

For each structure: its fields, its invariants and who may mutate it.

### {{Structure name}}

| Field | Type | Meaning | Invariant |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{type}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Invariants that hold only between calls are stated separately from those that
hold at all times.

## 6. State machine

Required where the component has observable modes.

```mermaid
stateDiagram-v2
    [*] --> {{initial}}
    {{initial}} --> {{next}}: {{event}}
    {{next}} --> [*]: {{terminal event}}
```

| State | Meaning | Permitted events | Forbidden events and result |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 7. Sequence of operations

### Operation — {{operation name}}

1. {{PLACEHOLDER}}
2. {{PLACEHOLDER}}

| Step | Inputs | Outputs | Side effects | Blocking |
|---|---|---|---|---|
| 1 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

## 8. Algorithms

For each non-obvious algorithm: the approach, its complexity, and the bound it
relies on.

| Algorithm | Approach | Time | Space | Bound relied on |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Error paths

| Error | Detection | Type returned | Retryable | Caller obligation |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{ErrorType}}` | yes / no | {{PLACEHOLDER}} |

Distinguish programming errors from environmental errors explicitly. They have
different correct responses.

## 10. Concurrency and reentrancy

| Concern | Mechanism | Guarantee provided |
|---|---|---|
| Shared mutable state | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Blocking calls in async context | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Cancellation | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Resource behaviour

| Resource | Acquired when | Released when | Bound |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 12. Extension points

| Extension | Mechanism | What the implementer must guarantee |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 13. Test strategy

| Behaviour | Test level | Test identifier |
|---|---|---|
| {{PLACEHOLDER}} | unit / integration / conformance | `TEST-NNNN` |

## 14. Edge cases

| Case | Expected behaviour | Rationale |
|---|---|---|
| Empty input | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Maximum size | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Duplicate request | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Partial failure | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
