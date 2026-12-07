# KF06 workflow dispatcher runbook (CONT-04-01)

## Bootstrap

1. Construct `PgWorkflowStorage` or `MySqlWorkflowStorage` with a fixed `WorkflowAccessScope`.
2. Register every immutable workflow manifest before admitting its instances.
3. Register handler bindings for each active `DefinitionReference` and `StepId`; confirm each `HandlerKey` matches the manifest.
4. Construct `WorkflowDispatcher` with the SQL storage as the `DurableWorkflowExecutionLeaseStore`, plus its repository, attempt store, checkpoint store and handler registry.
5. Configure a unique worker ID, `max_in_flight` and a lease TTL accepted by `validate_lease_ttl`.

## Dispatch behavior

- Call `dispatch_instance(scope, instance_id)` only from a trusted, authenticated internal runtime after its durable wake-up delivery path has been qualified.
- On `AtCapacity`, defer the upstream delivery. Do not create a local unbounded task queue.
- On `LeaseHeld`, another worker owns the workflow; defer rather than forcing a lease.
- On `LeaseLost`, do not retry the handler locally. Let the new owner inspect the durable attempt ledger.
- On `WorkflowQuarantined`, stop automatic retries and invoke the approved provider/resource reconciliation procedure.
- On a missing or mismatched handler, do not modify the immutable definition; deploy the exact binding or route the instance to an operator-controlled repair path.

## Shutdown

1. Call `close_for_drain()` before stopping the consumer.
2. Await `wait_for_drain()` under the deployment supervisor's fixed shutdown timeout.
3. If the timeout expires, terminate; do not force-complete any step. Restart recovery treats leftover `Running` attempts as indeterminate.

## Prohibited operations

- Do not wire a process-local `JobQueue` or in-memory lease map into clustered dispatch.
- Do not call remote APIs from an inbox transaction callback.
- Do not blindly replay an attempt in `Running` or `Indeterminate` state.
- Do not report an outcome committed solely because the handler returned; the SQL transaction must commit.
- Do not put free-form handler error text into workflow event payloads.
- Do not claim production acceptance until KF03 job claim handoff, KF04 inbox/re-pump, native Rust, PostgreSQL/MySQL, and chaos qualification pass.
