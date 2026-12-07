# ADR-0031 Amendment — Facade and Engine Boundary, Under Fused Distribution

- **Status:** ACCEPTED (amendment, 2026-12-05)
- **Amends:** ADR-0031 (W18 consumable-surface fence)
- **Decision owner:** framework architecture
- **Related:** ADR-P0-01, ADR-P0-03 (distribution), `xtask/src/surface.rs`, `xtask/src/fuse.rs`

## Context (preserved rationale — not erased)

ADR-0031 established two fences and this amendment keeps both:

1. `framework/keel` (the source umbrella) is **ports, contracts and app-facing types
   only**. Persistence engines (`keel-postgres`, `keel-mysql`), `keel-telemetry` and
   operator internals must not be reachable from it. `xtask surface` reports any such
   edge as `SURFACE-ENGINE-LEAK`.
2. The historic reason: an engine linked into the one-dependency facade costs every
   consumer who never touches a database, and the facade's doc comment must be true of
   its manifest.

## Amendment

Distribution has moved (ADR-P0-03): the **published artifact is the fused package
`kelson`**, produced by `cargo xtask fuse`, not the hand-written `framework/keel`.

- The **source facade** (`framework/keel`) keeps fence (1) verbatim. **No
  facade → adapters edge is added**, so **no `SURFACE-ENGINE-LEAK` exception is
  created.** `xtask surface` is unchanged.
- The **fused package** (`kelson`) may contain engine code, because fusion packages the
  whole application surface into one published crate. Engines are gated by **cargo
  feature** (`postgres`, `mysql`) and by the **D17 capability gate** (`fuse.rs:858`),
  which refuses a package whose `cfg(feature = "x")` names no fused feature.
- The application-facing database API lives on `kelson` (fused), not on `framework/keel`.
  It must not re-export sqlx or adapter types.

## Why the boundary moved

Under Option B the consumer installs `kelson`, and `kelson`'s closure legitimately
includes `keel-console`, which links `adapters` with `features = ["postgres","mysql"]`.
That is what lets one published crate offer an optional database engine. The old fence
was written against a hypothetical "facade publishes internal crates" model (Option A);
fuse never publishes the facade.

## Consequences

- `xtask surface` continues to guard the source umbrella; no new allow-list entry.
- `fuse --check` + `dist-manifest` become the distribution-boundary gates (parallel to,
  not replacing, `surface`).
- A future move back to Option A would require re-opening this amendment.

## Verification

- `xtask/src/fuse.rs:1-37` (fusion contract), `:858` (capability gate).
- `tooling/keel-console/Cargo.toml:33` — `adapters = { features = ["postgres","mysql"] }`
  is what pulls engines into the fused closure.
- Pending (build lane): prove fused `default` carries no engine feature (§4.2 of the spec).
