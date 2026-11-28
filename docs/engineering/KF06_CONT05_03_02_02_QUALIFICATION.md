# KF06 CONT-05-03-02-02 — Qualification record

**Source status:** implementation candidate
**Qualification status:** static/source and repository Python checks only
**Runtime status:** `NOT_RUN`
**Release status:** `NOT_ACCEPTED_BLOCKED`

## Implemented source scope

- Added typed event-wait status/record/registration and signal command/record/acceptance contracts with bounded IDs, correlation keys, payloads, timeouts and retention.
- Added `WorkflowEventWaitStore` and authenticated `WorkflowEventWaitService` ports.
- Derived signal scope and producer ID from `AuthenticatedWorkflowActor`; authorization is performed before storage, including exact idempotent retries.
- Implemented PostgreSQL and MySQL wait registration, signal buffering/matching, exact idempotency conflict checks, signal retention expiry and wait lookup.
- Supported signal-before-wait and signal-after-wait with deterministic FIFO consumption and database-clock expiry checks.
- Added same-transaction signal receipts, wait state, append-only workflow events and KF04 wake-up intent.
- Added suspended match behavior (`MatchedSuspended`) with wake-up deferred until explicit workflow resumption.
- Aligned signal matching and timeout completion lock order to `workflow instance -> timeout timer -> wait`.
- Made signal receipt relational timestamps and immutable JSON timestamps use the same database-derived epoch-millisecond values.
- Added reversible PostgreSQL/MySQL migration v10, root migration mirrors, RLS/adapter-scope predicates and an operations/qualification guide.

## Evidence required in this increment

The source guard is `scripts/kf06_cont05_03_02_02_guard.py`; it is intended to check API exports, actor-derived identity/authorization order, both adapters, lock order, idempotency/digest validation, suspension/timeout transitions, migration registration/mirrors and explicit non-claims. The guard does not compile Rust or execute SQL.

Repository Python tests are run with `python -m pytest -q scripts/tests`. Their actual result is recorded in `conformance/evidence/kf06-cont05-03-02-02-qualification.json` after execution; do not infer it from a previous increment.

## Runtime gates not executed

- Rust toolchain availability is checked in the environment. If unavailable, `cargo fmt`, `cargo check`, `cargo test`, Clippy and doc tests remain `NOT_RUN_TOOLCHAIN`.
- PostgreSQL migration clean-install/upgrade/rollback, RLS context and `FOR UPDATE`/`SKIP LOCKED` race behavior require a live supported PostgreSQL instance.
- MySQL migration clean-install/upgrade/rollback, InnoDB lock ordering, unique-key collision handling and UTC timestamp behavior require a live supported MySQL instance.
- Signal-before-wait, signal-after-wait, duplicate ID across concurrent workers, changed-content replay, timeout-vs-signal, signal-vs-suspension, terminal cancellation and cross-tenant isolation require live DB/multi-process tests.
- Production host identity/auth integration, periodic signal expiry, lifecycle/readiness/metrics/alerts and performance SLOs remain open.

## Acceptance rule

Do not mark CONT-05-03-02-02 production accepted on the basis of source checks or Python regressions. Acceptance requires native Rust quality gates, live PostgreSQL and MySQL migration and concurrency suites, host authentication/authorizer wiring, multi-process chaos and retained operations evidence. No exactly-once guarantee for arbitrary external side effects is implied.
