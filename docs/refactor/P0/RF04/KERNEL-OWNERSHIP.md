# RF04 — Kernel Ownership and Foundation Boundary

## Proposed authority

`crates/kernel` is the candidate canonical owner of the smallest trusted foundation: stable identity primitives, lifecycle state/transition primitives, canonical `AppError`/`PublicError`, deadlines, cancellation, clock abstractions, content digests, bounded resource types and domain primitives.

Its manifest is intentionally small and currently has no direct dependency on Tokio, Axum, SQLx, Redis, Wasmtime, cloud SDKs or HTTP clients. Preserve this property.

## `platform/keel-core` disposition

Do not delete `platform/keel-core`. It is a compatibility and higher-level foundation package with additional date/time, locale, money, secrets, profile, translation and view-context functionality. It already re-exports several kernel identity and error classification types and has tests proving selected type identity/conversion.

It also retains legacy `Clock`/`Deadline` semantics. KF02 explicitly warns that wall-clock `keel-core` deadline semantics must not be aliased to monotonic kernel deadlines. Keep the distinction until callers are inventoried and migrated.

## Canonical ownership rules

- New shared identity newtypes belong in `kernel` only when they are low-level and policy-neutral.
- High-level locale, currency, date formatting and application presentation types do not automatically belong in kernel.
- `PublicError` is the external projection; internal diagnostics must not cross untrusted boundaries.
- Trusted execution context is not deserializable as approved state without verification.
- Clock interfaces must distinguish wall-clock timestamps from monotonic elapsed-time deadlines.
- No database, HTTP, async runtime or provider implementation enters kernel.

## RF04 test cases

| ID | Scenario | Expected result |
|---|---|---|
| KRN-001 | Kernel manifest dependency audit | No forbidden infrastructure/runtime dependency |
| KRN-002 | Same `TenantId` through `keel-core` and kernel | Same Rust type identity, not lookalike duplicate |
| KRN-003 | Legacy error converted to kernel `AppError` | Public classification preserved; private diagnostics not exposed |
| KRN-004 | Serialize kernel `AppError` | Only `PublicError` projection emitted |
| KRN-005 | Deserialize hostile error payload | Attacker-controlled public wording not trusted |
| KRN-006 | Wall-clock deadline passed into monotonic API | Compile-time/type boundary prevents accidental alias |
| KRN-007 | Active execution context deserialized from wire | Rejected or downgraded to untrusted input pending verification |
| KRN-008 | Kernel unsafe-code inventory | No unapproved unsafe block or crate exception |
| KRN-009 | Add a duplicate identity type outside kernel | Architecture guard fails |
| KRN-010 | Add SQLx/Tokio/Axum to kernel manifest | Architecture test fails |

## Acceptance

Kernel ownership is approved only after source and API inventories prove one authoritative definition for each canonical primitive, every compatibility bridge has an expiry/migration owner, and Rust compilation plus contract tests pass.
