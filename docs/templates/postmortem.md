---
doc_id: KELSON-TPL-023
title: Postmortem Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - operations
  - engineering
  - architecture
  - executive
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

# Postmortem Template

A postmortem explains why an incident happened and what will prevent the next one.
It is blameless in method, not in consequence: it names systemic causes precisely
and assigns actions to roles, but it does not attribute failure to a person who
was working inside a system that allowed the failure.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Postmortem identity

| Field | Value |
|---|---|
| Incident | `{{incident_ref}}` |
| Incident report | `{{doc_id}}` |
| Severity | SEV-1 / SEV-2 / SEV-3 |
| Postmortem owner | {{PLACEHOLDER}} |
| Review meeting | {{PLACEHOLDER}} |
| Attendees | {{PLACEHOLDER}} |
| Status | draft / reviewed / actions-open / closed |

## 2. Executive summary

Four to six sentences a non-engineer can act on: what broke, how long it lasted,
who was affected, the single most important cause, and the most important change
being made as a result.

{{PLACEHOLDER}}

## 3. Impact

| Dimension | Value |
|---|---|
| Duration of customer impact | {{PLACEHOLDER}} |
| Users affected | {{PLACEHOLDER}} |
| Requests failed | {{PLACEHOLDER}} |
| Data loss | {{PLACEHOLDER}} |
| Financial impact | {{PLACEHOLDER}} |
| Detection | {{PLACEHOLDER}} |

## 4. Timeline

Detailed, in UTC, with the responder actions and the system events interleaved.

| Time | Actor | Event | Evidence |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 5. Contributing factors

List every factor that had to be true for the incident to reach the severity it
did. The incident was not caused by one of them.

| ID | Factor | Category | Would the incident have occurred without it |
|---|---|---|---|
| CF-001 | {{PLACEHOLDER}} | design / implementation / configuration / process / observability / staffing | yes / no |

Categories matter more than the story: a design factor and a staffing factor are
remediated in different documents by different owners.

## 6. Root cause analysis

### Analysis method

{{PLACEHOLDER}} — for example five whys, fault tree, or a counterfactual
walkthrough. Name the method actually used.

### Findings

| Level | Finding | Evidence |
|---|---|---|
| proximate | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| contributing | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| systemic | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Separating proximate from systemic is the point of the exercise. A proximate
cause with no systemic finding produces a fix that lasts until the next time.

## 7. What went well

| Observation | Why it mattered |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 8. What went badly

| Observation | Consequence | Contributing factor |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | CF-001 |

## 9. Detection and response analysis

| Question | Answer | Finding |
|---|---|---|
| Time to detect | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Time to mitigate | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Did monitoring fire correctly | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Did the runbook apply | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Was escalation timely | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Action items

| ID | Action | Type | Owner role | Due | Tracking | Verification |
|---|---|---|---|---|---|---|
| AI-001 | {{PLACEHOLDER}} | prevent / detect / mitigate / document | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An action with no verification method is a resolution to try harder. Name the
test, check or document that will show the action worked.

## 11. Lessons

| Lesson | Applies to | Where it is recorded |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

A lesson that lives only in this document will be relearned. Point it at a
runbook, a checklist, a test or an ADR.

## 12. Supporting evidence

| Evidence | Path | Commit | Term |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{path}}` | {{PLACEHOLDER}} | `{{evidence_term}}` |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
