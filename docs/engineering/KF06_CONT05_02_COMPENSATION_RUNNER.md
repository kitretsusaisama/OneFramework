# KF06 CONT-05-02 — Version-pinned compensation runner and resource fencing

## Scope

CONT-05-02 adds the executable compensation layer above the durable compensation ledger implemented by CONT-05-01. It does not replace the PostgreSQL/MySQL `CompensationStore`, introduce a second queue, or automatically replay uncertain external side effects.

## Execution protocol

1. Read the workflow instance in its exact platform/tenant scope and require `Compensating` state.
2. Load the immutable definition by exact `(scope, workflow_id, version, digest)` and recompute its digest.
3. Read one record from the database's reverse-ordinal `list_pending` query.
4. Resolve the handler from an immutable process registry keyed by definition reference, source step ID, compensation step ID and expected `compensation_handler_key`.
5. Acquire the durable database-authoritative workflow execution lease.
6. Re-read instance and pending record under the lease.
7. Persist `Intent/RetryableFailure -> Running`, increment attempt count and append the start event atomically.
8. Start lease heartbeat and invoke the handler under its immutable step deadline.
9. Commit outcome, append-only event and optional KF04 wake-up atomically under the exact current lease/fence.
10. Release the lease. A release error after a successful outcome commit is logged; database expiry is the fallback.

Only one compensation is run per invocation. The database enforces reverse-ordinal dependencies and provides bounded ordering; runner concurrency is bounded across instances by a semaphore.

## Handler identity and external idempotency

`WorkflowCompensationContext::provider_idempotency_key()` returns the stable `EffectId`. A provider adapter must send this exact key on all retries for the same compensation effect. The request digest remains bound to the stored compensation intent; reusing an effect ID with a changed normalized request is an idempotency conflict.

A handler may return:

- `Succeeded`: provider accepted the compensation.
- `RetryableFailure`: handler has proof that the provider did not accept it; retry follows the source step's immutable `RetryPolicy`.
- `PermanentFailure`: handler has proof of non-acceptance but retry is inappropriate/exhausted.
- `Indeterminate`: acceptance is unknown. This is never automatically replayed.

Timeouts, handler panic and task cancellation are classified as `Indeterminate`. If the workflow lease is lost, the handler task is aborted and the durable `Running` record is left for reconciliation rather than attempting a stale commit.

## Fencing model — do not conflate token scopes

The workflow execution lease generation is scoped to one workflow instance. It fences workflow ledger transitions, but it is not globally comparable across different workflows that may mutate the same business resource.

For every protected database mutation, the resource adapter must:

1. Begin a short transaction.
2. Call `PgWorkflowStorage::verify_compensation_workflow_fence_in_transaction` or `MySqlWorkflowStorage::verify_compensation_workflow_fence_in_transaction` first. This locks the current workflow lease row in shared mode until commit and rejects stale/expired workflow owners.
3. For a resource shared across workflow instances, acquire a KF05 resource-specific token from `PgFencingAuthority` / `MySqlFencingAuthority` using a stable resource lock ID.
4. Call that adapter's `check_and_advance_resource_fence` inside the same transaction as the business mutation.
5. Perform the protected update and commit.

Required lock order: workflow execution lease -> KF05 resource authority/fence -> domain rows. Do not use the per-instance workflow generation as a shared-resource fence. Do not check the fence in a separate transaction from the mutation.

The runner provides stable effect identity and current workflow lease context. It cannot infer the business resource key or mutate every application-specific repository itself; application resource handlers must wire the above check into each protected adapter. This source increment supplies the transaction-bound workflow lease helpers and KF05 usage contract, not automatic instrumentation of every business repository.

## Host composition

`WorkflowCompensationRunner` and the immutable registry are exported from `platform-services`. The existing `eghil-host-worker` composition must register exact compensation bindings and mount the runner behind the workflow queue/job lifecycle before production readiness. This increment does not claim the host is already composing a compensation runner.

## Runtime and release limitations

The source archive's workspace references a missing `crates/build/Cargo.toml`; no Cargo/Rust compiler or live PostgreSQL/MySQL endpoints are available in this execution environment. Therefore this document and the source guard are not Rust compilation, live SQL, concurrency, crash-recovery or production acceptance evidence.
