---
doc_id: KELSON-TPL-021
title: Runbook Template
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

# Runbook Template

A runbook is a procedure executed by an on-call engineer during an incident or a
scheduled operation. It assumes the reader is competent, tired and under time
pressure: every step is a command or a decision, every branch names its
condition, and every escalation names a role.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Runbook identity

| Field | Value |
|---|---|
| Runbook | `OPS-NNNN` |
| Procedure | {{PLACEHOLDER}} |
| Trigger | {{PLACEHOLDER}} |
| Service or subsystem | {{PLACEHOLDER}} |
| Owner | {{PLACEHOLDER}} |
| Last exercised | {{PLACEHOLDER}} |
| Expected duration | {{PLACEHOLDER}} |

A runbook that has never been exercised is a hypothesis. Record the last exercise
and its outcome, or record that there has been none.

## 2. When to use this runbook

| Symptom | This runbook applies | If not, use |
|---|---|---|
| {{PLACEHOLDER}} | yes | {{PLACEHOLDER}} |

State the conditions under which this runbook is the *wrong* procedure. An
operator following the wrong runbook quickly is worse than one who escalates.

## 3. Preconditions and prerequisites

| Prerequisite | How to check | If missing |
|---|---|---|
| Access to {{PLACEHOLDER}} | {{PLACEHOLDER}} | escalate to {{PLACEHOLDER}} |
| Tool {{PLACEHOLDER}} installed | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Current incident channel | {{PLACEHOLDER}} | open one |
| Backup or restore point | {{PLACEHOLDER}} | do not proceed |

## 4. Procedure

### Step 1 — {{action}}

- **Run:** `{{command}}`
- **Expected:** {{PLACEHOLDER}}
- **If different:** go to {{branch}}.

### Step 2 — {{action}}

- **Decide:** if {{condition}} then {{path A}}, otherwise {{path B}}.
- **Record:** {{PLACEHOLDER}}

Every destructive step says what it destroys and how to recover.

## 5. Verification

| Check | Command or query | Expected | Meaning if wrong |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 6. Rollback

| Trigger | Steps | Recovery time | Data impact |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 7. Escalation

| Condition | Escalate to | Within | Include |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Escalate to a role. A name that is out of date at 03:00 is worse than a role that
routes correctly.

## 8. Communication

| Audience | Message | When |
|---|---|---|
| Incident channel | {{PLACEHOLDER}} | on start and on resolution |
| Stakeholders | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Post-incident | {{PLACEHOLDER}} | after resolution |

## 9. Known failure modes

| Failure | Symptom | Mitigation in this runbook | Prevention |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Post-procedure

| Action | Owner | Recorded where |
|---|---|---|
| Close the incident | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Write the incident report | {{PLACEHOLDER}} | `{{doc_id}}` |
| Update this runbook if it was wrong | {{PLACEHOLDER}} | this document |
| Schedule the postmortem | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Exercise log

| Date | Exercise | Executed by | Result | Changes made |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
