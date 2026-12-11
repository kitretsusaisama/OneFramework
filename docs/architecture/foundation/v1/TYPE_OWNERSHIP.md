# KF-02 — Foundation type ownership and migration boundaries

**State:** implementation-in-progress; not ratified.  
**Scope:** kernel primitive identity, error projection, runtime invocation context, clocks and deadlines.

## Current canonical authorities

| Contract | Canonical source | Compatibility status | Evidence / limitation |
|---|---|---|---|
| `TenantId`, `PrincipalId`, `ActorId`, `ExecutionId`, `CorrelationId` | `crates/kernel/src/identity` | `platform/eghil-core::id` re-exports the exact kernel types | Source-level alias verified; Cargo compilation unavailable because KF-00 is blocked |
| `OperationId` | `crates/kernel/src/identity/operation_id.rs` | `platform/eghil-core::id` re-exports kernel type | Original parser/module/display surface retained; literal constructor now validates |
| `ErrorCategory`, `Severity`, `Retryability` | `crates/kernel/src/error/classification.rs` | `platform/eghil-core::error` re-exports exact kernel enums | Variant sets now have one source |
| Kernel `AppError` public projection | `crates/kernel/src/error/context.rs::PublicError` | Legacy `eghil-core::AppError` is explicitly named `LegacyAppError` internally and exported through compatibility alias | The two payload structs are not yet the same type; conversion adapters exist; full migration remains open |
| Active host `ExecutionContext` and `ExecutionContextSnapshotV1` | `platform/eghil-context` | WASM host emits SnapshotV1; SDK downgrades it to private `GuestSnapshot` origin; engine and memory/PG/MySQL execution backends reject guest origin | Active context is non-Serde and sealed against struct literals, but public builder/fields remain and no verifiable host attestation exists; trust gate blocked |
| Runtime-local invocation metadata | `crates/runtime/src/engine/execution_context.rs::RuntimeInvocationContext` | Deprecated `ExecutionContext` type alias | No longer a second struct named `ExecutionContext`; serialization removed |
| Monotonic `Deadline` | `crates/kernel/src/deadline.rs` | Legacy `eghil-core::Deadline` remains wall-clock/serializable | Semantics differ; these are not safely aliasable |
| `Clock` | Kernel `Clock` for wall+monotonic control; legacy `eghil-core::Clock` remains in active consumers | Migration outstanding | Avoid silently treating wall-clock deadlines as monotonic budgets |

## Rules

1. New shared identity primitives belong in `kernel`; platform facades re-export instead of redefining them.
2. `OperationId::from_static` is source-controlled but validated; malformed literals fail immediately.
3. Kernel error serialization is a public projection only. Diagnostic `message` and `details` never serialize from `kernel::AppError`.
4. A public error message must be explicitly approved with `with_public_message`; otherwise the category-specific safe default is used.
5. HTTP transport must serialize `PublicError`, not the internal error object.
6. Time-of-day values and monotonic duration/deadline values are different semantic domains and must not be unified by a type alias.
7. Serialized execution context is data, not proof of authority. SnapshotV1 only creates a guest-origin context; host-issued attestation is required before a guest or worker may rely on principal/tenant/capability fields as authoritative.
8. The `LegacyAppError` bridge is temporary. No new public API may add a dependency on its legacy `internal`/`meta` payload fields.

## Exit evidence still required

- Restore/resolve the missing `crates/build` package and execute Cargo metadata/build/tests.
- Complete legacy AppError migration or prove a reviewed compatibility boundary with a versioned adapter.
- Authenticate the host context at every guest dispatch path and prove forged/tampered context rejection.
- Red-team all logging, HTTP, worker, CLI, WASM and SQL error surfaces using nested secret canaries.
- Deterministic cross-platform property tests for clock, cancellation, budgets and canonical digest vectors.
