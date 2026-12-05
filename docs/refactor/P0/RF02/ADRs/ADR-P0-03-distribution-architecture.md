# ADR-P0-03 — Distribution Architecture: Fused Single Package (`kelson`)

- **Status:** ACCEPTED (2026-12-05)
- **Decision owner:** framework architecture
- **Related:** ADR-P0-01, ADR-0031 amendment, spec `docs/superpowers/specs/2026-12-05-unified-distribution-design.md`

## Context

Consumers must install KELSON without a workspace checkout, and without reconstructing
79 internal crates. Three models exist: A (publish the facade + internal crates), B
(build a deterministic standalone package from the workspace), C (private registry of
internal crates).

## Problem statement

A published package whose dependencies are unpublished workspace-only crates cannot be
installed by an external consumer. The privacy of internals and the installability of
the product must both hold.

## Decision

**Option B.** The published artifact is one crate, **`kelson`**, assembled by
`cargo xtask fuse` from the `keel` + `keel-console` closures. The workspace keeps its
multi-crate shape for development and testing; fusion is a packaging step.

- Package name: `kelson`. Lib name: `kelson`. No separate `kelson-framework` publication.
- Determinism: `fuse --check` re-fuses to a temp dir and byte-compares (drift gate).
- External-dependency budget: `EXTERNAL_CAP = 27` enforced on the fused artifact.
- Assets and macros: `include_str!`/`sqlx::migrate!` literals vendored; `$crate` retargeted.

## Alternatives considered

- **A (publish facade + internals):** rejected — requires publishing or private-resolving
  every internal crate; duplicates an existing working machine; leaks internal topology.
- **C (private registry):** rejected — no registry/credential infrastructure; consumers
  still need credentials, which defeats `cargo add`.

## Positive consequences

- One install (`cargo add kelson`), one artifact, one SBOM, one license inventory.
- Internals stay private by construction (not merely `publish = false`).
- Reproducible: `fuse --check` fails on drift.

## Negative consequences

- Fused package is larger; a consumer who wants only ports pays for the closure they
  enable (mitigated by features, not by splitting the artifact).
- Fusing `keel-console` pulls `adapters` into the closure (see ADR-0031 amendment).

## Security implications

Private Rust modules are not a security boundary against in-process malicious code; they
are a distribution and API-hygiene boundary. Runtime authorization remains the job of RLS,
tenancy and `KELSON_BOOT` contracts, unchanged.

## Migration strategy

None for consumers (there is no prior published artifact). Internal: P3 registry, P4
consumer audit, P7 fused `kelson::db`, P8 consumer fixture.

## Verification evidence

- `xtask/src/fuse.rs:1-37, 858-895, 1287-1340` (fusion, capability gate, capability map).
- `xtask/src/dist.rs:1-17` (install manifest from fused metadata).
- **Open:** `fuse --check` is not yet in CI (P6).

## Supersession

None. Would be superseded by a return to Option A or C.
