# ADR — Task supervisor lives in crates/runtime and may use keel-adapter-kit

Status: ACCEPTED (owner decision, 2026-12-06)

## Context
The L14 task supervisor composes RetryPolicy / CircuitBreaker / RetryBudget, which
live in keel-adapter-kit. `deps-policy.toml` allowed `[allow.runtime].platform`
only `["kernel"]`, and `automation/keel-analyzer` enforces that list.

## Decision
Add `keel-adapter-kit` to `[allow.runtime].platform`. The supervisor stays in
System 3 (runtime) because it supervises runtime tasks; it reuses the existing
resilience primitives rather than duplicating them.

## Consequence
One new upward edge runtime -> keel-adapter-kit. keel-adapter-kit (class
`adapter-support`) has no back-edge to runtime, so there is no cycle. The edge is
guarded by `cargo xtask dep-rules`.
