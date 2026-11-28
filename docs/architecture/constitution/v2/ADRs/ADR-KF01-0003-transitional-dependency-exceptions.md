# ADR-KF01-0003: Transitional Dependency Exception Lifecycle

- **Status:** PROPOSED / NOT RATIFIED
- **Date:** 2026-11-19
- **Decision owners:** UNASSIGNED
- **Scope:** 16 historical `crates/adapters` to platform-package direct dependency edges

## Context

The P02 governance register records 16 adapter-to-platform dependencies as `TRANSITIONAL_ALLOWLIST`. The current `deps-policy.toml` explicitly allows these direct dependencies, so the current manifest scan does not classify them as unreviewed edges. Their historical rationale exists, but the current edge register has no accountable owner or approved exception. A policy allowlist is not itself an architecture approval.

## Decision proposed

Keep the 16 edges visible and operationally unchanged until a migration is designed and tested. Do not remove them mechanically or represent them as approved exceptions. Every exception requires:

- stable exception ID;
- source package and source path;
- target package and exact dependency alias;
- rule/category and root cause;
- accountable owner;
- approving architecture/security authority as required;
- expiry phase and rationale;
- target port/contract and migration plan;
- consumer inventory;
- removal acceptance test and proof reference.

The exception expires at the phase specified in the register unless a new ADR renews it. `expiry_phase` is a planned engineering milestone, not an automatic authorization window. A deadline without a migration owner is not a valid exception.

## Migration principles

1. Define a stable inward-facing port in the appropriate inner layer.
2. Move shared semantic types into the canonical foundation or capability contract only where the type belongs there; do not create a dumping-ground kernel.
3. Keep database, cache, storage and broker implementation details in adapter packages.
4. Use dependency inversion at compile time: inner policy owns the trait, adapter implements it.
5. Preserve transaction, tenant, idempotency, error and delivery semantics through contract tests.
6. Update exact allowlists only after consumers have migrated and parity tests pass.
7. Remove an exception only after the package graph confirms the edge is gone and all supported features still pass.

## Alternatives considered

- **Delete all 16 dependencies immediately:** rejected; could break runtime behavior and public APIs.
- **Accept all allowlisted edges permanently:** rejected; turns a transitional state into permanent architecture debt.
- **Replace each dependency with a generic trait immediately:** rejected; traits without semantic ownership, transaction boundaries and test contracts can increase abstraction without reducing coupling.

## Acceptance criteria

- All 16 rows map one-to-one to the P02 historical edge inventory.
- No exception is `APPROVED` without owner, approver, expiry phase, migration plan and removal proof.
- A synthetic exception missing owner or expiry is rejected by the governance guard.
- Every removed edge has consumer and adapter contract tests passing.
- The exact dependency allowlist and generated graph are updated in the same reviewed change.
- No exception silently renews after its expiry phase.
