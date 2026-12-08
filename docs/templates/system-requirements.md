---
doc_id: KELSON-TPL-003
title: System Requirements Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - architecture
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

# System Requirements Template

A system requirements document translates product intent into requirements the
engineering organisation can implement, verify and trace. Each requirement is
single, numbered, testable and carries the method by which it will be verified.
Use it after the product requirements are agreed and before design commits to a
particular structure.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. How to use this template

1. Copy to `docs/specifications/` and allocate a `KELSON-SPEC-` `doc_id`.
2. One requirement per row. A row containing "and" is usually two requirements.
3. Every requirement needs a verification method. A requirement nobody can
   verify is a preference, and preferences do not belong in this document.

## 2. Scope and stakeholders

| Field | Value |
|---|---|
| System or capability in scope | {{PLACEHOLDER}} |
| Parent product capability | `CAP-NNNN` |
| Accountable owner | {{PLACEHOLDER}} |
| Consulted reviewers | {{PLACEHOLDER}} |
| Verification owner | {{PLACEHOLDER}} |

## 3. Requirement conventions

| Field | Rule |
|---|---|
| Identifier | `REQ-NNNN`, allocated once, never renumbered |
| Statement | One obligation, present tense, "shall" or "must" |
| Rationale | Why the requirement exists; links to a `CAP-NNNN` or `BR-NNNN` |
| Verification | One of the methods in §6 |
| Priority | `must` / `should` / `could` / `will-not` |
| Status | `proposed` / `accepted` / `implemented` / `verified` / `withdrawn` |

## 4. Functional requirements

| ID | Requirement | Rationale | Priority | Status |
|---|---|---|---|---|
| REQ-0001 | The system shall {{PLACEHOLDER}}. | {{PLACEHOLDER}} | must | proposed |

Add subsections when the set is large — grouping by capability keeps the table
readable, and a single 200-row table is not.

## 5. Non-functional requirements

| ID | Attribute | Requirement | Target and measurement point | Priority |
|---|---|---|---|---|
| REQ-0100 | performance | {{PLACEHOLDER}} | {{PLACEHOLDER}} | must |
| REQ-0101 | availability | {{PLACEHOLDER}} | {{PLACEHOLDER}} | must |
| REQ-0102 | security | {{PLACEHOLDER}} | {{PLACEHOLDER}} | must |
| REQ-0103 | observability | {{PLACEHOLDER}} | {{PLACEHOLDER}} | should |
| REQ-0104 | operability | {{PLACEHOLDER}} | {{PLACEHOLDER}} | should |

Attribute vocabulary: performance, scalability, availability, reliability,
recoverability, security, privacy, maintainability, testability, portability,
compatibility, observability, operability, accessibility, localization,
sustainability. Use one of these words, or justify a new one in the row.

## 6. Verification method

Every requirement declares exactly one primary method. The method determines
which evidence term a completed verification may claim.

| Method | Means | Evidence term on success |
|---|---|---|
| `analysis` | Reasoning over a model or calculation; no execution | `SOURCE_PRESENT` at best |
| `inspection` | A human examines the artifact against a checklist | `STATIC_PASS` |
| `demonstration` | The behaviour is exercised and observed | `INTEGRATION_PASS` |
| `test` | An automated test asserts the requirement | `UNIT_PASS` / `INTEGRATION_PASS` |
| `conformance` | A contract suite asserts the requirement | `CONFORMANCE_PASS` |
| `benchmark` | A measured run compares against the target | `PERFORMANCE_PASS` |
| `security-test` | A scan or attack scenario exercises the control | `SECURITY_PASS` |

Terms are defined in
[the evidence vocabulary](../governance/evidence-vocabulary.md). A positive term
is valid only for the commit it was recorded on.

## 7. Interfaces

| Interface | Direction | Counterparty | Contract | Constraints |
|---|---|---|---|---|
| {{PLACEHOLDER}} | inbound / outbound | {{PLACEHOLDER}} | `API-NNNN` / `SPEC-NNNN` | {{PLACEHOLDER}} |

## 8. Constraints

| Constraint | Kind | Applies to | Consequence |
|---|---|---|---|
| {{PLACEHOLDER}} | platform / toolchain / legal / data / operational | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Requirement-to-verification matrix

| Requirement | Primary method | Verification record | Evidence term | Commit |
|---|---|---|---|---|
| REQ-0001 | test | `TEST-NNNN` | `{{evidence_term}}` | `{{commit}}` |

Leave the evidence term blank until a run exists. Writing `UNIT_PASS` for a test
that has never executed is the failure mode this column exists to prevent.

## 10. Traceability

| Business requirement | Product capability | System requirement | Design | Package | Test | Release |
|---|---|---|---|---|---|---|
| `BR-NNNN` | `CAP-NNNN` | `REQ-NNNN` | `SPEC-NNNN` | `{{package}}` | `TEST-NNNN` | `REL-NNNN` |

See [the traceability model](../governance/traceability-model.md) for the
required links and the refusal codes that report a missing one.

## 11. Open issues

| Issue | Affects | Owner | Disposition |
|---|---|---|---|
| {{PLACEHOLDER}} | `REQ-NNNN` | {{PLACEHOLDER}} | `TBD` |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
