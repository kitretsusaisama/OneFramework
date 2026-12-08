---
doc_id: KELSON-TPL-020
title: Deployment Guide Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - operations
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

# Deployment Guide Template

A deployment guide takes an operator from a known starting state to a running,
verified deployment, and back out again if it fails. It is written to be followed
under pressure by someone who did not write it, so every step states its
precondition, its expected output and its verification.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Deployment identity

| Field | Value |
|---|---|
| Component deployed | {{PLACEHOLDER}} |
| Release | `REL-NNNN` |
| Artefact | {{PLACEHOLDER}} |
| Target environment | {{PLACEHOLDER}} |
| Deployment owner | {{PLACEHOLDER}} |
| Estimated duration | {{PLACEHOLDER}} |
| Downtime required | yes / no — {{PLACEHOLDER}} |

## 2. Preconditions

| Precondition | Check | Expected |
|---|---|---|
| Access to {{PLACEHOLDER}} | {{PLACEHOLDER}} | granted |
| Artefact published | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Configuration present | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Database migration applied | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Backup taken | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Change window approved | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Rollback plan rehearsed | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Do not begin until every precondition has a checkable result. A precondition that
cannot be checked is not a precondition.

## 3. Deployment steps

| Step | Action | Command | Expected output | If it fails |
|---|---|---|---|---|
| 1 | {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Commands must be copy-pasteable and must name the tool. Mark any command that has
not been executed `NOT_RUN`.

## 4. Verification

| Check | Method | Expected | Actual | Passed |
|---|---|---|---|---|
| Process running | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Health endpoint | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Smoke test | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Error rate within baseline | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Latency within target | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Logs free of new error classes | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

## 5. Rollback

| Field | Value |
|---|---|
| Trigger | {{PLACEHOLDER}} |
| Decision owner | {{PLACEHOLDER}} |
| Target state | {{PLACEHOLDER}} |
| Estimated duration | {{PLACEHOLDER}} |
| Data implications | {{PLACEHOLDER}} |

| Step | Action | Command | Expected |
|---|---|---|---|
| 1 | {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} |

State explicitly what rollback cannot undo: applied migrations, sent events,
deleted data. An operator who discovers that during rollback has lost the window.

## 6. Configuration

| Key | Required | Default | Environment-specific | Secret |
|---|---|---|---|---|
| {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} | yes / no | yes / no |

## 7. Post-deployment monitoring

| Signal | Baseline | Watch for | Window | Action if abnormal |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 8. Escalation

| Situation | Contact role | Escalate when | Channel |
|---|---|---|---|
| Deployment step fails | {{PLACEHOLDER}} | immediately | {{PLACEHOLDER}} |
| Verification fails | {{PLACEHOLDER}} | after one retry | {{PLACEHOLDER}} |
| Data integrity concern | {{PLACEHOLDER}} | immediately | {{PLACEHOLDER}} |

Roles, not names, unless a rotation is maintained elsewhere.

## 9. Communication

| Audience | What they are told | When | By whom |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | before / during / after | {{PLACEHOLDER}} |

## 10. Completion record

| Field | Value |
|---|---|
| Deployed at | {{PLACEHOLDER}} |
| Deployed by | {{PLACEHOLDER}} |
| Verification result | {{PLACEHOLDER}} |
| Deviations | {{PLACEHOLDER}} |
| Rolled back | yes / no |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
