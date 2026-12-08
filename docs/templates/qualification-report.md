---
doc_id: KELSON-TPL-016
title: Qualification Report Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - quality
  - engineering
  - auditor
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

# Qualification Report Template

A qualification report answers one narrow question: did a named capability meet
its own acceptance criteria, on a named commit, under named conditions, as judged
by a named authority? It is the document that turns test results into a
`QUALIFIED` claim, and it is deliberately narrower than a release approval.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Qualification scope

| Field | Value |
|---|---|
| Capability qualified | {{PLACEHOLDER}} |
| Requirements qualified | `REQ-NNNN` |
| Commit | {{PLACEHOLDER}} |
| Build artifact | {{PLACEHOLDER}} |
| Environment | {{PLACEHOLDER}} |
| Qualification owner | {{PLACEHOLDER}} |
| Accepting authority | {{PLACEHOLDER}} |

`QUALIFIED` means the criteria below were met on this commit under these
conditions. It does not mean the capability is approved for production; that is a
separate decision with a separate record.

## 2. Acceptance criteria

| ID | Criterion | Source | Method | Threshold |
|---|---|---|---|---|
| QAC-001 | {{PLACEHOLDER}} | `REQ-NNNN` | test / inspection / benchmark / demonstration | {{PLACEHOLDER}} |

Criteria are copied from the requirement, not invented here. If a criterion was
renegotiated, record the renegotiation and who accepted it.

## 3. Approach

| Aspect | Value |
|---|---|
| Approach | {{PLACEHOLDER}} |
| Levels exercised | analysis / inspection / demonstration / test / conformance / benchmark / security-test |
| Independent witnesses | {{PLACEHOLDER}} |
| Order of execution | {{PLACEHOLDER}} |

State whether the qualifying authority observed the execution or accepted a
report of it. The two support different strengths of statement.

## 4. Method

| Criterion | Procedure | Environment | Data | Performed by |
|---|---|---|---|---|
| QAC-001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 5. Results

| Criterion | Expected | Observed | Verdict | Evidence |
|---|---|---|---|---|
| QAC-001 | {{PLACEHOLDER}} | {{PLACEHOLDER}} | met / not met / inconclusive | `{{path}}` |

`inconclusive` is a permitted verdict and must not be rounded to `met`. Name what
would settle it.

## 6. Evidence index

| Evidence | Term | Path | Commit |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{evidence_term}}` | `{{path}}` | {{PLACEHOLDER}} |

Terms follow [the evidence vocabulary](../governance/evidence-vocabulary.md). Any
term above `SOURCE_PRESENT` must be supported by a recorded run at the commit
above.

## 7. Cases and conditions

| Boundary | Case | Value | Consequence |
|---|---|---|---|
| Workload modelled | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Data volume | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Duration exercised | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Failure injection performed | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Adversary modelled | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Qualification is always qualification *under conditions*. A report without this
section is claiming qualification everywhere, which nobody can do.

## 8. Deviations

| Deviation | Reason | Effect on verdict | Accepted by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Open items

| Item | Blocks qualification | Owner | Target |
|---|---|---|---|
| {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Qualification statement

| Field | Value |
|---|---|
| Verdict | qualified / qualified with limitations / not qualified |
| Limitations carried forward | {{PLACEHOLDER}} |
| Statement | {{PLACEHOLDER}} |
| Signed by | {{PLACEHOLDER}} |
| Signing reference | {{PLACEHOLDER}} |
| Date | {{PLACEHOLDER}} |

An unsigned qualification statement is a proposal to qualify, not a qualification.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
