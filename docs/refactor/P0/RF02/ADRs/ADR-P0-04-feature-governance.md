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

## Open finding (2026-12-06) — level 2 "engines not in default" is NOT yet met

The fused `kelson` `[features] default` currently reads:

```
default = ["adapters-mysql", "adapters-postgres", "caching-tenant-ports",
           "runtime-http", "storage-tenant-ports"]
```

Two invariants above are therefore violated in the artifact:

1. **Engines are in `default`** (level 2). Cause: `tooling/keel-console` declares
   `adapters = { features = ["postgres","mysql"] }`, and fuse promotes an
   internal-dep feature request into the fused `default` (`fuse.rs:632-638`).
2. **`sqlx` is non-optional** in the fused manifest (`sqlx = {…}` with no
   `optional = true`), so the database stack links regardless of feature; the
   `adapters-*` features gate dialect *code* (13 modules), not whether the engine
   ships.

These are properties of the current fusion of the console+adapters, not defects
introduced by the distribution work. Meeting level 2 requires a deliberate change:
either ship the CLI separately (drop `keel-console` from the fuse closure roots,
so its engines stop seeding `default`), or make `sqlx` optional and gate the
adapters modules behind it. Recorded here because ADR-P0-04 claimed the invariant
before it was verified; it is not satisfied today. Do not silently flip `default`.

### Measured verdict (2026-12-06, `scripts/feature_matrix.py`, `-j 1`, no debuginfo)

- `default` (both engines) → **compiles** (EXIT 0).
- `--no-default-features`, `adapters-postgres` alone, `adapters-mysql` alone →
  **128 errors each**, all in `keel_console`, e.g.
  `error[E0432]: unresolved import crate::adapters::database::mysql` /
  `::postgres::PgOutboxStore` — the CLI names both engine modules unconditionally
  while `adapters/src/database/mod.rs` gates them
  (`#[cfg(feature = "adapters-mysql")] pub mod mysql;`).

**Conclusion: the fused `kelson` WAS all-or-nothing on engines.** It could not build
without BOTH `adapters-postgres` and `adapters-mysql`, because the console CLI was
in the closure and depended on both.

### Resolution (2026-12-06) — level 2 met

The console CLI was moved behind a `keel_console` feature that carries both
engines; it and `kelson::db` are gated, `default` no longer names any engine, and
the bin declares `required-features = ["keel_console"]`. A member's *required*
internal feature requests (keel-tenancy -> caching/storage `tenant-ports`, which
its source needs) are now unioned into every feature and `default`, so they
survive `--no-default-features`. Verified engine-free build:

```
--no-default-features --features caching-tenant-ports,storage-tenant-ports,runtime-http
  -> Finished (0 engines, 0 console, full tenancy)
```

`default` (the shipped CLI, with both engines) is unchanged and re-verified:
`cargo check` on the fused package → **Finished, EXIT 0** (9m19s, cold). The
fused `default` is now `["caching-tenant-ports", "runtime-http",
"storage-tenant-ports"]` — **no engine feature**. Note a literally empty feature
set (`--no-default-features` alone) still fails because tenancy requires the port
features; that pathological config is documented as known-unsupported, and the
`engine-free` config above is the supported no-engine build.

## Supersession

None.
