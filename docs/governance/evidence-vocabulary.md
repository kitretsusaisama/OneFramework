---
doc_id: EGHIL-GOV-007
title: Evidence Vocabulary
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - quality
  - security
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
related_evidence:
  - conformance/acceptance-matrix.csv
  - docs/documentation-audit/evidence-reference-matrix.csv
related_releases: []

review_cycle: on-change
---

# Evidence Vocabulary

Fourteen terms. Each one answers a narrow question and proves nothing beyond it.

## 1. Positive evidence

| Term | Proves | Does **not** prove | Minimum required |
|---|---|---|---|
| `SOURCE_PRESENT` | A named file or symbol exists at a named path | That it compiles, runs, or is reached by any caller | The path |
| `STATIC_PASS` | A named static analysis passed on a named commit | Runtime behaviour | Tool, command, commit, output |
| `UNIT_PASS` | Named unit tests passed on a named commit | Integration, concurrency, security, performance | Command, commit, toolchain, pass count |
| `INTEGRATION_PASS` | Named integration tests passed against real components | Production behaviour under load | Command, commit, environment, service versions |
| `CONFORMANCE_PASS` | A named contract/conformance suite passed | That every adapter satisfies it | Suite id, commit, per-adapter result |
| `SECURITY_PASS` | A named security test or scan passed | Absence of vulnerabilities | Scan id, tool version, commit, raw report |
| `PERFORMANCE_PASS` | A named benchmark met a named target | Behaviour outside the measured envelope | Hardware, dataset, percentiles, commit |
| `CHAOS_PASS` | Failure injection produced the required outcome | Failure modes not injected | Scenario id, injection points, commit, log |
| `QUALIFIED` | The capability met **its** acceptance criteria on a named commit under named conditions | Production approval | Acceptance record: criteria, commit, environment, result, approver |
| `PRODUCTION_APPROVED` | An authorized human accepted it for production | That it remains safe | Named approver, decision reference, date, scope |

## 2. States describing the absence of evidence

| Term | Means | Is it a failure? |
|---|---|---|
| `NOT_RUN` | The check exists; it was not executed on this commit | Not by itself — but it blocks every positive claim above it |
| `BLOCKED` | Cannot be executed: missing service, environment, toolchain or authority | No — but name what blocks it |
| `FAILED` | Executed and did not pass | Yes |
| `PROPOSED` | Design only. Nothing built. | No — this is a legitimate starting state |

## 3. The rule that matters

> **A positive term may only be used for the commit it was recorded on.**

Evidence does not transfer. A `UNIT_PASS` at commit `7bf91e3` says nothing
about `main` after one more commit. Every claim therefore carries its commit,
and `validate_metadata.py` checks that `source_commit` is present whenever a
document asserts any term above `SOURCE_PRESENT`.

## 4. Worked examples

### Correct

> Tenant scoping on read models is enforced: a read-model call without a tenant
> scope refuses rather than matching every row. The claim
> `no-cross-tenant-tautology` in `claims.toml` names the check `SQL-TAUTOLOGY`.
> **`STATIC_PASS`** at the configured commit; live PostgreSQL qualification
> **`NOT_RUN`** (no server in this environment).

Precise: names the mechanism, names the check, states what ran and what did not.

### Incorrect

> Tenant isolation is fully implemented and production-ready.

No mechanism, no check, no commit, no boundary. This is the pattern
`claims.toml` was written to reject.

## 5. Vocabulary already in the repository

Two vocabularies exist and this page reconciles them:

| Source | States used |
|---|---|
| `docs/refactor/README.md` §5 | `SOURCE_PRESENT`, `STATIC_PASS`, `NOT_RUN`, `BLOCKED`, `FAILED`, `CLOSED-BY-PLAN`, `PASS` |
| `README.md` "Evidence rules" | `NOT_RUN`, `BLOCKED`, `SKIPPED`, `FAIL`, `PASS` |

Where they differ:

- `PASS` alone is **not** a permitted term here. It does not say what passed.
  Use the specific term (`UNIT_PASS`, `INTEGRATION_PASS`, …).
- `SKIPPED` maps to `NOT_RUN` when nothing was attempted, and `BLOCKED` when
  something prevented it.
- `CLOSED-BY-PLAN` is a **planning** state, not evidence: a gap has a binding
  task and test assigned but no execution. It is retained for existing plan
  documents and is equivalent to `PROPOSED` for maturity purposes.

## 6. Applying this to the current tree

| Claim | Reality at `7bf91e3` | Term |
|---|---|---|
| "69 of 69 acceptance gates passed" | No commit, no signer, 6 evidence artifacts absent | `NOT_RUN` |
| "the ADRs govern the architecture" | 28 IDs cited; zero ADR documents | `BLOCKED` |
| "documentation examples compile" | `docs/APP-AUTHORING.md` and `docs/API-STABILITY.md` declared by the corpus do not exist | `FAILED` |
| "the workspace builds" | No build was run in this programme | `NOT_RUN` |
| "3,715 `#[test]` functions exist" | Counted in source | `SOURCE_PRESENT` |
| "the facade exports a published surface" | `framework/eghil/src/lib.rs` contains 66 `pub use`/`pub mod` items | `SOURCE_PRESENT` |
| "58 public API entries are registered" | `platform/eghil-contracts/api-registry.toml` lists them | `SOURCE_PRESENT` |

Reading a row in that table is the whole discipline: it is the difference
between a documentation set and a brochure.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial vocabulary at commit `7bf91e3` |
