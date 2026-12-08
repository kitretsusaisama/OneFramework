---
doc_id: KELSON-TPL-028
title: Troubleshooting Guide Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - operations
  - external-developer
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

# Troubleshooting Guide Template

A troubleshooting guide starts from the symptom a person can actually see and
works back to the cause: what the message means, which component emitted it, what
to check first, and what the fix costs. It is organised by symptom, never by
internal architecture, because the reader does not yet know which component is at
fault.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Scope

| Field | Value |
|---|---|
| Component covered | {{PLACEHOLDER}} |
| Versions covered | {{PLACEHOLDER}} |
| Environments covered | {{PLACEHOLDER}} |
| Not covered | {{PLACEHOLDER}} |

## 2. How to use this guide

1. Find your symptom in §3.
2. Run the diagnostic steps in order and stop at the first that fails.
3. If no symptom matches, collect the artefact set in §8 before escalating.

## 3. Symptom index

| Symptom | Likely area | Section |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | §4.1 |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | §4.2 |

## 4. Symptoms and diagnosis

### 4.1 {{symptom}}

| Field | Value |
|---|---|
| Observed | {{PLACEHOLDER}} |
| Emitted by | {{PLACEHOLDER}} |
| First check | {{PLACEHOLDER}} |

| Diagnostic step | Command | If this result | Then |
|---|---|---|---|
| 1 | `{{command}}` | {{PLACEHOLDER}} | go to step 2 / cause A |
| 2 | `{{command}}` | {{PLACEHOLDER}} | cause B |

**Cause A — {{cause}}**

- **Why it happens:** {{PLACEHOLDER}}
- **Fix:** {{PLACEHOLDER}}
- **Cost of the fix:** {{PLACEHOLDER}}
- **Prevention:** {{PLACEHOLDER}}

**Cause B — {{cause}}**

- **Why it happens:** {{PLACEHOLDER}}
- **Fix:** {{PLACEHOLDER}}
- **Cost of the fix:** {{PLACEHOLDER}}

Repeat §4 per symptom. One symptom per subsection keeps anchors and search
results useful.

### 4.2 {{symptom}}

| Diagnostic step | Command | Expected | If different |
|---|---|---|---|
| 1 | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 5. Error messages

| Message or code | Meaning | Where emitted | Usual cause | Reference |
|---|---|---|---|---|
| `{{error}}` | {{PLACEHOLDER}} | `{{path}}` | {{PLACEHOLDER}} | `SEC-NNNN` / `SPEC-NNNN` |

Quote messages verbatim. A paraphrased error message cannot be searched for.

## 6. Environmental checks

| Check | Command | Healthy result | Unhealthy means |
|---|---|---|---|
| Toolchain version | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Configuration present | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Dependency reachable | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Permissions | `{{command}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 7. Escalation

| Situation | Escalate to | Include |
|---|---|---|
| Diagnosis exhausted | {{PLACEHOLDER}} | §8 artefact set |
| Suspected data loss | {{PLACEHOLDER}} | immediately, do not retry |
| Suspected security issue | {{PLACEHOLDER}} | do not include secrets in the ticket |

## 8. Artefact collection

The bundle a reader attaches when escalating.

| Artefact | Command | Contains secrets |
|---|---|---|
| Version output | `{{command}}` | no |
| Configuration dump | `{{command}}` | yes — redact |
| Last N log lines | `{{command}}` | maybe — redact |
| Trace or profile | `{{command}}` | maybe — redact |

## 9. Known limitations

| Limitation | Consequence | Workaround |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
