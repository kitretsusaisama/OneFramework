---
doc_id: KELSON-TPL-014
title: Test Plan Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - quality
  - engineering
  - operations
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

# Test Plan Template

A test plan states what will be verified, how, in what environment, against which
requirements, and what counts as passing before the work is attempted. It is a
planning document: its results are recorded in the
[test report](test-report.md), never here.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Objective and scope

| Field | Value |
|---|---|
| Plan for | {{PLACEHOLDER}} |
| Requirements covered | `REQ-NNNN` |
| Release target | `REL-NNNN` |
| QA owner | {{PLACEHOLDER}} |
| Planned execution window | {{PLACEHOLDER}} |

### In scope

- {{PLACEHOLDER}}

### Out of scope

| Excluded | Reason | Where it is planned instead |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 2. Approach

| Test level | What it establishes | Proportion of effort | Owner |
|---|---|---|---|
| static analysis | structural rules hold | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| unit | individual behaviour is correct | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| integration | components work together against real dependencies | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| conformance | every adapter satisfies its contract | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| security | controls resist the modelled adversary | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| performance | targets are met under a defined load | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| chaos | failure injection produces the required outcome | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State which of these levels is not planned and why. An untested level is a
decision, and it should be visible.

## 3. Environment

| Aspect | Requirement | Available in this environment |
|---|---|---|
| Toolchain | {{PLACEHOLDER}} | yes / no |
| Operating system | {{PLACEHOLDER}} | yes / no |
| Database | {{PLACEHOLDER}} | yes / no |
| External services | {{PLACEHOLDER}} | yes / no |
| Hardware class | {{PLACEHOLDER}} | yes / no |
| Dataset | {{PLACEHOLDER}} | yes / no |

For each `no`, state whether the corresponding test becomes `BLOCKED` or `NOT_RUN`.
They are different facts: `BLOCKED` names what prevents execution, `NOT_RUN` means
nobody attempted it.

## 4. Test cases

| ID | Requirement | Level | Scenario | Expected result | Data |
|---|---|---|---|---|---|
| `TEST-NNNN` | `REQ-NNNN` | unit / integration / conformance | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Each case names one observable expectation. A case with several independent
expectations cannot report a single honest result.

## 5. Negative and boundary cases

| Case | Boundary exercised | Expected behaviour | Why it matters |
|---|---|---|---|
| Empty input | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Maximum size | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Malformed input | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Unavailable dependency | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Concurrent access | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 6. Entry and exit criteria

| Criterion | Kind | Definition |
|---|---|---|
| Build succeeds at the target commit | entry | {{PLACEHOLDER}} |
| Test environment provisioned | entry | {{PLACEHOLDER}} |
| All `must` requirements have a case | entry | {{PLACEHOLDER}} |
| All planned cases executed | exit | {{PLACEHOLDER}} |
| No open critical or high defect | exit | {{PLACEHOLDER}} |
| Residual `NOT_RUN` and `BLOCKED` recorded | exit | {{PLACEHOLDER}} |

## 7. Deviations

| Anticipated deviation | Reason | Effect on conclusions | Approved by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

This section records deviations known before execution. Anything that arises
during execution is recorded in the [test report](test-report.md), not edited into
the plan afterwards: the plan is what was intended, and the difference between the
two is the finding.

## 8. Evidence to be recorded

| Evidence | Format | Stored at | Term it supports |
|---|---|---|---|
| Test run output | {{PLACEHOLDER}} | `{{path}}` | `UNIT_PASS` / `INTEGRATION_PASS` |
| Static analysis report | {{PLACEHOLDER}} | `{{path}}` | `STATIC_PASS` |
| Benchmark output | {{PLACEHOLDER}} | `{{path}}` | `PERFORMANCE_PASS` |
| Security scan report | {{PLACEHOLDER}} | `{{path}}` | `SECURITY_PASS` |
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{path}}` | `{{evidence_term}}` |

Evidence is valid only for the commit it was recorded against. Terms are defined
in [the evidence vocabulary](../governance/evidence-vocabulary.md).

## 9. Defect management

| Severity | Definition | Blocking | Response time |
|---|---|---|---|
| critical | {{PLACEHOLDER}} | yes | {{PLACEHOLDER}} |
| high | {{PLACEHOLDER}} | yes | {{PLACEHOLDER}} |
| medium | {{PLACEHOLDER}} | no | {{PLACEHOLDER}} |
| low | {{PLACEHOLDER}} | no | {{PLACEHOLDER}} |

## 10. Roles and responsibilities

| Role | Named person or `UNASSIGNED` | Responsibility |
|---|---|---|
| QA owner | {{PLACEHOLDER}} | Owns this plan and its report |
| Test executor | {{PLACEHOLDER}} | Runs the cases and records raw output |
| Environment owner | {{PLACEHOLDER}} | Provisions and maintains the environment |
| Acceptance authority | {{PLACEHOLDER}} | Decides whether the exit criteria are met |

## 11. Schedule

| Phase | Entry condition | Output |
|---|---|---|
| Environment preparation | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Execution | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Triage | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Reporting | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 12. Traceability

| Requirement | Case | Evidence expected | Report section |
|---|---|---|---|
| `REQ-NNNN` | `TEST-NNNN` | `EVID-NNNN` | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
