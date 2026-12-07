# API surface — what an application builds against

This page is the short list of types you will actually name. For exhaustive
signatures, read the crate; for the contracts, read
[`platform/keel-contracts`](../../platform/keel-contracts/src/lib.rs).

## The plan (build once, per operation)

```rust,doc-test
// `kelson` is the fused distribution package (`cargo xtask fuse`). A one-
// dependency project writes these paths verbatim; the umbrella facade `keel`
// exposes the same types under `keel::keel_execution` etc.
use kelson::keel_execution::ExecutionPlan;
use kelson::keel_foundation::{ExecutionProfileKind, OperationId, SecurityPlane};

let plan = ExecutionPlan::new(
    OperationId::from_static("notes.create"),
    ExecutionProfileKind::Command,
)
.with_capability("notes.create")   // what the policy must grant
.with_module("notes")              // override the owning module
.with_plane(SecurityPlane::Tenant)
.with_timeout_secs(5);

assert_eq!(plan.authorization.capability.as_deref(), Some("notes.create"));
assert_eq!(plan.authorization.module.as_deref(), Some("notes"));
```

| Method | Effect |
|---|---|
| `with_capability` | The capability the authorization layer checks |
| `with_module` | Overrides the module derived from the operation id |
| `with_plane` | `Tenant` or `Platform` |
| `with_stream` | The delta stream a mutation belongs to |
| `with_timeout_secs` | Per-operation timeout |
| `with_retry` | Per-operation retry policy |
| `with_serialized_key` | Lock-key template for `Serialized` concurrency |

Source: [`platform/keel-engine/src/plan.rs`](../../platform/keel-engine/src/plan.rs).

## The handler

```rust,ignore
// Illustrative signature — the real trait lives in platform/keel-engine.
pub trait OperationHandler: Send + Sync {
    fn plan(&self) -> &ExecutionPlan;
    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>>;
}
```

## The engine

| Method | Use |
|---|---|
| `Engine::new(authz, backend, idempotency)` | Construct |
| `execute_attested(signed, handler, input, key)` | Verify a signed context, then run |
| `execute_verified_context(&verified, handler, input, key)` | Run under a context verified once at ingress |
| `verify_context(signed)` | Verify once; reuse for several operations |

`execute` (raw context) is **deprecated and always fails closed**. Do not use it.

## The context

```rust,ignore
// Illustrative — the builder validates its parts and returns Result.
ExecutionContext::builder(profile_kind, now)
    .plane(plane)
    .principal(PrincipalContext { id, display })
    .tenant(TenantContext { id, slug, plan })
    .with_credential_abilities(abilities)
    .build()?;
```

| Accessor | Returns |
|---|---|
| `tenant_id()` | `Option<TenantId>` — tenant-plane operations must have one |
| `principal()` | The acting principal |
| `plane()` | The security plane |

The context is immutable after `build()`. Downstream code cannot change the
tenant or the principal.

## The authorization port

```rust,ignore
// Illustrative signature — the real trait lives in platform/keel-engine.
pub trait AuthorizationPort: Send + Sync {
    fn authorize(&self, ctx: &ExecutionContext, req: &AuthzRequest<'_>) -> AuthzDecision;
}
```

| Implementation | Resolves against |
|---|---|
| `PolicyAuthz` | The customer tenant's `AccessSnapshot` |
| `PlatformPolicyAuthz` | The system tenant's operator snapshot (no customer grants) |

## The execution unit (mutations only here)

Everything a handler needs to change state goes through the unit:

| Operation | Meaning |
|---|---|
| Write a row | Recorded so the engine commits it in the transaction |
| `queue_outbox` | Recorded so the event commits with the row |

A handler that bypasses the unit defeats the transaction boundary.

## The backends

| Backend | Use |
|---|---|
| `PostgresBackend` | Production PostgreSQL |
| `MySqlBackend` | Production MySQL |
| `InMemoryBackend` | Examples and tests — a real engine, not a mock |

## Module types

| Type | Crate | Meaning |
|---|---|---|
| `ModuleManifest` | `keel-registry` | A parsed `module.toml` |
| `PlatformGraph` | `keel-registry` | The compiled set of modules, routes and operations |
| `ModuleActivation` | `keel-contracts` | The port that answers "is `module.<name>` enabled for this tenant?" |

## Errors

`AppError` is the only error type a handler returns. Use the named constructors
(`validation`, `denied`, `not_found`, `conflict`, `persistence`, `internal`) —
they set the code, category and retryability. See
[Error codes](error-codes.md).
