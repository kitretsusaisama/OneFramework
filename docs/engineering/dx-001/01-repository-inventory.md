---
doc_id: EGHIL-QA-003
title: "DX-001 01 — Repository Inventory"
document_type: audit-report
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0001
related_specs: []
related_packages: []
related_requirements:
  - RFC-DX-001
related_tests: []
related_evidence:
  - docs/engineering/crate-inventory.csv
  - docs/engineering/00-executive-summary.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 01 — Repository Inventory

What is actually in the tree, measured. This page does not repeat the
`platform/eghil-*` capability detail already recorded in
`docs/engineering/crate-inventory.csv`; it records what RFC §57.A asks for that
is not yet written down, and it corrects the numbers that have moved.

## Workspace

| Measure | Value | Command |
|---|---:|---|
| Workspace members | 79 | `cargo metadata --locked --no-deps` |
| Packages on disk | 90 | `python tools/audit/metrics.py` |
| Outside the root workspace | 11 | same |
| Rust files | 1,180 | same |
| Rust lines | 421,367 | same |
| `#[test]`/`#[tokio::test]` functions | 3,981 | same |

The 11 packages outside the root workspace are the ones RFC §57.A warns about:
`cargo check --workspace` does not compile them. Three are conformance fixtures
— exactly the harnesses that exist to prove out-of-tree consumers work — and
several are WASM example modules, the framework's headline extension mechanism.
They must be built by their own lanes or they are not verified.

## The facade

`framework/eghil` — 39 `pub use` blocks at the root, re-exports only, no logic.

| Property | Value |
|---|---|
| Package name | `eghil` |
| **Lib name** | **`eghil_framework`** |
| Workspace dependents | **none** |
| Dependency closure built out of tree | yes — 273 crates, offline |

Two facts together, and they are the story of the DX-0 baseline:

1. **No package in the 79-member workspace depends on the facade.** Every
   in-repo consumer, the conformance fixtures included, reaches the framework
   through internal crates or through a path alias. The facade is therefore
   unexercised by the workspace's own build: it compiles, and nothing proves it
   is usable.
2. The two out-of-tree fixtures that *do* depend on it write
   `use eghil_framework::`, while `docs/APP-AUTHORING.md` tells a developer to
   write `use eghil::`. The documented path does not compile.

This is a precise, small, high-leverage defect. It is not a missing feature; it
is the entry point being wrong.

## Consumer fixtures

| Fixture | Dependency form | Its own `[workspace]` | Tests | Status here |
|---|---|---|---:|---|
| `conformance/sdk-fixture` | path → façade + testkit | yes | 20 | Imports only `eghil_framework::` and `eghil_testkit` — **the strongest existing evidence that the facade surface is sufficient**. Not run: disk. |
| `conformance/host-fixture` | path → façade | yes | 2 | Not run |
| `conformance/upgrade-fixture` | **registry** `eghil = "=0.0.9"` | yes | 1 | Cannot resolve offline: the fused `eghil` package has never been produced |
| `qualification/external-consumer` | — | — | — | Did not exist; added under this programme |

`target/fuse/eghil` — the single-crate distribution `xtask fuse` builds — **does
not exist in this tree**. The upgrade fixture depends on it by version and so
cannot build here at all.

## Examples

`examples/eghil-example-minimal` is the framework's "golden path" example. It
imports eight internal crates (`eghil_command`, `eghil_context`, `eghil_execution`,
`eghil_foundation`, `eghil_lifecycle`, `eghil_policy`, `eghil_identity`,
`eghil_observability`) and **does not depend on the facade at all**. The only
example that touches the facade is `examples/multi-tenant-saas`, and it also
path-depends on eleven internal crates.

**No example anywhere in the tree demonstrates that an application can be built
through the public facade alone.** That is what `qualification/external-consumer`
now exists to prove.

## Tooling

| Tool | Size | What it gates |
|---|---:|---|
| `xtask` | 47 modules, ~1.1 MB source | 40+ gates: `dep-rules`, `surface`, `semver`, `fuse`, `sbom`, `provenance`, `cite-audit`, `install-verify`, `docs-test`, `unsafe-inventory`, `msrv-check`, `kernel-async-free`, … |
| `eghil-cli` | 8 files, ~120 KB | 48 commands; see `03-cli-capability-matrix.md` |
| `tools/audit/*.py` | 6 scripts | Repository, architecture and metrics measurement |
| `tools/dx001/*.py` | 3 scripts | **New.** Gate-evidence, capability inventory, test receipts |

The gate tooling is extensive and, in this session, largely unexecuted. A gate
that has not run is a policy, not a proof; `tools/dx001/capability_inventory.py`
does not treat it as evidence.

## Release and distribution

| Artifact | Present | Ever produced |
|---|---|---|
| `install/install.ps1` | yes | no |
| `install/install.sh` | yes | no |
| `install/verify-release-signature.py` | yes | no |
| `specs/release/*.schema.json` (6) | yes | n/a |
| `trust/release-signing.toml` | yes | never used to sign |
| `target/fuse/eghil` | **no** | no |
| Signed artifact | **no** | no |
| SBOM | **no** | no |
| Provenance | **no** | no |

Publishing status, measured against crates.io: `eghil` and `eghil-cli` **do not
exist**; the crate named `eghil` on crates.io is an unrelated 2018 Kubernetes
client (max version 0.0.1). There is no distribution channel.

## Honest status

`SOURCE_PRESENT`. Counts are `MEASURED`; the out-of-tree build result is
`MEASURED`; the fixture test runs are `NOT_RUN` and the reason is recorded.
