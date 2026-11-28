# KF06 durable timer and workflow deadline runbook

**Status:** operational contract; production enablement blocked pending qualification.

## Startup requirements

- Apply migration `20261121000009_kf06_timer_deadline_control` and verify that the migration pair is recorded on the target database.
- Confirm every workflow instance has a corresponding `platform_workflow_execution_leases` row. The migration backfills existing rows; new workflow creation inserts them transactionally.
- Construct timer and deadline services using the same scope-qualified PostgreSQL/MySQL storage adapter used by the workflow runtime.
- The host must run `WorkflowTimerWorker::run_once` and `WorkflowDeadlineSweeper::run_once` from a supervised loop with bounded cadence, cancellation, readiness and graceful drain. This source increment does not wire the loop into the runtime host.
- Do not use an in-memory timer or local lock as a distributed timer authority.

## Timer worker configuration

Set:

- `batch_size` within the port page limit;
- `max_concurrency` from 1 to 128 and no greater than `batch_size`;
- `lease_ttl_ms` within the shared lease TTL contract;
- `heartbeat_interval_ms` strictly below half the lease TTL;
- `processing_deadline_ms` from 1 ms to 24 hours. The claim API call is bounded as well as per-claim heartbeat and completion.

The deadline sweeper defaults to a 30-second processing deadline. Hosts may use `WorkflowDeadlineSweeper::new_with_deadline` to select 1 ms through 5 minutes; timeout means rerun is required because earlier candidate transactions in that batch may already have committed.

The worker claims no more than the immediate concurrency bound. Keep database connection pool capacity above the sum of timer worker concurrency, workflow dispatch, deadline sweeps and ordinary request traffic.

## Failure behavior

- Lease-renewal failure: stop processing that claim. Never complete with the pre-renewal handle. Renewal locks workflow before timer and rejects suspended or expired workflows.
- Completion after absolute deadline or after suspension/terminal state: reject; the timer sweeper will retire or deadline processing will cancel it. An exact retry of an already-committed event ID remains an idempotent no-op.
- Timer builder error or processing deadline: do not mark the timer fired. The lease expires; a later worker may reclaim it with a newer fence.
- Completion timeout: outcome may be ambiguous. Let the lease expire and retry; deterministic event identity makes a committed completion recognizable by the persistence contract.
- Repeated builder failures: alert and investigate. This increment has no timer poison/dead-letter counter or automatic operator replay.
- Workflow deadline while a step/compensation may have executed externally: workflow is quarantined and the attempt is recorded as indeterminate. Reconcile with the provider before any replay.

## Suspension and resume

- Entering Suspended pauses pending/claimed timers and records remaining milliseconds using database time.
- Resuming resets each timer's due time from database time plus the saved remaining delay.
- The absolute workflow deadline does not pause. An over-deadline suspended workflow can still be failed or quarantined by the deadline sweeper.
- Terminal workflows cancel all pending, claimed and suspended timers.
- Compensation-side protected resource writes must use the transaction-bound compensation workflow fence; it requires a live lease, unexpired deadline and `Compensating` state and holds the workflow row through commit. Shared cross-workflow resources still need KF05 resource-specific fencing.

## Tenant/platform isolation

- PostgreSQL: tenant operations must run with transaction-local `kelson.tenant_id`; platform scope requires the approved platform principal. Do not bypass RLS.
- MySQL: use a fixed `WorkflowAccessScope` and explicit scope predicates. A shared MySQL credential is not an RLS-equivalent hostile-tenant boundary.
- Never accept workflow scope from a timer payload as authorization. Derive scope from the authenticated host/service context.

## Required telemetry before production

Export and alert on at least: due timer count/oldest due age, claims/reclaims, claim lease loss, renewal latency/failures, completion latency/ambiguous timeout, timer builder failures, deadline sweep candidates/expired/quarantined, suspended timer count, timer lag and deadline-to-terminal-transition latency. Avoid tenant IDs, instance IDs and timer IDs as metric labels; retain them only in access-controlled structured logs/traces with redaction.

## Recovery

- Do not manually change timer state or `fence_generation` with ad hoc SQL.
- For an expired claimed timer, allow the normal claim path to reassign it; exact lease ID/owner/fence checks reject stale completion.
- For a quarantined deadline, inspect the workflow event, step/compensation attempt, provider idempotency key and external outcome. Use the governed operator-recovery phase for audited repair; do not reset the workflow to Running directly.
- After DB restore/failover, verify the promoted database contains acknowledged timer fence generations, lease expiries, workflow terminal transitions and event rows before workers resume.

## Not yet available

Durable event-wait registration, signal deduplication/matching, signal-before-wait handling and signal-after-wait handling are scheduled for CONT-05-03-02-02. Production host loop, dashboards/alerts and runtime chaos evidence are also still open.
