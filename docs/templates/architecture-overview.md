---
doc_id: KELSON-TPL-004
title: Architecture Overview Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - architecture
  - engineering
  - operations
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

# Architecture Overview Template

An architecture overview describes how a system is put together at a level a new
senior engineer can absorb in half an hour: its context, its containers, its
components, how data moves between them, where it runs, and which decisions
produced that shape. It is a map, not the territory — every box on it links to
the specification that owns the detail.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Purpose and audience

- **What this document answers:** the shape of the system and why it has that
  shape.
- **What it does not answer:** field-level data structures, function signatures
  and operational procedure — those live in the design and runbook documents
  linked from each section.
- **Intended readers:** {{PLACEHOLDER}}

## 2. System context

Who and what surrounds the system. Show the system as one box and everything it
talks to as external.

```mermaid
flowchart LR
    user[{{actor}}] --> system[{{system name}}]
    system --> external[{{external system}}]
```

| External actor or system | Direction | Protocol | Contract owner |
|---|---|---|---|
| {{PLACEHOLDER}} | inbound / outbound | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State explicitly what is inside the boundary and what is not. An unstated
boundary is discovered later as an integration.

## 3. Container view

A container is a separately deployable or separately runnable unit: a process, a
service, a database, a job runner, a CLI. One box per container, with the
technology and the responsibility.

| Container | Technology | Responsibility | Owns data | Deployed by |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

```mermaid
flowchart TD
    api[{{container: api}}] --> core[{{container: core}}]
    core --> db[({{container: database}})]
```

Label the diagram `PROPOSED` if it has not been verified against source. A
diagram that has drifted from the code is worse than no diagram.

## 4. Component view

Components are the significant modules inside a container. Map each to the
workspace package that implements it; a component with no package is a proposal,
not a description.

| Component | Container | Package | Responsibility | Specification |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{package}}` | {{PLACEHOLDER}} | `SPEC-NNNN` |

## 5. Data flow

Describe the primary flows end to end, including where data is transformed and
where it is persisted. One subsection per flow.

### Flow — {{flow name}}

| Step | From | To | Payload | Persistence | Failure behaviour |
|---|---|---|---|---|---|
| 1 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | none / `{{table}}` | {{PLACEHOLDER}} |

## 6. Deployment view

| Environment | Containers | Infrastructure | Data store | Owner |
|---|---|---|---|---|
| development | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| staging | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| production | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Include the unit of deployment and the unit of rollback. If they differ, say how.

## 7. Cross-cutting concerns

Each concern gets a short paragraph naming the mechanism and the document that
owns it. Do not restate the mechanism here; restating it creates a second copy
that will drift.

| Concern | Mechanism | Owner document |
|---|---|---|
| Authentication and authorization | {{PLACEHOLDER}} | `SEC-NNNN` / `SPEC-NNNN` |
| Observability | {{PLACEHOLDER}} | `SPEC-NNNN` |
| Configuration | {{PLACEHOLDER}} | `SPEC-NNNN` |
| Error handling | {{PLACEHOLDER}} | `SPEC-NNNN` |
| Data retention | {{PLACEHOLDER}} | `SPEC-NNNN` |
| Dependency and supply chain | {{PLACEHOLDER}} | `SPEC-NNNN` |

## 8. Quality attributes

| Attribute | Requirement | Architectural response | Where it is verified |
|---|---|---|---|
| {{PLACEHOLDER}} | `REQ-NNNN` | {{PLACEHOLDER}} | `TEST-NNNN` |

## 9. Decisions referenced

| Decision | Title | Status | Affects |
|---|---|---|---|
| `ADR-NNNN` | {{PLACEHOLDER}} | proposed / accepted / superseded | {{PLACEHOLDER}} |

A decision cited here and absent from the ADR register is a traceability defect
(`TRACE-ADR-MISSING-DOCUMENT`). See
[the traceability model](../governance/traceability-model.md).

## 10. Known limitations

| Limitation | Consequence | Mitigation | Accepted by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Name the limitation in the section that creates it rather than in a closing
caveat.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
