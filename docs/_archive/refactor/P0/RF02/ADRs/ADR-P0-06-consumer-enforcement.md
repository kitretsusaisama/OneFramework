# ADR-P0-06 — Consumer Dependency Enforcement

- **Status:** ACCEPTED (2026-12-05)
- **Decision owner:** framework architecture
- **Related:** ADR-P0-01, ADR-P0-03, spec §6.1, `xtask/src/classes.rs`, `xtask/src/dist.rs`

## Context

"Applications depend only on the facade" is currently documentation, not a gate.
`your-app/` — the canonical consumer template — depends on `kelson-postgres`,
`kelson-http`, `kelson-observability` directly. A rule that lives only in prose is not a
rule.

## Problem statement

Nothing fails when a consumer reaches into an internal crate. The distribution class of
every package is not recorded anywhere (`packages.toml` indexes WASM modules;
`deps-policy.toml` classifies layers, not distribution).

## Decision

1. Add `distribution.toml`: every workspace member maps to exactly one distribution class
   — `public` (`kelson`), `internal`, `tooling`, `fixtures`.
2. Add `xtask consumer-audit`: parse every `examples/**` and `your-app/**` manifest and
   resolve **package identity** (normal, dev, build, target-specific, workspace-inherited,
   renamed, path, git). Fail if any consumer depends on a package whose class is
   `internal`. Allowed framework dependency: `kelson` (pre-fuse: the `keel` umbrella).
3. Rewrite `your-app` to a single `kelson`-with-features dependency as the positive test.
4. Run `consumer-audit` in CI (P6).

Not a text grep: a manifest parse resolving package identities, or a renamed/path dep
slips through.

## Alternatives considered

- Rely on `publish = false`: rejected — it controls registry eligibility only; a workspace
  consumer can still `use` the crate. (Privacy also needs `pub(crate)`, private modules,
  curated re-exports — tracked separately, P7.)
- Only fix `your-app` and document the rule: rejected — regresses silently.

## Positive consequences

The rule is executable; a violating consumer turns CI red with the offending dependency named.

## Negative consequences

Every new example must be classified; a legitimately internal example (conformance fixture)
must be marked `fixtures` and excluded from the consumer rule by class, not by path allow-list.

## Security implications

None direct. This is API-hygiene, not an in-process security boundary.

## Migration strategy

P3 populate registry → P4 audit + `your-app` rewrite → P6 CI wiring.

## Verification evidence

- `your-app/Cargo.toml:19,35,42,48` — current direct internal deps (to be removed).
- `examples/keel-example-minimal/Cargo.toml` — also direct internal deps (decide: example
  is `fixtures` class or must migrate).
- Pending: `consumer-audit` (P4).

## Supersession

None.
