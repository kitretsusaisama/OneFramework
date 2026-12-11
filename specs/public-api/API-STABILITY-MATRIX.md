---
doc_id: EGHIL-DX-011
title: API Stability Matrix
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
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/API-STABILITY.md
  - platform/eghil-contracts/api-registry.toml
  - framework/eghil/src/lib.rs
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# API Stability Matrix

The tiers, what each one permits, and where the current facade actually stands.

**Authority.** The policy itself is `docs/API-STABILITY.md`; the per-item tiers
are `platform/eghil-contracts/api-registry.toml`. This page is a *matrix view* of
those two files, not a second source of truth. If this page and the registry
disagree, the registry wins.

## 1. The four tiers

Copied from `docs/API-STABILITY.md:71-76` so the matrix below is readable on its
own; the normative wording stays in that document.

| Tier | Promise | What may change in a minor release |
|---|---|---|
| `stable` | Semver-compatible for as long as the major version holds | additions; a deprecation with its adaptation rule |
| `beta` | Semver-compatible in practice, but a change may land in a minor with a recorded decision | a breaking change, with a decision naming the target version |
| `experimental` | No compatibility promise | anything, at any time |
| `deprecated` | Still present, scheduled for removal | removal at the next major |

A tier outside those four is **refused** by `cargo xtask surface`, not defaulted
(`xtask/src/surface.rs:363-368`). A `deprecated` entry with no adaptation rule is
refused too (`xtask/src/surface.rs:375-380`).

## 2. Tiers × what may change

The matrix the task asks for. "Gate" names the command that makes the row
non-negotiable.

| Change | `stable` | `beta` | `experimental` | `deprecated` | Gate |
|---|---|---|---|---|---|
| Add an export | allowed | allowed | allowed | n/a | `cargo xtask surface` (lands `experimental` until reviewed) |
| Remove an export | **major only** | minor + decision | allowed | at next major | `cargo xtask semver`, `cargo xtask surface` |
| Rename an export | **major + adaptation rule** | minor + decision | allowed | n/a | `cargo xtask surface` (K11) |
| Change a function's arity or types | **major only** | minor + decision | allowed | n/a | `cargo xtask semver` |
| Add a required struct field | **major only** | minor + decision | allowed | n/a | `cargo xtask semver` |
| Add an optional field with `serde` default | allowed | allowed | allowed | n/a | `cargo xtask semver` |
| Tighten a bound | **major only** | minor + decision | allowed | n/a | `cargo xtask semver` |
| Add a variant to a non-exhaustive enum | allowed | allowed | allowed | n/a | `cargo xtask semver` |
| Change a `Result` variant's meaning | **major only** | minor + decision | allowed | n/a | `cargo xtask semver` |
| Move an item off the facade root | **major only** | minor + decision | allowed | n/a | `cargo xtask surface` |

`docs/API-STABILITY.md:101-122` is the normative list of breaking versus
compatible changes; the rows above are its tier projection.

## 3. The facade's current re-export set — measured

Read from `framework/eghil/src/lib.rs` and cross-checked against the registry in
this session. Counts are exact, not approximate.

**42 crate-level `pub use` statements** at the facade root, of which:

- **35 are `keel_*` modules** covered by a `surface = "facade"` registry entry;
- **4 are feature-gated** behind `experimental-ai` (`eghil_ai`, `eghil_ai_agents`,
  `eghil_ai_mcp`, `eghil_ai_tools`) — they are still in the registry;
- **7 are third-party pass-throughs** with **no tier** (`axum`, `serde`,
  `serde_json`, `time`, `tokio`, `tower`, `uuid`), because they are not Eghil
  surface (`docs/API-STABILITY.md:31-34`).

The bijection was verified with a script in this session: **0** facade modules
have no registry entry, and **0** registry `facade` entries name a module the
facade does not document.

### 3.1 The full module table

Every row below is one `pub use` in `framework/eghil/src/lib.rs` and one entry in
the registry. The tier column is the registry's `stability` value.

| # | Facade module | Registry API-ID | Tier |
|---|---|---|---|
| 1 | `eghil::eghil_application_host` | `FACADE-API-0001` | `experimental` |
| 2 | `eghil::eghil_caching` | `FACADE-API-0002` | `experimental` |
| 3 | `eghil::eghil_config` | `FACADE-API-0003` | `experimental` |
| 4 | `eghil::eghil_consents` | `FACADE-API-0004` | `experimental` |
| 5 | `eghil::eghil_context` | `FACADE-API-0005` | `experimental` |
| 6 | `eghil::eghil_deployment` | `FACADE-API-0006` | `experimental` |
| 7 | `eghil::eghil_elevation` | `FACADE-API-0007` | `experimental` |
| 8 | `eghil::eghil_event` | `FACADE-API-0008` | `experimental` |
| 9 | `eghil::eghil_execution` | `FACADE-API-0009` | `experimental` |
| 10 | `eghil::eghil_feature_flags` | `FACADE-API-0010` | `experimental` |
| 11 | `eghil::eghil_foundation` | `FACADE-API-0011` | `experimental` |
| 12 | `eghil::eghil_http` | `FACADE-API-0012` | `experimental` |
| 13 | `eghil::eghil_http_client` | `FACADE-API-0013` | `experimental` |
| 14 | `eghil::eghil_identity` | `FACADE-API-0014` | `experimental` |
| 15 | `eghil::eghil_jobs` | `FACADE-API-0015` | `experimental` |
| 16 | `eghil::eghil_lifecycle` | `FACADE-API-0016` | `experimental` |
| 17 | `eghil::eghil_models` | `FACADE-API-0017` | `experimental` |
| 18 | `eghil::eghil_notifications` | `FACADE-API-0018` | `experimental` |
| 19 | `eghil::eghil_ownership` | `FACADE-API-0019` | `experimental` |
| 20 | `eghil::eghil_policy` | `FACADE-API-0020` | `experimental` |
| 21 | `eghil::eghil_realtime` | `FACADE-API-0021` | `experimental` |
| 22 | `eghil::eghil_registry` | `FACADE-API-0022` | `experimental` |
| 23 | `eghil::eghil_scheduling` | `FACADE-API-0023` | `experimental` |
| 24 | `eghil::eghil_scope` | `FACADE-API-0024` | `experimental` |
| 25 | `eghil::eghil_search` | `FACADE-API-0025` | `experimental` |
| 26 | `eghil::eghil_session` | `FACADE-API-0026` | `experimental` |
| 27 | `eghil::eghil_storage` | `FACADE-API-0027` | `experimental` |
| 28 | `eghil::eghil_tenancy` | `FACADE-API-0028` | `experimental` |
| 29 | `eghil::eghil_tokens` | `FACADE-API-0029` | `experimental` |
| 30 | `eghil::eghil_views` | `FACADE-API-0030` | `experimental` |
| 31 | `eghil::eghil_wasm` | `FACADE-API-0031` | `experimental` |
| 32 | `eghil::eghil_ai` | `FACADE-API-0032` | `experimental` |
| 33 | `eghil::eghil_ai_agents` | `FACADE-API-0033` | `experimental` |
| 34 | `eghil::eghil_ai_mcp` | `FACADE-API-0034` | `experimental` |
| 35 | `eghil::eghil_ai_tools` | `FACADE-API-0035` | `experimental` |

Item-level exports at the facade root — `eghil::ApplicationHost`,
`eghil::ExecutionContext`, `eghil::TenantId`, `eghil::AppError`, the `builder`
module and the `prelude` — are covered by the crate-level tier of the module
they come from. `docs/APP-AUTHORING.md` documents them against the real surface.

## 4. Registry composition — measured

Parsed from `platform/eghil-contracts/api-registry.toml` with `tomllib` in this
session:

| Measure | Count |
|---|---|
| Total `[[api]]` entries | 58 |
| `surface = "facade"` | 35 |
| `surface = "workspace"` | 23 |
| Tier `stable` | 13 |
| Tier `beta` | 6 |
| Tier `experimental` | 39 |
| Tier `deprecated` | **0** |
| Entries missing a required key | **0** |
| Duplicate API-IDs | **0** |
| Duplicate api paths | **0** |

The all-zero `deprecated` count is the important row: it means the adaptation
machinery described in `DEPRECATION-POLICY.md` has **no shipped subject**. It is
implemented and unit-tested, but it has never run against real registry data.

## 5. The honest status of this matrix

- The **bijection** (§3) was measured in this session and is clean.
- The **tier distribution** (§4) was measured and is real.
- The **promise** is almost entirely absent. 35 of 35 facade entries are
  `experimental`, which `docs/API-STABILITY.md:75` defines as *no compatibility
  promise at all*. A customer reading "the facade is tiered" should understand
  that the tier currently says "this may change at any time".
- `cargo xtask semver` **has not diffed anything**. Measured output:
  `semver [SKIP]: no eghil/platform-v* release tag yet … This is NOT a pass`.
  No breaking-change detection has ever run on this tree.
- The whole surface is pre-1.0 (`0.1.0`), so under semver anything may change
  regardless of tier.

## 6. Acceptance criteria

- [ ] At least one facade module reaches `stable` through a recorded review
- [ ] A `eghil/platform-v*` tag exists so `cargo xtask semver` produces a real
      diff instead of `[SKIP]`
- [ ] The tier of every facade module is reviewed rather than defaulting to
      `experimental`
- [ ] An owner is assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Matrix derived from `framework/eghil/src/lib.rs` and the registry at commit `4f97196`; counts measured in-session |
