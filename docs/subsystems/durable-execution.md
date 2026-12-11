---
doc_id: EGHIL-SUB-005
title: Durable Execution Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - operations

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0007
related_specs: []
related_packages:
  - eghil-jobs
  - eghil-events
  - eghil-scheduler
  - eghil-transaction
  - eghil-pipeline
  - eghil-buffer
related_requirements:
  - REQ-0001
related_tests: []
related_evidence:
  - docs/engineering/KF04_CONT02_OUTBOX_CORRECTNESS.md
  - docs/engineering/KF04_CONT05_DURABLE_INBOX.md
  - docs/engineering/KF06_DURABLE_WORKFLOW_RUNTIME.md
  - docs/runbooks/KF06_WORKFLOW_OPERATIONS.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Durable Execution Subsystem

Jobs, events, the outbox/inbox, the scheduler, workflows and sagas — the part of
EGHIL that must survive a process crash.

**Implementation status: `SOURCE_PRESENT`.** `platform/eghil-jobs` alone is 6,424
lines with 57 `#[test]` functions. No live database run is recorded.

## 1. Executive summary

Durable execution is the hardest part of any framework, because every guarantee
is about what happens *between* two successful writes. EGHIL implements the
standard toolkit: an outbox for reliable publishing, an inbox for duplicate
suppression, leases with fencing for job claiming, a scheduler with misfire
policy, and sagas with compensation.

The source is substantial. The qualification is not: **no live PostgreSQL or
MySQL run is recorded**, and the guarantees that matter are exactly the ones a
unit test cannot establish.

## 2. The guarantees, separated by what would prove them

| Guarantee | Mechanism | What proves it | State |
|---|---|---|---|
| A committed state change publishes exactly once | Outbox written in the same transaction | Kill between commit and publish, then replay | `NOT_RUN` |
| A duplicate delivery is processed once | Inbox with a unique receipt | Deliver the same message twice concurrently | `NOT_RUN` |
| Two workers cannot both hold a job | Lease with fencing epoch | Two processes, same job, racing claim | `NOT_RUN` |
| A stale lease holder cannot commit | Fencing token checked on write | Replay a claim from a superseded epoch | `NOT_RUN` |
| A crashed worker's job is reclaimed | Lease expiry | Kill the holder, wait, observe reclaim | `NOT_RUN` |
| A timer fires once | Scheduler with occurrence id | Restart between scheduling and firing | `NOT_RUN` |
| A failed saga step compensates | Compensation runner | Fail step N, observe step N−1 undone | `NOT_RUN` |

Every row is a distributed-systems property. Every one requires a real database
and process kills. The repository contains the code and the tests; it contains
no recorded run.

## 3. Why fencing matters here

The dangerous bug in a lease-based job system is not "two workers run the job".
It is "worker A's lease expired, worker B took it, then **A finished and
committed**". A fencing token — a monotonically increasing epoch carried with
the claim and verified on write — is what makes A's late commit fail.

`README.md` §KF13 records that the implementation includes "lease tokens,
fencing epochs and bounded misfire policies". `ADR-0007` (missing) is cited by
the error and HTTP layers, not by the job layer, so there is no documented
decision about job fencing specifically.

**Whether fencing is enforced on every write path is unverified.**

## 4. The outbox/inbox

Standard pattern, correctly chosen:

1. In the transaction that changes state, also insert into the outbox.
2. A publisher reads the outbox and delivers.
3. The consumer records receipt in its inbox, keyed to suppress duplicates.

The failure this prevents: a commit that succeeds while the publish fails. The
failure it does not prevent: a consumer that is not idempotent by design, in
which case the inbox protects only against redelivery of the *same* message, not
against two different messages with the same effect.

## 5. Recovery and operator surface

Thirteen runbooks exist under `docs/runbooks/` and `runbooks/`, covering outbox
and inbox operations, coordination, approvals, event waits, operator recovery,
recovery execution, recovery handlers, saga compensation and its runner, timers,
and the workflow dispatcher/worker.

All thirteen are registered as `OPS-0002`…`OPS-0014` in
`docs/registry/runbooks.json`, and **every one has `owner: UNASSIGNED` and
`status: NOT_RUN`** — the procedure has never been executed at a recorded commit.

A runbook nobody has run is a hypothesis about recovery, not a recovery plan.

## 6. Failure modes

| Failure | Expected behaviour | Verified |
|---|---|---|
| Worker crashes holding a lease | Lease expires; job reclaimed by another worker | No |
| Publisher crashes after reading the outbox | Message redelivered; inbox suppresses | No |
| Duplicate delivery races | Inbox prevents double effect | No |
| Two workers claim one job | Fencing rejects the loser | No |
| Saga step fails mid-chain | Compensation runner undoes prior steps | No |
| Scheduler restart | Occurrence ids prevent double fire | No |
| Database unavailable during job execution | Job fails; retry per policy | No |

## 7. Known limitations

1. `README.md` §KF06 records the "fenced recovery executor remains open" — the
   recovery ledger records requests but does not execute recovery actions.
2. Application modules must register their actual schedule definitions through
   `jobs.schedule_registry`; without that, the scheduler has nothing to fire
   (`README.md` §KF13).
3. Production recovery authorization, provider and evidence adapters require
   application composition.
4. `docs/engineering/KF06_EXECUTION_STATUS` style records show many
   `CLOSED-BY-PLAN` items: a binding task exists, execution evidence is owed.

## 8. Open risks

| Risk | Severity | Note |
|---|---|---|
| Every durability guarantee is unqualified | **Critical** | 7 of 7 properties require a live database |
| No runbook has ever been executed | High | Recovery is untested |
| No owner | High | 13 runbooks, 0 owners |
| Fencing enforcement unverified per write path | High | A late commit could apply stale authority |

## 9. What would move this forward

The cheapest high-value experiment: bring up PostgreSQL from
`docker-compose.test.yml`, run the two-process failover and crash-replay
scenarios, and record the results bound to a commit. That single run would move
several rows in §2 from `NOT_RUN` to a real state — positive or negative.

Until then, this page must not be read as a description of a working durable
execution system. It is a description of one that has been written.

## 10. Implementation references

| Path | What |
|---|---|
| `platform/eghil-jobs/` | Job model, lease, claim, execution |
| `platform/eghil-events/` | Event contracts, outbox/inbox |
| `platform/eghil-scheduler/` | Definitions, occurrences, misfire policy |
| `platform/eghil-transaction/` | Transaction boundary |
| `crates/platform-services/src/workflows/` | Workflow and saga runtime |
| `database/migrations/` | Durable tables |
| `docs/runbooks/KF06_*.md` | Operational procedures (unexecuted) |

## 11. Acceptance criteria

- [ ] Outbox: kill between commit and publish, replay, no double effect
- [ ] Inbox: concurrent duplicate delivery, single effect
- [ ] Lease: two processes racing for one job, exactly one wins
- [ ] Fencing: a superseded epoch cannot commit
- [ ] Lease expiry reclaims an abandoned job
- [ ] Scheduler fires once across restart
- [ ] A saga compensates on step failure
- [ ] At least one runbook executed and updated with real output
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source at `7bf91e3`; all guarantees NOT_RUN |
