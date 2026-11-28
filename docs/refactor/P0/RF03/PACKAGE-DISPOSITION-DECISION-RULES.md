# RF03 — Package Disposition Decision Rules

## Decision

Do not merge all 79 workspace members into one crate. Preserve the current nine umbrella crates and granular implementation packages until each has a source-backed disposition.

## Mandatory evidence per package

- Cargo package identity, member path, features and direct dependencies.
- Public exports and API registry entries.
- Internal and external consumers (including dev/build/target dependencies).
- Runtime registration and boot path.
- Data/schema/migration ownership.
- Security and trust boundary impact.
- Unit, integration, conformance and failure-injection tests.
- Performance and compile-time impact.
- Migration, compatibility and rollback plan.

## Proposal vocabulary

The accompanying `PACKAGE-DISPOSITION-PROPOSAL.csv` contains candidate dispositions only. `PROPOSAL_ONLY` is not an approval state. The authoritative v2 ownership register remains `UNASSIGNED` / `NOT_ASSESSED` until human approval.

## High-priority review clusters

1. Kernel and `keel-core` foundational overlap.
2. `crates/runtime`, `keel-engine`, `keel-runtime-control` and `keel-runtime-data-plane` authority boundaries.
3. `crates/application`, `keel-composition`, `keel-registry` and `keel-application-host` composition boundaries.
4. `crates/platform-services` versus granular service packages.
5. `crates/adapters` versus top-level adapter packages.
6. `crates/control` versus `keel-runtime-control`.
7. `crates/release` versus `keel-integrity` and `keel-deployment`.

A cluster is not a duplicate finding until behavioral equivalence and consumer mapping are proven.
