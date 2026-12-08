---
doc_id: KELSON-TPL-030
title: Enterprise Assurance Report Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - auditor
  - executive
  - security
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

# Enterprise Assurance Report Template

An enterprise assurance report answers a procurement or audit question: does this
system meet the controls it is claimed to meet, what is the evidence for each, and
where are the gaps? It is written for a reader outside the engineering
organisation who will make a decision from it, so the evidence index is the
substance and the prose is the guide to it.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Report identity

| Field | Value |
|---|---|
| Subject | {{PLACEHOLDER}} |
| Assessment period | {{PLACEHOLDER}} |
| Commit or release assessed | `REL-NNNN` |
| Framework or control set | {{PLACEHOLDER}} |
| Prepared by | {{PLACEHOLDER}} |
| Independent reviewer | {{PLACEHOLDER}} |
| Classification | {{PLACEHOLDER}} |

## 2. Purpose and intended use

State what decision this report supports and what it must not be used for. An
assurance report that is silently reused as a security certification is worse than
none.

{{PLACEHOLDER}}

## 3. Scope

| Included | Excluded | Why excluded |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 4. Control objectives

| ID | Control objective | Source | Applies to |
|---|---|---|---|
| CO-001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 5. Controls and status

| Objective | Control | Implementation status | Evidence | Result |
|---|---|---|---|---|
| CO-001 | `SEC-NNNN` | implemented / partial / absent | `EVID-NNNN` | effective / partial / ineffective / not tested |

Use the evidence terms from
[the evidence vocabulary](../governance/evidence-vocabulary.md) in the evidence
column. A control recorded as implemented with no evidence is `SOURCE_PRESENT`,
not effective.

## 6. Evidence index

The substance of the report. Every row is a claim a reader can check.

| ID | Claim | Evidence artefact | Path | Commit | Term |
|---|---|---|---|---|---|
| EV-001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{path}}` | {{PLACEHOLDER}} | `{{evidence_term}}` |

## 7. Assessment method

| Method | Applied to | Coverage | Limitation |
|---|---|---|---|
| document review | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| source inspection | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| tool execution | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| interview | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 8. Gaps

| ID | Gap | Objective affected | Severity | Consequence | Remediation owner |
|---|---|---|---|---|---|
| GAP-001 | {{PLACEHOLDER}} | CO-001 | critical / high / medium / low | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

A gap named with no consequence is a checklist item. Name what a customer is
exposed to while it is open.

## 9. Statement of limitations

| Limitation | Consequence for the conclusions |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Mandatory and non-negotiable. Name at minimum: what was not tested, what was
sampled rather than examined exhaustively, what depends on evidence produced by
others, and the commit at which the assessment stops being valid.

## 10. Opinion

| Field | Value |
|---|---|
| Overall posture | meets / partially meets / does not meet |
| Basis | {{PLACEHOLDER}} |
| Scope qualifier | {{PLACEHOLDER}} |
| Validity period | {{PLACEHOLDER}} |
| Signed by | {{PLACEHOLDER}} |
| Signature reference | {{PLACEHOLDER}} |

An opinion signed by nobody is a draft opinion.

## 11. Follow-up

| Gap | Action | Owner role | Due | Verified by |
|---|---|---|---|---|
| GAP-001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
