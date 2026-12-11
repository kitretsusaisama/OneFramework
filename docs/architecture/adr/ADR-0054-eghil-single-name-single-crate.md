---
doc_id: KELSON-ARCH-026
title: "ADR-0054: One Name, One Published Crate — eghil"
document_type: adr
domain: architecture

status: PROPOSED
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - executive

classification: internal

created: 2026-12-11
updated: 2026-12-11

source_commit: 7962b4d

related_adrs:
  - ADR-0022
  - ADR-0024
  - ADR-P0-01
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - conformance/rename-manifest.toml
  - conformance/name-inventory.json
  - claims.toml
related_releases: []
implementation_status: PROPOSED
review_cycle: on-change
---

# ADR-0054: One Name, One Published Crate — eghil

**Status: PROPOSED — requires ratification.**

## 1. Context

The repository currently carries **three** names for one framework:

| Layer | Current name | Scope |
|---|---|---|
| Product brand | `KELSON` / `Kelson` | prose, ~1,600 occurrences |
| Crate prefix | `keel-*`, lib `keel_*` | 79 workspace members |
| Fused/CLI package | `kelson` | the published artifact and the CLI binary |

None of the three is the name of the framework a developer adopts. A developer who
follows the current documentation meets `keel` in `Cargo.toml`, `kelson` on
crates.io, and `KELSON` in the handbook, and has to be told that these are the
same thing. That is a naming defect, not a branding preference.

Separately, the repository makes a **claim it does not keep**. `claims.toml`
declares:

> `one-crate-distribution` (W8/D17): "The release ships exactly one crate: the
> publishable closure is flattened into a single `kelson` package and a fresh
> fuse must match the staging byte for byte."

Measured against the tree at `7962b4d`:

| Statement | Reality |
|---|---|
| "The release ships exactly one crate" | `cargo xtask publish` publishes **66** crates |
| The single package exists | `cargo xtask fuse` builds it, but only `just fuse-publish-dry` publishes it |
| `publish = false` marks internals | 23 of 89 manifests are gated; the other 66 are publishable |

So the one-crate model is **implemented but not adopted**: the packaging machine
exists and is tested, while the default release path still publishes the whole
workspace. `oneframework.txt` independently asks for the same end state —
"Public API: One supported facade", "feel like one framework to developers".

## 2. Decision

Adopt **`eghil`** as the framework's single name, and make the existing fusion a
package the release actually ships.

### 2.1 One name

| Layer | Before | After |
|---|---|---|
| Brand | `KELSON` / `Kelson` | `EGHIL` / `Eghil` |
| Facade | `framework/keel`, package `keel`, lib `keel_framework` | `framework/eghil`, package `eghil`, lib `eghil_framework` |
| Crate dirs and packages | `platform/keel-core`, `keel-core` | `platform/eghil-core`, `eghil-core` |
| Workspace dependency keys | `keel-foundation`, … | `eghil-foundation`, … |
| Published crate | `kelson` | `eghil` |
| CLI binary | `kelson` | `eghil` |
| Environment variables | `KEEL_*` (62), `KELSON_*` (30) | `EGHIL_*` |
| Project profile file | `kelson.toml` | `eghil.toml` |
| WASM guest exports | `kelson_manifest/alloc/call/response_alloc` | `eghil_*` |
| Trust root IDs | `kelson-dev*` | `eghil-dev*` |

The alias→package structure is preserved exactly: `eghil-execution` is the
dependency key for package `eghil-engine` with lib `eghil_execution`. This ADR
renames; it does not re-architect the mapping.

`eghil` is unclaimed on crates.io (verified: HTTP 404 at
`https://crates.io/api/v1/crates/eghil`), as is `kelson`, so no squatting blocks
either name.

### 2.2 One published crate

1. Every workspace member except `framework/eghil` is gated `publish = false`.
2. `cargo xtask publish` runs `fuse` and publishes the single staged `eghil`
   package. The former 66-crate topological walk is retained behind
   `--all-internal` for emergencies and is not the default.
3. The `one-crate-distribution` claim is re-pointed at a test that **fails when
   the publishable set exceeds one**, so the claim cannot drift from the release
   path again.

**The 79-crate workspace stays.** It is the development and enforcement shape:
`dep-rules`, `classes`, `graph-coverage` and `surface` all read its member list
and per-crate topology classes. Collapsing the workspace into one source crate
would delete the topology those gates enforce. `docs/architecture/target-architecture.md:90`
already records this: *"The target is not 'delete platform/' — it is 'make
`crates/*` compose it'"*. Internal crates become **private**; they do not become
**fewer**.

## 3. Consequences

### 3.1 Breaking changes

- **WASM guest ABI.** `kelson_manifest`/`kelson_alloc`/`kelson_call`/
  `kelson_response_alloc` are binary export names matched as strings by the host,
  emitted by SDK macros, and baked into six tracked `.wasm` artifacts. Renaming
  them breaks every out-of-tree module built against `kelson_*`. The manifest
  `abi` discriminator is bumped so a stale guest is refused with an explicit ABI
  error rather than an opaque "export not found".
- **Environment variables.** `KEEL_*` and `KELSON_*` become `EGHIL_*`.
- **Project file.** `kelson.toml` becomes `eghil.toml`.
- **Published crate.** `kelson` becomes `eghil`; no version of the old name was
  ever published, so no deprecation release is owed.

Two surfaces get a **one-release compatibility fallback**, because they are
user-owned files rather than internal identifiers: the profile file (read
`eghil.toml`, fall back to `kelson.toml` with a deprecation warning) and the
environment variables (`EGHIL_*` preferred, `KEEL_*` honoured with a warning).
Everything else is a clean break.

Version becomes `0.2.0`; the CLI and ABI breaks justify it.

### 3.2 Frozen historical evidence

Renaming inside a record of a past observation makes the record lie, and the
qualification manifests hash each other in a chain. These are **excluded** from
the sweep and allowlisted in the name gate:

- `KF18/19/20/21/22-SHA256-MANIFEST.txt` (chained digests)
- `_KELSON-UNIFIED-FRAMEWORK-AUDIT-V4-FULL/**` (30 files, ~230k occurrences)
- `docs/audits/**` (447 files, including forensic snapshots and `RAW-EVIDENCE/`)
- `docs/refactor/P0/RF08-PACKAGE-EVIDENCE.json`
- `docs/architecture/constitution/v2/package-ownership.csv` (signed snapshot;
  regenerate as a new version, never edit in place)

The boundary is a rule, not a list: **a document that reports what was measured is
frozen; a document that instructs what to build is renamed.**

### 3.3 Supersession

This record supersedes the naming half of ADR-0022 §3 ("directories and packages
become `keel-*`, the `[lib] name` follows in W16"). ADR-0022's structural content
—the stage plan, the coverage/uniqueness/freshness gate, the topology-class
freeze— remains in force and is what the rename manifest continues to enforce. It
also supersedes ADR-P0-01's "supported dependency is `framework/keel`" on the
name alone; the one-facade decision stands.

## 4. Alternatives considered

| Alternative | Rejected because |
|---|---|
| Keep `keel`, rename only `kelson` → `keel` | Leaves three names collapsing to two, and the docs.rs page (`keel`) still differs from the CLI (`kelson`) |
| One source crate, delete `platform/` | Discards 265k of 421k lines of working implementation and the topology `dep-rules`/`classes`/`graph-coverage` enforce |
| Keep publishing 66 crates, fix only the claim | Keeps the claim true by weakening it, when the packaging machinery to do better already exists and is tested |
| Rename evidence artifacts too | Invalidates the KF18→KF22 hash chain and makes historical audit findings unfalsifiable |
| No compatibility fallback at all | The profile file and env vars are user-authored across deployment environments; a hard cutover breaks running systems for a cosmetic gain |

## 5. Acceptance

1. `git grep -i -E 'kelson|keel'` returns only §3.2 allowlist paths.
2. `cargo xtask publish --dry-run` selects exactly one crate, `eghil`.
3. A gate fails if the publishable set exceeds one.
4. `just fuse-check` byte-identical; `just fuse-verify` compiles the fused crate.
5. `eghil new` generates a project that `cargo check`s naming only `eghil`.
6. `dep-rules`, `classes`, `graph-coverage`, `surface`, `rename-plan`,
   `name-inventory` all green (the two pre-existing failures at `7962b4d` are
   fixed or re-baselined, not inherited silently).

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-11 | 1.0.0 | Record created at commit `7962b4d` |
