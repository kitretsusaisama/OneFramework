---
doc_id: KELSON-TPL-007
title: High-Level Design Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - architecture
  - engineering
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

# High-Level Design Template

A high-level design explains how a capability is structured before anyone writes
code: the boundaries between parts, what each part is responsible for, how the
parts talk to each other, and where the operations fail. It stops at the level of
interfaces and responsibilities; the algorithms inside each part belong in the
[low-level design](low-level-design.md).

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Purpose and scope

- **Capability designed here:** `CAP-NNNN` / `REQ-NNNN`
- **What this design covers:** {{PLACEHOLDER}}
- **What it does not cover:** {{PLACEHOLDER}} — name the sister document that does.
- **Assumed reader:** {{PLACEHOLDER}}

## 2. Boundaries

State where this design stops. A boundary that is not written down is discovered
during integration.

| Boundary | Inside | Outside | Interface between |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

```mermaid
flowchart LR
    subgraph inside[Bounded context]
        a[{{component}}]
    end
    outside[{{external}}] --> inside
    inside --> outside
```

## 3. Responsibilities

| Component | Owns | Does not own | Depends on |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Two components owning the same fact is a design defect, not a convenience.

## 4. Interfaces

Every interface between components, with its direction and its stability
expectation.

| Interface | Provider | Consumer | Shape | Stability | Contract document |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | request/response / stream / shared state | internal / stable / experimental | `SPEC-NNNN` |

## 5. Data structures

The significant data a component holds or passes. Field-level detail belongs in
the [low-level design](low-level-design.md); this section names the structures,
their identity and their lifetime.

| Structure | Meaning | Identity | Lifetime | Owner component |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | request / session / process / permanent | {{PLACEHOLDER}} |

## 6. Sequence of operations

One subsection per significant operation, showing the order of calls and where
state changes.

### Operation — {{operation name}}

| Step | Component | Action | State change | Failure mode |
|---|---|---|---|---|
| 1 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | none / {{PLACEHOLDER}} | {{PLACEHOLDER}} |

```mermaid
sequenceDiagram
    participant A as {{component A}}
    participant B as {{component B}}
    A->>B: {{call}}
    B-->>A: {{result}}
```

## 7. Error paths

| Error condition | Detected at | Propagation | Caller observes | Recovery |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | returned / raised / logged / retried | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Design the error path with the same care as the success path; an undocumented
error path is where the incident will happen.

## 8. Extension points

| Extension point | Kind | What may be plugged in | Compatibility promise |
|---|---|---|---|
| {{PLACEHOLDER}} | trait / registry / configuration / event | {{PLACEHOLDER}} | stable / experimental |

## 9. Non-functional design responses

| Requirement | Design response | Where verified |
|---|---|---|
| `REQ-NNNN` {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` |

## 10. Alternatives considered

| Alternative | Why rejected |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Risks and open questions

| Item | Kind | Impact if realized | Owner |
|---|---|---|---|
| {{PLACEHOLDER}} | risk / open question | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
