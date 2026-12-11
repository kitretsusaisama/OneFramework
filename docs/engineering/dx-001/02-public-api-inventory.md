---
doc_id: EGHIL-DX-002
title: "DX-001 02 — Public API Inventory"
document_type: audit-report
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - external-developer

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs:
  - ADR-0031
  - ADR-0052
related_specs: []
related_packages:
  - eghil
  - eghil-contracts
related_requirements:
  - RFC-DX-001
related_tests:
  - framework/eghil/src/lib.rs
related_evidence:
  - platform/eghil-contracts/api-registry.toml
  - docs/API-STABILITY.md
  - docs/APP-AUTHORING.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 02 — Public API Inventory

RFC §6 requires every package to be classified, and a developer to be able to
identify which API is safe to depend on. This is that inventory, measured
against the tree rather than against intent.

## The three doors

| Door | What it is | Who may use it |
|---|---|---|
| **Facade** | `framework/eghil` — 39 `pub use` blocks, no logic | external applications |
| **Workspace** | any `platform/eghil-*` crate named directly | workspace members only |
| **Engine/operator internals** | `eghil-postgres`, `eghil-mysql`, `eghil-integrity`, `eghil-telemetry` | **nobody outside the framework** — deliberately absent from the facade closure |

`cargo xtask surface` enforces two things: the closure fence
(`SURFACE-ENGINE-LEAK` — no engine or operator pipeline in the facade's
dependency closure) and the registry bijection (`SURFACE-REGISTRY` — a documented
export with no registry entry is refused). Both are described in
`docs/API-STABILITY.md` §2. **Neither was executed in this session.**

## Facade surface, measured

`framework/eghil/src/lib.rs` re-exports at its root:

| Category | Re-exports |
|---|---|
| Framework crates (24) | `eghil_application_host`, `eghil_caching`, `eghil_config`, `eghil_consents`, `eghil_context`, `eghil_deployment`, `eghil_elevation`, `eghil_event`, `eghil_execution`, `eghil_feature_flags`, `eghil_foundation`, `eghil_http`, `eghil_http_client`, `eghil_identity`, `eghil_jobs`, `eghil_lifecycle`, `eghil_models`, `eghil_notifications`, `eghil_ownership`, `eghil_policy`, `eghil_realtime`, `eghil_registry`, `eghil_scheduling`, `eghil_scope`, `eghil_search`, `eghil_session`, `eghil_storage`, `eghil_tenancy`, `eghil_tokens`, `eghil_views`, `eghil_wasm` |
| App-facing types | `ApplicationHost`, `Host`, `HostError`, `PLAN_ABSENT_CODE`, `CachePort`, `FrozenConfig`, `PlatformConfig`, `ExecutionContext`, `ListenerRegistry`, `OutboxPump`, `OutboxStore`, `AuthorizationRevision`, `CorrelationId`, `ExecutionId`, `ExecutionProfile`, `ExecutionProfileKind`, `FeatureRevision`, `PrincipalId`, `CsrfGuard`, `SecurityHeaders`, `PasswordParams`, `DurableJob`, `InMemoryJobStore`, `JobRegistry`, `JobStatus`, `JobStore`, `JobStoreAdmin`, `queue_restart_requested`, `BootError`, `Phase`, `Provider`, `ServiceRegistry`, `PolicyEngine`, `BroadcastHub`, `ApplicationPlan`, `MiddlewareCatalog`, `ModuleManifest`, `PlatformGraph`, `RouteSpec`, `ScheduleRegistry`, `SchedulerRunner`, `SearchEngine`, `SessionManager`, `SessionPolicy`, `SessionStore`, `StoragePort`, `TenantScope`, `WasmHandler`, `WasmPlugin`, `AppError`, `TenantId` |
| Builder | `Eghil`, `Eghil`, `PreparedEghilApplication` |
| Third-party pass-through | `axum`, `serde`, `serde_json`, `time`, `tokio`, `tower`, `uuid` |

Third-party pass-throughs carry **no tier**: their compatibility is upstream's,
and the policy neither promises nor forbids anything about them
(`docs/API-STABILITY.md` §1).

## The defect that makes the facade unusable as documented

```toml
[package]
name = "eghil"

[lib]
name = "eghil_framework"
```

Cargo links the **lib** name. An out-of-tree crate that names the package
`eghil = { path = "…/framework/eghil" }` and writes the documented
`use eghil::prelude::*;` gets:

```
error[E0433]: failed to resolve: use of unresolved module or unlinked crate `eghil`
```

Measured: 273 crates compiled out of tree, offline, including
`Compiling eghil v0.1.0`; `libkeel_framework-*.rlib` was produced. Only the
17-line consumer failed, on the name.

The correct spelling today is one of:

```toml
eghil_framework = { package = "eghil", path = "…/framework/eghil" }
```
```rust
use eghil_framework::prelude::*;
```

`docs/APP-AUTHORING.md` §0 documents this in its three-spelling table, but its
own examples and `docs/handbook/04-getting-started.md` §4.5 use `use eghil::`,
which does not compile. The documentation is internally inconsistent about the
one thing a new developer needs first.

**This inventory does not recommend renaming `[lib]`.** Renaming would break
every in-repo consumer, the conformance fixtures and the API registry in one
change. The correction is to make the documented spelling match the shipped one.

## Registry

`platform/eghil-contracts/api-registry.toml` — every public API owns a stable
API-ID with a stability tier (`stable | beta | experimental | deprecated`), the
version that introduced it, and its `surface` (`facade` or `workspace`). A
`deprecated` entry must carry at least one executable adaptation rule.

| Property | Measured |
|---|---|
| Registry present | yes, ~10 KB |
| `cargo xtask surface` run in this session | **no** |
| Facade block regenerated in this session | **no** |
| Bijection currently proven | **no** — policy exists, no result |

`docs/API-STABILITY.md` §7 already says exactly this, and the honesty is to its
credit. This inventory repeats it so nobody reads the registry's existence as a
verification.

## Workspace dependents of the facade

**Zero.** No package among the 79 workspace members depends on `eghil`
(`cargo metadata`, dependency scan). The facade is therefore never compiled by
`cargo check --workspace` as a dependency — it is compiled only as a member. Its
usability is untested by the workspace's own gates.

The only crates that consume it are three out-of-tree fixtures, of which
`conformance/sdk-fixture` is the meaningful one: 20 tests across 8 files
(authn 2, authz 4, crud 1, jobs 4, mvvc 1, outbox 1, tenancy 5, uploads 2), all
through `eghil_framework::*` and `eghil_testkit`, with **no internal-crate
imports**. That is the strongest existing evidence that the facade surface is
sufficient — and its tests were not run in this session (disk).

## Classification of the crates

| Class | Crates | Stability |
|---|---|---|
| Public stable | none yet — nothing has been released | SemVer not yet in force |
| Public experimental | the facade's `experimental` registry tier | no promise |
| Internal | the 30 `eghil_*` re-exports behind the facade | no external promise; may move |
| Test-only | `tooling/eghil-testkit` | development dependency |
| Platform extension | `eghil-wasm`, `eghil-adapter-kit` | dedicated contract, unproven |
| Deprecated | none recorded with an adaptation rule | — |

## Honest status

`SOURCE_PRESENT`. The surface is enumerated from source. The gates that would
prove it consistent (`surface`, `semver`, `dep-rules`) were not run. The
out-of-tree consumer was compiled up to the crate-name boundary and no further.
