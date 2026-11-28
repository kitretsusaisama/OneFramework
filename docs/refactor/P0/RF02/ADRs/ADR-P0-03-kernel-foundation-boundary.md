# ADR-P0-03 — Kernel and Foundation Ownership

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

`crates/kernel` is the candidate owner of low-level trusted primitives and canonical error/identity/lifecycle contracts. `platform/keel-core` remains a compatibility/higher-level foundation for types and behavior that do not belong in the minimal kernel. Shared identity/error types must be re-exports or explicit conversions, not lookalike duplicate definitions. Wall-clock deadlines and monotonic deadlines remain distinct types.

## Acceptance

One canonical definition per primitive; explicit migration bridges; no forbidden infrastructure dependencies in kernel; contract tests and compile-fail tests for trust/time boundaries.
