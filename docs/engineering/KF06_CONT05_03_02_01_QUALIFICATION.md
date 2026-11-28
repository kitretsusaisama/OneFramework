# KF06 CONT-05-03-02-01 — Qualification record

**Source status:** source implementation candidate  
**Qualification status:** source conformance and repository Python regression only  
**Runtime status:** NOT_RUN  
**Release status:** NOT_ACCEPTED_BLOCKED

## Implemented source scope

- Bounded `WorkflowTimerWorker` with validated batch/concurrency/lease/heartbeat/processing-deadline settings.
- Exact timer claim renewal and exact-claim completion through the existing `TimerStore` contract; claim acquisition, heartbeat and completion database calls have explicit processing deadlines.
- Timer renewal locks the workflow instance before the timer row and rejects suspended/terminal/expired workflows; completion rejects late timer effects while preserving exact already-committed event-ID retries.
- Workflow execution lease acquire/renew and compensation resource-side checks reject post-deadline authority; compensation-side resource authorization requires `Compensating` and holds the instance shared lock through commit.
- The deadline sweeper bounds its adapter call (30-second default, configurable from 1 ms through 5 minutes).
- Deterministic UUIDv5 timer event identity and atomic event/wakeup completion contract.
- Default event mapping for standard timers and a timeout-kind mapping reserved for the next event-wait increment.
- Database-clock absolute workflow deadlines based on the immutable definition manifest's `max_runtime_ms`.
- PostgreSQL/MySQL deadline sweepers using the database clock and bounded unlocked candidate scans.
- Lease-first lock ordering; active step/compensation outcomes are changed to `Indeterminate` and the workflow is quarantined when the deadline crosses a potentially external side-effect boundary.
- Atomic cancellation of timers, revocation of execution leases and closure of pending approval gates on deadline expiry.
- Timer pause/resume preserving remaining duration; absolute workflow deadline continues while suspended.
- Reversible PostgreSQL/MySQL migration pair and root migration copies; the rollback path preserves suspended timer delays, and MySQL epoch-to-`DATETIME(6)` conversion is independent of session time zone.

## Source evidence

The source guard is `scripts/kf06_cont05_03_02_01_guard.py`. It checks service API bounds, deterministic event/wakeup construction, bounded claim/renew/complete/sweep calls, PostgreSQL/MySQL timer query and transition markers, lock ordering, lease and compensation resource deadline checks, migration registration, and documentation/backlog status. The source guard does not parse or compile Rust and does not execute SQL.

Evidence generated in this increment: **50/50 source checks passed** and **90/90 repository Python tests passed** (`python -m pytest -q scripts/tests`). Existing CONT-03 guard expectations were also updated to require stale, suspended, terminal and deadline-expired timer retirement. These results establish source/guard consistency only.

## Runtime gates not executed

- Rust toolchain: `cargo`, `rustc` and `rustfmt` are not available in this execution environment. No `cargo fmt`, `cargo check`, unit/Tokio test, Clippy or doc-test result is claimed.
- PostgreSQL: no live server/endpoint is configured. Migrations, RLS context, row-lock ordering, skip-locked races, DB-clock expiry and rollback have not been executed.
- MySQL: no live server/endpoint is configured. InnoDB locking, CHECK constraints, timer state transitions, deadline sweep and upgrade/rollback have not been executed.
- Multi-process races, process-kill, DB failover and ambiguous completion commit have not been executed.
- Production host loop, readiness, health, metrics, alerts and graceful shutdown remain open.
- Durable event-wait registration, signal idempotency and signal matching are deferred to CONT-05-03-02-02.

## Acceptance decision

CONT-05-03-02-01 is a source candidate only. Do not claim runtime qualification or production acceptance until native Rust gates, live PostgreSQL/MySQL migration and concurrency tests, host composition, multi-process resilience tests and operational telemetry are retained as evidence. CONT-05-03-02-02 remains open.
