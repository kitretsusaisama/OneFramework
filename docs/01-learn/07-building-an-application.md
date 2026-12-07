# 7. Building an application

This chapter is the practical walkthrough: from `kelson new` to a working
operation that is authorized, transactional, auditable and emits an event.

## 1. Create the project

```bash
kelson new my-app
cd my-app
kelson doctor
```

`kelson new` materialises templates embedded in `tooling/keel-templates`; no
Kelson checkout is required.

## 2. Define the module contract

Create or edit `module.toml`:

```toml
[module]
name        = "notes"
api         = 1
version     = "0.1.0"
maturity    = "L0"
plane       = "tenant"
description = "Notes: create, list"

[capabilities]
create = { profile = "COMMAND", inputs = ["title", "body"] }
list   = { profile = "READ",    inputs = ["page"] }

[dependencies]
contracts = []

[[routes]]
method     = "POST"
path       = "/api/v1/notes"
operation  = "create"
capability = "create"
name       = "create"

[[routes]]
method     = "GET"
path       = "/api/v1/notes"
operation  = "list"
capability = "list"
name     = "list"
```

Compile and inspect the graph before writing a handler — a manifest error caught
here is a boot error, not a 500 under load:

```bash
kelson check
kelson route:list
```

## 3. Write the handler

A handler is two things: a plan, and business logic.

```rust,ignore
use keel_execution::{BoxFuture, ExecutionPlan, ExecutionUnit, OperationHandler};
use keel_foundation::{AppError, ExecutionProfileKind, OperationId};
use keel_context::ExecutionContext;

pub struct CreateNoteHandler {
    plan: ExecutionPlan,
    store: Arc<NoteStore>,
}

impl CreateNoteHandler {
    pub fn new(store: Arc<NoteStore>) -> Self {
        Self {
            // The plan is built once, at registration.
            plan: ExecutionPlan::new(
                OperationId::from_static("notes.create"),
                ExecutionProfileKind::Command,
            )
            .with_capability("notes.create"),   // the capability the policy must grant
            store,
        }
    }
}

impl OperationHandler for CreateNoteHandler {
    fn plan(&self) -> &ExecutionPlan { &self.plan }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        let store = self.store.clone();
        Box::pin(async move {
            let title = input["title"].as_str()
                .ok_or_else(|| AppError::validation("title is required"))?;
            // Tenant comes from the verified context, never from the payload.
            let tenant = ctx.tenant_id()
                .ok_or_else(|| AppError::denied("tenant scope required"))?;
            // Mutations go through the unit so they join the transaction.
            let note = store.create(unit, tenant, title).await?;
            Ok(serde_json::json!({ "id": note.id, "title": note.title }))
        })
    }
}
```

Three rules are visible in this shape:

1. **The plan is constructed once**, not per request.
2. **The handler mutates through `unit`**, so the engine can commit atomically.
3. **It returns the result**; it does not send a response, write an event, or
   audit — the engine does those from the plan.

## 4. Register it

Registration makes the handler reachable under its operation id:

```rust,ignore
bus.register(Arc::new(CreateNoteHandler::new(store.clone())));
```

The edge maps `POST /api/v1/notes` → `notes.create` → this handler, because
that is what the manifest declares.

## 5. Serve it

```bash
cargo run
```

Or, for a full local stack:

```bash
just dev
```

## 6. What you get without writing it

| Behaviour | Because the plan says |
|---|---|
| Only `notes.create` holders may call it | `with_capability("notes.create")` |
| Runs in a transaction | Profile `Command` |
| Concurrent edits are caught | Optimistic concurrency from the profile |
| Duplicate submissions return the first receipt | Idempotency from the profile |
| An event is emitted atomically | The unit's outbox, committed with the write |
| `module.notes` must be activated for the tenant | The operation id's prefix |
| The call is audited | Audit from the profile |
| A slow handler is cut off | `timeout_secs` from the profile |

None of that is in your handler. That is the point.

## 7. Test it

Use the real engine over the in-memory backend — not a mock:

```rust,ignore
let backend = Arc::new(InMemoryBackend::new());
let engine = Arc::new(Engine::new(authz, backend.clone(), Arc::new(InMemoryIdempotency::new())));
// dispatch through the verified-context path and assert on the outcome and the unit's records
```

For the fuller harness — factories, deterministic clocks, fault injection —
use `tooling/keel-testkit`.

## 8. Add the next entry point for free

Because the operation is a plan, these all work without touching the handler:

| Surface | How |
|---|---|
| CLI | `kelson run` / the console maps operations to commands |
| Jobs | Enqueue the operation; the worker executes the same plan |
| Workflows | A workflow step references the operation |
| Agents & MCP | Tool manifests are generated from `Command`/`Query` contracts |

That is the payoff of declaring requirements instead of coding them per edge.

## Checklist before shipping

- [ ] `module.toml` compiles (`kelson check`).
- [ ] Capability names follow `{module}.{operation}`; no undeclared route
      capability.
- [ ] Handlers mutate **only** through the execution unit.
- [ ] No handler opens its own database connection.
- [ ] Tenant-plane operations assume a tenant exists; they do not invent one.
- [ ] `just check` passes (workspace check, gates, dep-rules, cache-size).

Next: [`02-reference/`](../02-reference/README.md) for exact signatures.
