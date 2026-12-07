# 2. The execution engine

The engine is the single path every operation takes. This chapter follows one
call through it.

Source: [`platform/keel-engine/src/engine.rs`](../../platform/keel-engine/src/engine.rs).

## The shape of a call

```rust
let outcome = engine
    .execute_verified_context(&verified, handler.as_ref(), input, idempotency_key)
    .await?;
```

Three things go in:

| Input | Type | Meaning |
|---|---|---|
| `verified` | `VerifiedExecutionContext` | A context whose origin seal proves it came from trusted ingress |
| `handler` | `&dyn OperationHandler` | Business logic, and **its own plan** |
| `input` | `serde_json::Value` | The operation's payload |

## What the engine does, in order

The order is not an implementation detail — each step **fails closed before the
next runs**.

```
1. Provenance       the context carries a private origin seal and an
                    uncloneable expiry. An absent seal is a denial.
                    (engine.rs: ensure_verified_host)

2. Trace            request/trace ids ride along; nothing is executed
                    before they exist.

3. Authorization    if the plan has a capability, ask the AuthorizationPort.
                    A non-ALLOW decision is a denial — there is no
                    "warn and continue".

4. Concurrency      resolve the strategy from the plan:
                    - Optimistic  → CAS at the data layer
                    - Pessimistic → row locks at the data layer
                    - Serialized  → acquire a central sequence before the unit

5. Transaction      if plan.transaction.required, open one. The handler's
                    writes and its outbox rows commit together or not at all.

6. Idempotency      if plan.idempotency.required, look the key up. A replay
                    returns the stored receipt, never the handler again.

7. Handler          your code runs, with the execution unit as its only
                    mutation channel.

8. Delta + outbox   the unit's recorded mutations become delta stones and
                    outbox events, inside the same transaction.

9. Commit           one commit. If it fails, everything above is discarded.

10. Audit           if plan.audit.required, the record is emitted.
```

## The two entry points that matter

The engine deliberately refuses the old raw-context path:

```rust
#[deprecated(note = "raw context execution is disabled; use execute_attested")]
pub async fn execute(..) -> Result<OperationOutcome, AppError> {
    Err(AppError::denied(
        "raw execution-context entry is disabled; submit a signed host context",
    ))
}
```

Source: [`engine.rs:248`](../../platform/keel-engine/src/engine.rs).

Use one of:

| Method | When |
|---|---|
| `execute_attested(signed, handler, input, key)` | You have a signed host context; the engine verifies it |
| `execute_verified_context(&verified, handler, input, key)` | You verified the context once at ingress and will run several operations under it |

Verification is not free, so high-throughput edges call
`CommandBus::verify_context` once and then `dispatch_verified` per operation.

## The handler contract

A handler supplies a plan and performs business logic:

```rust
impl OperationHandler for BookHandler {
    fn plan(&self) -> &ExecutionPlan { &self.plan }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        // read input, mutate through the unit, return the result
    }
}
```

The `ExecutionUnit` is the **only** legal way to mutate. It records writes and
outbox events so the engine can commit them atomically. A handler that opens its
own database connection defeats the transaction boundary — and the engine has no
way to include its writes.

## The transaction ↔ outbox guarantee

This is the property that makes events trustworthy: **a domain mutation and its
event commit together or not at all**.

```rust
// inside the domain transaction, not after it
tx.enqueue_platform_outbox(event).await?;
```

Source: [`crates/adapters/src/database/postgres/tx.rs`](../../crates/adapters/src/database/postgres/tx.rs);
the MySQL backend mirrors it. A handler that writes a row and enqueues an event,
then returns `Err`, leaves **neither** visible: the savepoint and transaction
rollback both did their job. This is proven by an integration test in
`crates/adapters/tests/kf04_engine_atomicity_tests.rs`.

There is no separate coordinator. An earlier in-process "transactional outbox
coordinator" was deleted precisely because the real atomic path already existed
in both backends — a second one would have been the duplication the architecture
forbids.

## Failure boundaries

| Failure | Result |
|---|---|
| No verified context | `AUTH_DENIED` — handler never runs |
| Authorization denies | `AUTH_DENIED` — handler never runs |
| Idempotency replay | stored receipt returned; **no** handler execution |
| Handler returns `Err` | transaction rolled back; no rows, no events |
| Commit fails | transaction discarded; caller sees the error |
| Timeout (`plan.timeout_secs`) | aborted; transaction rolled back |
| Backend unavailable | surfaced as a persistence error, not a silent success |

Every one of these is fail-closed. There is no path where an error is swallowed
and a handler's partial effects survive.

## Where the plan comes from

`PlanCompiler::compile(&intent)` resolves a `PlanIntent` into an
`ExecutionPlan`. Two details are worth knowing because they are easy to get
wrong:

1. **Handlers usually build the plan directly** with
   `ExecutionPlan::new(OperationId, profile).with_capability(..)`. When they do,
   anything not set by the builder comes from the profile defaults.
2. **The owning module of an operation is the operation id's prefix**
   (`appointments.book` → `appointments`). This is what per-tenant module
   activation keys on, and `ExecutionPlan::with_module` lets a host override it.

Next: [Chapter 3 — Security model](03-security-model.md).
