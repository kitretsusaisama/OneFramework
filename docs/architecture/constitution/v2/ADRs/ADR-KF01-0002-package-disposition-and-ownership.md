# ADR-KF01-0002: Package Ownership and Disposition Model

- **Status:** PROPOSED / NOT RATIFIED
- **Date:** 2026-11-19
- **Decision owners:** UNASSIGNED
- **Scope:** all declared Cargo workspace members and intentionally excluded package trees

## Context

The repository contains granular capability packages, umbrella crates, a public facade, adapters, control/release packages, tooling, test packages and examples. Package names and topology classes alone do not identify which implementation is canonical, who is accountable, or whether a package is a facade, adapter or migration bridge.

The generated ownership catalogue has 79 rows. Human owner coverage and approved canonicality coverage are both zero. This is an honest state, not a reason to manufacture owners or dispositions.

## Decision proposed

Every declared workspace member has exactly one ownership row with separate fields for:

- source identity: package name, member path, topology class and manifest digest;
- proposed ownership domain (inferred only from topology class);
- accountable owner and owner approval state;
- canonicality and target disposition;
- decision record and evidence reference.

Allowed package dispositions are `CANONICAL`, `FACADE`, `ADAPTER`, `MIGRATION_BRIDGE`, `TEST_FIXTURE`, `EXAMPLE`, `DEPRECATED`, `DELETE_CANDIDATE` and `REVIEW_REQUIRED`.

A package may be classified as a facade while re-exporting a canonical implementation. Re-exporting does not transfer implementation ownership. An adapter implements an approved port and may depend on adapter-support contracts, but domain/application code must not import concrete adapters.

No package is moved, deleted, renamed, merged or marked canonical solely by static similarity or historical recommendations. The decision requires API inventory, consumer graph, test inventory, data/schema implications, migration plan and compatibility evidence.

## Historical findings disposition policy

- `DUP-01` validation: compare semantics and consumers before choosing the single public validation contract; keep a facade only if compatibility requires it.
- `DUP-02` composition: compare the application composer/plan against `eghil-composition` resolver/schema/delta behavior; decide ownership after deterministic serialization and consumer tests.
- `DUP-03` storage: do not deprecate `eghil-storage` until generic storage and streaming semantics are mapped and tested; existing interfaces are not assumed equivalent.
- `DISC-01` ORM: prove model-to-repository-to-transaction-to-request flow with real database and generated-app tests.
- `DISC-02` realtime: add a host integration port and verify authenticated route mounting, tenant channels, backpressure and shutdown without reversing dependency direction.
- `ORPH-01` historical 49-package count: only close after `cargo metadata --locked` from a restored workspace reconciles members, excludes, lockfile and source manifests.
- `LEAK-01` adapter coupling: handle each of 16 edges through the transitional exception process in ADR-KF01-0003.

## Alternatives considered

- **Assign canonicality from package names or folder structure:** rejected.
- **Select the umbrella layer as canonical for every subsystem:** rejected; source shows granular packages with their own implementations and facades.
- **Delete packages with historical duplicate labels:** rejected because semantic equivalence and consumer migration are not proven.

## Consequences

- Initial owner and canonicality coverage remains zero until approved human assignments.
- Every package has an explicit review state, and missing source packages remain in the registry as blockers.
- Consolidation becomes incremental and evidence-led rather than a repository-wide rewrite.

## Acceptance criteria

- Every workspace member has exactly one row matching the source package name, path and topology class.
- Every package has a named accountable owner and approved disposition before KF-01 closure.
- Every proposed canonical implementation is supported by consumer, API, behavior and test evidence.
- Every deprecated or removed package has migration, compatibility and rollback evidence.
- No duplicate capability is removed solely because names or descriptions are similar.
