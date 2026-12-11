---
doc_id: EGHIL-SPEC-001
title: Technical Specifications Index
document_type: index
domain: specification

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture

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
  - specs/release/release-manifest.schema.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Technical Specifications Index

Where normative contracts live. **Most of the `specs/` tree is empty** — this
page records exactly which contracts exist and which are declared but absent.

## 1. What exists

| Path | Kind | Status |
|---|---|---|
| `specs/release/release-manifest.schema.json` | JSON Schema | present |
| `specs/release/install-manifest.schema.json` | JSON Schema | present |
| `specs/release/sbom-policy.schema.json` | JSON Schema | present |
| `specs/release/signature-envelope.schema.json` | JSON Schema | present |
| `specs/release/channel-promotion.schema.json` | JSON Schema | present |
| `specs/release/uninstall-ownership.schema.json` | JSON Schema | present |

Six schemas, all for the release and supply chain. They are the only normative
machine-readable contracts in `specs/`.

## 2. What does not exist

| Declared directory | Contents |
|---|---|
| `specs/architecture/` | `.gitkeep` only |
| `specs/runtime/` | `.gitkeep` only |
| `specs/security/` | `.gitkeep` only |
| `specs/contracts/` | `.gitkeep` only |
| `specs/compatibility/` | `.gitkeep` only |
| `specs/build-system/` | `.gitkeep` only |
| `specs/ADR/` | **does not exist** — see [ADR register](../architecture/adr-register.md) |

`tools/ci/adr-index.sh` gates on `specs/ADR/README.md`. That gate would fail
immediately if anything ran it, which nothing does.

## 3. Where the real contracts are

The absence of `specs/` content does not mean there are no contracts. They live
elsewhere, and these are authoritative:

| Contract | Authoritative location |
|---|---|
| Workspace membership | `Cargo.toml` |
| Dependency allow-lists and topology | `deps-policy.toml` |
| Public API surface and stability tiers | `platform/eghil-contracts/api-registry.toml` |
| Documentation claims | `claims.toml` |
| Unsafe sites | `conformance/unsafe-inventory.toml` |
| Release and supply chain | `specs/release/*.schema.json` |
| Acceptance gates | `conformance/acceptance-matrix.csv` (contradicted — see §4) |
| Database schema | `database/migrations/` |
| Module ABI | `packages.toml` + `tooling/eghil-module-marker/module.toml` |

[Source Authority](../governance/source-authority-register.md) is the complete
map.

## 4. The one contract that cannot be relied on

`conformance/acceptance-matrix.csv` is named as the acceptance-gate authority.
Its 69 rows all read `PASSED` with no commit, command, signer or timestamp, and
6 of its named evidence files are absent.

Recorded as `CONFLICT-001`. This programme does not edit it: rewriting another
team's gate register requires an owner.

## 5. Missing specifications

These are the normative documents the target architecture calls for and the tree
does not have. Each is registered in
`documentation-audit/documentation-gap-register.csv` with an acceptance
criterion:

| Specification | Why it matters |
|---|---|
| Error code registry (ratified) | `docs/architecture/foundation/v1/error-code-registry.csv` exists but is unowned and pre-standard |
| Configuration schema | No key/type/default reference exists |
| Protocol specifications | HTTP, realtime and MCP surfaces are undocumented |
| State machine specifications | Lifecycle transitions are described in subsystem pages, not specified |
| Compatibility contracts | No MSRV/ABI/semver policy document |
| Security contracts | Trust boundaries documented; controls not catalogued |
| Conformance requirements | Gate definitions exist; the standard for passing one does not |

## 6. What would fix this

1. Ratify an owner for `specs/`.
2. Move or link each existing authoritative contract into a `specs/` location
   **without duplicating it** — a copy is a second source of truth.
3. Author the missing specifications from source, marking each
   `SOURCE_PRESENT` until verified.
4. Wire a schema-validation gate so a schema cannot drift from the artifacts
   produced under it.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Index created at `7bf91e3` |
