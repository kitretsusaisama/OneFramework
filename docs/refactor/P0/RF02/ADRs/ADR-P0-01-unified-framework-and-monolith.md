# ADR-P0-01 — Unified Framework and Monolithic-by-Default Application

- Status: ACCEPTED (2026-12-05)
- Decision owners: framework architecture (governance sign-off still required — see Verification)
- Ratified by: design `docs/superpowers/specs/2026-12-05-unified-distribution-design.md`
- Distribution mechanism: **Option B**, `cargo xtask fuse` → one published crate `kelson`
  (see ADR-P0-03). Internal crates remain workspace modules; they are not separately
  published, and consumers never depend on them.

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

## Verification (2026-12-05)

- **Distribution fact:** `xtask/src/fuse.rs` already publishes exactly one crate, `kelson`,
  fusing the `keel` + `keel-console` closures including `publish = false` members.
  This discharges the "published facade must not rely on unpublished deps" concern —
  the published artifact *is* the fused crate.
- **Consumer-shape gap (open):** `your-app/{apps,modules}/*/Cargo.toml` still depend on
  `kelson-postgres`, `kelson-http`, `kelson-observability` directly, contrary to this ADR.
  Closing it is P4 (`xtask consumer-audit`) + P7 (`kelson::db`).
- **Acceptance not yet met:** no compiled facade-only consumer exists yet (build lane
  required; tracked as P8). This ADR records the decision, not completion.
