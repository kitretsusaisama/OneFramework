---
doc_id: KELSON-TPL-002
title: Product Requirements Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - product
  - engineering
  - quality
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

# Product Requirements Template

A product requirements document states what users need and how the product will
be judged as meeting that need, before engineering chooses a solution. It is
written in user-visible terms: personas, journeys, capabilities and acceptance
criteria. It deliberately does not choose architectures, packages or schemas;
those belong in the system requirements and design documents it seeds.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. How to use this template

1. Copy to `docs/00-project/` and allocate a `KELSON-PROJ-` `doc_id`
   ([allocation rules](../governance/document-id-registry.md)).
2. Keep it to user-visible statements. If a sentence names a crate, a table or a
   function, it belongs in the
   [system requirements](system-requirements.md) instead.
3. Give every capability a stable identifier in the `CAP-NNNN` form and never
   renumber it; downstream requirement, test and evidence records will cite it.

## 2. Problem and context

- **Problem:** {{PLACEHOLDER}}
- **Current workaround:** {{PLACEHOLDER}}
- **Why it is inadequate:** {{PLACEHOLDER}}
- **Business or user evidence:** {{PLACEHOLDER}} — cite a source path,
  measurement or incident identifier.

## 3. Personas

| Persona | Context | Goals | Frustrations today | Frequency of use |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | daily / weekly / occasional |

Keep the list short. A persona nobody can name an actual user for is a
placeholder, not a requirement.

## 4. User journeys

Describe each journey as a numbered sequence a reviewer can follow. State the
trigger, the steps, the outcome and what happens when a step fails.

### Journey 1 — {{journey name}}

| Step | Actor | Action | System response | Failure path |
|---|---|---|---|---|
| 1 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Add one subsection per distinct journey. Do not merge journeys that have
different failure behaviour.

## 5. Capability list

A capability is a durable unit of user-visible ability, not a sprint item and not
an implementation. Identifiers are permanent once published.

| ID | Capability | Persona served | Priority | Source of demand |
|---|---|---|---|---|
| CAP-0001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | must / should / could / will-not | {{PLACEHOLDER}} |

Priority vocabulary — state which one this document uses, and use only it:

| Priority | Meaning |
|---|---|
| `must` | The release is not shippable without it |
| `should` | Important, but a release with a recorded exception is acceptable |
| `could` | Desirable; dropped first under constraint |
| `will-not` | Deliberately excluded from this release |

## 6. Acceptance criteria

Every `must` capability needs at least one acceptance criterion that a verifier
can execute without interviewing the author.

| Criterion ID | Capability | Given | When | Then | Verified by |
|---|---|---|---|---|---|
| AC-0001 | CAP-0001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` / manual |

Criteria written as "the system works correctly" are not criteria. Name the
observable signal.

## 7. Non-functional expectations

State targets the user can feel: latency, availability, capacity, retention,
accessibility, localization. Numeric targets and their measurement point belong
here; the engineering response belongs in the system requirements.

| Attribute | Target | Measurement point | Evidence term |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{evidence_term}}` |

Evidence terms are defined in
[the evidence vocabulary](../governance/evidence-vocabulary.md).

## 8. Out of scope

| Excluded capability | Reason | Revisit trigger |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An out-of-scope item with no revisit trigger is an unowned decision. Either name
the trigger or delete the row.

## 9. Dependencies and assumptions

| Dependency or assumption | What it means | Consequence if false |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Open questions

| Question | Owner | Needed by | Resolution |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TBD` |

## 11. Traceability

| Capability | System requirement | Design | Verification | Release |
|---|---|---|---|---|
| CAP-0001 | `REQ-NNNN` | `SPEC-NNNN` | `TEST-NNNN` | `REL-NNNN` |

The chain is defined in
[the traceability model](../governance/traceability-model.md). A blank cell is a
reported gap, not an acceptable state for an approved document.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
