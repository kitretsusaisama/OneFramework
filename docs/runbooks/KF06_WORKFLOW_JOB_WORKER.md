# KF06 Workflow Job Worker — Operations Runbook

## Scope

This runbook covers the source-level KF04 outbox → KF04 inbox receipt → KF03 durable `workflow` job → KF06 dispatcher path, including pending-wakeup re-pump and the `keel-host-worker` lifecycle.

## Required database role and deployment mode

Workflow runtime composition is enabled only when a durable PostgreSQL or MySQL pool is present. Degraded in-memory boot intentionally does not dispatch workflows.

The host constructs a platform-scoped workflow adapter because the worker consumes wakeups across tenant and platform namespaces. PostgreSQL must use the repository's authorized platform database role and satisfy the `kelson_platform` RLS policy behavior. MySQL has no native RLS; use a dedicated privileged service account, restrict its credentials, and rely on the adapter's explicit tenant predicates. Do not infer database privilege from `WorkflowAccessScope::Platform` alone.

Before enabling workflow dispatch:

1. Apply the KF04 inbox migration and KF06 workflow runtime + queue index migrations for the selected database.
2. Verify `platform_inbox`, `platform_workflow_wakeups`, `jobs_queue` and the `workflow` queue indexes.
3. Verify database privileges and RLS behavior using the actual worker credentials.
4. Ensure application modules register exact immutable definition/step handler bindings before admitting workflow jobs.

## Inbox handoff and acknowledgement

The listener is registered for `kelson.workflow.wakeup.v1` with at-least-once delivery. It checks the event topic, payload schema, event ID and tenant metadata. The database adapter then atomically:

- locks the persisted wake-up row;
- inserts or verifies `(tenant_scope_id, consumer_id, event_id)` in `platform_inbox`;
- verifies the canonical payload digest;
- inserts or verifies the deterministic KF03 workflow job;
- transitions the wake-up from `pending` to `consumed`;
- finalizes the inbox marker to `processed` with the resulting job ID and due time.

The listener returns success only after commit. `OutboxPump` then marks the outbox record published. No external workflow step or handler runs inside the inbox transaction.

## Wake-up re-pump

A separate bounded background task scans pending wake-ups in batches of at most 500 using `FOR UPDATE SKIP LOCKED`. It hands each row to the same durable inbox/job invariant, copies `available_at` exactly, and relies on deterministic job IDs plus inbox digest checks for duplicate safety.

If the outbox listener and re-pumper race, they lock the same wake-up row and serialize. If re-pump commits first, later outbox delivery verifies the existing inbox and job and returns a duplicate success; the outbox event can then be marked published.

Monitor pending wake-up count and age, duplicate re-pump count, listener failures, workflow queue depth/age and stale claimed jobs.

## Worker readiness and handler registration

The host exposes `workflow.definition_registry`, `workflow.repository`, `workflow.handler_registry`, `workflow.dispatcher` and `workflow.worker.health` through the lifecycle registry.

Readiness is false while no immutable handler bindings are registered. Application modules must bind each handler to the exact definition digest and step ID, and the registered handler key must equal the manifest's handler key. During a mixed-version rollout, an individually missing handler is claim-fenced-deferred for 60 seconds without burning the KF03 retry budget. Do not replace a missing handler with a similarly named or newer handler.

A non-empty registry is only a coarse readiness signal; it does not prove every queued definition has a valid binding. Monitor handler-not-ready deferrals and require deployment checks to verify all active definition manifests are fully bound.

## Worker identity and fencing

Use one stable worker identity for both KF03 job claims and KF06 workflow leases. The bridge heartbeats KF03 `(job_id, claim_generation, owner)` while the dispatcher independently renews the database-authoritative KF06 lease. A KF03 claim loss cancels the dispatch future; a KF06 lease loss prevents further workflow mutations.

Only fenced completion, failure, defer and quarantine operations are allowed. Never directly update queue claim columns or workflow lease generations.

## Shutdown and recovery

On SIGINT, SIGTERM or queue restart:

1. Stop admitting new work in the host loop.
2. Let the current workflow dispatch complete or remain durably recoverable.
3. Close dispatcher admission and wait up to 30 seconds for in-flight dispatch drain.
4. Stop the wake-up re-pump and outbox pump within their bounded shutdown windows.
5. Run the final outbox drain. Any resulting unclaimed workflow job is durable and will be claimed on the next start.

If drain times out or the process is killed, do not manually reset lease generations. Allow the KF03 claim and KF06 workflow lease to expire; the next worker uses new fences. Indeterminate external side effects require the workflow reconciliation path and must not be blindly replayed.

## Incident handling

- **Outbox listener errors:** inspect safe event ID, topic, tenant scope and error code. Do not print unredacted payloads. The event stays unpublished for redelivery.
- **Pending wake-ups increasing:** inspect database privileges/RLS, repump task health, transaction errors and `available_at` values.
- **Workflow jobs not claimed:** check handler registry readiness, queue-specific claim permissions and due time.
- **Handler binding unavailable:** deploy the exact immutable binding or fix the manifest; the job should remain deferred, not manually completed.
- **Duplicate digest conflict:** treat as an integrity/security incident. Do not edit inbox or job payload in place.
- **Claim/lease loss:** inspect DB latency, worker pause, pool saturation and failover; never settle under a stale fence.

## Current release limitations

CONT-04-03 has source-level implementation and conformance evidence only (39/39 increment checks, 85/85 Python regressions, and 317/317 cross-increment source checks). Native Rust, live PostgreSQL/MySQL, migration rollback, outbox acknowledgement-loss, process-kill, multi-repumper and multi-worker tests have not been executed in this environment and have not been native-compiled because the Rust toolchain is unavailable. Treat the implementation as a source candidate, not a production-certified capability.
