---
doc_id: KELSON-TPL-018
title: Audit Report Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - auditor
  - executive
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
related_evidence: []
related_releases: []
review_cycle: on-change
---

# Audit Report Template

An audit report evaluates a subject against a stated standard, records the
evidence examined, and issues findings with severities and required dispositions.
It is written for a reader who was not present and who must be able to reach the
same conclusion from the same evidence.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Audit identity

| Field | Value |
|---|---|
| Audit subject | {{PLACEHOLDER}} |
| Standard applied | {{PLACEHOLDER}} |
| Commit or artefact audited | {{PLACEHOLDER}} |
| Period covered | {{PLACEHOLDER}} |
| Auditor | {{PLACEHOLDER}} |
| Independence statement | {{PLACEHOLDER}} |
| Report classification | {{PLACEHOLDER}} |

State the auditor's independence plainly. An audit performed by the author of the
thing audited is a self-assessment and must be labelled as one.

## 2. Objectives and scope

### Objectives

- {{PLACEHOLDER}}

### In scope

| Area | What was examined | Depth |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | full / sample / walkthrough |

### Out of scope

| Area | Reason excluded |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 3. Method

| Technique | Applied to | Sample size | Limitation |
|---|---|---|---|
| document review | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| source inspection | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| tool execution | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| interview | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 4. Evidence examined

| Evidence | Type | Path | Commit | Term |
|---|---|---|---|---|
| {{PLACEHOLDER}} | source / document / run output / configuration | `{{path}}` | {{PLACEHOLDER}} | `{{evidence_term}}` |

Terms follow [the evidence vocabulary](../governance/evidence-vocabulary.md). An
audit conclusion resting on a `NOT_RUN` check must say so.

## 5. Findings

| ID | Finding | Severity | Criterion violated | Evidence |
|---|---|---|---|---|
| F-001 | {{PLACEHOLDER}} | critical / high / medium / low / observation | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Finding F-001 — {{title}}

- **Condition:** {{PLACEHOLDER}}
- **Criteria:** {{PLACEHOLDER}}
- **Cause:** {{PLACEHOLDER}}
- **Effect:** {{PLACEHOLDER}}
- **Recommendation:** {{PLACEHOLDER}}
- **Management response:** {{PLACEHOLDER}}
- **Owner and due date:** {{PLACEHOLDER}}

Repeat the subsection for each finding above `observation`. A finding with no
owner and no date is not a finding; it is a remark.

## 6. Positives observed

| Observation | Evidence |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 7. Limitations of this audit

| Limitation | Consequence for the conclusions |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Mandatory. An audit report that does not state its limits is claiming universal
coverage.

## 8. Opinion

| Field | Value |
|---|---|
| Overall opinion | satisfactory / satisfactory with findings / unsatisfactory |
| Basis | {{PLACEHOLDER}} |
| Scope qualifier | {{PLACEHOLDER}} |
| Issued by | {{PLACEHOLDER}} |
| Issue reference | {{PLACEHOLDER}} |

## 9. Follow-up

| Finding | Disposition | Scheduled verification | Closed at |
|---|---|---|---|
| F-001 | remediate / accept / defer | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
