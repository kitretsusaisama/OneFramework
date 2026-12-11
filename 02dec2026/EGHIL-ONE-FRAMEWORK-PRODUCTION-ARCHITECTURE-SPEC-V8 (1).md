# KELSON — Canonical Architecture, Repository Layout, Folder & File Specification

**Version:** 8.0  
**Date:** 29 November 2026  
**Status:** Expanded production architecture and repository structure proposal; ADR ratification, ownership approval, source migration and qualification evidence required  
**Repository baseline inspected:** `KELSON-One-Framework-Refactor-18.zip`, extracted `OneFramework-main`  
**Controlling architecture:** Layer 0 Kernel → Layer 1 Framework / Platform → Layer 2 Application  
**Developer product:** KELSON (`kelson` CLI + existing public `keel` facade + versioned application blueprints); naming policy remains an ADR decision  
**Runtime model:** Modular monolith by default; optional separated control, serving, worker and extension execution roles where justified  
**No-rebuild model:** Existing D0–D3 classification retained; each no-rebuild guarantee is measured separately; D3 native code uses normal build/release

---

**V8 research and audit addendum:** appended after V7 sections. It supplements V7 and does not claim source implementation or architecture-board ratification.

# 0. Purpose and authority

This document defines the intended architecture, physical repository organization, package ownership, file responsibilities, dependency direction, application project structure, test layout and migration strategy for KELSON.

It is based on:
1. The consolidated V6 master plan.
2. Direct inspection of the Increment 18 repository snapshot.
3. The existing root Cargo workspace, nine umbrella crates, granular `platform/keel-*` crates, public facade, CLI, templates, conformance fixtures, database assets, examples and operational documentation.

It does **not** claim that the target layout already exists. The tree below is a target organization and a migration contract.

## 0.1 Architecture decision

The only top-level logical architecture is:

```text
L2  APPLICATION
    Product-specific software built by teams
        |
        | supported public `keel` APIs
        v
L1  FRAMEWORK / PLATFORM
    Developer experience + reusable enterprise capabilities
    Runtime + adapters + no-rebuild + operations
        |
        | minimal stable contracts
        v
L0  KERNEL
    Small trusted computing base + foundational primitives
```

Separate authorities are not extra product layers:

```text
BUILD AUTHORITY       builds artifacts and emits provenance
SIGNING AUTHORITY     signs approved release metadata/artifacts
CONTROL AUTHORITY     admits desired state and coordinates rollout
SERVING AUTHORITY     executes already admitted workloads
GOVERNANCE            owns policy, ADRs, package/API approvals
```

These authorities may be separate crates, processes or services depending on deployment and threat model. They must not be collapsed into one all-powerful process.

## 0.2 Non-negotiable rules

- Do not flatten the workspace into one crate.
- Do not make every internal crate a public package.
- Do not make every logical layer a separate service.
- Do not let application code depend on private implementation crates.
- Do not move or delete packages based only on names or duplicate-file heuristics.
- Do not put business concepts, HTTP, database drivers, WASM engines or provider SDKs into the Kernel.
- Do not allow a manifest declaration to grant authority.
- Do not let the serving process possess release-signing private keys.
- Do not mutate an active runtime generation in place.
- Do not claim no-rebuild for arbitrary native Rust code.
- Do not mark a folder “complete” because it exists; require code, tests, ownership, docs and runtime evidence.

---

# 1. Repository baseline: what exists in Increment 18

The inspected root workspace contains:
- `crates/kernel`
- `crates/runtime`
- `crates/platform-services`
- `crates/application`
- `crates/build`
- `crates/control`
- `crates/release`
- `crates/adapters`
- `crates/testkit`
- `framework/keel`
- `platform/keel-*` granular packages
- `tooling/kelson-cli`, `tooling/keel-templates`, `tooling/keel-testkit`, `tooling/keel-console`
- `automation/keel-analyzer`, `automation/keel-codegen`
- `conformance/`
- `database/`
- `examples/`
- `your-app/`
- `specs/`, `docs/`, `runbooks/`, `trust/`, `install/`, `xtask/`, `tools/`, `scripts/`, `fixtures/`, `fuzz/`, `benchmarks/`, `reports/`, `artifacts/`.

The root `Cargo.toml` currently uses resolver 2, explicit workspace members and exclusions, edition 2021 and `rust-version = 1.92` in the inspected snapshot. The workspace comments explicitly state that membership is not publication approval and that `framework/keel` plus the API registry are the intended public surface.

The existing workspace has nine umbrella integration packages. The current `crates/kernel` source contains more than foundational primitives: it includes `agent`, `data`, `domain`, `extension`, and `infra` modules in addition to cancellation, clock, digest, error, identity, lifecycle, limits and version. Those modules require a file-by-file ownership review against the narrow Kernel contract. They must not be moved blindly.

The existing `crates/runtime` already contains runtime engine, request pipeline, routing, generation, component, job, query and WASM-related code. `crates/platform-services` contains identity, authorization, events, jobs, configuration, connectors, governance, data, notifications, AI and other reusable service implementations. The `framework/keel` facade currently has `src/lib.rs` and `src/builder.rs`. The CLI currently has `main.rs`, `lib.rs`, `generator.rs`, `starter.rs` and `upgrade.rs`. The templates currently have project and starter templates.

**Interpretation:** the repository already has many of the right building blocks. The principal task is to establish canonical ownership and integration, not to create parallel replacements.

---

# 2. Target repository top-level layout

The recommended near-term target keeps the existing root paths to minimize migration risk. It introduces clear subdirectories and naming contracts rather than performing a mass directory rewrite.

```text
kelson/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── rustfmt.toml
├── clippy.toml
├── deny.toml
├── .cargo/
│   └── config.toml
├── .config/
│   └── nextest.toml
├── .github/
│   ├── CODEOWNERS
│   ├── workflows/
│   ├── ISSUE_TEMPLATE/
│   └── pull_request_template.md
├── framework/
│   └── keel/                       # one public Rust facade
├── crates/
│   ├── kernel/                     # L0 umbrella / TCB integration
│   ├── runtime/                    # L1 execution/runtime umbrella
│   ├── platform-services/          # L1 reusable capabilities
│   ├── application/                # L1 app-host/composition integration
│   ├── adapters/                   # L1 provider implementations
│   ├── testkit/                    # L1 developer/test support
│   ├── build/                      # build authority integration
│   ├── release/                    # release/signing integration
│   └── control/                    # control authority integration
├── platform/
│   ├── keel-core/                  # candidate foundational contract seam
│   ├── keel-context/
│   ├── keel-contracts/
│   ├── keel-lifecycle/
│   ├── keel-validation/
│   ├── keel-composition/
│   ├── keel-application-host/
│   ├── keel-engine/
│   ├── keel-command/
│   ├── keel-query/
│   ├── keel-transaction/
│   ├── keel-identity/
│   ├── keel-policies/
│   ├── keel-tenancy/
│   ├── keel-sessions/
│   ├── keel-tokens/
│   ├── keel-scopes/
│   ├── keel-ownership/
│   ├── keel-elevation/
│   ├── keel-integrity/
│   ├── keel-audit/
│   ├── keel-entities/
│   ├── keel-events/
│   ├── keel-jobs/
│   ├── keel-scheduler/
│   ├── keel-pipeline/
│   ├── keel-wasm/
│   ├── keel-contract/
│   ├── keel-sdk/
│   ├── keel-registry/
│   ├── keel-runtime-control/
│   ├── keel-runtime-data-plane/
│   ├── keel-deployment/
│   ├── keel-http/
│   ├── keel-http-client/
│   ├── keel-views/
│   ├── keel-realtime/
│   ├── keel-cache/
│   ├── keel-storage/
│   ├── keel-search/
│   ├── keel-notifications/
│   ├── keel-logging/
│   ├── keel-metrics/
│   ├── keel-tracing/
│   ├── keel-telemetry/
│   ├── keel-mcp/
│   ├── keel-agents/
│   ├── keel-tools/
│   ├── keel-client/
│   ├── keel-configuration/
│   ├── keel-feature-flags/
│   ├── keel-export/
│   ├── keel-buffer/
│   ├── keel-adapter-kit/
│   └── keel-repo-*/                 # product-specific repositories must be reviewed
├── tooling/
│   ├── kelson-cli/
│   ├── keel-templates/
│   ├── keel-testkit/
│   ├── keel-console/
│   └── keel-module-marker/
├── automation/
│   ├── keel-analyzer/
│   └── keel-codegen/
├── control-plane/                  # optional future process packaging, not new layer
├── serving/                        # optional future host binaries, not new layer
├── build-system/                   # optional isolated build workers
├── distribution/
│   ├── manifests/
│   ├── package-manager/
│   ├── containers/
│   ├── offline-bundles/
│   └── release-channels/
├── applications/
│   ├── reference/
│   │   ├── minimal/
│   │   ├── api/
│   │   ├── saas/
│   │   ├── worker/
│   │   ├── modular-monolith/
│   │   ├── workflow/
│   │   └── enterprise/
│   └── fixtures/
├── examples/
│   └── ...                           # compatibility aliases during migration
├── conformance/
│   ├── architecture/
│   ├── public-api/
│   ├── adapters/
│   ├── runtime/
│   ├── extensions/
│   ├── security/
│   ├── database/
│   ├── host-fixture/
│   ├── sdk-fixture/
│   ├── upgrade-fixture/
│   └── fixtures/
├── database/
│   ├── migrations/
│   ├── migrations-mysql/
│   ├── migrations-pairs/
│   ├── tenant-migrations/
│   ├── tenant-migrations-mysql/
│   ├── rls/
│   ├── provisioning/
│   └── seeds/
├── specs/
│   ├── architecture/
│   ├── contracts/
│   ├── runtime/
│   ├── security/
│   ├── compatibility/
│   ├── build-system/
│   ├── release/
│   └── adr/
├── docs/
│   ├── getting-started/
│   ├── concepts/
│   ├── guides/
│   ├── reference/
│   ├── developer-guide/
│   ├── architecture/
│   ├── security/
│   ├── operations/
│   ├── deployment/
│   ├── compatibility/
│   ├── migration/
│   ├── decisions/
│   ├── audits/
│   └── refactor/
├── runbooks/
│   ├── deployment/
│   ├── database/
│   ├── security/
│   ├── release/
│   ├── recovery/
│   ├── capacity/
│   └── incident-response/
├── trust/
│   ├── roots/
│   ├── policies/
│   ├── examples/
│   └── test-fixtures/
├── install/
│   ├── windows/
│   ├── macos/
│   ├── linux/
│   ├── scripts/
│   └── tests/
├── config/
│   ├── profiles/
│   ├── schemas/
│   └── examples/
├── resources/
│   ├── views/
│   ├── assets/
│   └── schemas/
├── routes/                          # remove only after ownership review
├── fixtures/
│   ├── schemas/
│   ├── policies/
│   ├── events/
│   ├── applications/
│   ├── releases/
│   └── manifests/
├── fuzz/
│   ├── fuzz_targets/
│   └── corpus/
├── benchmarks/
│   ├── micro/
│   ├── macro/
│   ├── workloads/
│   └── baselines/
├── tools/
│   ├── ci/
│   ├── generators/
│   ├── validators/
│   ├── analyzers/
│   └── benchmarks/
├── scripts/
├── xtask/
├── reports/
├── artifacts/
├── Dockerfile
├── docker-compose.yml
├── docker-compose.test.yml
├── justfile
├── README.md
├── CONTRIBUTING.md
├── SECURITY.md
├── GOVERNANCE.md
├── CHANGELOG.md
├── LICENSE-APACHE
└── LICENSE-MIT
```

### 2.1 What is target-only?

The following are organizational targets, not claims that these directories exist today:
- `control-plane/`
- `serving/`
- `build-system/`
- `distribution/`
- `applications/reference/`
- the proposed normalized subdirectories under `conformance/`, `docs/`, `specs/`, `install/`, `benchmarks/` and `tools/`.

Create them only when there is a real owner and content to put there. Avoid empty directories.

### 2.2 Why keep `crates/`, `platform/` and `framework/`?

- `framework/keel` is the public facade.
- `crates/` holds canonical umbrella integration packages and authority-specific packages.
- `platform/` holds granular implementation packages while the workspace is being consolidated.
- This avoids a risky mass move of dozens of crates and preserves current build paths.
- Later physical moves require an ADR, package path migration, lockfile/build validation and rollback plan.

---

# 3. Layer 0 — Kernel architecture and file structure

## 3.1 Kernel responsibility

The Kernel is the smallest trusted computing base. It contains foundational values and contracts only.

It owns:
- strongly typed identifiers;
- error categories and stable error codes;
- time/deadline and cancellation primitives;
- minimal lifecycle transition vocabulary;
- resource-budget value types;
- canonical digest and version primitives;
- correlation/operation context identifiers;
- opaque capability references and request vocabulary;
- minimal stable contract traits.

It does not own:
- HTTP, database, cache, broker or cloud drivers;
- identity protocols, sessions, OAuth/OIDC or password management;
- policy evaluation or authorization decisions;
- tenancy policy or tenant lookup;
- application host, DI container or scheduler;
- WASM engine, module registry or artifact distribution;
- control-plane services or signing keys;
- business domain models.

## 3.2 Target Kernel package

```text
crates/kernel/
├── Cargo.toml
├── README.md
├── CHANGELOG.md
├── src/
│   ├── lib.rs
│   ├── id/
│   │   ├── mod.rs
│   │   ├── opaque.rs
│   │   ├── operation.rs
│   │   ├── generation.rs
│   │   └── correlation.rs
│   ├── error/
│   │   ├── mod.rs
│   │   ├── code.rs
│   │   ├── category.rs
│   │   └── context.rs
│   ├── time/
│   │   ├── mod.rs
│   │   ├── clock.rs
│   │   ├── deadline.rs
│   │   └── duration.rs
│   ├── cancellation/
│   │   ├── mod.rs
│   │   └── token.rs
│   ├── lifecycle/
│   │   ├── mod.rs
│   │   ├── state.rs
│   │   ├── transition.rs
│   │   └── invariant.rs
│   ├── resource/
│   │   ├── mod.rs
│   │   ├── budget.rs
│   │   ├── limit.rs
│   │   └── accounting.rs
│   ├── digest/
│   │   ├── mod.rs
│   │   ├── canonical.rs
│   │   └── content.rs
│   ├── version/
│   │   ├── mod.rs
│   │   ├── semantic.rs
│   │   └── revision.rs
│   ├── context/
│   │   ├── mod.rs
│   │   └── operation_context.rs
│   └── capability/
│       ├── mod.rs
│       ├── id.rs
│       └── request.rs
├── tests/
│   ├── primitive_invariants.rs
│   ├── lifecycle_invariants.rs
│   ├── time_and_deadline.rs
│   ├── digest_canonicalization.rs
│   ├── identifier_validation.rs
│   └── public_contract_stability.rs
├── benches/
│   ├── id_hot_path.rs
│   ├── context_hot_path.rs
│   └── digest_hot_path.rs
└── README.md
```

This is the target semantic organization. Existing `identity/`, `limits/`, `domain/`, `data/`, `extension/`, `infra/` and `agent/` modules must be reviewed and mapped individually. Do not rename modules just to match this tree. Move only code that satisfies Kernel ownership tests.

## 3.3 Kernel file responsibilities

| File | Responsibility | Must not contain |
|---|---|---|
| `lib.rs` | curated exports, crate-level lint policy | feature orchestration |
| `id/opaque.rs` | opaque strongly typed ID primitive | user/tenant authorization |
| `id/operation.rs` | operation identifier | operation business service |
| `error/code.rs` | stable error code representation | HTTP status or retry logic |
| `error/context.rs` | safe source-independent context | secrets or transport response |
| `time/clock.rs` | clock abstraction/value contract | timer thread or scheduler |
| `time/deadline.rs` | monotonic deadline semantics | distributed lease renewal |
| `cancellation/token.rs` | cooperative cancellation primitive | job supervisor |
| `lifecycle/state.rs` | small state vocabulary | app boot orchestration |
| `lifecycle/transition.rs` | transition validation primitives | fleet rollout |
| `resource/budget.rs` | typed budget values | OS/container enforcement |
| `digest/canonical.rs` | canonical digest inputs/encoding | signing private key |
| `version/semantic.rs` | semantic version value | release channel service |
| `capability/request.rs` | capability request representation | grant issuance or policy decision |

## 3.4 Kernel dependency policy

- Prefer standard library/core types.
- Avoid async runtime dependency in the kernel.
- Avoid database/network/serialization framework dependencies unless a contract absolutely requires a narrowly scoped representation.
- No provider-specific error types.
- No global mutable state.
- No ambient authority.
- No hidden I/O.
- Avoid allocations in hot paths where practical and benchmarked.
- Any unsafe code requires explicit owner, invariant, safety comments, Miri/fuzz coverage where applicable and governance approval. Workspace `unsafe_code = forbid` remains the default.

---

# 4. Layer 1 — Framework / Platform architecture

The Framework is the product developers install and use. It provides the stable facade, CLI, application host, capabilities, adapters, runtime, testkit and deployment lifecycle.

## 4.1 Framework capability domains

```text
FRAMEWORK / PLATFORM
├── Public API
│   └── keel facade
├── Developer Experience
│   ├── CLI
│   ├── project generator
│   ├── module generator
│   ├── config schema/completion
│   └── diagnostics
├── Application Composition
│   ├── composition root
│   ├── dependency resolution
│   ├── module registry
│   ├── lifecycle coordinator
│   └── application host
├── Request / Execution
│   ├── HTTP/API
│   ├── routing
│   ├── command/query
│   ├── middleware
│   ├── transactions
│   └── execution context
├── Enterprise Security
│   ├── identity/session/token
│   ├── authorization/policy
│   ├── tenancy/ownership
│   ├── elevation/delegation
│   ├── audit/integrity
│   └── secret/key adapters
├── Data
│   ├── models/schema
│   ├── repositories
│   ├── migrations
│   ├── PostgreSQL/MySQL adapters
│   ├── cache/search/storage
│   └── data governance
├── Durable Execution
│   ├── events/outbox/inbox
│   ├── jobs/workers
│   ├── scheduler
│   ├── workflows/sagas
│   └── retry/idempotency
├── Extension / No-rebuild
│   ├── manifest and registry
│   ├── WASM host
│   ├── ABI/WIT contracts
│   ├── capability mediation
│   ├── generation manager
│   └── activation/drain/rollback
├── Operations
│   ├── logging/metrics/tracing
│   ├── health/readiness
│   ├── configuration/secrets
│   ├── backup/recovery
│   └── SLO/diagnostics
├── Adapters
│   ├── database
│   ├── cache
│   ├── messaging
│   ├── storage
│   ├── identity
│   └── deployment
└── Authorities
    ├── build
    ├── release/signing
    └── control/fleet
```

## 4.2 Public facade structure

```text
framework/keel/
├── Cargo.toml
├── README.md
├── CHANGELOG.md
├── src/
│   ├── lib.rs
│   ├── prelude.rs
│   ├── app/
│   │   ├── mod.rs
│   │   └── builder.rs
│   ├── config/
│   │   └── mod.rs
│   ├── http/
│   │   └── mod.rs
│   ├── data/
│   │   └── mod.rs
│   ├── identity/
│   │   └── mod.rs
│   ├── security/
│   │   └── mod.rs
│   ├── tenancy/
│   │   └── mod.rs
│   ├── events/
│   │   └── mod.rs
│   ├── jobs/
│   │   └── mod.rs
│   ├── workflows/
│   │   └── mod.rs
│   ├── extensions/
│   │   └── mod.rs
│   ├── observability/
│   │   └── mod.rs
│   ├── testing/
│   │   └── mod.rs
│   └── error.rs
├── tests/
│   ├── facade_public_api.rs
│   ├── facade_feature_matrix.rs
│   ├── no_private_crate_leakage.rs
│   └── external_consumer_compile.rs
└── examples/
    ├── minimal.rs
    ├── api.rs
    └── modular_app.rs
```

Rules:
- The facade re-exports curated stable APIs only.
- It must not expose every internal type.
- Its feature flags must be documented and tested.
- Application developers use `keel::...` paths by default.
- Private implementation crates may be split/renamed without breaking applications if the public API contract remains compatible.
- Facade integration tests must compile an external consumer that is not a workspace member.

## 4.3 Umbrella crate responsibilities

### `crates/runtime`

Owns runtime orchestration and execution integration:
- request pipeline;
- execution dispatcher;
- generation lifecycle and pinning;
- component loader/registry integration;
- serving host integration;
- worker execution;
- runtime-level resource governance.

It must not own:
- application-specific business rules;
- release private keys;
- control-plane signing authority;
- database provider implementation where that belongs in adapters.

### `crates/platform-services`

Owns reusable enterprise capabilities:
- identity integration services;
- authorization and policy services;
- tenancy service integration;
- events/jobs/workflow services;
- configuration;
- connectors;
- governance;
- notifications;
- data governance;
- AI/tool service integration.

It must not become a miscellaneous dumping ground. Every module must have a capability owner, contract, dependencies, tests and API status.

### `crates/application`

Owns the framework's application-host/composition integration, not product-specific customer applications:
- application builder;
- composition root;
- module assembly;
- provider selection;
- startup/readiness/shutdown orchestration;
- application-level configuration validation.

If the name causes confusion with Layer 2 applications, record a rename ADR before changing it. Do not rename solely for aesthetics.

### `crates/adapters`

Owns provider-specific implementations:
- PostgreSQL and MySQL;
- cache providers;
- message brokers;
- object storage;
- external identity providers;
- distributed coordination;
- deployment infrastructure.

Adapters implement framework-owned ports and pass conformance tests.

### `crates/testkit`

Owns reusable test support:
- deterministic clock;
- fixtures;
- fake adapters;
- fault injection;
- conformance harness;
- app harness;
- test assertions.

Resolve overlap with `tooling/keel-testkit` before expanding either package.

### `crates/build`

Build authority:
- build plans;
- hermetic build orchestration;
- toolchain identity;
- source and dependency attestations;
- artifact assembly;
- build logs/evidence.

Must not possess release signing authority by default.

### `crates/release`

Release authority integration:
- artifact manifest;
- SBOM reference;
- provenance verification;
- compatibility matrix;
- signature verification;
- release channel metadata;
- trust-root integration.

Private signing key custody belongs in a separate signer/KMS/HSM boundary, not in the serving host.

### `crates/control`

Control authority:
- application/node registry;
- desired state;
- rollout plan;
- approval;
- fencing;
- activation reconciliation;
- fleet convergence;
- rollback orchestration.

It may request serving changes but must not mutate process memory directly or bypass the serving admission contract.

## 4.4 Granular platform crate organization

Keep the existing `platform/keel-*` paths during migration. Classify packages by domain and ownership in `packages.toml` or the canonical package registry.

| Domain | Current packages to review |
|---|---|
| Foundation/contracts | `keel-core`, `keel-context`, `keel-contracts`, `keel-lifecycle`, `keel-validation`, `keel-contract` |
| Composition/execution | `keel-composition`, `keel-application-host`, `keel-engine`, `keel-command`, `keel-query`, `keel-transaction` |
| Security/authority | `keel-identity`, `keel-policies`, `keel-scopes`, `keel-tenancy`, `keel-sessions`, `keel-tokens`, `keel-ownership`, `keel-elevation`, `keel-integrity`, `keel-audit` |
| Data | `keel-entities`, `keel-repo-*`, `keel-cache`, `keel-storage`, `keel-search` |
| Durable execution | `keel-events`, `keel-jobs`, `keel-scheduler`, `keel-pipeline` |
| Extensions | `keel-wasm`, `keel-registry`, `keel-sdk`, `keel-contract` |
| Runtime/control | `keel-runtime-control`, `keel-runtime-data-plane`, `keel-deployment` |
| Transport | `keel-http`, `keel-http-client`, `keel-views`, `keel-realtime` |
| Observability | `keel-logging`, `keel-metrics`, `keel-tracing`, `keel-telemetry` |
| AI/tooling | `keel-mcp`, `keel-agents`, `keel-tools`, `keel-client` |
| Supporting | `keel-buffer`, `keel-export`, `keel-configuration`, `keel-feature-flags`, `keel-notifications`, `keel-adapter-kit` |

This is a first-pass domain map, not final ownership approval. Each crate needs code-level review and a single canonical owner.

---

# 5. Layer 2 — Application architecture and generated project structure

The Application layer contains the product developers build. It is a separate repository/project that depends on KELSON through the public facade.

## 5.1 Default generated project

```text
my-enterprise-app/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── keel.toml
├── application.toml
├── README.md
├── CHANGELOG.md
├── .gitignore
├── .env.example
├── src/
│   ├── main.rs
│   ├── app.rs
│   ├── interface/
│   │   ├── mod.rs
│   │   ├── http/
│   │   │   ├── mod.rs
│   │   │   ├── routes.rs
│   │   │   ├── middleware.rs
│   │   │   ├── handlers/
│   │   │   └── dto/
│   │   ├── api/
│   │   └── cli/
│   ├── modules/
│   │   ├── mod.rs
│   │   ├── customers/
│   │   │   ├── mod.rs
│   │   │   ├── domain/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── entity.rs
│   │   │   │   ├── value_objects.rs
│   │   │   │   ├── events.rs
│   │   │   │   └── rules.rs
│   │   │   ├── application/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── commands/
│   │   │   │   ├── queries/
│   │   │   │   └── services/
│   │   │   ├── ports/
│   │   │   │   ├── mod.rs
│   │   │   │   └── repository.rs
│   │   │   ├── interface/
│   │   │   │   ├── mod.rs
│   │   │   │   └── routes.rs
│   │   │   └── module.rs
│   │   └── orders/
│   │       └── ... same bounded-context shape ...
│   ├── policies/
│   │   ├── mod.rs
│   │   └── authorization/
│   ├── workflows/
│   │   ├── mod.rs
│   │   └── definitions/
│   ├── adapters/
│   │   ├── mod.rs
│   │   └── ... application-specific implementations ...
│   └── bootstrap/
│       ├── mod.rs
│       ├── composition.rs
│       ├── providers.rs
│       └── lifecycle.rs
├── config/
│   ├── schema/
│   ├── base.toml
│   ├── development.toml
│   ├── test.toml
│   └── production.toml
├── migrations/
│   ├── postgres/
│   └── mysql/
├── modules/                         # external KELSON modules if used
│   └── manifest.lock
├── tests/
│   ├── unit/
│   ├── integration/
│   ├── contract/
│   ├── architecture/
│   ├── security/
│   ├── adversarial/
│   ├── recovery/
│   └── e2e/
├── deploy/
│   ├── Dockerfile
│   ├── compose.yaml
│   ├── kubernetes/
│   └── systemd/
├── docs/
│   ├── architecture/
│   ├── decisions/
│   └── runbooks/
└── .kelson/
    ├── lock.json
    └── generated/
```

The generator must create only the folders needed for the chosen profile. A minimal project must not receive empty enterprise directories or speculative abstractions.

## 5.2 File responsibilities

| File | Responsibility |
|---|---|
| `Cargo.toml` | Application package and public KELSON dependencies |
| `Cargo.lock` | Reproducible resolved dependency graph for application/binary |
| `rust-toolchain.toml` | Pinned supported Rust toolchain |
| `keel.toml` | Product identity, profile and framework configuration |
| `application.toml` | Application module declarations and composition metadata |
| `main.rs` | Minimal process entry point; delegates to bootstrap |
| `app.rs` | Application type and top-level composition contract |
| `bootstrap/composition.rs` | Wires concrete providers to owned ports |
| `bootstrap/providers.rs` | Declares selected infrastructure providers |
| `bootstrap/lifecycle.rs` | Application startup/readiness/shutdown hooks |
| `interface/http/routes.rs` | Product HTTP route bindings |
| `interface/http/handlers/` | Transport handlers; no direct database access |
| `interface/http/dto/` | Request/response transport types |
| `modules/<name>/domain/` | Product invariants, entities, value objects, domain events |
| `modules/<name>/application/` | Product use cases and transaction orchestration |
| `modules/<name>/ports/` | Product-owned outbound interfaces |
| `modules/<name>/interface/` | Product module's inbound API/route bindings |
| `modules/<name>/module.rs` | Explicit module registration and metadata |
| `policies/` | Product-specific policy declarations, not grant authority |
| `workflows/` | Product workflow definitions |
| `adapters/` | Product-specific implementations of product-owned ports |
| `config/` | Environment configuration with schema and safe defaults |
| `migrations/` | Product schema migrations |
| `tests/` | Application-owned tests |
| `deploy/` | Deployment-specific manifests and build files |
| `.kelson/lock.json` | Resolved immutable module/provider identities; never secrets |

## 5.3 Application dependency rules

```text
Interface -> Application use cases -> Domain + Ports
Bootstrap -> Framework public API + concrete adapters
Adapters -> Ports they implement + provider SDKs
Domain -> Rust standard/core + explicitly approved domain libraries
```

Forbidden:
- domain imports HTTP framework;
- domain imports SQLx or database driver;
- handler calls repository directly;
- product code imports private KELSON implementation crates;
- application writes runtime generation pointer;
- application signs its own extension release;
- tenant ID from request automatically becomes authority;
- manifest capability request becomes permission.

---

# 6. Developer experience repository structure

```text
tooling/
├── kelson-cli/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── main.rs
│   │   ├── lib.rs
│   │   ├── cli.rs
│   │   ├── command/
│   │   │   ├── mod.rs
│   │   │   ├── new.rs
│   │   │   ├── init.rs
│   │   │   ├── dev.rs
│   │   │   ├── check.rs
│   │   │   ├── test.rs
│   │   │   ├── doctor.rs
│   │   │   ├── add.rs
│   │   │   ├── remove.rs
│   │   │   ├── generate.rs
│   │   │   ├── db.rs
│   │   │   ├── build.rs
│   │   │   ├── package.rs
│   │   │   ├── start.rs
│   │   │   ├── inspect.rs
│   │   │   ├── module.rs
│   │   │   ├── extension.rs
│   │   │   ├── release.rs
│   │   │   ├── deploy.rs
│   │   │   └── upgrade.rs
│   │   ├── project/
│   │   │   ├── discovery.rs
│   │   │   ├── manifest.rs
│   │   │   ├── lockfile.rs
│   │   │   └── workspace.rs
│   │   ├── generator/
│   │   │   ├── mod.rs
│   │   │   ├── blueprint.rs
│   │   │   ├── renderer.rs
│   │   │   ├── variable.rs
│   │   │   └── integrity.rs
│   │   ├── devloop/
│   │   │   ├── watcher.rs
│   │   │   ├── classifier.rs
│   │   │   ├── process.rs
│   │   │   └── diagnostics.rs
│   │   ├── package/
│   │   │   ├── cargo.rs
│   │   │   ├── registry.rs
│   │   │   └── compatibility.rs
│   │   ├── output/
│   │   │   ├── human.rs
│   │   │   └── json.rs
│   │   └── error.rs
│   ├── tests/
│   │   ├── cli_contract.rs
│   │   ├── clean_install.rs
│   │   ├── new_project.rs
│   │   ├── dev_loop.rs
│   │   ├── upgrade.rs
│   │   └── output_json.rs
│   └── README.md
├── keel-templates/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs
│   │   ├── catalog.rs
│   │   ├── manifest.rs
│   │   ├── integrity.rs
│   │   └── compatibility.rs
│   ├── blueprints/
│   │   ├── minimal/
│   │   ├── api/
│   │   ├── worker/
│   │   ├── saas/
│   │   └── modular-monolith/
│   └── tests/
│       ├── render.rs
│       ├── compile_generated.rs
│       └── blueprint_compatibility.rs
├── keel-testkit/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── app.rs
│   │   ├── clock.rs
│   │   ├── database.rs
│   │   ├── tenant.rs
│   │   ├── auth.rs
│   │   ├── faults.rs
│   │   ├── extensions.rs
│   │   └── assertions.rs
│   └── tests/
└── keel-console/
    ├── Cargo.toml
    └── src/
```

The tree is the intended command and module decomposition. It is not an instruction to create empty files immediately. Each command module is added when it has a real end-to-end contract and tests.

## 6.1 CLI command contract

The intended user workflow:

```bash
kelson new my-api --profile api
cd my-api

kelson doctor
kelson dev

kelson add postgres
kelson generate module billing
kelson check
kelson test

kelson build --profile production
kelson package
kelson start
```

The commands are target UX, not an assertion that they are currently all implemented.

Cargo remains the Rust package manager. `kelson add` is a validated project-aware wrapper around dependency and framework-module configuration; it must not invent a parallel dependency resolver.

---

# 7. Runtime, no-rebuild and extension folder architecture

## 7.1 Runtime source ownership

```text
crates/runtime/src/
├── lib.rs
├── bootstrap/
├── application/
├── request/
├── routing/
├── middleware/
├── execution/
├── dispatch/
├── generation/
│   ├── identity.rs
│   ├── snapshot.rs
│   ├── registry.rs
│   ├── pinning.rs
│   ├── lease.rs
│   ├── prepare.rs
│   ├── commit.rs
│   ├── drain.rs
│   └── rollback.rs
├── component/
│   ├── loader.rs
│   ├── instance.rs
│   ├── registry.rs
│   └── lifecycle.rs
├── extension/
│   ├── admission.rs
│   ├── capability.rs
│   ├── dispatch.rs
│   ├── revocation.rs
│   └── quotas.rs
├── worker/
├── scheduler/
├── query/
├── observability/
└── shutdown/
```

The existing runtime crate already has component, engine, generation, request, routing, serving, job, query and WASM modules. The target layout should be reconciled against actual modules; do not create a second generation manager or second component registry.

## 7.2 No-rebuild artifact and authority layout

```text
platform/keel-wasm/
├── Cargo.toml
└── src/
    ├── lib.rs
    ├── engine/
    ├── component_model/
    ├── abi/
    ├── validation/
    ├── sandbox/
    ├── resource_limits/
    ├── host_imports/
    ├── capability_mediation/
    ├── admission/
    └── errors/

crates/control/src/
├── desired_state/
├── extension/
├── rollout/
├── fencing/
├── fleet/
├── approval/
└── reconciliation/

crates/release/src/
├── manifest/
├── signing/
├── provenance/
├── sbom/
├── trust/
└── compatibility/
```

These directories express ownership. The runtime verifies and executes admitted artifacts; control authority coordinates desired state; release authority verifies or produces trusted release metadata. Signing private keys must remain outside the serving host.

## 7.3 D0–D3 change classes

The current repository's authoritative D0–D3 semantics must be read from its ADR/specification before changing the classifier. The developer-visible summary is:

- D0: constrained runtime data/configuration/flags/manifests.
- D1: constrained policy, decision and workflow definitions.
- D2: signed sandboxed executable components.
- D3: native host/application code requiring normal build and release.

Every update must produce a machine-readable decision record:
- detected change;
- classification and classifier version;
- host rebuild required or not;
- process restart required or not;
- service interruption expectation;
- compatibility result;
- signature/provenance status;
- requested and granted capabilities;
- target scope;
- generation before/after;
- rollback target;
- activation evidence.

No-rebuild acceptance requires unchanged host digest for supported D0/D1/D2 updates, executable dispatch after activation, safe request pinning, rollback and crash recovery. “No rebuild”, “no restart”, “no interruption” and “fleet convergence” are four separate guarantees.

---

# 8. Data and database folder architecture

```text
crates/adapters/src/
├── database/
│   ├── mod.rs
│   ├── postgres/
│   │   ├── mod.rs
│   │   ├── pool.rs
│   │   ├── transaction.rs
│   │   ├── repository.rs
│   │   ├── migration.rs
│   │   ├── rls.rs
│   │   ├── outbox.rs
│   │   ├── inbox.rs
│   │   └── recovery.rs
│   ├── mysql/
│   │   ├── mod.rs
│   │   ├── pool.rs
│   │   ├── transaction.rs
│   │   ├── repository.rs
│   │   ├── migration.rs
│   │   ├── tenant_isolation.rs
│   │   └── recovery.rs
│   ├── common/
│   │   ├── error_mapping.rs
│   │   ├── query_policy.rs
│   │   └── conformance.rs
│   └── test_support/
│
database/
├── migrations/
│   ├── postgres/
│   └── common/
├── migrations-mysql/
├── migrations-pairs/
├── tenant-migrations/
├── tenant-migrations-mysql/
├── rls/
│   ├── postgres/
│   ├── policies/
│   └── tests/
├── provisioning/
└── seeds/
```

Rules:
- Keep provider SQL and provider-specific behavior in adapters.
- Keep migration source and tenant policy source versioned and reviewable.
- Maintain PostgreSQL and MySQL migration pairs where semantic equivalence is required.
- A migration pair is not proof of equivalent locking, isolation or transaction behavior.
- Test RLS and tenant isolation against real database instances.
- Never use SQLite tests as proof of PostgreSQL/MySQL isolation.
- Migration files are immutable after release; corrections are new migrations.
- Destructive migrations require expand/migrate/verify/contract strategy and explicit approval.
- Application repositories must not bypass tenant-scoped transaction context.

---

# 9. Security and identity folder architecture

```text
platform/
├── keel-identity/
├── keel-policies/
├── keel-scopes/
├── keel-tenancy/
├── keel-sessions/
├── keel-tokens/
├── keel-ownership/
├── keel-elevation/
├── keel-integrity/
└── keel-audit/

crates/platform-services/src/
├── identity/
├── authorization/
├── governance/
├── compliance/
└── connectors/

trust/
├── roots/
├── policies/
├── examples/
└── test-fixtures/

specs/security/
├── threat-models/
├── principal-issuance/
├── authorization/
├── tenant-isolation/
├── capability-grants/
├── key-lifecycle/
├── audit/
└── extension-sandbox/
```

Security ownership rules:
- Identity proof and principal issuance must be explicit.
- Authentication is not authorization.
- Tenant selection is not tenant authorization.
- Policy evaluation and grant issuance are distinct.
- A capability request is not a grant.
- Every grant is scoped, time-bounded where appropriate, attributable, revocable and auditable.
- Serving processes receive only the authority needed to serve.
- Key material is not stored in application config, logs, manifests or source control.
- Security audit is distinct from ordinary operational logs.

---

# 10. Build, release, control and distribution structure

```text
crates/
├── build/
├── release/
└── control/

distribution/
├── manifests/
│   ├── cli/
│   ├── framework/
│   ├── runtime/
│   ├── application/
│   └── extensions/
├── package-manager/
│   ├── winget/
│   ├── homebrew/
│   ├── deb/
│   └── rpm/
├── containers/
│   ├── runtime/
│   ├── cli/
│   └── build-worker/
├── offline-bundles/
├── release-channels/
│   ├── stable/
│   ├── preview/
│   └── nightly/
└── verification/
```

Proposed responsibilities:
- `crates/build`: isolated build planning and provenance.
- `crates/release`: immutable release metadata, SBOM, provenance verification, compatibility and signature integration.
- `crates/control`: desired state, approvals, rollouts, fencing and fleet convergence.
- `distribution/`: packaging metadata and CI/release assets; not private signing keys.
- `trust/`: trust policy and public roots/test fixtures; private signing keys stay in KMS/HSM or a dedicated signing service.

---

# 11. Specifications, documentation and ADR files

## 11.1 Specifications

```text
specs/
├── architecture/
│   ├── layers.md
│   ├── dependency-rules.md
│   ├── modular-monolith.md
│   ├── package-ownership.md
│   └── application-composition.md
├── contracts/
│   ├── public-api.md
│   ├── module-contract.md
│   ├── provider-contract.md
│   ├── lifecycle-contract.md
│   └── error-contract.md
├── runtime/
│   ├── request-pipeline.md
│   ├── generation-model.md
│   ├── no-rebuild.md
│   ├── extension-abi.md
│   └── shutdown-and-drain.md
├── security/
│   ├── threat-model.md
│   ├── identity-and-principal.md
│   ├── authorization.md
│   ├── tenancy.md
│   ├── capability-grants.md
│   └── supply-chain.md
├── compatibility/
│   ├── semver.md
│   ├── rust-toolchain.md
│   ├── abi-matrix.md
│   ├── database-matrix.md
│   └── upgrade-policy.md
├── build-system/
├── release/
└── adr/
```

## 11.2 Documentation

```text
docs/
├── getting-started/
│   ├── installation.md
│   ├── create-project.md
│   ├── first-api.md
│   └── first-deployment.md
├── concepts/
│   ├── kernel-framework-application.md
│   ├── application-lifecycle.md
│   ├── modules.md
│   ├── dependency-injection.md
│   ├── tenancy.md
│   └── no-rebuild.md
├── guides/
│   ├── api/
│   ├── saas/
│   ├── database/
│   ├── identity/
│   ├── authorization/
│   ├── events/
│   ├── jobs/
│   ├── workflows/
│   ├── extensions/
│   └── deployment/
├── reference/
│   ├── cli/
│   ├── config/
│   ├── facade/
│   ├── modules/
│   └── extension-abi/
├── architecture/
├── security/
├── operations/
├── deployment/
├── compatibility/
├── migration/
├── decisions/
├── audits/
└── refactor/
```

Every page must declare the applicable framework version. Every code sample must compile in CI. Operational procedures must link to an owner and last validation date.

---

# 12. Testing and conformance file structure

```text
conformance/
├── keel-arch-validation/
├── architecture/
│   ├── dependency_direction/
│   ├── layer_boundaries/
│   ├── forbidden_imports/
│   └── package_ownership/
├── public-api/
│   ├── facade-consumer/
│   ├── semver/
│   └── feature-matrix/
├── adapters/
│   ├── postgres/
│   ├── mysql/
│   ├── cache/
│   ├── messaging/
│   └── storage/
├── runtime/
│   ├── lifecycle/
│   ├── generation/
│   ├── request-pipeline/
│   └── shutdown/
├── extensions/
│   ├── abi/
│   ├── admission/
│   ├── capability/
│   ├── resource-limits/
│   └── revocation/
├── security/
│   ├── identity/
│   ├── authorization/
│   ├── tenant-isolation/
│   ├── signing/
│   └── rollback/
├── database/
│   ├── migrations/
│   ├── transactions/
│   ├── outbox-inbox/
│   └── recovery/
├── host-fixture/
├── sdk-fixture/
├── upgrade-fixture/
└── fixtures/
    ├── compile-fail/
    ├── managed-source/
    └── hostile-modules/
```

Each suite must state:
- the invariant it proves;
- the implementation path it exercises;
- whether it is unit, integration, adversarial, chaos, performance or operational;
- required services/versions;
- expected evidence;
- known limitations.

A test name containing `enterprise`, `1000x`, `production` or `adversarial` is not evidence by itself. The test must exercise the real path and fail when the invariant is violated.

---

# 13. Cargo workspace and package naming policy

The existing workspace uses explicit members and exclusions. Preserve that policy.

## 13.1 Workspace rules

- Every source crate must be explicitly a member or explicitly excluded with a category and reason.
- Consumer fixtures must remain out-of-tree where their independence is being tested.
- WASM guests and compile-fail fixtures may have independent workspaces.
- No glob membership if repository governance tools depend on literal package paths.
- `cargo metadata --locked` is the source of truth for Cargo package graph.
- Workspace membership is not publication approval.
- Every public package must be present in a curated API/package registry.
- Every internal crate must have owner, role, layer, stability, consumers and retirement policy.

## 13.2 Package registry fields

Canonical `packages.toml` or equivalent machine-readable registry:

```toml
[[package]]
name = "kernel"
path = "crates/kernel"
layer = "kernel"
role = "trusted-foundation"
visibility = "internal"
owner = "kernel-maintainers"
stability = "restricted"
published = false
consumers = ["runtime", "platform-services", "application"]

[[package]]
name = "keel"
path = "framework/keel"
layer = "framework"
role = "public-facade"
visibility = "public"
owner = "framework-api"
stability = "stable"
published = true
```

This is an illustrative schema; implement only after checking the existing `packages.toml` format and governance tools. Do not introduce a second package registry if an authoritative one already exists.

## 13.3 Public API registry

The existing API registry under `platform/keel-contracts/api-registry.toml` is a candidate source of truth. It must identify:
- public symbols and modules;
- stability tier;
- owner;
- first version;
- deprecation state;
- replacement path;
- feature requirements;
- compatibility tests.

---

# 14. Naming and file conventions

- Rust module and file names: `snake_case`.
- Rust type names: `UpperCamelCase`.
- Public traits: capability-oriented names, not generic `Manager` unless lifecycle ownership is explicit.
- One primary responsibility per module/file; split when ownership or testability requires it.
- `mod.rs` only where consistent with the repository's module style; do not mass-convert module layout without value.
- `README.md` in every public package; internal crate README where the ownership contract is non-obvious.
- `CHANGELOG.md` for public packages.
- `Cargo.toml` must declare description, license, repository, rust-version, features and docs metadata where applicable.
- Tests use names that state invariant and scenario.
- Test fixtures must be deterministic and avoid real credentials.
- Avoid vague filenames: `common.rs`, `utils.rs`, `manager.rs`, `helpers.rs` require a clear domain-specific reason.
- Avoid giant `lib.rs` files; it should expose modules and stable exports, not hold implementation.
- No duplicate source-of-truth configuration files.
- No generated artifact committed unless intentionally versioned and reproducible.

---

# 15. Architecture dependency map

```text
                       ┌──────────────────────────────┐
                       │ Layer 2: APPLICATION         │
                       │ interface / use cases /      │
                       │ domain / product adapters    │
                       └──────────────┬───────────────┘
                                      │ public facade only
                                      v
                       ┌──────────────────────────────┐
                       │ framework/keel               │
                       │ public API + builder         │
                       └──────────────┬───────────────┘
                                      v
┌──────────────────────────────────────────────────────────────────────┐
│ Layer 1: FRAMEWORK / PLATFORM                                         │
│                                                                       │
│ composition | host | runtime | HTTP | data | identity | policy        │
│ tenancy | jobs | events | workflows | WASM | observability | adapters │
│ CLI | generator | testkit | deployment | diagnostics                 │
└──────────────────────────────┬───────────────────────────────────────┘
                               │ stable primitive contracts
                               v
                       ┌──────────────────────────────┐
                       │ Layer 0: KERNEL              │
                       │ IDs / errors / time /        │
                       │ cancellation / budgets /     │
                       │ lifecycle primitives         │
                       └──────────────────────────────┘

Separate authorities:
  build -> provenance -> signing approval -> release repository
  control -> desired state -> serving admission -> runtime generation
```

### 15.1 Three different graphs

1. Source dependency graph: Cargo packages and features.
2. Application composition graph: modules, providers, routes, handlers, workflows.
3. Runtime authority/evidence graph: principals, grants, artifacts, generations, leases and audit.

Never infer runtime authorization from source dependency or composition membership.

---

# 16. Repository migration sequence

Do not implement the target tree by moving everything at once.

## M0 — Inventory and freeze the baseline

- Record exact commit, dirty state, archive digest and toolchain.
- Capture Cargo metadata and all package manifests.
- Capture current public API registry.
- Capture package ownership and dependency graph.
- Inventory duplicate/overlapping implementations.
- Inventory all current source files in `crates/kernel`.
- Inventory existing ADRs, KF/RF acceptance and no-rebuild contracts.
- Mark each item `verified`, `unverified`, `not-run`, `blocked` or `conflicting`.

**Exit:** reproducible repository inventory.

## M1 — Ratify ownership and dependency rules

- Ratify Kernel ownership list.
- Ratify Framework package map.
- Ratify application-only code boundaries.
- Assign owners to every package.
- Resolve `crates/application` naming/role ambiguity.
- Resolve overlap between `crates/testkit` and `tooling/keel-testkit`.
- Resolve duplicate or competing lifecycle/composition registries.
- Approve facade API registry.

**Exit:** signed architecture ADR and package register.

## M2 — Kernel audit and narrowing

For every existing Kernel file:
- record purpose;
- direct/transitive dependencies;
- public symbols;
- actual consumers;
- whether it is primitive, domain model, provider, service or orchestration;
- proposed owner;
- migration plan;
- tests required.

Move only code that violates the ratified Kernel contract. Use compatibility shims where public consumers require them.

**Exit:** Kernel passes dependency and TCB gates.

## M3 — Framework canonical path

- Pick one composition root.
- Pick one application host lifecycle.
- Pick one request dispatch path.
- Pick one module registry/admission path.
- Pick one generation authority.
- Integrate capabilities through explicit ports.
- Remove duplicate implementations only after consumer migration and proof.

**Exit:** one application can boot and serve through the canonical facade.

## M4 — Application golden path

- Generate minimal API application.
- Compile from clean external directory.
- Run locally.
- Add a module.
- Add a database adapter.
- Test and build.
- Deploy a container.
- Upgrade within a supported version range.

**Exit:** no dependency on monorepo private paths.

## M5 — No-rebuild integration

- Complete D0/D1/D2 signed artifact lifecycle.
- Prove runtime dispatch.
- Prove generation pinning.
- Prove rollback and crash recovery.
- Prove host digest unchanged.
- Prove D3 native change requires build.

**Exit:** evidence-based no-rebuild qualification.

## M6 — Enterprise operations

- DB qualification.
- Tenant isolation.
- identity and authorization adversarial tests.
- durable execution recovery.
- backup/restore.
- observability and SLOs.
- capacity and performance.
- release provenance and trust rotation.

**Exit:** reference applications pass production gates.

---

# 17. File creation and deletion rules

## 17.1 Create a file only when

- an owner is assigned;
- its responsibility is unambiguous;
- it belongs to a ratified package;
- its dependency direction is allowed;
- it has tests or a defined test plan;
- it has documentation/API status;
- it does not duplicate an existing canonical implementation.

## 17.2 Do not create

- `common.rs` dumping grounds;
- duplicate `manager.rs` files for the same lifecycle;
- a second service registry;
- a second application host;
- a second module registry;
- parallel no-rebuild generation stores;
- empty placeholder crates;
- generated code committed without regeneration proof;
- separate service/process directories merely to make the architecture diagram look distributed.

## 17.3 Delete or retire only when

- no production or supported consumer imports it;
- package graph and dynamic registration paths are checked;
- tests and conformance references are migrated;
- docs/runbooks are updated;
- compatibility shim/deprecation path is addressed;
- rollback is possible;
- owner signs disposition.

---

# 18. Required acceptance criteria

## Architecture
- Kernel has no Framework/Application dependencies.
- Framework depends on Kernel through approved contracts.
- Application uses the public facade, not private implementation crates.
- Every package has owner, layer, role and stability.
- No duplicate canonical lifecycle/composition/registry authority.

## Developer experience
- CLI install is signed and verifiable on supported OSes.
- `kelson new` generates a valid standalone project.
- Generated project builds without KELSON source checkout.
- CLI commands have stable help, exit codes and JSON output.
- `kelson dev` reports the correct rebuild/restart classification.
- Templates compile in CI.

## Runtime
- One boot path and one lifecycle state machine.
- Graceful readiness, drain and shutdown.
- Bounded concurrency, memory and execution.
- Runtime generation pinning and rollback.

## Security
- No caller-created principal authority.
- No implicit tenant authorization.
- No implicit module capability grants.
- Signing authority isolated from serving.
- Revocation and rollback protection tested.

## No-rebuild
- D0/D1/D2 exact artifact contract.
- Signed artifact validation.
- ABI compatibility.
- Capability enforcement.
- Executable dispatch after activation.
- Host digest unchanged.
- Generation pinning and drain.
- Crash recovery and rollback.
- D3 native changes require normal build.

## Data
- Real PostgreSQL qualification.
- Real MySQL qualification before claiming support.
- Cross-tenant negative tests.
- Durable outbox/inbox/idempotency.
- Migration recovery and compatibility.

## Production
- SBOM and provenance.
- Signed release and trust-root rotation.
- Backup and restore test.
- SLO and capacity evidence.
- Adversarial and chaos qualification.
- Reference applications pass.

---

# 19. Recommended first implementation slice

Do not begin by rearranging hundreds of files.

The first vertical slice should be:

```text
framework/keel
    |
    v
crates/application (canonical composition/host)
    |
    v
crates/runtime (single serving path)
    |
    v
crates/kernel (minimal approved primitives)

tooling/kelson-cli
    |
    +--> tooling/keel-templates (minimal API blueprint)
    |
    +--> external generated consumer fixture
```

The test must:
1. install/use CLI from a clean environment;
2. generate a minimal application;
3. compile it without KELSON monorepo path dependencies;
4. start it;
5. serve a health endpoint;
6. execute one typed use case;
7. shut down gracefully;
8. produce a build manifest and artifact digest.

Only after this slice passes should the architecture expand into identity, tenancy, database, jobs, workflows and no-rebuild activation.

---

# 20. Final decision

KELSON's physical repository should remain a governed Rust workspace with a small Kernel, modular Framework implementation, one public facade, developer tooling, conformance assets and independent application fixtures.

The developer's generated project should be much smaller and should not expose the internal workspace topology.

The key distinction is:

- **Repository structure** optimizes ownership, engineering governance and safe evolution.
- **Public framework API** optimizes developer ergonomics and compatibility.
- **Generated application structure** optimizes product development.
- **Runtime structure** optimizes execution, security and operations.
- **Distribution structure** optimizes installation, publication and deployment.

Do not force these five concerns into the same folder hierarchy or one giant crate.

**Target outcome:** an enterprise developer installs KELSON like Laravel/Next.js, creates a clean independent application, uses the `keel` facade, and deploys it. Internally, KELSON preserves a small trusted Kernel, a modular Framework, separately governed authorities and a no-rebuild runtime that is only advertised where it has passed executable qualification.

**End of architecture and repository structure specification.**

---

# KELSON V8 — Production Architecture, Trust, Reliability and Qualification Addendum

**Research cut-off:** 29 November 2026  
**Applies to:** Increment 18 source snapshot and the V7 target architecture  
**Authority status:** Proposed; no architecture-board ratification is claimed  
**Supersession rule:** This addendum supplements V7. Where a V7 target-only folder proposal conflicts with an existing authoritative repository policy, this V8 addendum defers to the existing policy and records the required ADR. It does not silently override source manifests, policy files, signed release policy, ratified ADRs or security contracts.

> **Important:** V8 is an architecture and qualification specification. It is not evidence that current source code satisfies these requirements. “Production-ready” is an earned release state, not a document label.

## 0.3 V8 authority and evidence rules

The KELSON product architecture remains three logical layers:

- **L0 Kernel:** small, stable trusted primitives and contracts.
- **L1 Framework / Platform:** composition, runtime, data, identity, security, integration, extension, operations and developer experience.
- **L2 Application:** independently built product software consuming the supported public facade.

Build, signing, control, serving, workload identity and governance are **authorities / trust domains**, not additional application layers. They may become separate processes or services only when an explicit deployment, security or availability requirement warrants it.

V8 imposes six rules on every architecture claim:

1. **Source fact:** directly observed in a named source file or manifest.
2. **Static evidence:** produced by a source/manifest/graph checker; it does not prove compilation or runtime behavior.
3. **Compile evidence:** built with a named toolchain, target, features and lockfile.
4. **Test evidence:** exercised by named tests with recorded inputs and results.
5. **Qualification evidence:** tested against a defined operational profile, fault model and deployment topology.
6. **Production evidence:** observed in a real supported deployment, with runbooks, on-call ownership, recovery tests and security response procedures.

No state may be promoted to a stronger evidence class by wording alone. `NOT_RUN`, `NOT_ASSESSED`, `BLOCKED`, `FAIL`, `PASS_WITH_LIMITATIONS`, and `PASS` are distinct states. A weighted score must never average away a critical identity, data-isolation, integrity, or recovery failure.

---

# 21. Increment 18 source audit and governance reality

## 21.1 Audit performed for this V8 revision

The pre-Cargo guard already present in the repository was run against the extracted Increment 18 directory:

```bash
python3 scripts/kf01_architecture_guard.py \
  --report /tmp/kelson-kf01-current-audit.json \
  --dot /tmp/kelson-kf01-current-graph.dot \
  --verbose
```

The command completed with exit code `0` and status `REVIEW_REQUIRED`:

| Source-derived measure | Result | Interpretation |
|---|---:|---|
| Workspace members | 79 | Explicit Cargo workspace member paths |
| Present member manifests | 79 | All declared member manifests were found by the pre-Cargo guard |
| Explicit exclusions | 20 | Excluded fixtures/consumer projects remain separately governed |
| Package ownership rows | 79 | One registry row per member in the static scan |
| Dependency policy entries | 79 | One policy entry per member in the static scan |
| Shipped dependency edges | 725 | 342 internal and 383 external |
| Internal dependency cycles | 0 | Static graph result only |
| Unreviewed direct internal/external edges | 0 / 0 | Direct manifest edges match the existing allowlist scan |
| Accountable owner approvals | 0 of 79 | No human owner coverage was approved |
| Canonical disposition approvals | 0 of 79 | No package canonicality was approved |
| Transitional exception approvals | 0 of 16 | All 16 remain unapproved/pending |
| Historical findings with approved decisions | 0 of 7 | All seven remain pending |
| Warnings | 181 | 79 ownership + 79 canonicality + 16 exceptions + 7 findings |
| Structural blockers | 0 | This specific static guard found no structural blocker |

The report states that neither `cargo` nor `rustc` was available in the execution environment. The extracted source directory also had no `.git` metadata. Consequently:

- Cargo metadata resolution was **not run**.
- Rust compilation, Clippy, unit/integration tests and target checks were **not run**.
- Git cleanliness, branch, commit ancestry and change provenance were **not verifiable**.
- The static zero-cycle result is not a substitute for Cargo's resolved graph or the Rust topology analyzer.
- The static guard's zero structural blockers do not mean the project is production-qualified.

The machine-readable audit is a source-derived snapshot, not a signed release attestation. Re-run it against the exact canonical checkout before merging any implementation changes.

## 21.2 Existing governance is already present and must be reused

The repository already contains an architecture governance system. V8 must not create competing equivalents.

| Existing authority | Current path | V8 rule |
|---|---|---|
| Workspace membership / exclusions | `Cargo.toml` | Keep this as the source manifest authority |
| Exact direct dependency allowlist and declared topology class | `deps-policy.toml` | Do not duplicate in another policy file |
| Topology-class dependency matrix | `automation/keel-analyzer/src/lib.rs` | Do not copy its class matrix into Python or a second TOML authority |
| Pre-Cargo architecture guard | `scripts/kf01_architecture_guard.py` | Keep its scope narrow and evidence-labelled |
| Public API governance | `platform/keel-contracts/api-registry.toml` | Extend and validate this registry, not a duplicate API catalogue |
| Package ownership/disposition | `docs/architecture/constitution/v2/package-ownership.csv` | Complete this existing register through human approval |
| Finding dispositions | `docs/architecture/constitution/v2/finding-disposition.csv` | Resolve the seven findings in place |
| Transitional dependency exceptions | `docs/architecture/constitution/v2/transitional-edge-register.csv` | Resolve or renew the 16 recorded exceptions in place |
| Architecture policy / constitution | `docs/architecture/constitution/v2/architecture-policy.toml` and `ARCHITECTURE_CONSTITUTION.md` | Ratify or amend through the architecture board; do not replace by an assistant-authored policy |
| Existing P0/RF02 decisions | `docs/refactor/P0/RF02/ADRs/` | Reconcile proposal states and decision evidence before source movement |

The existing v2 constitution and KF-01 ADRs are explicitly marked draft/proposed and not ratified. Their presence is not approval. The current source scan also conflicts with stale statements in earlier governance text: the current pre-Cargo run found all 79 member manifests present, while an earlier ADR/constitution passage says `crates/build` is missing and blocks Cargo resolution. This is a **source-evidence discrepancy**, not grounds to assume Cargo now resolves. Update the historical statement only after a real `cargo metadata --locked` run and record the toolchain and lockfile result.

## 21.3 Required governance closure order

1. Reconcile source identity: branch/commit, archive digest, workspace manifest, lockfile and current file inventory.
2. Re-run the pre-Cargo guard and preserve the JSON/DOT report with source fingerprint.
3. Install/use the repository-pinned Rust toolchain and run `cargo metadata --locked`.
4. Run the Rust `keel-analyzer` and compare its resolved graph to the pre-Cargo graph.
5. Assign an accountable owner and reviewer to every package. A suggested domain is not an owner.
6. Approve exactly one disposition per package, using the existing vocabulary.
7. Resolve each of the 16 dependency exceptions: remove it with consumer evidence, or grant a narrowly scoped exception with named owner, approving ADR, expiry milestone, threat impact and removal test.
8. Resolve each of the seven historic findings with current source/test evidence.
9. Ratify the constitution only through the project’s authorized decision process.

No package renaming, mass merge, directory move or deletion is allowed before steps 1–8 produce a reviewable baseline.

---

# 22. Architecture views and separation of concerns

## 22.1 Maintain three logical layers and five orthogonal maps

The three layers are a dependency and ownership model, not a topology mandate. The architecture must additionally maintain five orthogonal maps:

1. **Capability map:** what KELSON provides and the accountable owner of each capability.
2. **Authority map:** which actor may issue identity, authorize, build, sign, activate, execute, store or audit.
3. **Data ownership map:** system of record, data classification, retention, tenant boundary, schema authority and recovery owner.
4. **Deployment map:** process roles, failure domains, trust boundaries, scaling units and network flows.
5. **Evidence map:** requirements → ADRs → code → tests → reports → release artifacts → operational controls.

Do not force these concerns into one directory hierarchy. A package may provide a capability without owning the process that deploys it. A service may execute a Framework capability without defining its contract.

## 22.2 Dependency direction

```text
L2 Product Application
   |  depends on stable public facade and declared third-party dependencies
   v
L1 Framework facade / application composition
   |  composes contracts, runtime, services and selected adapters
   +-----------------------------+
   |                             |
   v                             v
L1 Runtime + capabilities     L1 Provider adapters
   |                             |
   +-------------+---------------+
                 |
                 v
       L0 Kernel primitives/contracts
```

Normative constraints:

- Kernel has no dependency on Framework, application, transport, database driver, remote provider, runtime host, CLI or WASM execution engine.
- Domain/application policy depends on owned ports/contracts, not concrete adapters.
- Adapters depend inward on the ports they implement; business policy does not depend outward on adapters.
- Application code depends on `framework/keel` (Rust crate name `keel`) for the supported framework API. Private implementation crates are not an application SDK.
- CLI and operator tooling may depend on framework contracts and approved operator adapters; they must not become hidden runtime authorities.
- A dependency exception is explicit, owned, time-bounded and enforced by tooling.

## 22.3 Package boundaries: do not confuse package count with modularity

A package boundary is justified only when at least one is true:

- it has a different trust privilege or security review boundary;
- it has an independent lifecycle, deployment or availability boundary;
- it has a distinct adapter/port implementation;
- it must compile for a separate target or runtime;
- its API/versioning cadence differs materially;
- it has independent ownership and stable contracts;
- isolation materially improves testability or dependency governance.

Do not create crates solely for nouns, folders, code size aesthetics, or speculative future microservices. Conversely, do not merge independent authorities just to reduce the crate count.

## 22.4 Physical deployment modes

| Mode | Default | Process topology | Use when |
|---|---|---|---|
| Local development | Yes | CLI + one local application process | `kelson dev`, tests and debugging |
| Single-node modular monolith | Yes | One application host, optional local worker tasks | Most independent generated applications |
| Multi-process application | Optional | Serving and worker processes share durable contracts | Workload isolation, CPU separation, worker lifecycle or independent scaling is required |
| Fleet / multi-node | Optional | Control plane plus multiple serving/worker nodes | Multi-host rollout, availability or geographic capacity is required |
| Isolated extension execution | Security-driven | WASM sandbox or separate extension process | Untrusted/third-party module execution |

The modular monolith is the reference implementation, not a prohibition on process isolation. Every additional process creates a network, identity, deployment, observability and failure-recovery boundary that must be explicitly engineered.

---

# 23. Authority, trust boundaries and privileged operations

## 23.1 Authority matrix

| Authority | May do | Must not do |
|---|---|---|
| Build authority | Build from approved source inputs; produce digest and provenance | Sign release approval using the release trust root; activate production workloads |
| Signing authority | Sign a release/attestation after policy checks using HSM/KMS-backed or equivalently protected key material | Build arbitrary source, change serving state, or expose private keys to application hosts |
| Release policy authority | Evaluate evidence and approve release promotion | Execute tenant requests or mutate application business data |
| Control authority | Admit a verified candidate, create activation intent, issue fencing epochs, reconcile rollout and rollback | Execute arbitrary application handlers or mutate an active generation in place |
| Serving authority | Execute an admitted immutable generation within granted limits | Mint release signatures, approve its own deployment, or self-grant module capabilities |
| Workload identity authority | Attest workloads and issue short-lived workload credentials | Make application business authorization decisions by itself |
| Application authorization | Decide whether an authenticated principal may perform a specific action on a resource in a verified tenant scope | Trust an unverified user-supplied identity/tenant claim |
| Data authority | Enforce storage constraints, transactions, tenant predicates and durable records | Infer business permission solely from possession of a database identifier |
| Governance authority | Approve ADRs, package owners, public APIs and exceptions | Claim implementation or runtime proof without evidence |

A logical authority may be a module in the modular monolith during development, but the privilege boundary must remain visible in typed APIs and the production deployment. A process separation is required where the threat model depends on OS-level isolation or independent credentials.

## 23.2 Trusted context construction

The request path must construct authority in this order:

1. Receive bounded untrusted input.
2. Authenticate the credential and validate its issuer, audience, expiry, signature and revocation policy as applicable.
3. Resolve a **candidate** tenant/organization from verified routing or user input.
4. Validate the authenticated principal's membership and the tenant's status.
5. Produce an immutable, provenance-bearing execution context.
6. Authorize the exact operation and resource, including object-level authorization.
7. Apply row/data-level enforcement at the storage boundary as defense in depth.

A `tenant_id`, `user_id`, `role`, `scope`, `principal`, `policy_decision` or `capability` received from a request, JSON body, header or untrusted module is data, not authority. Trusted context constructors must not be publicly forgeable from raw strings. The context records issuer, subject, tenant, audience, authentication method/assurance, policy version, issue time, expiry, correlation IDs and relevant authorization decision provenance, without embedding secrets.

Authentication, identity resolution, tenant selection, membership validation, authorization and data isolation are separate decisions. Do not collapse them into a single middleware boolean.

## 23.3 Workload identity

User identity and workload identity have different issuers, lifetimes and audiences. Internal service-to-service identity must use authenticated workload credentials, not static shared API keys copied into application config. Evaluate SPIFFE-compatible SVIDs/Workload API and SPIRE attestation where the deployment environment supports it. KELSON should expose a provider-neutral identity port and conformance contract; it should not reimplement a CA, certificate lifecycle or platform attestation protocol without a concrete requirement.

Minimum workload identity controls:

- separate trust domains for environment/production boundaries;
- short-lived workload certificates or tokens and automatic rotation;
- audience and workload identity verification on every privileged connection;
- explicit policy for node/workload attestation and fallback behavior;
- immediate deny/re-authentication on expiry, revocation or invalid chain;
- no silent fallback to anonymous or static shared identity;
- traceable key/credential lifecycle with compromise and rotation runbooks.

## 23.4 Cross-boundary contract requirements

Every trust-boundary crossing has:

- a typed request/response contract and explicit protocol version;
- authentication and authorization requirements;
- input length, nesting, collection, decompression and execution-time bounds;
- idempotency and replay semantics where commands can be repeated;
- explicit timeout, cancellation and retry policy;
- structured error categories with safe external messages;
- security audit evidence for privileged actions;
- compatibility and negative tests;
- an observable failure mode.

Security-sensitive failure defaults to deny. Availability exceptions must be specific, justified and explicitly approved; do not silently convert a verification error into an allow.

---

# 24. Kernel: trusted computing base and source-level review

## 24.1 Kernel admission test

A type belongs in L0 only if it is a stable foundational primitive or contract with minimal dependencies, no provider-specific behavior, no orchestration, and a demonstrable need across independent Framework capabilities. “Used by many packages” is not enough: a widely used service abstraction can still belong in L1.

For each candidate item, record:

- semantics and invariants;
- dependencies and feature flags;
- public symbols and serde/wire behavior;
- all direct/transitive consumers;
- whether it can be forged by untrusted input;
- whether it owns authority or only represents data;
- test/compile-fail proof;
- migration compatibility and canonical owner.

## 24.2 Increment 18 Kernel candidate review matrix

This matrix is a review hypothesis based on the observed source paths, not an approved package disposition:

| Existing `crates/kernel/src` area | V8 review hypothesis | Required scrutiny |
|---|---|---|
| `cancellation/` | Candidate L0 primitive | Must remain runtime-agnostic; cancellation propagation and race behavior require tests |
| `clock/` and `deadline.rs` | Candidate L0 primitive | Distinguish monotonic timeout/deadline from wall-clock timestamp; never compare unrelated clock domains |
| `digest/` | Candidate L0 primitive | Canonical serialization, domain separation, algorithm agility and test vectors |
| `error/` | Candidate L0 contract | Stable error identity vs transport/storage formatting; no leaking sensitive context |
| `identity/` ID wrappers | Candidate L0 value types | IDs are not proof of identity; principal construction requires trusted issuer boundary |
| `identity/principal.rs` | Likely L1 security contract or carefully constrained L0 type | Ensure no deserialization or public constructor can mint authenticated principals |
| `limits/` | Candidate L0 numeric/resource primitives | Runtime enforcement belongs in L1; guard overflow, units and composition |
| `version/` | Candidate L0 compatibility primitives | SemVer parsing/ordering vs artifact compatibility policy; avoid conflating version types |
| `agent/` | Likely L1 identity/delegation capability | Delegation is authority and needs issuer, audience, scope, expiry and revocation semantics |
| `data/` | Likely L1 data governance/contracts | Classification may be a primitive; schema/query/identity and persistence policy are not generic TCB by default |
| `domain/` | Likely L1 domain building blocks | DDD convenience abstractions are not automatically trusted primitives; avoid framework forcing a single domain model style |
| `extension/` | Likely L1 extension contracts | Manifest/capability policy and ABI validation belong to extension governance, not Kernel execution |
| `infra/` | Likely L1 adapter/placement contracts | Placement and infra capability decisions are environment policy, not foundational kernel behavior |
| `lifecycle/` | Split required | Primitive state/envelope types may remain; provider lifecycle and application orchestration belong in L1 |

No move is authorized by this table. Inspect `Cargo.toml`, public exports, call graph, feature gates, tests and actual consumers before disposition.

## 24.3 Kernel hard limits

- No `sqlx`, ORM, HTTP framework, tracing exporter, cloud SDK, filesystem watcher, plugin runtime, WASM engine, broker client or business-service dependency.
- No hidden global mutable state or process-wide singleton.
- No environment-variable reads in core primitives.
- No direct network, filesystem or clock syscalls except behind an explicitly approved low-level abstraction.
- No panic as a normal validation/error path.
- No unsafe code by default; any exception is isolated, justified, reviewed, tested and covered by the existing unsafe inventory policy.
- No feature flag that silently pulls a provider stack into default Kernel builds.

The Kernel gate measures the actual trusted dependency closure, not the number of lines or source files. Require a generated dependency bill of materials, unsafe inventory and per-symbol consumer report for each Kernel release.

---

# 25. Contracts, module boundaries and public API

## 25.1 Contract taxonomy

KELSON must distinguish at least these contracts:

- **Domain contract:** business invariants and business-owned types.
- **Application contract:** commands, queries and use-case results.
- **Port contract:** dependency-inverted interface owned by the calling/policy side.
- **Adapter contract:** infrastructure implementation of a port.
- **Transport contract:** HTTP, CLI, webhook, event, job or MCP wire representation.
- **Extension ABI contract:** versioned module boundary with explicit host imports/capabilities.
- **Persistence contract:** transaction, serialization, schema and durability semantics.
- **Operational contract:** readiness, health, metrics, logs, tracing, lifecycle and drain.

A Rust struct must not be reused automatically as a database model, public JSON DTO, event schema, WASM ABI and authorization object. These boundaries have different compatibility and trust requirements.

## 25.2 Commands, queries and events

- Commands express intent and may mutate state. They require explicit idempotency/replay behavior where retries are possible.
- Queries are side-effect-free by contract. They can still require authorization, resource limits and bounded query cost.
- Events describe committed facts. A domain event is not published as durable external truth before the transaction that created it commits.
- Integration events have explicit schema version, producer identity, tenant/context rules, compatibility policy and delivery semantics.
- Internal in-process calls use typed Rust contracts; do not serialize every internal function call into a message or network request.

## 25.3 Error model

Errors are typed internally and mapped at system boundaries:

- validation and contract rejection;
- authentication and authorization denial;
- not found / intentionally concealed resource;
- conflict / concurrency / idempotency replay;
- rate limit / quota / capacity exhaustion;
- dependency unavailable / timeout;
- serialization / compatibility;
- integrity / signature / attestation failure;
- permanent business failure;
- transient infrastructure failure;
- internal defect.

Every error mapping must define retryability, public status/code, observability severity, audit need, and whether internal details must be redacted. Do not retry authorization denial, invalid signature, malformed request, unsupported ABI or permanent business rejection as though it were transient.

## 25.4 Public API admission

The `keel` facade is the one supported application-facing Rust boundary. Public exports need:

- stable `api_id` in the existing API registry;
- owner package and source symbol;
- stability tier (`experimental`, `beta`, `stable`, `deprecated` or existing approved vocabulary);
- introduced and minimum Rust versions;
- feature/target requirements;
- semantic compatibility tests and a compile-only downstream fixture;
- deprecation schedule and automated adaptation only if safe;
- migration guide and release-note entry.

Do not label an API `stable` because it has been exported once. Stable means KELSON will preserve compatibility within its declared SemVer/support policy and test it against consumer fixtures. Cargo SemVer checks are necessary but cannot detect every behavioral, serialization, security or performance break.

## 25.5 Compatibility envelope

A release compatibility record must state the tested combination of:

`framework version × Rust MSRV × OS/architecture × enabled feature set × database adapter/version × migration version × runtime ABI × module ABI × control protocol × configuration schema`.

Compatibility is a matrix, not a single version string. Every supported combination is tested or explicitly marked unsupported. Avoid claiming “works on all platforms” from a single Linux CI build.

---

# 26. Composition root, boot and lifecycle

## 26.1 Single canonical composition root

There is one normal application composition root. It:

1. loads bounded and validated configuration;
2. resolves and verifies module manifests;
3. validates the dependency/activation graph;
4. constructs providers and adapters;
5. validates feature and ABI compatibility;
6. derives an immutable runtime plan and deterministic plan digest;
7. verifies required secrets and workload identity dependencies;
8. runs migrations only through an explicitly authorized migration workflow;
9. starts providers in declared dependency order;
10. exposes readiness only after the runtime plan is active and all required dependencies are ready.

The public facade may make this concise, but it must call the canonical implementation. It must not create a second provider lifecycle, plan registry, module graph or activation store.

## 26.2 Lifecycle state machine

Minimum application host states:

`Created → Configured → Validated → Prepared → Starting → Ready → Draining → Stopping → Stopped`

Exceptional states:

`Failed`, `Degraded`, `RecoveryRequired`, `Quarantined`.

Every transition specifies:

- allowed source state and target state;
- preconditions and side effects;
- whether the transition is durable;
- owning authority;
- timeout and cancellation semantics;
- retry/idempotency rule;
- compensation or safe terminal state;
- emitted metric/event/audit record;
- crash points and recovery behavior.

A process must not claim Ready when required services are absent or its runtime generation is not verified. Liveness means the process can make progress; readiness means it may receive traffic. These probes must not be conflated.

## 26.3 Shutdown and drain

Graceful shutdown has a bounded, configurable deadline:

1. stop accepting new work;
2. remove readiness / stop new routing;
3. allow in-flight operations to complete within deadline;
4. cancel or hand off remaining work according to contract;
5. persist final checkpoints and leases;
6. close streams, pools and providers in reverse dependency order;
7. flush bounded telemetry and security audit buffers;
8. report clean or unclean termination.

If forced termination occurs, the system must rely on durable lease expiry, fencing and recovery—not an assumption that cleanup code always runs.

---

# 27. Runtime execution, concurrency and resilience

## 27.1 Bounded execution is mandatory

Every ingress and execution surface has limits for:

- request bytes and decompressed bytes;
- header count/size, JSON depth and collection sizes;
- concurrent requests, per-tenant work and per-principal work;
- worker queue depth and queued bytes;
- execution deadline and CPU/fuel budget where applicable;
- memory/stack limits where applicable;
- database connections and query duration;
- outbound connections, response size and total retry budget;
- event payload size and delivery lag;
- extension invocations and host-call count.

No user-controlled value can cause an unbounded queue, recursive expansion, unconstrained fan-out, unlimited retry or unbounded memory allocation. A capacity limit must have an observable rejection mode and a documented operator tuning method.

## 27.2 Admission control and backpressure

- Reject work before resource exhaustion, not after all workers are saturated.
- Apply fair scheduling across tenants and workload classes; do not let one noisy tenant consume the entire service.
- Make queue capacity and overflow policy explicit: reject, shed, defer, or spill to durable storage.
- Separate latency-sensitive request traffic from background workers when they compete for CPU, memory or pools.
- Use concurrency limits and bulkheads around slow dependencies.
- Expose saturation, queue depth, oldest item age, rejection and per-tenant fairness metrics.

## 27.3 Timeouts, cancellation, retry and circuit breakers

- Deadlines propagate across async work and provider calls; each downstream timeout is less than or bounded by the remaining parent deadline.
- Cancellation is cooperative but must be checked at safe points; cancellation does not imply that a remote side effect was rolled back.
- Retries require a classified transient error, bounded attempts/time, exponential backoff with jitter, and idempotency or deduplication.
- Use a single retry owner per boundary to avoid multiplicative retry storms.
- Circuit breakers protect the caller from repeated dependency failure; half-open probes must be bounded and coordinated.
- Do not apply blanket retries to every HTTP/DB/event failure.

## 27.4 Runtime generation invariants

- A generation is immutable after admission.
- Each operation pins exactly one generation for its lifetime.
- A request never observes a partial mix of generations.
- Activation is a state transition with durable intent, a fencing epoch and an unambiguous commit point.
- Acknowledgement loss after commit is recovered by querying durable state, not by generating a new activation identity.
- A stale controller or worker cannot commit using an older fence.
- Rollback creates/selects a previously verified generation; it does not mutate old bytes.
- Garbage collection cannot remove a generation still pinned by an operation, lease, rollback window or recovery process.

## 27.5 Distributed consistency and delivery claims

Do not claim end-to-end “exactly once” across a database, broker and arbitrary external provider unless a protocol and provider guarantee make that statement precise. The default honest model is at-least-once delivery with idempotent effect, deduplication and durable state transitions.

Every job/event/workflow contract specifies:

- stable message/operation ID;
- aggregate or partition ordering key where ordering matters;
- delivery attempt and visibility/lease semantics;
- producer commit and outbox atomicity;
- consumer inbox/dedupe transaction;
- idempotency retention window;
- max attempts, backoff and dead-letter policy;
- poison-message/manual-replay policy;
- cancellation, compensation and expiry semantics;
- replay/recovery audit evidence.

A retry must not duplicate payment, appointment, order, notification or external side effect. Where the provider lacks an idempotency key, define reconciliation and ambiguous-outcome recovery.

---

# 28. Data architecture, tenancy and database qualification

## 28.1 Database adapter contract

The PostgreSQL adapter is the reference backend only after it passes the real integration suite. MySQL is a separate backend with its own behavior and security qualification. A shared trait does not prove semantic parity.

The adapter conformance contract covers:

- transaction begin/commit/rollback behavior;
- isolation level and concurrency anomalies;
- unique constraints and conflict semantics;
- locking and lease/fencing correctness;
- migration ordering and idempotence;
- JSON/decimal/time/UUID behavior;
- pagination and cursor stability;
- connection pool cancellation/timeout/reset;
- transaction boundaries for outbox and inbox;
- RLS/tenant enforcement, where supported;
- backup/restore and point-in-time recovery assumptions.

A backend is `supported` only for the feature set whose tests pass. Feature support is declared per adapter; do not use a generic `Database` trait to imply every backend can support every feature.

## 28.2 PostgreSQL RLS requirements

For a tenant-scoped relation protected by PostgreSQL RLS:

1. Enable RLS on every protected table.
2. Use a dedicated application runtime role that does not own the table and does not have `BYPASSRLS` or superuser privilege.
3. Use a separate migration/owner role for DDL and controlled maintenance.
4. Consider `FORCE ROW LEVEL SECURITY` so table-owner access is subject to policy during ordinary operations; superusers and `BYPASSRLS` roles remain privileged and must never be application credentials.
5. Specify command-specific `USING` and `WITH CHECK` behavior, including `INSERT`, `UPDATE`, `DELETE` and upsert paths.
6. Review policy composition: permissive policies combine using OR; restrictive policies combine using AND. An accidental permissive policy can broaden access.
7. Set tenant context transaction-locally, bind values (never SQL concatenate), and clear/reset it before connection reuse.
8. Ensure every access path—ORM, raw SQL, background job, export, report, migration and admin console—uses the correct identity/tenant boundary.
9. Test with the exact non-owner runtime role, not a superuser, migration user or table owner.
10. Test both read isolation and write/check isolation, including conflict/error side channels and referential integrity behavior.

Pool safety tests must prove that request A's tenant context cannot survive a connection return and leak into request B. Also test cancellation, timeout, rollback, nested transaction and connection re-use paths.

## 28.3 Tenant isolation matrix

For each tenant strategy (shared schema + RLS, schema-per-tenant or database-per-tenant), document:

- isolation guarantees and what is not isolated;
- tenant identity resolution and authorization proof;
- data export/delete and retention;
- encryption key scope;
- backup/restore and tenant restore procedure;
- unique key and foreign key scoping;
- background job and event tenant propagation;
- search/cache/object-store namespace isolation;
- observability and support access controls;
- noisy-neighbor quotas;
- disaster recovery blast radius.

A `tenant_id` column alone is not an isolation control. Every object lookup must include resource-level authorization. Cache keys, object names, search indexes, vector namespaces and event keys are also tenant-scoped resources.

## 28.4 MySQL qualification

Do not claim PostgreSQL RLS equivalence on MySQL unless a separate enforcement model and conformance suite prove it. If application-layer predicates are used, make bypass paths explicit and test repository interfaces, raw queries, bulk updates, exports, background tasks and administrator tools. The product may declare PostgreSQL-only support for some advanced features until MySQL achieves equivalent guarantees.

## 28.5 Schema evolution and data safety

Use expand → migrate/backfill → verify → contract. The new code must tolerate both old and new schema during the compatibility window. Destructive migration is a separate controlled operation with backup, validation and rollback/forward-fix plan.

A release rollback is not automatically a database rollback. Before deployment, define whether a failed release can safely run against the migrated schema. Never roll a database back by blindly restoring an old snapshot after new writes unless data loss is explicitly accepted and authorized.

---

# 29. Security architecture and secure SDLC

## 29.1 Adopt a security profile, not a slogan

Map KELSON's application-facing security controls to OWASP ASVS 5.0.0 and API controls to the OWASP API Security Top 10 2023. Use NIST SP 800-207 for zero-trust architecture principles and NIST SP 800-218 SSDF for the secure development lifecycle. These mappings are engineering verification references, not a claim of certification or compliance.

For security-sensitive product deployments, create a control applicability matrix containing:

- control identifier and version;
- applicable component and trust boundary;
- implementation path;
- test or evidence reference;
- risk if not applicable;
- accountable security owner;
- approval/exception and review date.

Use NIST SP 800-53 Rev. 5.2.0 as an additional control catalogue where customers require enterprise control mapping; do not implement the entire catalogue indiscriminately in the core framework.

## 29.2 Required API security controls

Every API endpoint/operation needs:

- authentication and session/token validation;
- function-level and object-level authorization;
- property/field-level authorization for reads/writes;
- input schema validation and canonicalization;
- resource consumption controls and tenant quotas;
- rate limits and abuse protection;
- SSRF controls for any user-selected URL or network destination;
- safe outbound API consumption with TLS verification and bounded response parsing;
- inventory, versioning and deprecation policy;
- secure configuration defaults;
- audit of privileged/admin operations.

Do not treat UUIDs, opaque IDs or hard-to-guess URLs as authorization. Do not allow fields such as `tenant_id`, `owner_id`, `role`, `is_admin`, `price`, `status`, `verified`, `capabilities` or `policy` to become privileged through mass assignment or generic deserialization.

## 29.3 Secret and key lifecycle

- No secrets in source, generated templates, logs, panic messages, metrics labels or build artifacts.
- Use secret references and runtime secret providers; local development uses a clearly marked dev-only mechanism.
- Define owner, purpose, scope, issuance, storage, rotation, expiry, revocation, audit and compromise response for each key class.
- Separate encryption keys, signing keys, workload identity keys, database credentials and application secrets.
- Prefer HSM/KMS-backed signing roots for release operations.
- Never place release private keys in the serving host, generated app, module artifact or client installer.
- Rotation must support overlap, staged verification and emergency revocation. Document what happens to old artifacts after key rotation.

## 29.4 Audit versus diagnostic telemetry

Security audit is an independently governed record of security-relevant decisions and administrative actions. It must not be merely an application log stream. Define:

- event schema and stable audit event IDs;
- actor/workload identity and authority source;
- target object/resource and tenant context;
- action, decision and policy/version;
- timestamp source and event sequence;
- correlation/trace IDs without treating them as identity;
- integrity protection, append-only or tamper-evident guarantees;
- retention, access, export, legal hold and deletion policy;
- key rotation and verification procedure;
- failure behavior if audit persistence is unavailable.

Do not log passwords, access tokens, private keys, full sensitive payloads or unnecessary personal data. If an audit write is a precondition for a privileged operation, the operation must fail closed when the required audit durability cannot be established. For non-security diagnostics, bounded loss may be accepted by policy.

## 29.5 Extension, agent and tool security

An extension manifest declares what it requests; it does not grant authority. The host verifies the publisher, artifact digest, ABI, declared imports, policy approval and runtime profile, then grants only the capabilities allowed for that workload/tenant. Capability grants are scoped, expiring and revocable where feasible.

AI/agent tools follow the same zero-trust boundary:

- tool calls are authenticated, authorized and schema-validated;
- model output is untrusted input;
- tool results are untrusted data and cannot modify system/developer instructions or mint privileged context;
- secrets are not exposed to the model by default;
- tool arguments and result sizes are bounded;
- egress destinations are allowlisted/mediated;
- high-impact actions require explicit policy and, where required, human approval;
- tool execution is idempotent or carries a dedupe/compensation model;
- every tool invocation records caller, policy decision, tool/version, result class and execution trace.

---

# 30. No-rebuild, artifact integrity and software supply chain

## 30.1 Separate no-rebuild promises

KELSON must never use “no-rebuild” as shorthand for every operational guarantee. Record these independently:

- **NR-BUILD:** application host binary does not need to be recompiled.
- **NR-RESTART:** application process need not restart.
- **NR-INTERRUPTION:** in-flight request/operation continuity is preserved.
- **NR-FLEET:** all eligible nodes converge to the approved generation.
- **NR-ROLLBACK:** prior compatible generation can be restored under declared state/schema constraints.

Each change class declares which guarantees are offered, on which target, and with what preconditions. D0/D1/D2 may qualify only when their contracts and runtime implementation support it. D3 native code changes require normal build/release.

## 30.2 Artifact admission pipeline

```text
Source revision + lockfile + toolchain + build policy
                     |
                     v
             Isolated build worker
                     |
           artifact + SBOM + provenance
                     |
                     v
              Signing authority
                     |
         signature + attestations + policy
                     |
                     v
             OCI distribution store
                     |
                     v
           independent verification
                     |
                     v
          control-plane admission
                     |
      staged generation + health checks
                     |
            fenced activation
                     |
                     v
            serving generation
```

The serving process does not build or sign the release. The installer does not decide whether an artifact is authorized. The control plane verifies policy evidence before activation. The runtime verifies the local artifact and compatibility again at the trust boundary.

## 30.3 Required release metadata

Every distributable release/module records:

- canonical artifact digest and media/artifact type;
- source repository and immutable revision;
- build definition and builder identity;
- toolchain, target triple and relevant build flags;
- dependency lockfile digest;
- SBOM in the one declared canonical release format;
- SLSA/in-toto-compatible provenance and predicate version;
- signature/attestation identity, issuer and transparency evidence as applicable;
- ABI, host API and configuration compatibility ranges;
- capability requests and granted policy profile;
- vulnerability evaluation and exception record;
- rollout channel, release sequence and anti-rollback metadata;
- reproducibility status and evidence where required.

Use one canonical SBOM output per published release profile. Additional formats may be generated for customer tooling, but must be deterministic conversions and must not become competing sources of truth.

## 30.4 Verification policy

Before any module or runtime artifact is admitted:

1. fetch by immutable digest, not mutable tag alone;
2. verify digest and manifest structure;
3. validate the expected signature identity and OIDC issuer/key trust root;
4. validate provenance predicate, source, builder and build parameters against policy;
5. verify SBOM presence and policy;
6. verify vulnerability policy and explicit exceptions;
7. verify ABI/host API/configuration compatibility;
8. verify publisher and capability grants;
9. verify release sequence/anti-rollback state;
10. record the decision and evidence digest.

Sigstore Cosign is a candidate interoperability tool for signature/attestation workflows; KELSON's actual trust policy must pin allowed signer identities and issuers. A valid signature from an unapproved identity is still a denial.

## 30.5 Distribution

Prefer OCI-compatible registries for immutable artifact distribution where practical. Use manifest subject/referrer associations for SBOM, signatures and attestations where the registry supports the required APIs. Test registry copy, mirror, offline, garbage collection, digest preservation and referrer availability. A mirror must not silently strip required verification material.

For offline/air-gapped deployments, use a signed bundle with a manifest of all blobs, digests, dependencies, trust roots, revocation/validity policy, compatibility metadata and verification instructions. Import is an admission process, not a privileged file copy.

## 30.6 Rollback and anti-rollback

Rollback must be an authorized state transition to a previously verified compatible generation. Anti-rollback counters/epochs must stop stale or malicious downgrades while allowing an explicitly authorized disaster-recovery rollback. Define the break-glass procedure, two-person approval (where required), audit record and post-incident reconciliation. Do not destroy keys or trust roots in a way that prevents validating legitimate historical releases needed for recovery.

---

# 31. WASM and extension runtime qualification

## 31.1 Maintain ABI generations explicitly

The current source snapshot declares `wasm32-wasip1` as a target and keeps guest artifacts in package indexing. That is a WASI Preview 1 core-module path; it is not itself a WebAssembly Component Model ABI.

V8 therefore separates:

- **WASM ABI v1:** preserve the current core-module/WASI P1 contract until an explicit migration is approved and compatibility evidence exists.
- **Component ABI v2:** optional/experimental track based on Component Model + WIT with a pinned WASI feature profile.

Do not relabel v1 artifacts as components or silently switch host/guest compilers. The Component Model/WASI 0.3.x feature set is evolving; experimental features remain opt-in and cannot be a default production compatibility promise until the exact host runtime, compiler, toolchain and guest profile pass conformance.

## 31.2 Module contract

Every module has:

- immutable artifact digest and publisher identity;
- ABI major/minor and host API compatibility range;
- schema-validated manifest;
- declared imports/exports;
- requested capabilities and host-approved capability grants;
- memory, table, stack, fuel/epoch and wall-clock limits;
- filesystem/network access policy;
- deterministic or non-deterministic execution declaration;
- resource lifecycle and cancellation contract;
- error mapping and trap/quarantine behavior;
- activation/rollback compatibility metadata;
- reproducible build/provenance and adversarial test evidence.

## 31.3 Isolation requirements

- No ambient filesystem or network access.
- No implicit access to environment variables or host process memory.
- Host functions validate caller identity, grant, tenant and resource every call; validating once at load time is not sufficient for revocable authority.
- Bound memory, stack, fuel/instruction budget, wall time, host-call count, I/O and output size.
- Prevent reentrancy and callback abuse from violating host invariants.
- Quarantine a module after repeated traps or integrity violations according to policy.
- A module trap cannot corrupt the runtime generation registry or other tenants' state.
- Test resource exhaustion, malicious import behavior, malformed component metadata, stale grant, replay, trap storms and module removal while invocations are in flight.

## 31.4 Upgrade compatibility

Host and guest upgrade tests must cover:

- N-1 host with N guest where supported;
- N host with N-1 guest where supported;
- incompatible major ABI rejection;
- unknown manifest fields and extension behavior;
- resource ownership and cleanup;
- schema/config migration;
- canary activation and rollback;
- host restart/crash during staging/activation;
- deterministic artifact digest across reproducible builds.

---

# 32. Observability, SLOs and operational contracts

## 32.1 Standard telemetry model

Use OpenTelemetry as the semantic interoperability boundary for traces, metrics and logs. KELSON may provide a small native API, but exporters and storage backends remain adapters. Pin supported OTel API/SDK/OTLP and semantic-convention versions in the compatibility matrix.

Required correlation fields where applicable:

- trace ID and span ID;
- service name, version, environment and deployment instance;
- operation/request/job/module ID;
- tenant reference only when approved for telemetry and never as an unbounded label;
- runtime generation and release digest;
- bounded error classification;
- security decision/audit reference rather than raw sensitive payload.

Never place arbitrary user IDs, email addresses, raw tenant IDs, tokens, search strings, URLs containing secrets or full request bodies in metric labels. High-cardinality values belong in controlled traces/logs with redaction and retention policy, not metric dimensions.

## 32.2 Four golden signals plus platform-specific signals

Every user-facing service exposes latency, traffic, errors and saturation. Add framework-specific metrics:

- active/in-flight requests by bounded route class;
- rejection, timeout and cancellation;
- per-tenant quota and fairness decisions;
- database pool wait/usage and query latency class;
- queue depth, oldest age, retry and dead-letter counts;
- generation activation stage/duration/failure;
- current, candidate and draining generations;
- extension fuel use, traps and host-call latency;
- control-plane reconciliation lag;
- backup age and restore verification status;
- audit append/verification failures;
- release signature/provenance denials.

Metrics must describe behavior without leaking sensitive values. Every instrument has unit, type, cardinality budget, owner and alert/dashboard use.

## 32.3 Service-level objectives

No service may enter a production profile with “high availability” as an unmeasured adjective. Each deployable component has a versioned service profile defining:

- user-visible SLIs and measurement source;
- SLO target and rolling window;
- exclusions (if any) and why they are valid;
- error-budget policy and deployment freeze behavior;
- latency percentiles and workload mix;
- throughput and saturation limits;
- dependencies and dependency SLO assumptions;
- backup/restore RPO and RTO;
- security/audit durability objectives;
- support hours and incident severity model.

Targets must be chosen from product/business requirements and measured capacity, not invented as universal KELSON defaults. Before a profile is approved, run load/soak/failover tests and publish baseline. Alert on user-impacting SLO burn, not every transient low-level error. Keep successful-request latency separate from fast failures.

## 32.4 Runbook contract

Every production service has a runbook for:

- deploy, rollback and failed rollout;
- readiness/liveness and dependency outage;
- database exhaustion/slow queries/lock contention;
- queue backlog, poison jobs and stuck leases;
- key expiry/rotation/revocation;
- signing/provenance verification failure;
- generation split-brain or activation ambiguity;
- tenant isolation/security incident;
- backup restore and regional disaster;
- telemetry loss and audit pipeline failure.

Runbooks identify what the operator can safely do, what requires an approver, how to verify recovery, and how to preserve evidence. No runbook may instruct an operator to disable RLS, skip signature verification, reuse a privileged credential or bypass fencing as a routine workaround.

---

# 33. Availability, disaster recovery and data lifecycle

## 33.1 Failure model

Every capability documents its failure domains and behavior when these components are unavailable:

- application process/host;
- control plane;
- database primary/replica;
- broker or scheduler;
- object/artifact registry;
- key manager / trust service;
- identity provider;
- DNS/network/egress;
- telemetry pipeline;
- one node, one zone and one region;
- tenant-specific data or quota exhaustion.

Classify each dependency as required for readiness, required for a specific operation, optional/degraded, or irrelevant. Do not allow optional telemetry to take down ordinary requests unless audit policy makes it a required security control.

## 33.2 RPO and RTO

Each production deployment has an approved RPO and RTO for each data class and service tier. These are business commitments, not compiler defaults. Evidence includes:

- backup frequency and retention;
- backup encryption and key recovery;
- immutable/offsite copy policy;
- point-in-time recovery where supported;
- restore procedure tested on isolated infrastructure;
- integrity checks and record counts;
- application replay/reconciliation procedure;
- measured restore time;
- evidence that restored tenant isolation and permissions remain correct.

A backup is not verified until restored and checked. A database restore is not sufficient if artifact registry, signing trust roots, control-plane state or encryption keys are missing.

## 33.3 Multi-region behavior

Do not introduce multi-region active-active writes until conflict handling, transaction ownership, event ordering, fencing, failover and data residency have explicit designs. Start with a declared primary write region and a tested recovery strategy unless the product requirements justify more complexity.

## 33.4 Data retention and deletion

For every persisted data class specify owner, purpose, classification, retention period, legal hold, deletion semantics, backup expiry and export path. Security audit data, diagnostic logs, business records, identity data and telemetry have distinct retention policies. Deleting a tenant must include caches, indexes, object storage, event payloads, queued work and search/vector stores, subject to legal and recovery obligations.

---

# 34. Verification strategy and CI/CD release gates

## 34.1 Test layers

| Layer | Primary question | Evidence required |
|---|---|---|
| Static governance | Are workspace, ownership, dependencies and policy records structurally valid? | Pre-Cargo audit, source fingerprint, zero unexplained blockers |
| Cargo graph | Does Cargo resolve the intended graph with the lockfile? | `cargo metadata --locked`, Rust analyzer report |
| Compile | Do packages build for each supported target/feature set? | Clean locked build logs |
| Unit | Do local contracts and state transitions behave correctly? | Deterministic tests with boundary cases |
| Property/model | Do invariants hold across generated states/interleavings? | Proptest/model checking reports |
| Contract/conformance | Do facades/adapters/hosts preserve required semantics? | Shared conformance suite and versioned results |
| Integration | Do DB, broker, identity and runtime work together? | Real dependency/container-backed tests |
| Adversarial security | Can hostile callers bypass authorization, tenancy, limits or artifact admission? | Negative tests, fuzz findings, security review |
| Chaos/recovery | Does the system recover from crashes, partitions and ambiguous outcomes? | Fault-injection timeline and post-recovery invariant checks |
| Performance/capacity | Does workload meet the declared SLO and capacity envelope? | Reproducible benchmark/soak reports |
| Consumer | Can an external project use only the public facade? | Excluded out-of-tree consumer build and tests |
| Production readiness | Can operators deploy, observe, recover and upgrade it safely? | Runbook drills, restore evidence, release attestations and approved SLO |

## 34.2 Required baseline CI stages

1. Formatting and lint policy.
2. Pre-Cargo guard and report upload even on failure.
3. `cargo metadata --locked`.
4. Rust topology analyzer and architecture conformance tests.
5. `cargo check --locked` for supported target/feature combinations.
6. Unit and integration tests with recorded test inventory.
7. Dependency/license/advisory audit and unsafe inventory.
8. Public API surface diff and SemVer check.
9. Generated external-consumer fixture.
10. WASM guest/host conformance for supported ABIs.
11. Database adapter matrix with real PostgreSQL and separately qualified MySQL.
12. Fuzz/property/compile-fail tests on schedule and critical PR scopes.
13. Build provenance, SBOM and artifact signature verification.
14. Performance regression gate on stable runners for critical hot paths.

A failure in a required gate must fail the release candidate. Do not use `continue-on-error` or downgrade required tests to warnings to obtain a green badge. Time-consuming jobs may be scheduled or tiered, but every released candidate must have a recorded current qualification result for each required control.

## 34.3 Adversarial test catalogue

At minimum, maintain repeatable tests for:

- forged principal/tenant/role/capability in headers, JSON and deserialized internal structs;
- object-level and property-level authorization bypass;
- cross-tenant reads/writes through every adapter and background path;
- RLS owner/superuser/BYPASSRLS misconfiguration;
- connection-pool tenant context leakage;
- replayed, duplicated and out-of-order event/job delivery;
- lease expiry, stale fencing token and concurrent controller activation;
- process crash before/after every durable commit and after response loss;
- poisoned queue items and retry storms;
- malformed manifest, signature mismatch, missing provenance and revoked signer;
- anti-rollback, stale release and registry/referrer loss;
- malformed WASM import/manifest, fuel exhaustion and trap storm;
- SSRF, unsafe redirects and DNS rebinding in outbound adapters;
- oversized/decompressed payloads and recursive JSON;
- telemetry cardinality attack and sensitive-data logging;
- backup restore with key rotation and tenant deletion state;
- corrupted config, secret provider outage and partial dependency startup.

Tests should target invariants and failure transitions, not only happy-path API responses.

## 34.4 Release gate states

- `DEV`: local experimentation; no production promise.
- `INTERNAL_PREVIEW`: compile and basic tests pass; non-critical gaps explicitly listed.
- `BETA`: supported public API subset, external consumer test, threat model, compatibility matrix and operational runbook exist.
- `RC`: release provenance/signature verification, conformance, upgrade, performance, recovery and security gates pass for declared profile.
- `GA`: approved owners, support policy, SLO, incident response, tested backup/restore, security response, migration/rollback and production evidence exist.

GA is per **feature + adapter + platform + deployment profile**, not a blanket status for the entire repository. A beta MySQL adapter does not prevent a PostgreSQL profile from being GA, but the product must state this precisely.

---

# 35. Developer experience and product distribution

## 35.1 Developer-facing simplicity, internal rigor

A developer should not need to understand the internal crate graph to create an application. The expected top-level user flow is:

```bash
# Install one primary KELSON developer/operator command
kelson --version
kelson doctor

# Create a standalone product application
kelson new orders --profile saas
cd orders

# Develop and verify
kelson dev
kelson test
kelson check --security --architecture
kelson package --locked

# Deploy/promote through configured environments
kelson deploy --environment staging
kelson release promote --channel stable
```

These are target command contracts, not claims that every command is implemented. Cargo remains the Rust package manager and resolver. KELSON CLI wraps application-aware workflows and must not invent a parallel dependency resolver.

## 35.2 `kelson new` generated project acceptance

The generated application must:

- be an independent Cargo workspace outside the monorepo;
- depend on the published `keel` facade and declared third-party dependencies only;
- pin/record a supported framework compatibility range;
- include a minimal `keel.toml`/application config with schema validation;
- have one composition/bootstrap entry point;
- expose at least a health/readiness example and one typed use case;
- include a migration/test structure without speculative empty modules;
- ship a generated lockfile according to the profile's policy;
- compile and test offline where all dependencies are already cached;
- contain no monorepo-relative path dependency or private KELSON source path;
- include generated project metadata and a reproducible blueprint version.

## 35.3 CLI contract

Every CLI command has:

- stable name and documented grammar;
- `--help`, `--version`, predictable exit codes;
- human-readable output and opt-in stable JSON output;
- structured error code and remediation guidance;
- bounded output/logging and redaction;
- deterministic behavior for generators and formatters;
- explicit confirmation for destructive operations;
- dry-run/plan mode where useful;
- safe handling of terminal/non-terminal use;
- integration tests from a temporary external directory.

The CLI must never output secrets or trust a project file as authority to access arbitrary host paths. Template expansion and codemods are sandboxed to the target project root and reject path traversal/symlink escape.

## 35.4 Distribution channels

The product can have one primary `kelson` CLI while the runtime may ship one or more host/worker binaries for operational separation. The installation experience should be unified, but do not merge privileged runtime roles into one executable if that destroys key isolation.

Distribution contract:

- signed, digest-addressed release artifacts;
- supported OS/architecture matrix;
- package manager and manual/offline installation;
- signature/provenance check before execution;
- atomic update and rollback of CLI binaries;
- version pinning and channel policy;
- uninstall/repair/upgrade behavior;
- no download-time code execution without verification;
- support lifecycle and security update policy.

Do not commit a proliferating set of root-level process directories until those executables or container images exist. Proposed `control-plane/`, `serving/`, `build-system/`, `distribution/` and `applications/` trees remain target-only and should be introduced when a package owner and deployable artifact are approved.

---

# 36. Performance, capacity and cost engineering

## 36.1 No unmeasured “fast” claim

Every performance claim names:

- exact source revision and build profile;
- hardware/OS/kernel and runtime configuration;
- compiler/toolchain and CPU feature set;
- dataset size, tenant count and payload distribution;
- concurrency and arrival pattern;
- warm/cold state and cache behavior;
- p50/p95/p99/p99.9 latency as applicable;
- throughput, errors, timeouts and saturation;
- CPU, RSS, allocation and I/O metrics;
- baseline, variance and regression threshold.

A single microbenchmark does not establish end-to-end application performance. Keep microbenchmarks for hot path regressions and load/soak tests for whole-system behavior.

## 36.2 Performance budgets

Create a performance budget for each stable hot path:

- ingress parsing/validation;
- authentication/context construction;
- authorization/policy evaluation;
- tenant resolution;
- routing/composition overhead;
- DB pool wait and query latency;
- serialization/deserialization;
- extension host call;
- job enqueue/dispatch;
- generation lookup/pinning.

Budgets must be derived from representative baselines and must not hide cost by excluding serialization, I/O, authorization or error paths. Each budget has a regression threshold and owner. Performance gates should run on controlled runners or report variance bands; noisy CI machines must not create false confidence.

## 36.3 Capacity model

For each service profile, define peak and sustained request rates, workload mix, concurrency, tenant distribution, DB connections, queue growth, payload sizes, external dependency limits and burst duration. Model worst-case queue memory and retry amplification. Capacity planning includes failover headroom and maintenance mode, not just steady-state averages.

## 36.4 Cost and noisy-neighbor guardrails

For multi-tenant services, meter CPU/time, memory, storage, egress, API calls, DB query class and async work. Enforce quotas at admission/execution and provide usage data for operators. Do not let billing/metering failure silently become unlimited resource consumption; define explicit fail-open/fail-closed behavior per capability.

---

# 37. Master implementation sequence and exit gates

V8 does not approve a repository-wide rearrangement. The sequence below preserves the Increment 18 source while progressively proving one vertical slice.

| Phase | Goal | Primary outputs | Exit gate |
|---|---|---|---|
| V8-00 Baseline truth | Freeze exact source and evidence | Commit/archive hash, toolchain, workspace manifest report, package graph, current audit JSON/DOT | Source fingerprint reproducible; Cargo metadata run on pinned toolchain or explicitly blocked |
| V8-01 Governance closure | Resolve package authority | 79 package owners/dispositions, 16 exception decisions, seven finding decisions, ratified ADRs | 100% approved owner/disposition coverage or explicit reviewed excluded states; no owner inferred |
| V8-02 Graph and TCB | Prove dependency topology and Kernel boundary | Cargo metadata, Rust analyzer, dependency diff, unsafe inventory, per-file Kernel map | No unauthorized dependency edges/cycles; Kernel contract tests pass |
| V8-03 Single boot/runtime path | Prove one app host | one composition root, lifecycle, serving path, immutable plan | clean app boot/ready/serve/drain/restart integration tests pass |
| V8-04 External developer golden path | Prove DX product | signed CLI, minimal template, external consumer fixture, docs | fresh independent project builds/runs/tests with facade only |
| V8-05 Identity and tenancy | Prove authority and row isolation | identity contract, tenant context, authz, PG RLS, MySQL separate plan | adversarial cross-tenant suite passes under real runtime credentials |
| V8-06 Durable execution | Prove jobs/events/workflows | outbox/inbox, leases, idempotency, retry/DLQ, recovery | crash-point matrix and duplicate/replay tests pass on DB/broker adapters |
| V8-07 No-rebuild extension | Prove signed generation changes | artifact manifest, signature/provenance, module sandbox, activation fencing | NR-BUILD/RESTART/INTERRUPTION/FLEET claims individually tested |
| V8-08 Release and operations | Prove operability | SBOM, provenance, SLO profiles, dashboards, runbooks, restore drills | RC/GA profile evidence complete; security and operations approval |

Each phase is a set of mergeable increments. Do not start V8-05 through V8-08 by building parallel subsystems while V8-02/V8-03 remain unproven.

## 37.1 First executable vertical slice

The first implementation slice remains intentionally narrow:

```text
External generated app
       |
       v
framework/keel (public facade)
       |
       v
one composition root / application host
       |
       v
one request/operation path
       |
       v
kernel primitives + one adapter port
```

Required proof:

1. Create a project from the current template through the CLI.
2. Compile the project outside the monorepo with `--locked`.
3. Start the application and verify liveness/readiness separately.
4. Execute one typed command and one query.
5. Verify a denied request is denied for the correct reason.
6. Verify graceful drain and shutdown.
7. Produce a digest/provenance record for the built artifact.
8. Re-run from a clean environment and compare the resulting contract and expected reproducibility scope.

Do not add ORM, full identity, workflow engine, WASM hot-swap or control-plane distribution to this first proof. Prove the public product seam first.

---

# 38. Production qualification matrix

The following are non-negotiable release gates for any profile claiming production support:

| Domain | Minimum production proof | Automatic failure condition |
|---|---|---|
| Ownership | Named accountable owner and reviewer | Unassigned owner or conflicting canonical implementation |
| Architecture | Cargo resolved graph + analyzer + CI conformance | Unauthorized edge, unresolved cycle or missing authority owner |
| Public API | Registry + SemVer + external consumer + migration docs | Unsupported private path dependency or breaking stable API change |
| Identity | Issuer/audience/signature/expiry/revocation tests | Forged or stale principal accepted |
| Authorization | Function/object/property-level negative tests | Cross-user or cross-tenant access succeeds |
| Tenant data | Real DB adapter and RLS/application isolation tests | Tenant context leak or bypass path not controlled |
| Durable work | Crash/duplicate/ambiguous-outcome recovery | Duplicate external side effect without defined reconciliation |
| Runtime | Bounded resources, deadlines, drain and generation pinning | Unbounded queue or operation mixes generations |
| Extensions | Signature, ABI, capabilities, sandbox and resource limits | Manifest self-grants authority or escapes sandbox policy |
| Release | SBOM/provenance/signature and policy verification | Unknown signer, missing required provenance or digest mismatch |
| Observability | SLIs, traces/metrics/logs, redaction and alert policy | No user-impact detection or sensitive secret leakage |
| Recovery | Restore test with verified data and keys | Backup cannot be restored within approved RPO/RTO |
| Performance | SLO and capacity tests on declared profile | SLO not measured or critical regression above gate |
| Operations | Runbooks, on-call, incident and rollback procedure | Operator must disable core security to recover |
| Compatibility | Declared tested version/OS/DB/ABI matrix | Release advertised for untested combination |

A feature that fails one critical gate may remain experimental, beta or unsupported. It must not inherit the whole product's GA claim.

---

# 39. Adversarial architecture review: assumptions that must be broken

| Assumption | Attack / failure scenario | Required countermeasure and proof |
|---|---|---|
| “Private crate means trusted” | Internal crate receives hostile plugin or tenant data | Trust boundary is based on input/authority, not crate visibility; validate and authorize at boundary |
| “The tenant ID is in the context” | Caller forges tenant and accesses another tenant | Verified membership + immutable context + DB enforcement + cross-tenant tests |
| “RLS is enabled” | Table owner/BYPASSRLS/superuser bypasses policy or pool context leaks | Dedicated runtime role, `FORCE RLS` where appropriate, pool reuse adversarial tests |
| “Message is only delivered once” | Worker crashes after external side effect before acknowledgement | At-least-once model, provider idempotency key or reconciliation ledger |
| “Activation API returned timeout” | Commit occurred but response was lost; retry activates duplicate/stale generation | Durable activation ID, fencing epoch and query-after-ambiguity recovery |
| “Signature is valid” | Artifact signed by unapproved identity or wrong issuer | Verify signer identity, issuer, predicate and policy—not cryptography alone |
| “Artifact tag points to approved build” | Tag moves after verification | Fetch and run by immutable digest; bind attestation to subject digest |
| “No rebuild means no downtime” | New generation fails after old generation drained | Separate NR-BUILD/RESTART/INTERRUPTION/FLEET evidence and rollback window |
| “WASM is sandboxed” | Host import grants filesystem/network/tenant authority | Deny-by-default host capabilities, runtime limits and adversarial host-call tests |
| “Observability is harmless” | Tenant IDs or credentials leak in labels/logs; cardinality exhausts metrics | Schema policy, redaction, cardinality budget and injection tests |
| “Backup job succeeded” | Backup omits RLS-filtered rows, keys or control-plane state | Restore-and-verify drill including data, keys, artifacts, config and tenancy |
| “One facade is enough” | Facade reexports conflicting duplicate implementations | Canonical owner registry, one behavior path, contract/consumer tests |
| “Monolith means one privilege domain” | Serving process gains signing key or DB superuser | Separate authority APIs and credentials; process isolation for critical trust boundaries |
| “All DB adapters are interchangeable” | MySQL lacks PostgreSQL RLS semantic parity | Per-backend capability declaration and independent conformance/qualification |

## 39.1 Explicit anti-goals

- A “1000x” claim without benchmark data.
- Creating a crate, process, registry, daemon or control plane before an accountable capability and requirement exist.
- Treating a directory tree, ADR draft, test count or README as proof of production behavior.
- Making the Kernel a dumping ground for anything reused by many packages.
- Reimplementing Cargo, OCI, cryptographic signing, workload identity or OpenTelemetry without a demonstrated gap.
- Adopting a preview ABI as a stable public contract without compatibility evidence.
- Advertising PostgreSQL/MySQL parity without equivalent tests.
- Claiming exactly-once messaging as a blanket property.
- Calling rollback safe when schema/data changes are irreversible.
- Making all deployment roles one executable at the cost of key separation.
- Creating parallel registries when an authoritative file already exists.

---

# 40. Architecture decisions required from project maintainers

These are decisions requiring actual maintainers/owners; the specification intentionally does not invent approval:

1. Ratify, amend or reject the existing KEEL/KELSON architecture constitution v2.
2. Approve package owners and dispositions in the existing 79-row package register.
3. Decide the long-term brand/namespace policy: KELSON product name versus existing `KEEL` docs and `keel` Rust facade naming.
4. Confirm the canonical composition/host lifecycle packages, based on current source and P0/RF02 proposal evidence.
5. Resolve `crates/application` versus `keel-application-host` ownership and naming without conflating application products with host lifecycle.
6. Resolve overlap between `crates/testkit` and `tooling/keel-testkit`.
7. Approve the exact 16 adapter dependency exception dispositions and remove obsolete edges with consumer proof.
8. Ratify the service-process split and credential boundary for build/sign/control/serve in each deployment profile.
9. Choose supported database/tenant profiles and define what guarantees each actually provides.
10. Choose the production extension ABI profile and whether/when Component Model support becomes stable.
11. Approve the release artifact/SBOM/provenance policy and signing identity model.
12. Set actual SLO, RPO, RTO, retention, support and compatibility commitments based on target customer/service profiles.

No generated architecture document can sign these decisions on behalf of the project.

---

# Appendix A. External standards and ecosystem references

Research checked on 29 November 2026. Standards are cited by exact version/status where the upstream source exposes it. KELSON must pin versions in its own conformance matrix and periodically review changes.

| Area | Reference | How KELSON should use it | Qualification caveat |
|---|---|---|---|
| Zero trust | NIST SP 800-207 | Resource-centric authentication/authorization and explicit trust boundaries | Architecture guidance, not certification |
| Secure SDLC | NIST SP 800-218 SSDF v1.1 | Secure development, vulnerability prevention and supplier assurance practices | Tailor to KELSON's product and SDLC |
| Security controls | NIST SP 800-53 Rev. 5.2.0 | Customer/control mapping where required | Avoid indiscriminate implementation of every control |
| Application security | OWASP ASVS 5.0.0 stable | Requirements and verification checklist | Do not substitute bleeding-edge draft for stable profile |
| API security | OWASP API Security Top 10 2023 | Threat-driven API abuse and authorization testing | Top 10 is not a complete secure API specification |
| Supply chain | SLSA 1.2 approved | Build/source provenance and artifact verification | Claim only the levels actually implemented and assessed |
| Signing / attestations | Sigstore Cosign | Sign artifacts and verify signer identity/issuer/attestations | Valid signature alone is not release authorization |
| Artifact distribution | OCI Image + Distribution specifications | Content-addressable artifacts and related metadata/referrers | Test registry implementation support and mirror behavior |
| Workload identity | SPIFFE / SPIRE | Attested workload identities and short-lived workload credentials | Use supported attestors and deployment-specific trust domains |
| WASM | WebAssembly Component Model / WASI | Explicit ABI and WIT contract; experimental profile for preview features | Pin toolchain/runtime and do not overstate preview stability |
| Telemetry | OpenTelemetry specification | Trace, metric and log semantics/export interoperability | Pin spec/SDK/OTLP/semantic convention versions; control cardinality |
| DB isolation | PostgreSQL RLS documentation | Command-specific RLS design and policy composition | Test actual runtime role; table owners and privileged roles need special handling |
| Rust packages | Cargo SemVer / workspace references | MSRV, dependency and public API compatibility | Cargo metadata/compile evidence is still required |
| SRE | Google SRE monitoring guidance | Latency, traffic, errors and saturation dashboards | SLOs must match actual workload and user impact |

## Appendix A.1 Source URLs

- NIST SP 800-207: https://csrc.nist.gov/pubs/sp/800/207/final
- NIST SP 800-218: https://csrc.nist.gov/pubs/sp/800/218/final
- NIST SP 800-53 Rev. 5: https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final
- OWASP ASVS 5.0: https://asvs.owasp.org/
- OWASP API Security Project: https://owasp.org/www-project-api-security/
- SLSA 1.2: https://slsa.dev/spec/v1.2/
- SLSA provenance: https://slsa.dev/spec/v1.2/provenance
- Sigstore Cosign verification: https://docs.sigstore.dev/cosign/verifying/verify/
- Sigstore container signing: https://docs.sigstore.dev/cosign/signing/signing_with_containers/
- OCI Distribution Specification: https://github.com/opencontainers/distribution-spec/blob/main/spec.md
- OCI Image Manifest Specification: https://github.com/opencontainers/image-spec/blob/main/manifest.md
- SPIFFE overview: https://spiffe.io/docs/latest/spiffe-about/overview/
- SPIRE concepts: https://spiffe.io/docs/latest/spire-about/spire-concepts/
- WASI Component Model features: https://github.com/WebAssembly/WASI/blob/main/docs/ComponentModelFeatures.md
- WebAssembly Component Model: https://github.com/WebAssembly/component-model
- OpenTelemetry specifications: https://opentelemetry.io/docs/specs/
- PostgreSQL row security: https://www.postgresql.org/docs/current/ddl-rowsecurity.html
- PostgreSQL CREATE POLICY: https://www.postgresql.org/docs/current/sql-createpolicy.html
- Cargo workspaces: https://doc.rust-lang.org/cargo/reference/workspaces.html
- Cargo SemVer compatibility: https://doc.rust-lang.org/cargo/reference/semver.html
- Google SRE monitoring: https://sre.google/sre-book/monitoring-distributed-systems/

---

# Final V8 decision

Adopt V7's three-layer logical architecture and one-facade developer product direction, but do **not** begin with a repository-wide directory move or crate merge. The critical path is now:

1. establish a reproducible source/toolchain baseline;
2. ratify and complete existing architecture governance;
3. prove the dependency graph and narrow Kernel boundary;
4. establish one public-facade boot/serve/drain path;
5. prove a standalone generated application;
6. qualify identity, tenancy and durable execution;
7. qualify signed no-rebuild extensions and generation rollout;
8. qualify operations, SLOs, backup/restore and release supply chain.

**Production qualification rule:** KELSON may claim production support only for the exact feature, adapter, ABI, platform and deployment profile whose security, compatibility, recovery, performance and operational gates have passed with inspectable evidence.

That is the difference between a large framework plan and an enterprise framework capable of surviving real production failure.
