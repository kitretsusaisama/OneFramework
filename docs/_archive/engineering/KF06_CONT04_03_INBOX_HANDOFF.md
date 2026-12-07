# KF06 CONT-04-03 — KF04 inbox handoff, wake-up recovery and host lifecycle

## Status

Source implementation candidate assembled. This document does not claim native Rust compilation, live PostgreSQL/MySQL acceptance or multi-process chaos success. The current execution environment did not provide Cargo/rustc or database endpoints. Qualification markers: native Rust `NOT_RUN_TOOLCHAIN_UNAVAILABLE`; PostgreSQL `NOT_RUN_ENDPOINT_UNAVAILABLE`; MySQL `NOT_RUN_ENDPOINT_UNAVAILABLE`; multi-worker crash/ack-loss `NOT_RUN`.

## Scope and invariants

CONT-04-03 closes the durable handoff from KF04's transactional outbox/wakeup record to KF03's durable `workflow` job queue and starts the KF06 workflow worker from `keel-host-worker`.

The implementation preserves these invariants:

1. **Inbox acknowledgement is after commit.** `WorkflowWakeupListener` returns success only after the database transaction has committed the inbox receipt, deterministic KF03 job and wake-up status transition. `OutboxPump` marks the outbox event published only after the listener succeeds.
2. **No handler runs in the inbox transaction.** The inbox adapter only validates, persists and hands off a durable job. The workflow dispatcher runs later through the KF03 queue worker.
3. **Atomic handoff per database.** PostgreSQL and MySQL transactions insert or verify `platform_inbox`, insert or verify `jobs_queue`, update `platform_workflow_wakeups` from `pending` to `consumed`, and finalize the inbox marker as `processed` before commit.
4. **Idempotency is content-bound.** The inbox consumer identity is `kelson.workflow.wakeup-to-job.v1`. A repeated `(tenant_scope_id, consumer_id, event_id)` with a different canonical payload digest is a conflict. A duplicate must also find the expected deterministic job with matching workflow identity, payload, scope, queue and schedule.
5. **Database due-time is authoritative.** The repumper copies `platform_workflow_wakeups.available_at` into `jobs_queue.available_at`. The serialized delay is normalized to zero so replay does not apply the original delay twice.
6. **Concurrent repumpers are bounded.** Both adapters scan a bounded batch (`1..=500`) using `FOR UPDATE SKIP LOCKED`; each wakeup row remains locked while its inbox/job handoff is committed.
7. **Tenant metadata is cross-checked.** The host listener verifies the outbox event ID and tenant metadata against the strict versioned payload before calling the database handoff.
8. **Handlers are version-pinned.** The host exposes the durable definition registry, repository, dispatcher and in-memory exact `(definition digest, step ID, handler key)` registry to application modules. No worker claim is taken while the handler registry is empty. If an individual pinned handler is not installed during a mixed-version rollout, its job is fenced-deferred without burning the retry budget.
9. **Lifecycle is bounded.** The host runs a bounded repump loop and a queue-isolated workflow worker. Shutdown stops admission, waits for the current dispatch, closes dispatcher admission and waits up to 30 seconds for drain. Expired KF03/KF06 leases remain the recovery mechanism if the process cannot drain.

## Implementation map

- `crates/adapters/src/workflow_job_bridge/wakeup_handoff.rs`
  - strict `WorkflowWakeupOutboxEvent` schema and scope validation;
  - PostgreSQL `PgWorkflowWakeupHandoff`;
  - MySQL `MySqlWorkflowWakeupHandoff`;
  - transactional inbox/job/wakeup transition;
  - bounded pending-row repump and deterministic duplicate verification.
- `crates/adapters/src/workflow_job_bridge.rs`
  - exact due-time job builder;
  - separate `JobStore` and `JobStoreAdmin` trait objects for worker composition;
  - claim-fenced defer for temporarily missing pinned handler bindings.
- `crates/platform-services/src/workflows/dispatcher.rs`
  - handler-registry binding count/readiness probe.
- `examples/keel-host-worker/src/main.rs`
  - outbox listener registration;
  - platform-scoped PostgreSQL/MySQL handoff and workflow storage construction;
  - lifecycle registry exposure;
  - background wake-up re-pump and workflow queue worker;
  - one-shot work path, readiness/health and bounded drain.

## Transaction behavior

### Outbox listener path

```text
KF04 OutboxPump fetches wake-up event
    -> verify event name/topic and outbox row metadata
    -> validate strict wake-up envelope
    -> begin database transaction
       -> lock exact platform_workflow_wakeups row
       -> insert inbox marker (or verify prior marker digest/status)
       -> insert deterministic workflow job (or verify all identity fields)
       -> mark wake-up consumed if pending
       -> mark inbox processed with job receipt
    -> commit
    -> listener returns success
    -> OutboxPump marks outbox event published
```

### Crash recovery path

The repumper independently scans durable rows still marked `pending`. It copies the stored `available_at` directly into the deterministic job and performs the same transaction. This recovers the case where the workflow transition committed but the outbox listener did not complete. If the outbox listener and repumper race, the wake-up row lock serializes them; the inbox/job uniqueness and content verification make the loser a safe duplicate.

## Host composition and readiness

The worker host now constructs the workflow services only when a durable database pool is available. Degraded in-memory boot intentionally does not claim or dispatch workflow jobs because the cross-process inbox and wake-up guarantees do not exist in that mode.

The host exposes these lifecycle service keys:

- `workflow.definition_registry`
- `workflow.repository`
- `workflow.handler_registry`
- `workflow.dispatcher`
- `workflow.worker.health`

Application modules must register every workflow's exact immutable definition/step handler binding before production traffic is admitted. An empty registry leaves workflow jobs pending rather than repeatedly claiming them. Jobs that encounter a temporarily missing exact handler are deferred with the current KF03 `(job_id, claim_generation, owner)` fence.

The PostgreSQL platform-scoped adapter must use a database role with the required platform access (including the repository's `kelson_platform` RLS policy behavior). MySQL has no native RLS; its platform worker credentials and explicit adapter scope must be protected as privileged infrastructure credentials. Do not run this host with tenant credentials and assume `WorkflowAccessScope::Platform` grants database privilege.

## Qualification performed

Source-level checks cover:

- strict schema, unknown-field and scope validation;
- deterministic inbox/job identity and digest conflict handling;
- atomic transaction source ordering for both SQL engines;
- `SKIP LOCKED` bounded re-pump and exact due-time preservation;
- OutboxPump listener registration and metadata checks;
- worker startup, empty-handler fail-closed behavior, health/readiness and graceful drain;
- one-shot mode and degraded boot boundaries.

Validation evidence from this source pass:

- CONT-04-03 source conformance: **39/39** checks passed (`conformance/evidence/kf06-cont04-03-source.json`).
- Repository Python regression suite: **85/85** tests passed (`scripts/tests`).
- Cross-increment guard suites passed: KF04 outbox 66/66; KF06 CONT-01 33/33; CONT-02 54/54; CONT-03 55/55; CONT-04-01 43/43; CONT-04-02 27/27; CONT-04-03 39/39 (**317/317** source checks total).
- Rust unit tests for strict envelope parsing and persisted due-time preservation are authored but **not executed**.

Python repository regression and source conformance reports are stored under `conformance/evidence/`.

## Acceptance still required

- Native Rust build for the full workspace and adapter feature matrix; rustfmt, Clippy, unit/Tokio/doc tests.
- PostgreSQL and MySQL clean migration, transaction rollback, duplicate delivery, RLS/privilege and multi-session lock tests.
- Kill the process between wake-up creation, outbox delivery, inbox marker/job insert and outbox acknowledgement; verify re-pump and inbox idempotency.
- Run multiple repumpers and workflow workers; validate `SKIP LOCKED`, queue claims, lease heartbeats, claim-loss cancellation and stale fence rejection.
- Verify application modules bind every manifest step handler before the worker becomes ready.
- Benchmark pending-wakeup scan, transaction duration, job-claim latency and queue age.

## Release position

CONT-04-03 is a source candidate. KF06 remains **NOT PRODUCTION ACCEPTED** until the native/database/multi-process acceptance gates above are executed and evidence is retained.
