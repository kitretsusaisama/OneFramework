# KF06 CONT-04-02 — KF03 Durable Job Bridge

**Status:** source implementation candidate; native/runtime acceptance open  
**Scope:** convert a persisted KF06 workflow wake-up into a KF03 durable job and execute it under both KF03 job-claim fencing and KF06 workflow-lease fencing.

## 1. Purpose and boundary

CONT-04-01 added the bounded workflow dispatcher and KF04 outbox publication from workflow state commits. It did not claim or settle work through the existing KF03 durable job queue. CONT-04-02 adds that bridge without duplicating the KF03 retry/claim machinery.

This increment does **not** implement the KF04 inbox consumer or the repair/re-pump loop that atomically transfers internal wake-up rows to jobs. Those remain CONT-04-03. Until CONT-04-03 is complete, callers may invoke the enqueue bridge for already-retrieved wake-ups, but that call is not atomic with inbox acknowledgement or wake-up consumption.

## 2. Queue identity

`WorkflowDispatchJobPayload` is a versioned, strict JSON envelope:

- schema: `kelson.workflow.dispatch-job.v1`
- original `WorkflowWakeup` including event ID, scope, instance ID, reason and not-before delay
- no closure, function pointer or executable handler data

The durable job ID is UUIDv5 over the schema, platform/tenant scope and wake-up event ID. Tenant scope is part of the identity because workflow event IDs are not assumed globally unique across tenants.

The KF03 job is enqueued with:

- name `platform.workflow.dispatch.v1`
- queue `workflow`
- schema version `1`
- execution ID equal to the wake-up event ID
- tenant ID derived from `WorkflowScope`
- `available_at` derived from `not_before_delay_ms`
- bounded retry count and a hard job deadline

Duplicate enqueue is accepted only when the existing row matches the deterministic identity, routing, payload, schema version, retry budget, tenant and execution ID. Reusing the same identity for different content is a conflict. The in-memory JobStore now enforces primary-key uniqueness to match the durable adapters.

## 3. Queue isolation

The workflow worker must not call the generic `JobStore::claim`, because it could claim an unrelated application job and pass it to the workflow handler registry.

A new `JobStore::claim_from_queue(worker, queue)` port is therefore defined. Its trait default fails closed. InMemory, PostgreSQL and MySQL implementations apply the queue predicate inside the atomic claim operation. The expiry and retry-exhaustion housekeeping in the queue-specific claim path is also scoped to that queue, so a workflow worker does not mutate other queues as a side effect of claiming.

- PostgreSQL selects/updates with `queue = $n` inside its `SKIP LOCKED` claim statement.
- MySQL uses queue-filtered candidate selection, row locking and fenced update in one transaction.
- InMemory applies the queue predicate to cleanup and selection.
- A paired migration adds queue/status/due-time, queue/lease-expiry and queue/deadline indexes for both engines; query plans and index cost still require live workload qualification.

## 4. Worker lifecycle

`WorkflowJobWorker` requires the KF03 job owner and KF06 dispatcher worker identity to be exactly equal. One pump claims at most one due job from the `workflow` queue.

For a valid claim, the worker:

1. verifies running status, claim generation, owner, lease expiry and hard deadline;
2. deserializes and validates the strict versioned wake-up envelope;
3. recomputes deterministic job ID and checks queue/name/tenant/execution identity;
4. starts a background KF03 heartbeat using `(job_id, claim_generation, owner)`;
5. calls the dispatcher, which independently owns a database-authoritative KF06 workflow lease and heartbeat;
6. cancels the dispatch future if the KF03 job claim is lost;
7. settles the job with the exact KF03 claim fence.

Malformed or identity-mismatched jobs are quarantined using fenced `kill_claim`. Retryable dispatch errors use fenced `fail_claim`, allowing KF03 to apply its retry schedule. Successful dispatch and safe `NotRunnable` duplicates use fenced `complete_claim`.

The dispatcher itself keeps handler and lease-heartbeat task ownership. Dropping the dispatch future aborts its owned child tasks; it does not detach handler execution.

## 5. Dual-fence requirement

KF03 and KF06 fences protect different records:

- KF03 claim generation protects ownership of the queue row.
- KF06 workflow lease generation protects mutation of the workflow instance and its step ledger.

Neither fence substitutes for the other. The worker renews both; loss of the KF03 claim cancels dispatch, and the dispatcher independently rejects a stale KF06 lease on state commits.

## 6. Retry and uncertainty semantics

The job bridge does not infer that an external side effect failed merely because a worker or network call failed. The dispatcher has already persisted step intent/running state and classifies ambiguous handler outcomes as indeterminate. The KF03 job retry only re-enters the workflow state machine; it must not blindly repeat an indeterminate external effect.

A dispatch error is failed through KF03's fenced retry path. A malformed or identity-mismatched job is quarantined rather than retried. A wake-up whose workflow instance is no longer runnable is completed as a safe no-op.

## 7. Remaining work (CONT-04-03)

- Consume workflow wake-ups with the KF04 durable inbox.
- Atomically create/verify the deterministic KF03 job before inbox acknowledgement.
- Preserve original due time and idempotency identity through the handoff.
- Add a durable re-pump for pending wake-up rows after a crash between event consumption and job handoff.
- Compose the worker into the production runtime lifecycle with configuration, bounded polling, readiness/health, cancellation, graceful drain and in-flight claim recovery. The adapter worker API is not yet started by a host composition root.
- Prove inbox redelivery, duplicate event, lost acknowledgement and job-store unavailable scenarios.

## 8. Acceptance status

Source conformance and repository Python tests are not native Rust or database acceptance. The following remain open until executed in supported CI/integration infrastructure:

- Rust formatting, workspace compilation and Clippy for PostgreSQL/MySQL feature combinations;
- KF03 queue-claim integration tests against supported PostgreSQL and MySQL versions;
- concurrent workers proving queue isolation and single-claim generation advancement;
- heartbeat, stale completion, claim-loss cancellation and process-kill tests;
- end-to-end KF04 inbox handoff and wake-up re-pump (CONT-04-03).

The repository currently declares a missing `crates/build` workspace member, and the current environment has no `cargo`, `rustc`, PostgreSQL or MySQL endpoint. Therefore this increment is **not production-accepted**.
