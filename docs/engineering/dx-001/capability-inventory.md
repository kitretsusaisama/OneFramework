---
doc_id: KELSON-QA-006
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
| `CLI-ABOUT` | kelson about | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-AGENT-LIST` | kelson agent:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-CHECK` | kelson check | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-CONFIG-SHOW` | kelson config:show | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DATA-CATALOG` | kelson data:catalog | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DATA-PRODUCTS` | kelson data:products | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DEV` | kelson dev | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-DOCTOR` | kelson doctor | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EDGE-LIST` | kelson edge:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EVENT-REPLAY` | kelson event:replay | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXPLAIN` | kelson explain | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXTENSION-INSPECT` | kelson extension:inspect | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXTENSION-LIST` | kelson extension:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-EXTENSION-PERMISSIONS` | kelson extension:permissions | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-GENERATION-LIST` | kelson generation:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-INFRA-INVENTORY` | kelson infra:inventory | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-INFRA-PROVIDERS` | kelson infra:providers | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-LINEAGE-TRACE` | kelson lineage:trace | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-AGENT` | kelson make:agent | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-CONTRACT` | kelson make:contract | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-CONTROLLER` | kelson make:controller | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-EVENT` | kelson make:event | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-FORM` | kelson make:form | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-JOB` | kelson make:job | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MCP` | kelson make:mcp | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MIDDLEWARE` | kelson make:middleware | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MIGRATION` | kelson make:migration | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MODEL` | kelson make:model | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-MODULE` | kelson make:module | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-POLICY` | kelson make:policy | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-SEEDER` | kelson make:seeder | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-TEST` | kelson make:test | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MAKE-TOOL` | kelson make:tool | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MIGRATE-ROLLBACK` | kelson migrate:rollback | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MIGRATE-STATUS` | kelson migrate:status | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-MISSING-KELSON-BUILD` | kelson build (§9.4) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson build is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-BUILD-RELEASE` | kelson build --release (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson build --release is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-DEPLOY` | kelson deploy (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson deploy is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-DOCTOR-PRODUCTION` | kelson doctor --production (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson doctor --production is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-MIGRATE-RUN` | kelson migrate run (§9.4) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson migrate run is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-RELEASE-BUILD` | kelson release build (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson release build is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-RELEASE-CHECK` | kelson release check (§9.5) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson release check is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-TEST` | kelson test (§9.4) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson test is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-UPGRADE-CHECK-PLAN-APPLY-VERIFY` | kelson upgrade check|plan|apply|verify (§33.2) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson upgrade check\|plan\|apply\|verify is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-MISSING-KELSON-VERSION` | kelson --version (§9.1) | `NOT_IMPLEMENTED` | cli | CLI/tooling | kelson --version is not dispatched by tooling/kelson-cli/src/main.rs. |
| `CLI-NEW` | kelson new | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-PLACEMENT-EXPLAIN` | kelson placement:explain | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-QUERY-EXPLAIN` | kelson query:explain | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-QUEUE-WORK` | kelson queue:work | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-RELEASE-INSPECT` | kelson release:inspect | `IMPLEMENTED_UNVERIFIED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-ROLLOUT-ROLLBACK` | kelson rollout:rollback | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-ROLLOUT-STATUS` | kelson rollout:status | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-ROUTE-LIST` | kelson route:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-SERVE` | kelson serve | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-TOOL-LIST` | kelson tool:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-WORKER-DRAIN` | kelson worker:drain | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
| `CLI-WORKFLOW-LIST` | kelson workflow:list | `NOT_IMPLEMENTED` | cli | CLI/tooling | Status read from the CLI catalogue (`catalog.rs`), which a drift test guards. |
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
| `SDK-FACADE` | Public facade (`keel`) re-export surface | `IMPLEMENTED_UNVERIFIED` | sdk | SDK/facade | 61 root `pub use` blocks. |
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
