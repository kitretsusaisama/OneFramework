---
doc_id: EGHIL-ARCH-001
title: Architecture Overview
document_type: architecture
domain: architecture

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - security
  - executive

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - Cargo.toml
  - deps-policy.toml
related_releases: []

review_cycle: on-change
---

# Architecture Overview

The shape of EGHIL as it exists in source: layering, planes, and the dependency
rules that hold it together.

Every structural claim on this page is read from `Cargo.toml` and
`deps-policy.toml`. Where a rule is only *stated* in a comment, this page says so.

## 1. Context

```mermaid
flowchart TB
    app[Application code] --> facade[framework/eghil<br/>public facade]
    facade --> umbrella[crates/*<br/>nine umbrella packages]
    umbrella --> platform[platform/eghil-*<br/>granular capabilities]
    platform --> kernel[crates/kernel<br/>foundation]
    platform --> adapters[crates/adapters<br/>PostgreSQL / MySQL / Redis / S3 / SMTP]
    facade --> wasm[WASM guest modules]
    control[crates/control<br/>control plane] -.activates.-> umbrella
    release[crates/release<br/>supply chain] -.signs and attests.-> control
```

## 2. The layers

| Layer | Packages | Class (`deps-policy.toml`) |
|---|---|---|
| Foundation | `crates/kernel`, `eghil-core`, `eghil-context`, `eghil-contracts`, `eghil-adapter-kit`, `eghil-lifecycle`, `eghil-validation` | `foundation` |
| Execution | `crates/runtime`, `eghil-engine`, `eghil-command`, `eghil-query`, `eghil-transaction` | `execution` |
| Services | `crates/platform-services`, `eghil-jobs`, `eghil-events`, `eghil-scheduler`, … | `services` |
| Application | `crates/application`, `eghil-registry`, `eghil-composition`, `eghil-application-host`, `eghil-configuration` | `application` |
| Infrastructure | `crates/adapters` | `adapters` |
| Facade | `framework/eghil` | `framework` |
| Tools | `xtask`, `tooling/*`, `automation/*` | `tools` |

`deps-policy.toml` declares the class for each package and its exact external
allow-list. `claims.toml:topology-declared` asserts that *every* member declares
a class so the matrix covers the whole tree rather than only the folders that
still name a layer (`ADR-0024`, missing).

## 3. The dependency rule

> Dependencies point toward stable policy. Domain and application policy depend
> on contracts, not on concrete infrastructure.
>
> — `ARCHITECTURE_CONSTITUTION.md` A-02

Enforced by `cargo xtask dep-rules`, which reports `DEP-CLASS` when a
cross-class edge is illegal and `DEP-CLASS-MISMATCH` when a topology class
disagrees with `deps-policy.toml`.

Plain-language version of the rule:

- **`crates/kernel` depends on nothing in the workspace.** Externals are
  `serde`, `thiserror`, `time`, `uuid` — four.
- **The kernel is async-free** (`ADR-0051`, missing document). The
  `deps-policy.toml` comment for `crates/application` records that the engine is
  "the lowest layer allowed to await".
- **Adapters implement ports; they do not define policy.**
- **The facade re-exports; it does not reimplement.** A facade that diverges
  behaviourally is a second implementation, which A-01 forbids.

## 4. The two planes

| | Data plane | Control plane |
|---|---|---|
| Executes | An immutable runtime generation | Candidate validation and activation |
| Where | `eghil-runtime-data-plane`, serving host | `crates/control`, `eghil-runtime-control` |
| Rule | Requests pin to one generation | Must not mutate data-plane state via undocumented imports |

`ARCHITECTURE_CONSTITUTION.md` A-04. See
`docs/subsystems/runtime-control.md`.

## 5. Dependency budget

`deps-policy.toml` `[policy].external_cap = 27`. `Cargo.toml` records the cap
being raised from 26 to 27 for `ring` (`ADR-0034`, D-99).

Externals are pinned exactly where an unpinned update could change behaviour
inside a trust boundary: `axum =0.8.6`, `wasmtime =36.0.19`,
`base64 =0.22.1`.

## 6. What is genuinely enforced versus merely stated

| Rule | Enforced by | State |
|---|---|---|
| External allow-list per package | `cargo xtask dep-rules` | `SOURCE_PRESENT` |
| No illegal cross-class edge | `cargo xtask dep-rules` | `SOURCE_PRESENT` |
| Every member declares a class | `cargo xtask classes` | `SOURCE_PRESENT` |
| `unsafe` forbidden by default | Cargo lint + `unsafe-inventory` | `SOURCE_PRESENT` |
| Public surface is registered | `cargo xtask surface` | `SOURCE_PRESENT` |
| Kernel is async-free | **Comment only** | `PROPOSED` |
| Facade does not reimplement | **Comment only** | `PROPOSED` |
| Control plane does not mutate data plane | **Comment only** | `PROPOSED` |

The last three are the interesting rows: they are architectural constraints with
no mechanical check. Whether they hold is a matter of review, not of CI.

## 7. Migration state

The tree contains three coexisting generations:

1. **Granular** `platform/eghil-*` — 58 packages.
2. **Umbrella** `crates/*` — nine integration packages.
3. **Facade** `framework/eghil` — the published surface.

`README.md` states plainly: "Their coexistence is part of the current migration
state; package presence does not establish that all paths are consolidated or
exposed through the public facade."

`Cargo.toml` names the stepping stones "ADR 0051 retires only as they are
replaced and verified." None has yet been retired, and the ADR does not exist.

## 8. Known structural risks

| Risk | Severity |
|---|---|
| 33 ADR citations with no documents — the rules rest on uncited authority | **Blocker** |
| Three architectural constraints have no mechanical check | High |
| Migration state has no completion criterion | High |
| 79 packages, 0 owners | High |

## 9. Pages here

| Page | Status |
|---|---|
| This overview | authored |
| ADR register (33 missing documents) | [`adr-register.md`](adr-register.md) |
| C4 container and component models | gap |
| Deployment architecture | gap |
| Security architecture | see `docs/security/README.md` |
| Pre-KF01 constitution (draft, unratified) | `docs/architecture/constitution/v2/` |
| Pre-KF01 foundation registers | `docs/architecture/foundation/` |

The two pre-KF01 families are retained as evidence. Both predate this
documentation standard, carry no metadata, and the constitution itself is
`DRAFT_NOT_RATIFIED`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from `Cargo.toml` and `deps-policy.toml` at `7bf91e3` |
