---
doc_id: KELSON-TPL-022
title: Incident Report Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - operations
  - engineering
  - security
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

# Incident Report Template

An incident report is the factual record of a disruption: what broke, when,
for how long, who was affected, what was done, and what is still unknown. It is
written quickly and corrected later; it is not the place for root-cause analysis
or blame, which belong in the [postmortem](postmortem.md).

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Incident identity

| Field | Value |
|---|---|
| Incident reference | `{{incident_ref}}` |
| Severity | SEV-1 / SEV-2 / SEV-3 / SEV-4 |
| Detected at | {{PLACEHOLDER}} |
| Detected by | monitoring / customer report / {{PLACEHOLDER}} |
| Incident commander | {{PLACEHOLDER}} |
| Resolved at | {{PLACEHOLDER}} |
| Duration | {{PLACEHOLDER}} |
| Current status | investigating / identified / mitigating / monitoring / resolved |

## 2. Impact

| Dimension | Impact | Magnitude |
|---|---|---|
| Users affected | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Services affected | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Data affected | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Revenue or contractual impact | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Security or privacy impact | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State "unknown" where it is genuinely unknown, and say when it will be known.
An empty impact field is read as "no impact".

## 3. Timeline

Times in UTC, with the source of each entry (alert, log, chat message, operator
recollection).

| Time | Event | Source |
|---|---|---|
| {{PLACEHOLDER}} | First signal | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | Detected | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | Responder engaged | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | Mitigation applied | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | Service restored | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | Incident closed | {{PLACEHOLDER}} |

The gap between "first signal" and "detected" is a detection finding; the gap
between "detected" and "responder engaged" is an escalation finding. Fill both in
even when they are zero.

## 4. What happened

A neutral narrative in past tense. What the system did, what the responders did,
in order. No adjectives, no speculation.

{{PLACEHOLDER}}

## 5. Detection and response

| Question | Answer |
|---|---|
| How was it detected | {{PLACEHOLDER}} |
| What alert fired | {{PLACEHOLDER}} |
| Time from fault to detection | {{PLACEHOLDER}} |
| Time from detection to acknowledgement | {{PLACEHOLDER}} |
| Runbook used | `OPS-NNNN` / none |
| Did the runbook help | {{PLACEHOLDER}} |

## 6. Mitigation and resolution

| Action | Taken at | Taken by | Effect |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Distinguish mitigation (service restored) from resolution (cause removed). Many
incidents close at mitigation, and saying so is honest.

## 7. Affected systems and changes

| System | Version or commit | Change under suspicion | Confirmed related |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no / unknown |

## 8. Escalation and communication

| Time | Audience | Message |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Current knowns and unknowns

| Known | Unknown | How it will be established |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Immediate follow-up

| Action | Owner | Due | Recorded as |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

The postmortem is scheduled here, not written here.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
