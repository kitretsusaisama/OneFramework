---
doc_id: EGHIL-DX-013
title: Compatibility Matrix
document_type: governance
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - external-developer
  - operations

classification: public

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196fa90b1cafc3ebcefda0243a5e8a0472ec

related_adrs:
  - ADR-0031
  - ADR-0051
related_specs: []
related_packages:
  - eghil
  - eghil-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/API-STABILITY.md
  - docs/compatibility/README.md
  - docs/registry/compatibility.json
  - docs/registry/releases.json
  - platform/eghil-contracts/api-registry.toml
  - rust-toolchain.toml
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Compatibility Matrix

The version domains this framework has to keep consistent, and the **current**
status of each.

The headline is uncomfortable and it is the reason this page exists: **almost
every domain is `DESIGN_ONLY`**, because nothing in this repository has ever been
released. A compatibility promise is a promise to consumers, and there are
currently no consumers.

## 1. Status vocabulary

The statuses below are the RFC §4.4 / DX-0 vocabulary already in use in
`docs/engineering/dx-001/`, not a private scale:

| Status | Meaning here |
|---|---|
| `VERIFIED` | implementation path **and** evidence path resolve **and** a test receipt exists |
| `IMPLEMENTED_UNVERIFIED` | code exists, no test receipt |
| `PARTIAL` | some of the domain exists |
| `DESIGN_ONLY` | a schema, document or decision exists; no runtime enforcement |
| `NOT_IMPLEMENTED` | nothing exists |
| `BLOCKED` | cannot be advanced in this environment |

## 2. The domains

| # | Domain | Current status | What actually exists | What is missing |
|---|---|---|---|---|
| 1 | **Facade** (`eghil`) | `IMPLEMENTED_UNVERIFIED` | 42 `pub use` re-exports; 35 tiered registry entries; bijection measured clean | no release; every facade tier is `experimental`; no `semver` diff has ever run |
| 2 | **SDK** (`eghil-testkit`, `eghil-sdk`) | `DESIGN_ONLY` | `TEST-API-0001` tiered `beta` in the registry; `platform/eghil-sdk` exists but is `publish = false` | no published SDK; no SDK version line distinct from the workspace version |
| 3 | **CLI** (`eghil-cli`) | `PARTIAL` | 48 dispatch arms; 20 tests pass; `cargo check -p eghil-cli` exit `0` (measured) | no `--version`, no clap; 28 commands return hardcoded JSON; a usage error exits `0`; no published binary |
| 4 | **Templates** | `DESIGN_ONLY` | `tooling/eghil-templates/{starter,project}-template/` exist and are **unwired** | `--starter` is parsed and discarded; the generator emits no template |
| 5 | **Module manifest** (`module.toml`) | `PARTIAL` | the manifest is parsed and pinned in the application plan; malformed manifests fail closed (unit-tested in `framework/eghil/src/lib.rs:281-300`) | no schema version field enforcement; no compatibility window |
| 6 | **Extension ABI** (WASM) | `DESIGN_ONLY` | `platform/eghil-contract`, `platform/eghil-wasm`; `wasmtime` pinned `=36.0.19`; guest target `wasm32-wasip1` | **no ABI compatibility policy at all** — `docs/compatibility/README.md:124-126` calls this "a gap, not a decision" |
| 7 | **Config schema** (`application.toml`) | `PARTIAL` | `schema = "eghil.application/v1"` is written by the generator; the CLI names the schema in a diagnostic (`tooling/eghil-cli/src/lib.rs:183`) | no schema validator, no migration path between schema versions |
| 8 | **DB migrations** | `PARTIAL` | 58 PostgreSQL files in `database/migrations/`, 61 MySQL files in `database/migrations-mysql/`, 314 `.sql` files under `database/` | no migration has been applied to a live engine in this environment (no PostgreSQL/MySQL binary present); `cargo xtask migration-pairs` not run |
| 9 | **Runtime artifacts** | `DESIGN_ONLY` | schemas exist: `specs/release/release-manifest.schema.json`, `install-manifest.schema.json`, `sbom-policy.schema.json`, `signature-envelope.schema.json`, `channel-promotion.schema.json`, `uninstall-ownership.schema.json` | **zero releases**: `docs/registry/releases.json` has `"releases": []` and says so in a note |

## 3. Why "almost all `DESIGN_ONLY`" is the honest answer

`docs/registry/releases.json` is a deliberately empty seed registry. Its own
`note` field states:

> "SEED REGISTRY, DELIBERATELY EMPTY. No release has been produced from this
> tree in any recorded run. … Recording a release here without those artefacts
> would be the exact false-green this programme documents elsewhere."

Compatibility between versions requires at least two versions. This tree has
one, unreleased. Consequently:

- A **schema** for a release manifest is not a release manifest.
- A **tier** of `stable` on an API is not a compatibility record; no minor
  version has ever been compared against another.
- A **migration directory** is not a migration history against a live database.

`cargo xtask semver` makes the same point in its own output, which is measured
in this session:

```
semver [SKIP]: no eghil/platform-v* release tag yet — no baseline to compare.
This is NOT a pass — the API-versioning gate has no baseline and breaking
changes are unverified.
```

## 4. The toolchain envelope — the one domain that *is* pinned

This is the only compatibility statement in the tree that is mechanically
checked rather than promised.

| Fact | Value | Source |
|---|---|---|
| MSRV | `1.92` | `Cargo.toml` `[workspace.package].rust-version` |
| Pinned channel | `1.92.0` | `rust-toolchain.toml:5` |
| Components | `rustfmt`, `clippy` | `rust-toolchain.toml:7` |
| Declared target | `wasm32-wasip1` | `rust-toolchain.toml:10` |
| Edition | `2021` | `Cargo.toml` |

**Measured in this session** (`rustc --version`, `rustup target list --installed`):

```
rustc 1.92.0 (ded5c06cf 2025-12-08)
cargo 1.92.0 (344c4567c 2025-10-21)
1.92.0-x86_64-pc-windows-msvc (overridden by '…\rust-toolchain.toml')

wasm32-unknown-unknown
wasm32-wasip1
x86_64-pc-windows-msvc
```

Two observations worth recording rather than smoothing over:

1. `rust-toolchain.toml` declares **only** `wasm32-wasip1`, but
   `wasm32-unknown-unknown` is also installed. That is an environment fact, not
   a policy fact; the pin does not ask for it.
2. `cargo xtask msrv-check` is the gate that asserts the pin and the declared
   MSRV agree (`docs/compatibility/README.md:60`). **It was not run in this
   session.**

## 5. Cross-domain coupling

The domains are not independent. These are the couplings that will bite first,
and none of them is currently gated:

| Coupling | Risk |
|---|---|
| Facade ↔ SDK | An SDK released against facade version N breaks when a `beta` facade item changes. Nothing pins the pair. |
| Module manifest ↔ facade | A `module.toml` compiled against one facade can be loaded by another; only structural validity is checked. |
| Extension ABI ↔ host | No ABI policy, so a host upgrade may break every guest module silently. |
| Config schema ↔ CLI | The generator writes `eghil.application/v1`; nothing refuses an unknown schema version. |
| DB migrations ↔ adapters | PostgreSQL and MySQL migration sets are separate (58 vs 61 files) and have never been proven equivalent — `docs/registry/compatibility.json` records them independently for this reason. |

## 6. What I could not verify

| Claim | Why not |
|---|---|
| "The adapter behaves identically on PostgreSQL and MySQL" | no PostgreSQL or MySQL binary in this environment; no qualification run recorded |
| "Migrations apply cleanly" | requires a live engine; none available |
| "The WASM extension ABI is stable" | no ABI policy exists to test against |
| "A release artifact verifies" | no release has been produced; `install/install.ps1` 404s (see `docs/getting-started/installation.md`) |
| "The MSRV gate passes" | `cargo xtask msrv-check` not run in this session |

## 7. Acceptance criteria

- [ ] A first release exists with a recorded manifest, SBOM, provenance and
      signature, so at least two versions can be compared
- [ ] A WASM ABI compatibility policy exists and names what may change
- [ ] Config schema versioning has a validator and a migration path
- [ ] PostgreSQL and MySQL migration sets are proven equivalent or an explicit
      divergence record exists
- [ ] `cargo xtask msrv-check` is run at a named commit and its result recorded
- [ ] An owner is assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Authored against commit `4f97196`; toolchain and registry facts measured in-session |
