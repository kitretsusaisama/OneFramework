# ADR-P0-04 — Cargo Feature Governance

- **Status:** ACCEPTED (2026-12-05)
- **Decision owner:** framework architecture
- **Related:** ADR-P0-03, spec §4.2, D17 capability gate (`fuse.rs:858`)

## Context

The fused package's `[features]` table is its boot contract. A `cfg(feature = "x")` that
names no fused feature compiles nothing — the gated area silently vanishes instead of
refusing to boot without its capability. The D17 gate already refuses such a package.

## Decision

Three feature classes, each documented, each with a test:

- **A Foundation:** `default` (minimal), `std`, `macros`.
- **B Capabilities:** `database`, `postgres`, `mysql`, `redis`, `cache`, `queue`,
  `scheduler`, `http`.
- **C Profiles:** `server`, `worker`, `full` — compose other features only; no hidden
  behaviour.

Invariants (machine-checked, P5):

1. `full` is not in `default`.
2. Engines (`postgres`, `mysql`) are never reachable through `std` or `default`.
3. No wildcard feature forwarding.
4. Every optional dependency is documented and mapped to the feature that activates it.
5. Every feature gates shipped code or is implied by another (existing "vestigial" report).

## Alternatives considered

- Hand-maintained feature list on the fused manifest: rejected — fuse derives features
  from member manifests; a second hand list would drift.
- Enable engines in `default` for convenience: rejected — violates the minimal-default
  product goal and links databases into non-DB apps.

## Positive consequences

Predictable compile footprint; explicit capability activation; the capability gate
catches dead `cfg(feature)` before publish.

## Negative consequences

Adding a capability requires touching a member manifest and the registry (reviewed diff).

## Security implications

Feature activation is a compile-time capability, **not** a runtime authorization grant.
Enabling `postgres` does not authorize a tenant to reach a database (RLS/tenancy govern that).

## Migration strategy

P5 adds `features.toml` and a `fuse --check`-adjacent validation; assert fused `default`
has no engine feature against a real fuse run (build lane).

## Verification evidence

- `xtask/src/fuse.rs:858-911` (capability gate, vestigial-feature report).
- `xtask/src/fuse.rs:632-638, 716-730, 825-827` (how fused `default` is derived).
- Pending: `features.toml` registry check (P5).

## Supersession

None.
