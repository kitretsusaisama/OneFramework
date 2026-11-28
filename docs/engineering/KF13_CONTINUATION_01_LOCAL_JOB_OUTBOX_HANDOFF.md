# KF13 continuation 01 — local durable job-intent outbox handoff

**Date:** 2026-11-24  
**Disposition:** `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`  
**Baseline:** KF12 host/reference-adapter source archive, with KF13 backlog and phase notes reconciled against the opened source.

## Scope delivered

This increment implements one concrete KF13 path: durable job intent is appended to the platform outbox, consumed from a dedicated local-only topic, and materialized in the durable job store before the outbox record is acknowledged.

### Source changes

- `crates/platform-services/src/events/outbox.rs`
  - Adds exact-topic claim and expired-indeterminate exact-topic claim ports.
  - Defaults fail closed when an adapter cannot promise atomic topic filtering.
  - Generic delivery and generic reconciliation claims exclude `kelson.jobs.enqueue`.
  - In-memory storage implements exact-topic claim and reconciliation behavior.
- `crates/adapters/src/database/postgres/outbox_storage.rs`
  - Generic delivery/reconciliation SQL excludes the local job topic.
  - Exact-topic and exact-topic-indeterminate claims use DB time, row locking, `SKIP LOCKED`, tenant scope, and lease tokens.
- `crates/adapters/src/database/mysql/outbox_storage.rs`
  - Mirrors the same exact-topic and generic-exclusion behavior using MySQL DB time and `FOR UPDATE SKIP LOCKED`.
- `crates/adapters/src/messaging/outbox.rs`
  - Closes a second in-memory implementation escape: generic relay and indeterminate claims exclude local job intents, exact-topic claim APIs are implemented, and two Rust tests cover that isolation.
- `examples/keel-host-worker/src/job_handoff.rs`
  - Defines the versioned `kelson.jobs.enqueue.v1` envelope and stable job UUID identity.
  - Defines `JobIntentPublisher`, `JobOutboxHandoffPump`, and the bounded one-record handoff pass.
  - Validates exact topic/type/schema/shape, tenant consistency and fresh pending job state.
  - Runs synchronous job-store operations on Tokio's blocking pool.
  - Acknowledges only after the job exists in the durable job store.
  - Resolves uncertain enqueue outcomes through read-back by stable job UUID and immutable enqueue identity.
  - Reconciles expired `Indeterminate` handoffs before any reinsert; present resolves Published, missing resolves Retrying, collision resolves DeadLetter, and unknown remains Indeterminate.
  - Uses fenced ack/retry/dead-letter/indeterminate transitions and capped retry backoff.
- `examples/keel-host-worker/src/main.rs`
  - Selects the PostgreSQL or MySQL outbox adapter from the same boot-selected database pool.
  - Exposes `jobs.intent_publisher` through host services when a durable database is configured.
  - Starts the local job-topic handoff loop and joins it during graceful shutdown.
  - Fails closed for a schedule whose operation has no registered `JobDef`.
- `scripts/kf13_async_execution_guard.py` and `scripts/tests/test_kf13_async_execution_guard.py`
  - Add source-contract checks for exact-topic fencing, tenant/envelope validation, ambiguous-result reconciliation, publisher service registration, and explicit detection of still-open KF06/scheduler gaps.

## Delivery semantics and limits

The outbox-to-job transition is **at-least-once across two stores**, not a distributed atomic transaction. Stable job UUID uniqueness and authoritative read-back reconcile an uncertain job-store insert. A crash after job insertion but before outbox acknowledgement is expected and safe to replay; a conflicting identity is dead-lettered.

The producer service is made available to application modules, but this increment does not migrate a business/domain producer to it. Domain services that already own a PostgreSQL/MySQL transaction must append the intent using the adapter's caller-transaction `enqueue_batch_in_transaction` API, in the same transaction as the domain write. `job_enqueue_outbox_record` constructs the canonical record.

The existing scheduler remains process-local. Its `SchedulerRunner` and `ScheduleRegistry` are memory-backed, and its synchronous tick callback still calls `JobStore::enqueue` directly. It is not represented as durably scheduled or routed through `jobs.intent_publisher`.

## Verification evidence

| Check | Result | Evidence class |
|---|---:|---|
| KF13 source guard | 18/18 PASS | Static source inspection |
| Repository Python regression suite | 94/94 PASS | Python tests |
| Authored Rust async tests | 5 handoff + 2 adapter-messaging (7 total) | Not compiled or run |
| PostgreSQL/MySQL SQL runtime | NOT_RUN | No live database qualification |
| Native Rust formatting/check/test/Clippy | NOT_RUN | Rust toolchain unavailable; workspace is also missing `crates/build` |
| Multi-process crash/replay tests | NOT_RUN | No live multi-process qualification |

Commands:

```bash
python3 scripts/kf13_async_execution_guard.py --report conformance/evidence/kf13-async-handoff-source.json
python3 -m unittest discover -s scripts/tests -v
```

## Explicitly open KF13 work

1. KF06 recovery execution prerequisites: the `WorkflowRecoveryOperationCommitStore` port exists, but this source archive contains no PostgreSQL/MySQL implementation.
2. Durable schedule definitions, schedule versions, occurrence uniqueness, misfire handling, DST and leader/fence semantics.
3. Convert scheduler tick to a durable occurrence-to-outbox transaction; remove direct scheduler-to-`JobStore` enqueue.
4. Durable inbox deduplication by `(consumer, message identity)` and ordered aggregate/event sequencing.
5. Complete job state-machine qualification: generation fencing, heartbeat, cancellation, attempts, deadlines, poison handling and DB-clock claims.
6. Workflow version pinning, stable step IDs, checkpoint snapshots and state-transition guards.
7. Saga compensation ledger, reverse dependency ordering, independent retry budget and external-effect reconciliation.
8. Complete supervised worker loops with readiness/liveness/heartbeat, concurrency bounds, cancellation, graceful drain and crash recovery.
9. Live PostgreSQL/MySQL migration, transaction, tenant isolation, concurrency, crash injection and multi-process tests.
10. Resolve KF10/KF11 predecessor acceptance and restore the missing workspace member `crates/build` before full native qualification.

## Release decision

KF13 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`. This increment is a source-level, at-least-once local job handoff; it is not completion of KF13's durable scheduler, workflow, inbox, saga or host-worker requirements.
