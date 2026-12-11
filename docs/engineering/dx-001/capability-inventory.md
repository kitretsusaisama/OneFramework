---
doc_id: EGHIL-QA-006
title: "DX-001 capability inventory"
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

related_adrs: []
related_specs: []
related_packages: []
related_requirements:
  - RFC-DX-001
related_tests:
  - tools/dx001/capability_inventory.py
related_evidence:
  - docs/engineering/dx-001/capability-inventory.json
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 capability inventory

**GENERATED FILE — do not edit.** Produced by
`python tools/dx001/capability_inventory.py --write`. The rules are in that
script; the prose below is its output.

**The rule this inventory enforces.** A capability is `VERIFIED` only when it
names a resolvable implementation path, a resolvable evidence artifact **and** a
green test receipt. A missing receipt caps the status at
`IMPLEMENTED_UNVERIFIED` no matter how good the code is.

## Status distribution

| Status | Count |
|---|---:|
| `VERIFIED` | 1 |
| `IMPLEMENTED_UNVERIFIED` | 26 |
| `PARTIAL` | 3 |
| `DESIGN_ONLY` | 3 |
| `NOT_IMPLEMENTED` | 36 |
| `BLOCKED` | 4 |
| **total** | **73** |

## Test receipts

| Lane | Status | Exit | Passed | Failed |
|---|---|---:|---:|---:|
| `L-CLI` | PASS | 0 | 96 | 0 |
| `L-CONSUMER` | PASS | 0 | 14 | 0 |
| `L-FACADE` | PASS | 0 | 8 | 0 |
| `L-GEN` | PASS | 0 | 1 | 0 |

## Capabilities

| ID | Title | Status | Family | Owner | Blocks / reason |
|---|---|---|---|---|---|
| `APP-BOOT` | Application builder and boot path | `IMPLEMENTED_UNVERIFIED` | application | SDK/facade |  |
| `MOD-RESOLVER` | Module manifest discovery and dependency resolution | `IMPLEMENTED_UNVERIFIED` | application | Application services |  |
| `CLI-ABOUT` | eghil about | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-AGENT-LIST` | eghil agent:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-CHECK` | eghil check | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-CONFIG-SHOW` | eghil config:show | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DATA-CATALOG` | eghil data:catalog | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DATA-PRODUCTS` | eghil data:products | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DEV` | eghil dev | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DOCTOR` | eghil doctor | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EDGE-LIST` | eghil edge:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EVENT-REPLAY` | eghil event:replay | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXPLAIN` | eghil explain | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXTENSION-INSPECT` | eghil extension:inspect | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXTENSION-LIST` | eghil extension:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXTENSION-PERMISSIONS` | eghil extension:permissions | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-GENERATION-LIST` | eghil generation:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-INFRA-INVENTORY` | eghil infra:inventory | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-INFRA-PROVIDERS` | eghil infra:providers | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-LINEAGE-TRACE` | eghil lineage:trace | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-AGENT` | eghil make:agent | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-CONTRACT` | eghil make:contract | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-CONTROLLER` | eghil make:controller | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-EVENT` | eghil make:event | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-FORM` | eghil make:form | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-JOB` | eghil make:job | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MCP` | eghil make:mcp | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MIDDLEWARE` | eghil make:middleware | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MIGRATION` | eghil make:migration | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MODEL` | eghil make:model | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MODULE` | eghil make:module | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-POLICY` | eghil make:policy | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-SEEDER` | eghil make:seeder | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-TEST` | eghil make:test | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-TOOL` | eghil make:tool | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MIGRATE-ROLLBACK` | eghil migrate:rollback | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MIGRATE-STATUS` | eghil migrate:status | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MISSING-EGHIL-BUILD` | eghil build (§9.4) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil build is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-BUILD-RELEASE` | eghil build --release (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil build --release is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-DEPLOY` | eghil deploy (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil deploy is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-DOCTOR-PRODUCTION` | eghil doctor --production (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil doctor --production is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-MIGRATE-RUN` | eghil migrate run (§9.4) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil migrate run is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-RELEASE-BUILD` | eghil release build (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil release build is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-RELEASE-CHECK` | eghil release check (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil release check is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-TEST` | eghil test (§9.4) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil test is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-UPGRADE-CHECK-PLAN-APPLY-VERIFY` | eghil upgrade check|plan|apply|verify (§33.2) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil upgrade check\|plan\|apply\|verify is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-MISSING-EGHIL-VERSION` | eghil --version (§9.1) | `NOT_IMPLEMENTED` | cli | CLI/tooling | eghil --version is not dispatched by tooling/eghil-cli/src/main.rs. |
| `CLI-NEW` | eghil new | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-PLACEMENT-EXPLAIN` | eghil placement:explain | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-QUERY-EXPLAIN` | eghil query:explain | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-QUEUE-WORK` | eghil queue:work | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-RELEASE-INSPECT` | eghil release:inspect | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-ROLLOUT-ROLLBACK` | eghil rollout:rollback | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-ROLLOUT-STATUS` | eghil rollout:status | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-ROUTE-LIST` | eghil route:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-SERVE` | eghil serve | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-TOOL-LIST` | eghil tool:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-WORKER-DRAIN` | eghil worker:drain | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-WORKFLOW-LIST` | eghil workflow:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `GOV-ACCEPTANCE-MATRIX` | Acceptance gate register with resolvable evidence | `PARTIAL` | governance | QA/conformance | 69 gates, 48 marked PASSED. 21 are open. Enforced by tools/dx001/gate_evidence.py. |
| `GOV-PUBLIC-API-SPECS` | specs/public-api governance artifacts | `IMPLEMENTED_UNVERIFIED` | governance | Framework architecture |  |
| `PLAT-DATABASE` | Certified database backends | `BLOCKED` | platform | Application services | No PostgreSQL/MySQL server and no Docker on this host; backend certification cannot be executed here. |
| `PLAT-LINUX` | Linux qualification | `BLOCKED` | platform | Platform engineering | This host has no Linux execution environment: `wsl --list --quiet` returns no distributions and no Linux runner is available. |
| `PLAT-TENANCY` | Adversarial tenant-isolation qualification | `BLOCKED` | platform | Security | Requires a live database with row-level security; no database is available in this environment. |
| `PLAT-WINDOWS` | Windows qualification | `PARTIAL` | platform | Platform engineering | Builds and tests run on x86_64-pc-windows-msvc. No installer has been produced and no clean-machine installation test exists. |
| `QUAL-EXTERNAL-CONSUMER` | Out-of-tree consumer fixture (public facade only) | `VERIFIED` | qualification | QA/conformance | Passes from outside the workspace with only the two public doors. Wrote the clamp: no internal-crate imports (tools/dx001/check_consumer.… |
| `QUAL-GENERATED-APP` | Generated application builds and serves | `IMPLEMENTED_UNVERIFIED` | qualification | CLI/tooling |  |
| `REL-MANIFEST` | Release/install manifest schemas | `DESIGN_ONLY` | release | Release engineering | Schemas and validators exist; no release has ever been produced. |
| `REL-PROVENANCE` | Build provenance | `DESIGN_ONLY` | release | Release engineering |  |
| `REL-SBOM` | SBOM generation | `DESIGN_ONLY` | release | Release engineering | Generator exists; it has never produced an artifact in this tree. |
| `REL-SIGNING` | Signed release artifacts and signature verification | `BLOCKED` | release | Release engineering | No release signing key material exists in this tree, and no signing toolchain (`signtool`, `openssl`) is installed on this host. |
| `SDK-FACADE` | Public facade (`eghil`) re-export surface | `IMPLEMENTED_UNVERIFIED` | sdk | SDK/facade | 61 root `pub use` blocks. |
| `SDK-REGISTRY` | API registry with stability tiers | `PARTIAL` | sdk | Framework architecture | Registry carries 58 entries (13 stable); `cargo xtask surface` was not run in this session. |

## What this inventory does not say

- It does not say the framework is production-ready. Nothing here is
  `VERIFIED` unless all three of implementation, evidence and receipt are
  green, and the lanes above are the only runs this session recorded.
- It does not certify any database, any installer, or any Linux target:
  those are `BLOCKED` with the environment reason stated.
- It does not replace `conformance/acceptance-matrix.csv`. The matrix is the
  gate register; this is the capability register. `tools/dx001/gate_evidence.py`
  keeps the matrix honest.
