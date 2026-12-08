---
doc_id: KELSON-TPL-015
title: Test Report Template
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

# Test Report Template

A test report records what was actually executed, against which commit, with what
raw output, and what it means. It reports absences as carefully as passes: a
`NOT_RUN` recorded in a test report is worth more than a green summary that omits
it.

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
| Plan this reports against | `TEST-NNNN` / {{PLACEHOLDER}} |
| Commit tested | {{PLACEHOLDER}} |
| Toolchain | {{PLACEHOLDER}} |
| Environment | {{PLACEHOLDER}} |
| Execution window | {{PLACEHOLDER}} |
| QA owner | {{PLACEHOLDER}} |

If the commit tested is not the commit cited elsewhere in the documentation set,
say so here rather than letting a reader assume they match.

## 2. Scope and approach

| Field | Value |
|---|---|
| Scope | what this report covers, and what it does not |
| Approach | {{PLACEHOLDER}} |
| Levels executed | static / unit / integration / conformance / security / performance |
| Levels deliberately omitted | {{PLACEHOLDER}} — and why |

State the approach before the numbers: a reader must know which levels were
attempted before a summary table can be read correctly.

## 3. Summary of results

| Level | Planned | Executed | Passed | Failed | Not run | Blocked |
|---|---|---|---|---|---|---|
| static analysis | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| unit | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| integration | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| conformance | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| security | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| performance | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Never collapse this into a single pass rate. A rate hides which level did not run.

## 4. Environment as executed

| Aspect | Planned | Actual | Difference affects result |
|---|---|---|---|
| Toolchain | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Operating system | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Database | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Hardware | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Dataset | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

## 5. Results by case

| Case | Requirement | Result | Evidence | Notes |
|---|---|---|---|---|
| `TEST-NNNN` | `REQ-NNNN` | pass / fail / not-run / blocked | `{{path}}` | {{PLACEHOLDER}} |

`pass` is only used where the raw output exists and is linked. A case marked pass
with no artifact is `NOT_RUN` dressed up.

## 6. Evidence index

| Evidence | Term | Path | Commit | Collected at |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `{{evidence_term}}` | `{{path}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Term definitions: [evidence vocabulary](../governance/evidence-vocabulary.md).
Each term is valid only for the commit recorded beside it.

## 7. Failures and defects

| Defect | Failing case | Symptom | Severity | Root cause known | Status |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | `TEST-NNNN` | {{PLACEHOLDER}} | critical / high / medium / low | yes / no | open / fixed / accepted |

## 8. Deviations from the plan

| Deviation | Reason | Effect on conclusions | Approved by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

An unrecorded deviation turns a plan into a decoration.

## 9. What these results support

| Claim | Supported by | Term | Limit of the claim |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} |

State the boundary of every conclusion. A unit test suite passing says nothing
about integration, concurrency, security or production load.

## 10. What these results do not support

- {{PLACEHOLDER}}

This section is mandatory. A test report with no limitations section is claiming
more than it ran.

## 11. Acceptance decision

| Field | Value |
|---|---|
| Exit criteria met | yes / no / partially |
| Criteria not met | {{PLACEHOLDER}} |
| Decision | accepted / accepted with deviation / rejected |
| Decided by | {{PLACEHOLDER}} |
| Decision reference | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
