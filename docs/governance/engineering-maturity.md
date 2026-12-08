---
doc_id: KELSON-GOV-006
title: Engineering Maturity
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - quality
  - security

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
  - conformance/evidence/release-evidence.json
related_releases: []

review_cycle: on-change
---

# Engineering Maturity

This page defines the **second axis**: what is actually true of a capability,
independently of how well it is documented.

> A document is `PUBLISHED` or it is not. A capability is `SOURCE_PRESENT` or it
> is `TESTED` or it is `QUALIFIED`. These are different questions asked of
> different things. Merging them produces the exact defect this page exists to
> prevent.

## 1. The states

| State | Means | Requires |
|---|---|---|
| `PROPOSED` | A design exists. Nothing is built. | A written design |
| `SOURCE_PRESENT` | Code exists in the tree. | The file is present; **no behavioural claim** |
| `IMPLEMENTED` | Code is complete against its design, as judged by its author. | Author's assertion |
| `INTEGRATED` | It is wired into a real call path that runs. | A traced path from entry point to the code |
| `TESTED` | Automated tests exercise it and **passed on this commit**. | A recorded test run bound to a commit |
| `QUALIFIED` | It met its stated acceptance criteria under the required conditions. | Acceptance record bound to a commit, toolchain and environment |
| `PRODUCTION_APPROVED` | An authorized human accepted it for production. | A named approver and a decision reference |
| `DEPRECATED` | Still present; removal is scheduled. | A migration path |
| `REMOVED` | Gone from the tree. | The removal commit |

Three additional states describe the **absence** of evidence. They are not
rungs on the ladder — they are the honest answer when nothing was run:

| State | Means |
|---|---|
| `NOT_RUN` | The check exists but was not executed on this commit |
| `BLOCKED` | It cannot be executed (missing environment, service, or authority) |
| `FAILED` | It was executed and did not pass |

## 2. The escalation rule

**Only a recorded run moves a capability up.** Specifically:

- A file existing moves nothing past `SOURCE_PRESENT`.
- A `#[test]` function existing moves nothing. Only its **execution result**
  does — and only for the commit it ran on.
- A CI workflow existing proves nothing about whether it ran, whether it
  passed, or whether it was skipped. It is `SOURCE_PRESENT` at best.
- A migration file existing does not make a database qualified.
- An in-memory implementation does not make a durable system.
- A trait does not make a concrete provider.

## 3. Why this page exists

At commit `7bf91e3`, `conformance/acceptance-matrix.csv` contains 69 rows, all
`PASSED`, covering architecture, activation, security, RLS, persistence and
release-supply-chain gates. The rows carry no commit hash, no command, no
timestamp, no toolchain and no signer. Six of the evidence artifacts they name
do not exist:

```
activation.json  http.json  observability.json  plan.json
rls-tenancy.json  wasm-ext.json
```

Every one of those 69 rows is therefore **`NOT_RUN`**, not `PASSED`, under this
governance. The file is retained unchanged as historical evidence and the
conflict is recorded as `CONFLICT-001` in
`docs/documentation-audit/implementation-status-conflicts.csv`.

Correcting the matrix is a separate, owned change. This programme documents the
defect; it does not rewrite another team's gate register.

## 4. Where maturity is recorded

| Location | What it holds |
|---|---|
| Document frontmatter | `implementation_status` — the maturity of what the page describes |
| `docs/subsystems/*` | An "Implementation status" section per subsystem |
| `docs/registry/evidence.json` | Evidence records, each bound to a commit |
| `docs/documentation-audit/` | Derived coverage of what exists |

A page's `status: PUBLISHED` says the page was reviewed. Its
`implementation_status: SOURCE_PRESENT` says the capability was not.

## 5. Worked example: a subsystem two states apart

```yaml
status: PUBLISHED            # the specification is reviewed and published
implementation_status: TESTED # the code passes its tests on a named commit
```

That combination is legal and precise. It says: *you may rely on the document;
here is exactly how far the code has been proven.* Compare:

```yaml
status: PUBLISHED
implementation_status: QUALIFIED
```

This requires an acceptance record. Without one, writing it is a false claim.

## 6. Anti-patterns observed in this repository

Recorded so future contributors recognise them:

1. **The all-green matrix.** 69 rows `PASSED`, zero bound evidence.
2. **The phantom authority.** 28 ADR IDs cited in source, zero ADR documents.
3. **The empty gate.** `tools/ci/*.sh` scripts that gate on files which do not
   exist, wired into nothing, in a CI that never calls them.
4. **The self-describing contract.** `xtask/src/docs_test.rs` declares a corpus
   of three documents, two of which are absent — so its own unit test cannot
   pass, and the lane refuses before it starts.
5. **The plausible owner.** `owner: runtime` reads like accountability and is
   not. `UNASSIGNED` is honest; a team name nobody agreed to is not.

## 7. Reviewer checklist

Before raising any capability's maturity:

- [ ] Is there a recorded run — not a source file, not a test name, a run?
- [ ] Is that run bound to the exact commit now under review?
- [ ] Does it name the command, toolchain and environment?
- [ ] Is the artifact retained and reachable?
- [ ] Does the claim cover the specific acceptance criterion, or a weaker one?
- [ ] If it says `QUALIFIED`, who signed it and where?

Any "no" leaves the state where it was.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial definition at commit `7bf91e3` |
