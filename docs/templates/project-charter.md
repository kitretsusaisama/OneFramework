---
doc_id: KELSON-TPL-001
title: Project Charter Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - product
  - executive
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

# Project Charter Template

A project charter authorizes a bounded piece of work. It records the problem, the
outcome the work is chartered to deliver, the person accountable for that
outcome, and what the work deliberately does not cover. Use it before
significant engineering starts, so that the scope argument happens once, in
writing, instead of repeatedly in review.

## Unresolved markers

This template carries fill-in points of four kinds:

| Marker | Meaning | Required action before approval |
|---|---|---|
| `{{PLACEHOLDER}}` | An author must supply a value | Replace it with the real value |
| `TBD` | Not yet decided | Decide it, or record it as an open question with an owner |
| `TODO` | Known work still owed on this document | Complete it |
| `FIXME` | Content known to be wrong or misleading | Correct it |

All four must be removed before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` fails any document that still carries one of
these markers at those statuses; `docs/templates/` is exempt only because a
template is the blank form, not the filled document.

## 1. How to use this template

1. Copy this file to the destination domain directory and give it a new
   `doc_id` from the allocation rules in
   [`document-id-registry.md`](../governance/document-id-registry.md).
2. Set `status: DRAFT`, keep `owner: UNASSIGNED` until a named person accepts
   accountability, and leave `reviewers` empty until review is actually
   requested.
3. Replace every `{{PLACEHOLDER}}`. Delete sections that do not apply rather
   than leaving them empty; an empty section reads as an unmade decision.
4. Keep the charter to roughly four pages of Markdown. Detail belongs in the
   design documents it links to.

## 2. Problem statement

State the problem in observable terms, without the proposed solution.

- **Current situation:** {{PLACEHOLDER}}
- **Who is affected:** {{PLACEHOLDER}}
- **Cost of leaving it unsolved:** {{PLACEHOLDER}}
- **Evidence that the problem is real:** {{PLACEHOLDER}} — cite a source path, a
  measurement, or an incident reference, not an impression.

## 3. Vision statement

One paragraph describing the state of the world once the project has succeeded.
Write it in the present tense, as if it had already happened, so that success is
recognizable rather than aspirational.

{{PLACEHOLDER}}

## 4. Objectives

Between three and seven objectives. An objective is a direction of change, not a
task.

| ID | Objective | Why it matters | Linked requirement |
|---|---|---|---|
| OBJ-001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `BR-NNNN` / `REQ-NNNN` |

## 5. Success criteria

A success criterion must be measurable by a named method at a named point in
time. "Improved reliability" is not a criterion; "the p99 read latency is below
{{PLACEHOLDER}} ms on {{PLACEHOLDER}} hardware, measured by {{PLACEHOLDER}}"
is.

| Criterion | Measure | Target | Verification method | Evidence term |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{evidence_term}}` |

Evidence terms are defined in
[`evidence-vocabulary.md`](../governance/evidence-vocabulary.md). A criterion
that cannot be measured is a wish; either instrument it or drop it.

## 6. Scope

State what the project will change, in units a reviewer can check.

- **In scope:** {{PLACEHOLDER}}
- **Affected packages and directories:** {{PLACEHOLDER}}
- **Affected external interfaces:** {{PLACEHOLDER}}
- **Affected data:** {{PLACEHOLDER}}

## 7. Non-goals

Non-goals are the most load-bearing part of a charter, because they are the only
defence against scope growth. Each non-goal names what is excluded and where
that excluded work would live if it is ever chartered.

| Non-goal | Why excluded now | Where it belongs if pursued |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 8. Stakeholders and accountability

| Role | Named person or `UNASSIGNED` | Responsibility |
|---|---|---|
| Executive sponsor | {{PLACEHOLDER}} | Accepts the outcome and the risk |
| Accountable owner | {{PLACEHOLDER}} | The single sign-off |
| Lead engineer | {{PLACEHOLDER}} | Delivers the work |
| Consulted | {{PLACEHOLDER}} | Must be asked before scope changes |
| Informed | {{PLACEHOLDER}} | Told after decisions |

Writing a plausible name into this table when no person has accepted the role
converts a visible gap into an invisible falsehood. `UNASSIGNED` is the correct
value until acceptance is recorded.

## 9. Constraints

| Constraint | Kind | Consequence if violated |
|---|---|---|
| {{PLACEHOLDER}} | technical / legal / budgetary / staffing / schedule | {{PLACEHOLDER}} |

## 10. Risks and mitigations

| ID | Risk | Likelihood | Impact | Mitigation | Owner |
|---|---|---|---|---|---|
| RISK-001 | {{PLACEHOLDER}} | high / medium / low | high / medium / low | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Milestones

| Milestone | Definition of done | Target date or trigger |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Use a trigger rather than a calendar date where the dependency is on another
team; a date nobody controls is a forecast, not a plan.

## 12. Approval record

| Field | Value |
|---|---|
| Decision reference | {{PLACEHOLDER}} |
| Approver | {{PLACEHOLDER}} |
| Approved at | {{PLACEHOLDER}} |
| Scope approved | {{PLACEHOLDER}} |

No approval is recorded until a named person has accepted it. A charter with an
empty approval record is authorized by nobody, and is therefore still a draft.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
