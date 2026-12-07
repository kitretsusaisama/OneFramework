# KF06 event-wait and signal operations runbook

## Before enabling

1. Apply migration `20261121000010_kf06_event_wait_signals` to the correct database engine and verify the migration registry.
2. Configure the PostgreSQL tenant context/RLS principal or the MySQL fixed `WorkflowAccessScope`; do not rely on request-supplied tenant IDs.
3. Provision a `WorkflowSignalAuthorizer` backed by authenticated host identity and current policy. The authorizer must be fail-closed and must be called before every signal-store access, including duplicate-ID retries.
4. Set explicit ingress payload, rate, producer and retention limits. Do not accept arbitrary client-defined scope, producer IDs, run generations or absolute expiry timestamps.
5. Wire supervised bounded housekeeping for `expire_due_signals`; ensure failure is observable and safe to retry.
6. Verify the existing timer worker handles `event_wait.timeout` and is supervised with readiness and graceful shutdown.

## Expected behavior

- Signal first: the inbox row remains pending until a matching wait is registered or its retention expires.
- Wait first: the first matching unexpired signal atomically matches the wait and creates a workflow wake-up.
- Timeout first: signals observed after the wait's database-clock expiry do not match that expired wait. They can be buffered for a later wait if their own retention remains active.
- Duplicate signal ID with same content: returns the existing receipt after current producer authorization is rechecked.
- Duplicate signal ID with changed content: returns an idempotency conflict; investigate caller retry/key misuse.
- Signal during suspension: records a matched-suspended receipt but does not resume the workflow. A separately authorized state transition must resume it and release the wake-up.
- Terminal workflow: active waits are cancelled and pending signals expired transactionally.

## Locking and recovery

The signal-vs-timeout order is `workflow instance -> timeout timer -> event wait`. Wait registration additionally locks the exact execution lease before the instance. Never introduce an adapter path that locks a wait row and then its timer. A deadlock is safe only if the whole transaction rolls back; inspect database deadlock logs and retry only with the same stable signal/wait IDs and immutable content.

If a client times out after submitting a signal, retry with the same signal ID and same payload. Do not generate a new signal ID until the previous submission's outcome is reconciled. A changed payload under the same ID is an integrity conflict, not a fresh event.

## Monitoring

At minimum, instrument low-cardinality metrics for signal acceptance/match/buffer/expiry, idempotency conflicts, authorization denials, wait timeout lag, pending-signal age, expiry sweep duration and failures. Avoid event IDs, correlation keys, tenant IDs and producer IDs as metric labels. Use redacted structured logs with correlation IDs in logs/traces only under the platform's cardinality/privacy rules.

## Incident response

- Rising pending-signal age: inspect host expiry loop and DB latency; do not delete inbox rows manually.
- High timeout-vs-signal count: check timer queue lag and workflow deadline pressure; compare database timestamps, not app-node clocks.
- Repeated idempotency conflicts: inspect producer retries and signal ID generation; preserve records as evidence.
- Authorization failures: verify actor derivation and policy version/current permissions; do not bypass authorizer to restore availability.
- Deadlocks: verify instance -> timer -> wait lock order in all writers and capture DB deadlock traces before changing retry behavior.

No manual SQL repair is authorized by this runbook. Use the later governed operator-recovery phase with audited dual-control procedures for data repair or replay.
