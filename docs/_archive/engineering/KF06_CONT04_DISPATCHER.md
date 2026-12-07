# KF06 CONT-04 — Dispatcher and worker lifecycle

**Increment:** CONT-04-01  
**Status:** source implementation candidate; not runtime-accepted  
**Scope:** bounded dispatch admission, durable workflow lease integration, immutable handler binding, step attempt lifecycle, timeout/lease-loss behavior and KF04 outbox wake-up emission.

## 1. Execution model

The dispatcher executes one step per invocation and is bounded across workflow instances. It intentionally does not create a second broker relay. Workflow state commits create the internal workflow wake-up and the KF04 `platform_outbox` record in the same transaction. The existing KF04 relay remains the only broker publisher.

```text
KF04 outbox event (due and delivered by existing relay)
    -> trusted consumer / dispatch handoff (KF04 inbox bridge still open)
    -> WorkflowDispatcher::dispatch_instance
    -> bounded admission semaphore
    -> database-authoritative workflow lease (KF05)
    -> exact immutable definition reference + step handler binding
    -> durable StepAttempt Intent
    -> fenced Intent -> Running + workflow.step.started event transaction
    -> handler with stable EffectId and current lease snapshot
    -> atomic outcome + checkpoint + event + next wake-up
```

The `WorkflowDispatcher` is a service API, not a broker transport. The broker consumer / KF03 job handoff is intentionally a separate integration layer.

## 2. Lease authority and cluster-mode boundary

The dispatcher constructor requires `DurableWorkflowExecutionLeaseStore`. This marker is implemented by the PostgreSQL and MySQL workflow storage adapters only. It prevents an in-memory/local lease map from being passed accidentally as the workflow execution authority.

The lease is bound to `(scope, instance_id, lease_id, owner_id, fence_generation)` and uses database time. Handler heartbeat renews the exact lease. Every workflow outcome commit verifies the same live lease and fence in the transaction that mutates the durable workflow state.

This is the KF05 workflow-execution fence. It does **not yet** wrap invocations in the separate KF03 durable `JobStore` claim generation. KF03 job claim generation/heartbeat/complete/fail integration remains a separate CONT-04 acceptance gate.

## 3. Attempt lifecycle and side-effect boundary

The dispatcher derives a stable forward `EffectId` from tenant/platform scope, workflow instance, logical run generation, step ID and effect slot. Each attempt ID is UUIDv5-derived from that stable effect identity and attempt number. Retries therefore retain the provider idempotency key while getting distinct attempt records.

1. `StepAttemptStore.begin` persists `Intent` and binds the normalized request digest.
2. `mark_running` verifies the exact current workflow lease and active run, locks rows in the same order as completion (`lease -> instance -> attempt`), changes `Intent` to `Running`, and appends `workflow.step.started` in one DB transaction.
3. Only the worker that changed `Intent -> Running` may invoke the handler.
4. Completion rejects any attempt not durably in `Running`.
5. Success commits the attempt, output checkpoint, workflow state, event and next wake-up atomically.
6. A proved-not-accepted retryable failure schedules a DB-relative delayed wake-up with deterministic bounded jitter.
7. Permanent failure is terminal. Timeout, worker loss, panic/cancellation or a previously abandoned `Running` record is `Indeterminate` and is quarantined; it is never blindly replayed. Handler and heartbeat tasks use abort-on-drop ownership so cancellation of the dispatch future cannot silently detach work or keep renewing a lease indefinitely.

A crash after `Running` but before the external request may produce a conservative false-positive quarantine. This sacrifices automatic availability to avoid duplicate external effects. An operator/provider-specific reconciler must determine the real outcome before any replay.

Handlers must use `context.effect_id` as the provider idempotency key where supported. A handler that mutates a protected Kelson resource must validate the fencing generation in the same resource transaction. The dispatcher cannot create exactly-once semantics for an arbitrary third-party API that provides neither idempotency nor a reconciliation mechanism.

## 4. Handler registry

Handler bindings are process-local executable code bindings, keyed by exact `DefinitionReference` (scope, workflow ID, version, digest) and stable `StepId`. Each binding carries a `HandlerKey`; dispatcher resolution compares it to the immutable manifest. Duplicate binding replacement is rejected.

The handler registry is expected to be populated during deployment bootstrap. A deployment must retain code bindings for every definition version that may still have running instances. Every manifest loaded from durable storage is revalidated before execution, and its recomputed reference must exactly match the instance's persisted definition reference. Dynamic code loading, registry replication and rolling-upgrade compatibility qualification are not completed in this increment.

## 5. Capacity, deadlines and shutdown

- `max_in_flight` is validated and enforced with a Tokio semaphore.
- Saturation fails fast with `AtCapacity`; the upstream consumer must defer/nack rather than spawn an unbounded task queue.
- If the workflow outcome transaction commits but the subsequent lease release fails, the dispatcher logs the release failure and returns the committed outcome. The database lease is left to expire; the caller must not be induced to replay a committed step merely because the advisory release failed.
- Every handler invocation has a hard per-step timeout from its immutable manifest.
- The heartbeat renews the database lease at approximately one-third of the configured TTL and signals lease loss to the handler context.
- `close_for_drain` stops new admission; `wait_for_drain` waits for every in-flight permit. The process supervisor must wrap drain in its own shutdown deadline.
- A forced shutdown can leave an attempt in `Running`; restart recovery quarantines it as `Indeterminate`.

This first scheduler is serial within a workflow instance. It does not yet exploit `manifest.max_parallel_steps`; it bounds concurrency across instances only. Global `max_runtime_ms` enforcement using database time is also open; step-level deadlines are enforced here.

## 6. KF04 outbox and inbox integration boundary

Workflow transition/completion code writes a workflow wake-up row and its KF04 outbox row in the same database transaction. The event envelope schema is `kelson.workflow.wakeup.v1`, topic `kelson.workflow.wakeup`. KF04 remains the only broker relay.

The KF04 inbox consumer bridge is not yet implemented. The consumer must not call a side-effecting workflow handler from inside `PgInboxStorage::execute_once` or `MySqlInboxStorage::execute_once`: inbox callbacks run inside the inbox/domain/outbox transaction and must not perform remote side effects. The consumer must instead atomically hand off to a durable KF03 job claim path or equivalent durable dispatch command, then acknowledge. The internal pending wake-up record must also be re-pumped after a crash between inbox processing and job handoff. Until that bridge exists, the current dispatcher API is callable by a trusted runtime, but this increment alone is not a complete end-to-end delivery guarantee.

## 7. Privacy and event payloads

Handler-provided free-form failure text is not persisted in workflow event payloads. Events carry the typed failure class and a SHA-256 digest of a bounded reason string. Full diagnostics belong in a separately governed telemetry sink with explicit redaction and retention controls.

## 8. Remaining CONT-04 work

- Bridge KF03 `JobStore` claim generation, heartbeat, completion and failure with dispatcher invocations.
- Implement KF04 inbox consumer handoff and a durable pending-wakeup re-pump.
- Add adapter-level integration tests for `Intent -> Running`, append-only start event, attempt completion and KF04 outbox atomicity.
- Test process kill at every point around `Intent`, `Running`, external acceptance and outcome commit.
- Test pause/resume, stale job claims, stale workflow leases, database failover and broker acknowledgement loss.
- Implement per-instance step parallelism and global workflow runtime deadline if required by the accepted scheduler SLO.
- Compile and run Rust/Tokio tests, rustfmt, Clippy, PostgreSQL and MySQL test suites.

## 9. Acceptance statement

This increment is a source candidate with source conformance and Python regression evidence. It is not proof of native Rust compilation, database correctness, multi-process safety or production readiness. Do not mark KF06 or CONT-04 production accepted until all remaining items above have executed and evidence has been reviewed.
