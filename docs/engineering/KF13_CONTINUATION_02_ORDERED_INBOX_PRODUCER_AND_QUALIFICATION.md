# KF13 continuation 02 — ordered inbox, producer migration and worker shutdown

**Date:** 2026-11-24  
**Disposition:** `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`  
**Baseline:** `EGHIL-KF13-DURABLE-ASYNC-EXECUTION-CANDIDATE.zip`  
**Predecessor:** [KF13 continuation 01 — local durable job-intent outbox handoff](KF13_CONTINUATION_01_LOCAL_JOB_OUTBOX_HANDOFF.md)

## Executive result

This continuation closes several source-level gaps in the KF13 candidate but does **not** accept KF13 or close KF06. The central changes are:

1. Ordered inbox sequencing is implemented for PostgreSQL and MySQL. A per-consumer, per-tenant, per-aggregate cursor is locked and advanced in the same transaction as message deduplication and the handler's database effects.
2. `JobIntentPublisher` is moved into the reusable `adapters` crate. The notification business producer now uses it, and the scheduler's async dispatch path uses it instead of directly calling `JobStore::enqueue`.
3. The scheduler task now has an explicit cooperative shutdown signal and a bounded join. A timed-out task is aborted only as a logged final fallback.
4. DB-backed job-state-machine regression tests are authored for both drivers, covering claim, heartbeat, expired-lease reclaim, generation fencing, attempt exhaustion, hard deadline expiry and terminal state transitions.
5. Migration packaging mirrors the new paired migration into the PostgreSQL and MySQL SQLx migration directories. This keeps the authoritative pair manifest and legacy runtime migration scanners consistent.

## Changes

### KF13.02 — ordered inbox sequencing

- `crates/platform-services/src/events/inbox.rs`
  - Adds a typed sequence-violation error carrying consumer, aggregate and expected/received sequence information.
- `crates/adapters/src/database/postgres/inbox_storage.rs`
  - Adds `execute_once_ordered`.
  - Locks the aggregate cursor with `FOR UPDATE`, requires the exact next sequence, invokes the handler, and advances the cursor before commit.
  - Cursor, inbox idempotency marker and transactional handler effects roll back together on a sequence gap or handler failure.
  - Domain-separated inbox digest binds aggregate type, aggregate ID, event sequence and payload bytes; same-event replay with altered ordering metadata is a conflicting duplicate.
- `crates/adapters/src/database/mysql/inbox_storage.rs`
  - Adds the equivalent InnoDB implementation with `SELECT ... FOR UPDATE` and conditional cursor advancement.
- Migration package:
  - Adds PostgreSQL and MySQL paired up/down migrations for `platform_inbox_aggregate_cursors`.
  - Registers the pair in `database/migrations-pairs/manifest.toml`.
  - Adds matching dialect mirror files under `database/migrations/` and `database/migrations-mysql/` to satisfy the existing migration-byte consistency gate.
- `crates/adapters/tests/kf04_durable_inbox_tests.rs`
  - Adds PostgreSQL and MySQL tests for initial sequence acceptance, duplicate suppression, metadata-conflicting duplicate rejection, gap rejection and subsequent contiguous sequence acceptance.

The live SQL, contention and crash tests are authored but not run. This implementation assumes the producer supplies the authoritative aggregate sequence; it does not derive business ordering from timestamps or UUID order.

### Canonical job-intent producer path

- Adds `crates/adapters/src/job_intent.rs` as the shared home for the versioned `eghil.jobs.enqueue.v1` envelope, publisher and outbox-record constructor.
- `examples/eghil-host-worker/src/job_handoff.rs` re-exports the canonical publisher and helpers rather than owning a second copy.
- `platform/eghil-notifications/src/lib.rs` makes the queue port async so both principal-addressed and on-demand queued notification paths await publication.
- `examples/eghil-host-demo/src/host.rs` changes the notification producer to publish through `JobIntentPublisher`; it stamps `delivery.tenant_id` onto the durable job and preserves request correlation/causation metadata; it no longer writes a job directly into `JobStore`.
- `examples/eghil-host-demo/src/lib.rs` builds the publisher from the selected PostgreSQL or MySQL outbox adapter.
- `examples/eghil-host-worker/src/main.rs` sends scheduled work through the same publisher. The worker's handoff consumer remains the only component that materializes those intents in `JobStore`.

The producer migration is currently demonstrated by the notification producer. Other business domains still need to migrate. A business service that already owns a database transaction should append the canonical outbox record using the caller-transaction API rather than opening a second transaction through the standalone publisher.

### Scheduler and worker shutdown

- `platform/eghil-scheduler/src/lib.rs` adds `SchedulerRunner::tick_async`; the scheduler only updates its local last-fired stamp after the awaited job-intent publication succeeds.
- `examples/eghil-host-worker/src/main.rs` uses `tick_async` and the shared publisher; the direct `jobs.enqueue(job)?` callback has been removed.
- The scheduler loop now listens to a watch-channel shutdown signal, finishes the currently awaited tick where possible, and joins under a 35-second deadline. An abort is retained only as a logged timeout fallback.

This is **not** a persistent scheduler. Schedule definitions, versions, occurrence identities, cursor/next-fire state and leader/fence ownership are still process-local. In the absence of durable occurrence IDs, a process restart or uncertain publish can still create duplicate scheduled jobs. `tick_async` fixes the bypass into `JobStore`; it does not solve uniqueness, misfires, DST policy or cross-replica fencing.

### KF13.03 — DB job-state-machine regressions

Adds `crates/adapters/tests/kf13_job_state_machine_tests.rs` with environment-gated PostgreSQL and MySQL cases. Each driver test exercises:

- initial claim (`Pending -> Running`) with attempt and monotonic claim generation;
- claim heartbeat bounded by the job's hard deadline;
- lease expiry and reclaim under a new worker;
- rejection of a stale worker's completion and heartbeat;
- successful completion under the current generation;
- dead-lettering of an abandoned claim whose attempt budget is exhausted;
- hard deadline expiry before dispatch.

The DB implementations already contain fenced claim/renew/complete/fail/defer/kill operations and DB-clock lease/deadline predicates. These tests materially improve the evidence plan, but remain authored only. Cancellation, poison-job handling, backoff boundaries, concurrency races and process-kill injection still need broader qualification.

## Existing KF13.05 / KF13.06 source inventory

The source audit found that these are not absent from the archive:

- **KF13.05 workflow version pinning/checkpoints:** PostgreSQL and MySQL `WorkflowDefinitionRegistry`, `WorkflowRepository` and `WorkflowCheckpointStore` implementations exist. Definitions are immutable by scope/workflow/version and digest; workflow instances pin an exact definition reference; step completion commits a checkpoint with attempt/event/wake-up state transactionally. What remains is full restart, mixed-deployment, stale-handler, replay and cross-driver qualification.
- **KF13.06 saga compensation:** PostgreSQL and MySQL `CompensationStore` methods exist. `WorkflowCompensationRunner` uses the exact immutable definition/handler binding, reverse-ordinal pending records, a stable effect ID as the provider idempotency key, an independent step retry policy and a separate reconciliation path for indeterminate results. Resource handlers must still apply a resource-scoped KF05 fence in the same transaction as each protected business mutation. The current worker host does not compose and supervise the compensation runner as an active durable worker loop, and end-to-end saga finalization/recovery remains open.

Do not add parallel registries, checkpoint stores or compensation queues without a design decision explaining why the existing contracts cannot satisfy the requirement.

## Verification evidence

| Check | Result | Evidence class |
|---|---:|---|
| KF13 source guard | **22/22 PASS** | Static source inspection only |
| KF13 Python regression tests | **10/10 PASS** | Python tests |
| KF08 migration/persistence gate | **38/38 PASS** | Python source/migration package tests |
| Full `scripts/tests` suite | **195/195 PASS** | Python tests |
| Ordered inbox PostgreSQL/MySQL Rust tests | 2 authored | `NOT_RUN` |
| Job state-machine PostgreSQL/MySQL Rust tests | 2 authored | `NOT_RUN` |
| Scheduler async Rust regression | authored | `NOT_RUN` |
| Native Rust formatting/check/test/Clippy/doc tests | `NOT_RUN` | Cargo/rustc/rustfmt unavailable; workspace also lacks `crates/build` |
| Live PostgreSQL/MySQL migration and integration | `NOT_RUN` | No live DB evidence in this run |
| Multi-process crash/replay/failover | `NOT_RUN` | No process-level qualification |

The full Python run initially exposed four stale KF12 test expectations (14 versus 15 adapter manifests, 215 versus 223 matrix rows, 21 versus 23 fixtures). Those expectations were reconciled to the source artifact counts already recorded in the KF12 backlog; no runtime qualification was changed or inferred by that repair.

Commands:

```bash
python3 scripts/kf13_async_execution_guard.py --report conformance/evidence/kf13-continuation-02-source.json
python3 -m unittest discover -s scripts/tests -p 'test_kf13_async_execution_guard.py' -v
python3 -m pytest -q scripts/tests/test_kf08_persistence_gate.py
python3 -m pytest -q scripts/tests
```

## Remaining acceptance work by package

| Package | Source disposition after this continuation | Remaining work |
|---|---|---|
| KF13.01 | **Open / blocker** | Implement PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore` atomically across action/execution/resource fences, domain mutation, workflow event, KF04 outbox and audit chain; complete KF06 closure and host recovery integration. |
| KF13.02 | **Partial source implementation** | Live PG/MySQL transaction tests, out-of-order/concurrent consumer tests, retention/cleanup, crash injection and producer sequence contract validation. |
| KF13.03 | **Adapter source exists; qualification incomplete** | Execute DB state matrix, cancellation, backoff, claim races, lease expiry, deadlines, attempt exhaustion, dead-letter/requeue and process-crash tests on both drivers. |
| KF13.04 | **Open / major implementation gap** | Durable definitions/versions/occurrences, stable occurrence ID, uniqueness, transactional occurrence-to-outbox handoff, misfire policy, timezone/DST rules, cross-process leader and schedule fencing. |
| KF13.05 | **Durable source primitives exist; qualification incomplete** | Restart/replay, mixed-version deployment, exact digest binding, checkpoint corruption/continuity, schema compatibility and cross-driver recovery qualification. |
| KF13.06 | **Ledger and runner source exist; host integration incomplete** | Compose the compensation registry/runner into the worker, supervise it, finalize saga state after all compensations, wire resource-level fencing into business handlers, test indeterminate reconciliation and crash recovery across both drivers. |
| KF13.07 | **Partial host lifecycle** | Supervise all required loops with explicit readiness/liveness, restart policy, heartbeat, backpressure, bounded concurrency, cancellation, drain and crash/lease-recovery tests. Scheduler shutdown is improved but not complete supervision. |

Other release blockers remain unchanged: the workspace references missing `crates/build`; this environment lacks Cargo, rustc and rustfmt; and KF10/KF11 predecessor acceptance is unresolved. Do not treat these Python/static checks as native Rust or production evidence.

## Release decision

KF13 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`. The new source reduces concrete gaps, but KF13.01 and KF13.04 remain major blockers; KF13.06 is not host-integrated; and neither Rust nor database/runtime qualification has been performed.
