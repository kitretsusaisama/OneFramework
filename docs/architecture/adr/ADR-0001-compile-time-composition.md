---
doc_id: EGHIL-ARCH-003
title: "ADR-0001: Compile-Time Composition, Not a Runtime Container"
document_type: adr
domain: architecture

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture

classification: internal

created: 2026-12-09
updated: 2026-12-09

source_commit: 7a76d8d

related_adrs:
  - ADR-0051
related_specs: []
related_packages:
  - eghil-composition
related_requirements: []
related_tests: []
related_evidence:
  - docs/engineering/research/competitive-js.md
  - docs/research/README.md
related_releases: []

implementation_status: PROPOSED
review_cycle: on-change
---

# ADR-0001: Compile-Time Composition, Not a Runtime Container

**Status: PROPOSED — requires ratification.**

This record was written because the question was never answered, not because a
new decision was made. The repository has no dependency-injection container and
no document explaining why; this ADR supplies the missing reasoning.

## Context

Every framework this project is measured against has first-class dependency
injection:

| Framework | Mechanism |
|---|---|
| Laravel | Service container, auto-wiring by type hint |
| Symfony | Service container, compiler passes |
| Spring Boot | Application context, `@Autowired` |
| NestJS | Runtime container over `design:paramtypes` metadata |
| AdonisJS | Runtime container (`@adonisjs/fold`) |
| Django | Module-level imports, no container |

EGHIL has **none**. Verified:

- No `eghil-di`, `eghil-inject` or `eghil-container` in `platform/` or `crates/`.
- `platform/eghil-composition` is the "Application Composition Manifest (ACM),
  deterministic resolver, C0-C5 extension precedence, and delta graphs" — an
  **extension resolver**, not a service container.
- Its only public entry points are `resolve_extensions()` and `resolve()`.
  There is no `register`, `provide`, `bind` or `singleton`.

A developer arriving from Laravel, Symfony or Spring therefore finds no
equivalent, and nothing in the tree says why.

## The evidence against a runtime container in Rust

The delivered competitive research (`competitive-js.md`) documents the costs
that TypeScript frameworks pay for runtime DI, from the vendors' own
documentation:

| Cost | NestJS/AdonisJS | Root cause |
|---|---|---|
| Interfaces cannot be tokens | Documented: *"TypeScript types and interfaces are erased during compilation"* | Type erasure |
| Generics cannot be validated | Same erasure | Type erasure |
| Cycles are runtime failures | `forwardRef()` exists to work around them | Graph only exists in memory |
| Missing provider is a boot failure | Not a compile error | Late resolution |
| Resolution must be optimised | AdonisJS shipped "faster container resolution" | Repeated lookup |

**Every one of those costs is a consequence of type erasure.** Rust does not
erase types. A Rust framework that copied a runtime container would:

1. pay runtime resolution cost for a graph the compiler could have checked;
2. convert compile errors into boot errors — a regression in safety;
3. require `Arc<dyn Trait>` throughout, defeating monomorphisation and inlining;
4. add a `TypeId` registry whose failures surface only in production.

That is paying for a workaround of a problem this language does not have.

## Decision

**EGHIL composes applications at compile time through constructor parameters
and explicit wiring.** There is no general-purpose runtime service locator.

Concretely:

- A service is a `struct`; its dependencies are its fields.
- Wiring happens once, in application boot code or in a `Provider`'s `start`.
- Optional and substitutable collaborators are generic parameters or
  trait objects chosen at the composition root — not looked up at runtime.
- `platform/eghil-composition` stays an extension/resolver for declared
  capabilities, which is what it already is.

## Consequences

### What this buys

| Benefit | Why it matters |
|---|---|
| Compile-time verification | A missing dependency is a build error, not a boot error |
| No `Arc<dyn Trait>` tax | Monomorphised, inlinable, faster |
| No reflection, no metadata | Smaller binaries, faster startup |
| Tests construct real objects | No container setup in tests |
| Fewer failure modes in production | The class "container misconfigured at boot" does not exist |

### What this costs — stated honestly

| Cost | Mitigation |
|---|---|
| More wiring code than `#[inject]` | A generated `bootstrap/` file from `eghil new` |
| No ambient container for plugins | Scope a resolver to the extension boundary only |
| Unfamiliar to Laravel/Spring developers | Document the pattern with a worked example; say plainly that its absence is a decision |
| Adding a service means editing the root | Accept; it is the same edit Laravel makes in a provider |

The second row is the real limit, and it is why this ADR permits an exception.

## The permitted exception

A resolver **is** justified where the set of implementations is not known at
compile time:

- WASM extension modules loaded at boot
- third-party plugins discovered from a manifest
- test doubles substituted by name

For those only, a **boundary-scoped** resolver is permitted: it resolves
implementations declared in a reviewed manifest (`packages.toml`,
`application.toml`), returns a trait object, and does not become a general
service locator available to arbitrary code.

## Alternatives rejected

**Runtime container ported from NestJS.** Rejected — imports a workaround for a
problem Rust does not have, and converts compile errors into boot errors.

**`inventory`-style distributed registration (link-time collection).** Rejected
as the default — it makes "what is registered" invisible at the call site and
adds non-deterministic ordering risk. Viable later for plugin discovery, which
is the boundary case.

**No composition story at all.** Rejected — this is what the repository
currently does, and it leaves newcomers with no answer.

## What must happen next

1. **Ratify this ADR.** It is `PROPOSED`; until ratified it is a recommendation.
2. **Write the developer-guide page** showing the pattern: a service struct, its
   wiring at the composition root, and a test that constructs it directly.
3. **Generate `bootstrap/`** from `eghil new` so the wiring is visible rather
   than discovered.
4. **Update `docs/research/README.md` §5** — research section "8.1 Dependency
   injection" is obsolete; this ADR is the answer.

## Honest status

| Claim | Term |
|---|---|
| No DI container exists | `STATIC_PASS` — verified by search |
| TypeScript frameworks pay for runtime DI because of erasure | `UNVERIFIED` here — sourced in `competitive-js.md`, not re-checked |
| Compile-time composition is better for Rust | **`PROPOSED`** — reasoned, not measured |
| A boundary resolver suffices for plugins | **`PROPOSED`** |

No benchmark in this repository compares compile-time versus runtime
composition cost. The reasoning above is architectural, and a measurement would
strengthen it.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-09 | 1.0.0 | Written to close an unexplained gap; status PROPOSED pending ratification |
