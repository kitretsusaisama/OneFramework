# ADR-KF01-0001: Authoritative Architecture Policy Sources

- **Status:** PROPOSED / NOT RATIFIED
- **Date:** 2026-11-19
- **Decision owners:** UNASSIGNED
- **Scope:** workspace membership, package topology, dependency policy and architecture validation

## Context

EGHIL has overlapping package layers (`crates/*`, `platform/eghil-*`, `framework/eghil`, tooling and conformance packages). Architecture rules exist in the root workspace manifest, `deps-policy.toml`, the Rust `eghil-analyzer`, architecture CSVs and historical audit documents. Duplicating the topology-class matrix in another script would create multiple policy authorities and allow drift.

The KF-01 source scan found 79 declared workspace members, 78 source manifests, 79 policy package entries, 669 dependency entries, 320 internal edges and 349 external edges. The missing `crates/build` package currently blocks Cargo resolution.

## Decision proposed

1. Root `Cargo.toml` is authoritative for workspace membership and explicit exclusions.
2. `deps-policy.toml` remains authoritative for each package's exact direct internal and external dependency allowlist and declared topology class.
3. `automation/eghil-analyzer/src/lib.rs` remains authoritative for the topology-class dependency matrix until a separately approved migration establishes one declarative policy consumed by both Rust and pre-Cargo tools.
4. `platform/eghil-contracts/api-registry.toml` remains the API registry authority for its declared scope.
5. `package-ownership.csv`, `finding-disposition.csv` and `transitional-edge-register.csv` are human-governed decision registers; inferred values are proposals, never approvals.
6. `scripts/kf01_architecture_guard.py` is a pre-Cargo consistency audit. It must not claim to replace `cargo metadata`, `eghil-analyzer`, compilation, tests or runtime proof.
7. Generated JSON and DOT outputs are disposable evidence artifacts, not policy sources.

## Alternatives considered

- **Duplicate the class matrix in Python:** rejected because two executable matrices will drift.
- **Move all policy immediately into TOML:** deferred. The current Rust analyzer must first be inspected for semantic coverage and a conformance test plan must prove parity.
- **Treat historical CSVs as current truth:** rejected; paths and status labels can become stale.

## Consequences

- Changes to dependency rules require updating `deps-policy.toml` and reviewing the Rust analyzer's class-matrix impact.
- Pre-Cargo tooling can detect missing source paths even when Cargo itself cannot resolve the workspace.
- CI must retain both the pre-Cargo report and Rust/Cargo analyzer results.
- A future declarative policy migration requires parity tests against the current Rust analyzer before changing authority.

## Acceptance criteria

- Exactly one topology-class matrix is authoritative.
- A synthetic forbidden class edge is rejected by the Rust analyzer test suite.
- A synthetic direct dependency absent from a package's exact allowlist is rejected by the pre-Cargo guard.
- A missing local package target is reported before invoking Cargo.
- A generated report identifies the source fingerprint and exact policy sources.
- No historical status is promoted to `PASS` without current evidence.

## Risks and controls

Risk: divergence between the Python preflight and Rust analyzer. Control: narrow pre-Cargo scope, explicit non-replacement language, and tests proving shared examples without copying the class matrix.

Risk: treating a generated package domain as accountable ownership. Control: `UNASSIGNED` and `NOT_ASSESSED` remain invalid for approval metrics.
