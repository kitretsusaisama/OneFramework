# 5. Data and transactions

The engine never talks to a database. It talks to **ports**, and an adapter
implements each port for a specific backend. This is what lets the same
operation run against PostgreSQL, MySQL, or an in-memory backend in tests.

## The port/adapter split

```
        your handler
             │ (mutations only through the unit)
             ▼
    ExecutionUnit  ──────────────┐
             │                   │ records writes + outbox
             ▼                   │
    ExecutionBackend (port) ◄────┘
             │
     ┌───────┴────────┐
     ▼                ▼
PostgresBackend   MySqlBackend     InMemoryBackend (tests)
```

| Port | Responsibility |
|---|---|
| `ExecutionBackend` | Run a unit in a transaction; commit or roll back |
| `ExecutionUnit` | The mutation channel: writes, outbox, delta |
| `IdempotencyPort` | Store/lookup receipts |
| `AuthorizationPort` | Decide authority |

Sources: `platform/keel-engine` (ports), `crates/adapters` (backends).

`InMemoryBackend` is a first-class implementation, not a stub — examples and
tests run the real engine over it. That is why an example can demonstrate
policy, delta, outbox and idempotency without a database.

## Getting a transaction

The engine opens the transaction; the handler never does:

```rust
// the plan says whether this operation needs one
if plan.transaction.required {
    backend.run(tenant, |unit| async {
        // handler writes through `unit`
        Ok(outcome)
    }).await
}
```

The backend's `run` is where isolation, savepoints and rollback live. A handler
returns `Err` and the backend rolls back; it returns `Ok` and the backend
commits.

## The atomic outbox

The critical guarantee: **an event is never published for a mutation that rolled
back, and a mutation is never committed without its event.**

```rust
// crates/adapters/src/database/postgres/tx.rs (illustrative shape)
tx.enqueue_platform_outbox(event).await?;
```

The enqueue happens **inside** the domain transaction. The sequence is:

```
BEGIN
  INSERT order …
  INSERT platform_outbox …
COMMIT        ← both visible, or neither
```

A handler that writes a row, enqueues an event, then errors leaves **no trace**:
the savepoint/tx rollback removes both. A later outbox pump reads committed rows
only.

### Why there is no separate coordinator

There used to be an in-process `TransactionalOutboxCoordinator` in the
application crate. It was deleted, not refactored, because the real atomic path
already existed in both SQL backends. Maintaining a second mechanism would have
meant two answers to "when is an event durable?" — the exact duplication the
architecture forbids. If you find yourself needing a coordinator, check first
whether you are outside a backend transaction; that is usually the real bug.

## Delta vs outbox

They are related but distinct:

| | Delta | Outbox |
|---|---|---|
| Purpose | State change for incremental sync | Event for consumers |
| Audience | Subscribers of the resource's stream | Event handlers |
| Ordering | Per-resource version | Per-stream append order |
| Required by | Profiles that declare `delta` | Operations that emit events |

Both are recorded on the same unit and committed with the mutation.

## Concurrency strategies

The plan selects one; the data layer implements it:

| Strategy | Mechanism | Use |
|---|---|---|
| Optimistic | CAS on a version column | Default for commands |
| Pessimistic | `SELECT … FOR UPDATE` | Contended rows |
| Serialized | A central sequence acquired before the unit | Strict global order |

A serialized strategy **requires** a transaction — the compiler rejects a plan
that asks for one without the other.

## Idempotency

When the plan requires it, a key is looked up before the handler runs:

- First call: handler runs; the receipt is stored.
- Replay: the stored receipt is returned; the handler does **not** run.

`OperationOutcome.receipt.replayed` tells the caller which happened. This is
what makes at-least-once delivery safe: the redelivered message produces the
same result, not a second mutation.

## Migrations

Two migration systems, deliberately separate:

| System | Scope | Ledger |
|---|---|---|
| Platform migrations | The platform's own schema | Global |
| Tenant migrations | One tenant's data-plane schema | Per tenant, keyed `(module, version)` |

Tenant migrations are covered in
[chapter 4](04-multi-tenancy.md#per-tenant-schema-and-migrations); the key
points are the closed file set, the checksum, the forbidden-operation scan and
the per-module contiguous prefix.

## Where to change storage behaviour

| Want | Do |
|---|---|
| Support a new database | Implement `ExecutionBackend` in `crates/adapters` |
| Change a query's plan | Change the adapter, not the handler |
| Add an index | A migration, with the pair for both backends |
| Add a cache | A cache port (`platform/keel-cache`), not ad-hoc memoisation |

Next: [Chapter 6 — Modules](06-modules.md).
