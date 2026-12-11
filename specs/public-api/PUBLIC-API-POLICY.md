---
doc_id: EGHIL-DX-010
title: Public API Policy
document_type: governance
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - external-developer

classification: public

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196fa90b1cafc3ebcefda0243a5e8a0472ec

related_adrs:
  - ADR-0031
  - ADR-0052
related_specs: []
related_packages:
  - eghil
  - eghil-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/API-STABILITY.md
  - platform/eghil-contracts/api-registry.toml
  - deps-policy.toml
  - conformance/acceptance-matrix.csv
  - framework/eghil/src/lib.rs
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Public API Policy

What is public in this repository, who may name it, and which command refuses a
change that breaks the promise.

**This page does not report that its own gates passed.** It states the rules and
quotes the measured status of each enforcing command as observed on
2026-12-10 at commit `4f97196`. Where a gate was not run, the row says so.

This document is a *pointer*. The policy it describes already exists in
`docs/API-STABILITY.md` and `platform/eghil-contracts/api-registry.toml`; this
page does not restate them as new policy, because two copies of one rule is how
they drift apart.

## 1. What "public API" means

The public surface is **two things, and only two**:

| Door | File | What it is |
|---|---|---|
| The facade | `framework/eghil/src/lib.rs` | the `pub use` set. Re-exports only; no logic, no dependencies of its own. |
| The registry | `platform/eghil-contracts/api-registry.toml` | every public item's stable API-ID, tier, `introduced` version and `surface`. |

An item that is `pub` inside a re-exported crate but is **not reachable at the
facade root** is not public API. That is the purpose of the facade: an
application names `eghil::ExecutionContext`, and the crate that defines it stays
free to move. `docs/API-STABILITY.md:19-22` states this rule; this page cites it
rather than paraphrasing it further.

The registry's `surface` field decides which door an entry belongs to
(`docs/API-STABILITY.md:24-29`):

| `surface` | Meaning |
|---|---|
| `facade` | a module the `eghil` umbrella documents |
| `workspace` | an API a workspace member may name directly |

### 1.1 The two doors, concretely

An **application** (out of tree) takes exactly one dependency and writes
`eghil_framework::` or aliases the package. A **workspace member** (in repo) may
name any of the 79 members directly but is held to the `platform/` port set in
`deps-policy.toml`. Neither door is "everything in the repository".

## 2. The crate-name mismatch — measured, and it matters

`framework/eghil/Cargo.toml:2` declares `name = "eghil"` and
`framework/eghil/Cargo.toml:24` declares `[lib] name = "eghil_framework"`.

The consequence is measured and awkward: the crate's *package* name and its
*lib* name differ, so the spelling an out-of-tree consumer writes depends on how
they declared the dependency.

| Where the consumer is | Dependency declaration | Root they must write |
|---|---|---|
| A workspace member, or any consumer using the plain path | `eghil = { path = "framework/eghil" }` | `eghil_framework::` |
| A consumer that aliases the package | `eghil_framework = { package = "eghil", path = "..." }` | `eghil_framework::` |
| A consumer naming the package `eghil` out of tree | `eghil = "0.1.0"` | `eghil::` |

**Measured:** a crate that writes `use eghil::prelude::*;` against an unaliased
path dependency fails to compile. This is why
`docs/APP-AUTHORING.md:13-34` ("How the crate name resolves") exists, and why
the external-consumer fixture under `qualification/` aliases the package as
`eghil_framework = { package = "eghil", path = "..." }`.

**Status of the fix:** the mismatch is *real and currently unfixed*. Changing
`[lib] name` would break every in-repo consumer and the registry's
`eghil::<module>` api paths, so it is not a safe rename. This page records the
truth rather than the intended design.

## 3. Classification table

Every item in the repository falls into exactly one class. The class determines
who may name it and what a change costs.

| Class | Example | Who may name it | Gate that decides |
|---|---|---|---|
| **Facade public** | `eghil::prelude::*`, `eghil::Eghil`, `eghil::ApplicationHost` | any consumer, one dependency | `cargo xtask surface` (registry bijection + `SURFACE-ENGINE-LEAK`) |
| **Workspace public** | `eghil_execution::Engine::execute` with `surface = "workspace"` | workspace members only | `cargo xtask dep-rules` (`deps-policy.toml` allow-lists) |
| **Third-party pass-through** | `eghil::serde`, `eghil::axum`, `eghil::tokio` | any consumer through the facade | none — carries no tier; upstream's compatibility applies (`docs/API-STABILITY.md:31-34`) |
| **Adapter / engine** | `eghil-postgres`, `eghil-mysql` | composition root only; **never** the facade | `cargo xtask surface` (`SURFACE-ENGINE-LEAK` closure fence) |
| **Operator internal** | `eghil-telemetry`, `eghil-integrity` | nothing outside the workspace | `cargo xtask surface` (`SURFACE-ENGINE-LEAK`) |
| **Build/tooling** | `xtask`, `eghil-analyzer`, `eghil-cli` | no consumer; `publish = false` | `cargo xtask publish` prints `publish = false` skips |

The engine/internal exclusion is enforced by a transitive walk, not by a
convention. `xtask/src/surface.rs:27-31` lists the forbidden packages
(`eghil-persistence-postgres`, `eghil-persistence-mysql`, `eghil-telemetry`) and
`xtask/src/surface.rs:113-128` walks the facade's shipped closure.

## 4. Rule → gate → measured status

This is the table the task requires: **rule, enforcing command, and what was
actually observed**. Nothing here is inferred from the presence of code.

| # | Rule | Enforcing command | Status on 2026-12-10 |
|---|---|---|---|
| R1 | Every documented facade module has a registry entry, and every registry `facade` entry names a documented module | `cargo xtask surface` | **measured: clean.** Output `surface: clean (closure and registry)`, exit `0`. |
| R2 | No engine or operator internal appears in the facade's dependency closure | `cargo xtask surface` | **measured: clean** (same run as R1). |
| R3 | A facade dependency is on the reviewed allow-list | `cargo xtask surface`, reading `deps-policy.toml [allow."eghil"]` | **measured: clean** (same run as R1). |
| R4 | No duplicate API-ID, duplicate api path, unknown tier, unknown `surface` | `cargo xtask surface` | **measured: clean** (same run as R1). |
| R5 | A `deprecated` entry carries ≥1 executable adaptation rule (K11) | `cargo xtask surface` and `cargo xtask dep-rules` | **measured: vacuously clean** — the registry has **0** `deprecated` entries, so the rule has no subject (see §6). |
| R6 | Every adaptation rule's ADR resolves under `specs/ADR` | `cargo xtask dep-rules` (`api-adaptations` line) | **measured: no subject** — no adaptation rules exist to resolve. |
| R7 | Member dependency sets match `deps-policy.toml` allow-lists | `cargo xtask dep-rules` | run recorded separately; see `DEPENDENCY-POLICY.md` §5. |
| R8 | Breaking Rust changes are detected | `cargo xtask semver` | **measured: SKIPPED, not passed.** Output begins `semver [SKIP]: no eghil/platform-v* release tag yet` and says `This is NOT a pass`. Exit `0` because `KSN_SEMVER_STRICT` was unset. |
| R9 | Only publishable members reach a registry | `cargo xtask publish --dry-run` | **measured: 67 publishable, 12 gated**; dry-run only, nothing was published. |

A note on R1's exit code: `cargo xtask` is **not** a cargo alias in this
checkout — `cargo xtask surface` fails with `error: no such command: xtask`. The
runs above used `cargo run -p xtask -- surface` and the prebuilt
`target/k/debug/xtask.exe`. Every document in `specs/public-api/` uses the
`cargo xtask` spelling because that is the documented interface
(`docs/API-STABILITY.md:38-42`); treat that spelling as requiring the alias to
be installed, and note that in this environment it was not.

## 5. K11: no removal without a codemod

An API about to be removed or renamed must ship the rewrite that removes it, as
literal data in the registry (`docs/API-STABILITY.md:82-99`). `xtask/src/surface.rs:375-380`
refuses a `deprecated` entry with no adaptation rule; `xtask/src/main.rs:394-402`
re-checks the same property from the `dep-rules` side so a contributor who runs
the ordinary analyzer gate cannot miss it.

The mechanism is documented in full in `DEPRECATION-POLICY.md` in this
directory.

## 6. What is *not* enforced, and is stated as such

These are gaps, not decisions. Each one is a place where a reader could
otherwise assume a promise exists.

1. **The registry is not a tier-completeness proof.** All 58 entries parse and
   the bijection holds, but 35 of 39 `facade` entries are `experimental`. Only
   the tier machinery is proven; the *promise* is mostly absent.
2. **The K11 rule has never fired.** Zero `deprecated` entries means the
   adaptation path is untested against real data. The parser's unit tests
   (`platform/eghil-contracts/src/api_registry.rs:340-360`) exercise a synthetic
   rule, not a shipped one.
3. **`semver` has never diffed anything.** No release tag exists, so
   `cargo xtask semver` skips. Skip is not pass; the command says so in its own
   output.
4. **No published distribution.** `eghil` on crates.io is an unrelated 2018
   Kubernetes client (max `0.0.1`); `eghil` and `eghil-cli` return HTTP 404
   from the crates.io API. A policy about consumers therefore governs a surface
   that no consumer can currently obtain.
5. **`cargo xtask` is not registered as an alias here.** `cargo xtask surface`
   fails with `error: no such command: xtask`; the measured runs used
   `cargo run -p xtask --` and `target/k/debug/xtask.exe`. A policy page that
   quotes `cargo xtask …` as if it works in this checkout would overstate.

### 6.1 A claim I withdrew

An earlier draft of this document asserted that
`platform/eghil-contracts/api-registry.toml` contained a truncated `[[api]]`
record missing its required keys. That was a misreading of the file on my part.
Parsing the whole registry with `tomllib` in this session returns:

```
entries 58
entries missing required keys: []
facade entries 35
```

The claim is withdrawn, and it is recorded here rather than silently deleted
because a governance document that quietly loses an accusation is
indistinguishable from one that never made it. The registry's 58 records are
structurally complete.

## 7. Acceptance criteria

- [ ] The `[lib] name` / `[package] name` mismatch is resolved or documented as
      permanent in the registry itself
- [ ] At least one `deprecated` entry with a real adaptation rule exists, so K11
      is exercised against shipped data
- [ ] A `eghil/platform-v*` tag exists and `cargo xtask semver` reports a real
      diff instead of `[SKIP]`
- [ ] `cargo xtask` is registered as a cargo alias so the documented command
      spelling works
- [ ] An owner is assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Authored against commit `4f97196`; gate statuses measured in-session |
