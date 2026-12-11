---
doc_id: EGHIL-COMPAT-001
title: Compatibility and Lifecycle
document_type: compatibility
domain: compatibility

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - external-developer
  - operations

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0034
related_specs: []
related_packages:
  - eghil
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/registry/compatibility.json
  - platform/eghil-contracts/api-registry.toml
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Compatibility and Lifecycle

What a consumer may rely on, what may change, and what the supported envelope
actually is.

Every value here is read from a checked-in manifest or toolchain file — not from
a promise.

## 1. The toolchain envelope

| Fact | Value | Source |
|---|---|---|
| MSRV | `1.92` | `Cargo.toml` `[workspace.package].rust-version` |
| Pinned channel | `1.92.0` | `rust-toolchain.toml` |
| Components | `rustfmt`, `clippy` | `rust-toolchain.toml` |
| Targets | `wasm32-wasip1` | `rust-toolchain.toml` |
| Edition | `2021` | `Cargo.toml` |

`cargo xtask msrv-check` enforces that the pin and the declared MSRV agree.
`README.md` states the policy: "Keep the MSRV and toolchain pin aligned.
Qualification against a newer stable compiler should be a separate CI lane
rather than an undocumented MSRV change."

That is the correct policy, and it is one of the few in this repository that is
both written down and mechanically checked.

## 2. Version model

| Fact | Value | Source |
|---|---|---|
| Workspace version | `0.1.0` | `Cargo.toml` `[workspace.package].version` |
| Versioning | Lockstep — every member inherits the workspace version | `version.workspace = true` |
| Published crates | `framework/eghil` only | `Cargo.toml` member comment; `cargo xtask surface` |
| Releases produced | **None** | `docs/registry/releases.json` is empty |

The distribution model (`claims.toml:one-crate-distribution`): the publishable
closure is flattened into a single `eghil` package by `cargo xtask fuse`, and a
fresh fuse must match the staging byte for byte.

**0.1.0 is a pre-1.0 version.** Under semver, anything may change. Consumers
should treat the entire surface as unstable until 1.0.0, regardless of the
per-entry stability tiers below.

## 3. API stability tiers

`platform/eghil-contracts/api-registry.toml` is authoritative. 58 entries, each
with `stability` in:

| Tier | Meaning |
|---|---|
| `stable` | Changes only with a major version |
| `beta` | May change in a minor version with notice |
| `experimental` | May change at any time |
| `deprecated` | Removal scheduled; carries an adaptation rule |

A deprecated entry **must** carry at least one executable adaptation rule
(`cargo xtask surface` refuses otherwise). Rules are literal data: find/replace
on a project file, addressable only inside the project root.

This is a genuinely good design: the upgrade path for a breaking change is data
in the same registry as the change itself.

## 4. Supported databases

| Engine | Support level | Qualified |
|---|---|---|
| PostgreSQL | `SOURCE_PRESENT` | **No** |
| MySQL | `SOURCE_PRESENT` | **No** |

Recorded independently in `docs/registry/compatibility.json`. Neither may be
described as supported in the operational sense until each is qualified
separately — see `docs/subsystems/data-and-adapters.md` §2.

## 5. WASM ABI

| Fact | Value |
|---|---|
| Runtime | `wasmtime`, pinned `=36.0.19` |
| Guest target | `wasm32-wasip1` |
| Contract | `platform/eghil-contract` |
| Guest SDK | `platform/eghil-sdk` |

**No ABI compatibility policy is documented.** A host upgrade that changes the
seam would break every guest module, and nothing in the tree states which changes
are permitted. This is a gap, not a decision.

## 6. Dependency budget

| Fact | Value | Source |
|---|---|---|
| External dependency cap | 27 | `deps-policy.toml` `[policy].external_cap` |
| Current notable pins | `axum =0.8.6`, `wasmtime =36.0.19`, `base64 =0.22.1`, `semver 1.0.28` | `Cargo.toml` |

Exact pins on `axum`, `wasmtime` and `base64` are deliberate: they are the
crates where an unpinned update could change runtime behaviour inside a trust
boundary. `Cargo.toml` records the reasoning for `wasmtime` explicitly.

## 7. What a consumer can rely on today

| Statement | Reliable? |
|---|---|
| "The crate is named `eghil`" | Yes — `framework/eghil` is the published facade |
| "It builds on Rust 1.92" | **Unverified** — no build recorded |
| "The API will not break before 1.0" | **No** — 0.1.0 permits anything |
| "Deprecated APIs carry a codemod" | Yes, by construction of `cargo xtask surface` |
| "Both databases behave identically" | **No** — not proven, and they use different isolation mechanisms |
| "Guest modules survive a host upgrade" | **No** — no ABI policy |

## 8. Deprecation and removal

Neither process is documented. `docs/governance/document-lifecycle.md` defines
how a *document* is superseded; nothing defines how a *capability* is retired.
`docs/refactor/P0/RF03/PACKAGE-DISPOSITION-PROPOSAL.csv` proposes dispositions but
has no approved decisions.

## 9. Known limitations

1. No release has ever been produced, so no compatibility has ever been tested
   in the field.
2. No MSRV qualification beyond the pin.
3. No OS support matrix.
4. No WASM ABI compatibility policy.
5. No documented deprecation or end-of-life process for capabilities.
6. `ADR-0034` (the `ring` dependency decision) has no document.

## 10. Acceptance criteria

- [ ] A first release exists with a recorded manifest, SBOM and provenance
- [ ] MSRV verified by `cargo xtask msrv-check` at a named commit
- [ ] An OS support matrix is published and tested
- [ ] A WASM ABI compatibility policy exists
- [ ] Deprecation and EOL processes are defined
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from manifests at `7bf91e3` |
