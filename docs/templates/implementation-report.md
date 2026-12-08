---
doc_id: KELSON-TPL-017
title: Implementation Report Template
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

# Implementation Report Template

An implementation report states what was built, where it lives, what it claims,
how each claim was substantiated, and where the implementation departs from its
specification. It is written at the end of a build increment so that the next
reader does not have to reconstruct the work from the diff.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Increment identity

| Field | Value |
|---|---|
| Increment | {{PLACEHOLDER}} |
| Specification implemented | `SPEC-NNNN` |
| Requirements addressed | `REQ-NNNN` |
| Commit range | {{PLACEHOLDER}} |
| Author | {{PLACEHOLDER}} |
| Reviewers | {{PLACEHOLDER}} |

## 2. Claims

Every factual statement this report makes about the implementation, collected in
one place so a reader can check them one by one.

| ID | Claim | Evidence term | Supporting artifact | Commit |
|---|---|---|---|---|
| IC-001 | {{PLACEHOLDER}} | `{{evidence_term}}` | `{{path}}` | {{PLACEHOLDER}} |

A claim without an artifact is marked `NOT_RUN` or omitted. The evidence terms
are defined in
[the evidence vocabulary](../governance/evidence-vocabulary.md).

## 3. Method

| Step | Tool or command | Purpose | Reproducible |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{command}}` | {{PLACEHOLDER}} | yes / no |

Record a command only if it was run or copied verbatim from something that runs
it. Mark any command that has not been executed `NOT_RUN`.

## 4. What was implemented

| Element | Path or symbol | Nature | Specification section |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{path}}` | new / modified / removed | {{PLACEHOLDER}} |

### Not implemented

| Specified element | Reason | Disposition | Owner |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | deferred / dropped / blocked | {{PLACEHOLDER}} |

The second table is the important one. An implementation report that lists only
what was done describes an intention.

## 5. Evidence

| Artifact | Produced by | Path | Term | Valid for commit |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `{{command}}` | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |

## 6. Deviations from specification

| Specified behaviour | Implemented behaviour | Why | Approved by | Follow-up |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An unapproved deviation is a defect, not a variance. Say which one it is.

## 7. Findings

| ID | Finding | Kind | Affects | Disposition |
|---|---|---|---|---|
| IF-001 | {{PLACEHOLDER}} | defect / risk / deviation / observation | {{PLACEHOLDER}} | fix / accept / defer / escalate |

A finding here is something the increment discovered about the system, not a
statement about the implementer. Record observations even when they were fixed
before the report was written.

## 8. Limitations

| Limitation | Affects | Works around | Discovered by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Verification status

| Requirement | Implementation status | Verification status | Evidence |
|---|---|---|---|
| `REQ-NNNN` | `SOURCE_PRESENT` / `IMPLEMENTED` / `INTEGRATED` | `NOT_RUN` / `TESTED` / `QUALIFIED` | `{{path}}` |

Implementation status and verification status are separate axes. Code existing is
not evidence that it works.

## 10. Follow-on work

| Item | Kind | Owner | Target |
|---|---|---|---|
| {{PLACEHOLDER}} | defect / gap / improvement / test | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 11. Reproduction instructions

Exact steps a reviewer follows to reproduce the evidence. Copy-pasteable, naming
the tool.

```bash
{{command}}
```

Expected output:

```text
{{expected output}}
```

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
