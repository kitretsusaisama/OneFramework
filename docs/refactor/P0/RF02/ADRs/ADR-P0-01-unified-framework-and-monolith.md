# ADR-P0-01 — Unified Framework and Monolithic-by-Default Application

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Context

The repository already has a public `keel` facade and nine umbrella packages. A blind merge of all workspace packages would erase useful compilation, security, testing and adapter boundaries without proving semantic equivalence.

## Proposed decision

Ship one KELSON framework product and one supported application-facing dependency (`keel`). Applications compose as one logical monolith by default. Internal capability crates remain private implementation units. Distributed workers/fleet execution are optional deployment modes, not the default architecture.

## Consequences

- Generated applications depend on the facade, not internal packages.
- Internal packages remain governed by explicit ownership and dependency policy.
- The facade must not duplicate implementations.
- Package count is not a success metric; authority count, dependency direction and operational simplicity are.

## Rejected alternatives

- Merge all crates into one Cargo package immediately: rejected due to unresolved ownership, 22 dependency-policy blockers, and no behavior-preservation evidence.
- Keep every crate as a public SDK: rejected because it leaks internal topology to application developers.

## Acceptance

A clean generated consumer compiles with the facade alone; feature matrix is documented; package ownership and API stability are governed; monolithic startup/shutdown and module dispatch pass integration tests.
