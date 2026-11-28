# KF06 CONT-05-03-02-01 — Durable timer worker and workflow deadline operations

**Status:** source implementation candidate; native/runtime qualification not run  
**Baseline:** KF06 CONT-05-03-01  
**Scope:** bounded timer claim processing, exact lease renewal/completion, deterministic timer events and wake-ups, timer suspension/resumption, immutable workflow deadlines, and PostgreSQL/MySQL expiry sweeps.

## 1. Design boundary

This increment implements the timer execution and workflow-deadline primitives over the existing `TimerStore` and durable workflow tables. It does not introduce a second broker publisher. `TimerStore::complete_claim` remains the single transaction boundary that marks a timer fired, appends the event, and enqueues the workflow wake-up. The KF04 relay remains responsible for publishing the resulting outbox record.

The `WorkflowTimerWorker::run_once` and `WorkflowDeadlineSweeper::run_once` methods are bounded service APIs. A production host still must own their recurring cadence, lifecycle, health/readiness and graceful shutdown. This increment does not wire them into `keel-host-worker`.

Durable event-wait registration and signal matching are intentionally deferred to CONT-05-03-02-02. The default timer builder recognizes `event_wait.timeout` only as the typed timeout event mapping; no event-wait ledger or signal API is claimed here.

## 2. Timer worker contract

- Claim uses database time, a caller-supplied validated scope, owner identity, bounded claim limit and bounded lease TTL.
- The worker claims no more than `max_concurrency` items in one call. This prevents claimed work from waiting in a local queue while its lease is already expiring.
- Every claim carries an opaque lease ID, owner ID, monotonic timer fence generation and database-clock expiry.
- The event builder is deterministic and side-effect-free. Provider/network calls and domain mutation are prohibited in that phase; they happen only after the durable workflow wake-up is committed and dispatched.
- Claim acquisition, heartbeat renewal and completion are each bounded by the worker's processing deadline. A timeout is treated as ambiguous: the worker does not complete using a stale handle; it allows lease expiry/reclaim to establish a newer fence.
- Heartbeat renewal locks the workflow row `FOR SHARE` before the timer row, matching the state-transition order `workflow instance -> timer`. It rechecks the absolute deadline and excludes suspended/terminal workflows after acquiring the lock; a delayed heartbeat cannot extend a timer claim beyond the deadline.
- Completion locks the workflow row and then the timer row. It rechecks the database-clock deadline and non-suspended/nonterminal state before firing. An exact retry of an already-fired timer/event ID returns idempotently before applying the post-deadline rejection; a different event ID remains an idempotency conflict.
- Completion verifies the exact current lease and timer generation, marks the timer fired, appends the event and inserts the wake-up in one database transaction.
- Event identity is UUIDv5 over the versioned tuple `(scope, instance_id, timer_id, workflow_run_generation)`. It is independent of a worker attempt, so an ambiguous commit followed by a reclaim uses the same event identity. The timer lease fence is not used as the event identity.
- Claim turnover increments the timer fence. A stale worker cannot renew or complete after a successor has acquired the timer.

`WorkflowTimerWorkerConfig` bounds batch size, concurrency, lease TTL, heartbeat cadence and processing deadline. The configuration is rejected when concurrency exceeds the batch limit, heartbeat is not strictly below half the lease TTL, or the processing deadline exceeds 24 hours. The database `claim_due` call is also wrapped in that deadline.

`WorkflowDeadlineSweeper` bounds both candidate-page size and the adapter call itself. Its default processing deadline is 30 seconds; `new_with_deadline` permits 1 ms through 5 minutes. A timeout can occur after some candidate transactions committed, so the supervisor must safely rerun the sweep; each instance is revalidated under lock and terminal transitions are not repeated.

A builder error or processing timeout does not mark a timer as fired. The claim is allowed to expire so a later worker can reclaim it. This increment does not yet define a timer poison/dead-letter policy or bounded failure-attempt counter; repeated deterministic builder failures require an alert and operator investigation.

## 3. Suspension and resumption

Timer pause/resume is transactional with the workflow state transition:

1. On transition into `Suspended`, pending and claimed timers for the active run are changed to `suspended`; `remaining_ms` is calculated using the database clock, and any claim identity is cleared.
2. On transition from `Suspended` to `Resuming`, suspended timers return to `pending` with `due_at = database_now + remaining_ms`; `remaining_ms` is cleared.
3. A timer attached to the same transition that suspends the workflow is also immediately paused in that transaction.
4. Terminal workflow transitions cancel pending, claimed and suspended timers and clear lease fields.
5. Timers must carry the workflow's current run generation. The repository adapter rejects mismatched generations; terminal transitions cannot schedule new timers.

The absolute workflow deadline is deliberately **not paused**. Suspension preserves each timer's remaining delay but does not extend `max_runtime_ms`. A workflow that remains suspended beyond its immutable definition deadline is still eligible for deadline expiry.

## 4. Absolute workflow deadline

At instance creation, PostgreSQL and MySQL load the immutable definition manifest and calculate `deadline_at = database_now + max_runtime_ms`. PostgreSQL derives the timestamp from its database clock. MySQL stores UTC `DATETIME(6)` values using UTC epoch arithmetic; it deliberately avoids `FROM_UNIXTIME()`, which depends on the session time zone. The value is stored in a dedicated database column, not derived from an application node clock or mutable workflow payload.

The migration backfills existing instances from their pinned definition manifest (falling back to 30 days only for legacy rows with a missing/invalid manifest value), adds a due-scan index, and provisions an inert execution-lease row for every existing instance. New instance creation inserts that row atomically. The row allows deadline sweeps to use the global lock order without attempting to create lease records while a worker may be completing.

Deadline sweep lock order is:

`execution lease row -> workflow instance -> active step/compensation attempt -> timers/approval gates -> event`

Candidate discovery is an unlocked bounded scan. Each candidate is revalidated under current database locks and database time before any mutation. Competing sweepers may discover the same candidate; only the transaction that sees an unexpired terminal state transition commits an expiry event.

Expiry is one transaction that:

- advances workflow instance version and sets its terminal state;
- cancels pending/claimed/suspended timers;
- revokes the workflow execution lease;
- resolves outstanding approval gates so later decisions cannot revive a terminal workflow;
- marks any started step or compensation attempt `Indeterminate` when its external outcome may have crossed a side-effect boundary;
- appends one deterministic `workflow.deadline.exceeded` or `workflow.deadline.quarantined` event.

A workflow in `Running`, `Compensating` or `Resuming`, or one with a persisted running step/compensation attempt, is quarantined rather than labelled as a clean failure. This avoids claiming that an external side effect did not happen when the runtime cannot prove that. Non-running states with no active attempt are failed normally. The quarantine path preserves the current step for investigation; the ordinary failure path clears it.

## 5. Persistence and isolation rules

- PostgreSQL tenant queries set `kelson.tenant_id` transaction-locally before touching RLS-protected workflow rows.
- MySQL relies on the adapter's fixed `WorkflowAccessScope` and explicit `scope_kind` plus `tenant_scope_id` predicates; this is not native RLS.
- The deadline sweeper does not lock candidate instances before execution-lease rows. Reversing that order can deadlock with worker completion/heartbeat.
- Timer claim selection locks timer rows only. State transitions, timer completion and timer-claim renewal lock instance before timer; claim selection must not lock the instance in its correlated eligibility read.
- Compensation resource adapters must call `verify_compensation_workflow_fence_in_transaction` before domain-row locks in the same transaction. That helper requires a live lease, unexpired deadline and `Compensating` state, and holds a shared workflow-instance lock through commit. It is not a substitute for KF05 resource-specific fencing when a resource is shared across workflows.
- All state, timer, attempt, lease, approval-gate and event changes in a deadline expiry are committed atomically.
- Timer event builder implementations must not perform external effects. The wake-up/outbox path is the dispatch boundary.

## 6. Migration

`20261121000009_kf06_timer_deadline_control` is registered as a reversible PostgreSQL/MySQL pair. It adds `deadline_at`, `remaining_ms`, the suspended timer status/checks and the deadline due index. Legacy definition runtime values are validated and fall back to 30 days when missing or invalid. It backfills inert execution-lease rows. The rollback first converts suspended timers to pending using their persisted remaining delay, then removes the added deadline/timer columns, checks and index; it intentionally leaves execution-lease rows in place because those rows may have become active after deployment and are harmless when empty.

MySQL requires an InnoDB deployment with enforced CHECK constraints (MySQL 8.0.16+). Apply clean-install, upgrade, rollback and reapply tests on the exact supported server versions before acceptance.

## 7. Explicit exclusions

- No durable event-wait registration or signal ledger is added in 02-01.
- No signal-before-wait or signal-after-wait matching is implemented yet.
- No production host timer-loop composition is included.
- No native Rust build, live PostgreSQL/MySQL race test, multi-process chaos test or measured performance baseline is claimed.
- No exactly-once guarantee for external side effects is claimed.
