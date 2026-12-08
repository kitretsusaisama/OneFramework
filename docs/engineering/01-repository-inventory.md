---
doc_id: KELSON-GOV-021
title: Repository Inventory
document_type: audit-report
domain: governance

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

source_commit: f6296b7b369482e64b533163f6746e3de199541d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence: []
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Repository Inventory

Every crate, measured at commit `f6296b7b3`.

## Crates by size

| # | Crate | Family | Files | Lines | Tests | Tests/kloc | README | Description |
|---:|---|---|---:|---:|---:|---:|:---:|---|
| 1 | `adapters` | crates | 162 | 67,220 | 218 | 3.2 | â€” | Kelson infrastructure adapters: database, message brâ€¦ |
| 2 | `keel-host-demo` | examples | 56 | 40,803 | 396 | 9.7 | â€” | Kelson API host: boots the ApplicationHost, serves hâ€¦ |
| 3 | `platform-services` | crates | 188 | 33,696 | 286 | 8.5 | â€” | Kelson platform services: tenancy, identity, authoriâ€¦ |
| 4 | `xtask` | other | 39 | 29,304 | 274 | 9.4 | â€” | Kelson xtask: repo-level automation entry (dep-rulesâ€¦ |
| 5 | `keel-console` | tooling | 8 | 20,746 | 137 | 6.6 | â€” | Kelson CLI: doctor, check, graph, migrations, seed, â€¦ |
| 6 | `keel-entities` | platform | 10 | 14,054 | 156 | 11.1 | â€” | Kelson framework: data model + relationship contractâ€¦ |
| 7 | `keel-runtime-control` | platform | 20 | 13,903 | 125 | 9.0 | â€” | Kelson runtime control plane: candidate validation, â€¦ |
| 8 | `control` | crates | 113 | 11,578 | 92 | 7.9 | â€” | Kelson control plane: activation coordination, desirâ€¦ |
| 9 | `keel-http` | platform | 23 | 11,214 | 226 | 20.2 | â€” | Kelson framework: MVVM presentation adapter — axum, â€¦ |
| 10 | `runtime` | crates | 75 | 11,162 | 118 | 10.6 | â€” | Kelson runtime engine: request, job, component, and â€¦ |
| 11 | `keel-views` | platform | 16 | 8,879 | 121 | 13.6 | â€” | Kelson framework: zero-dep interpreted-AST views engâ€¦ |
| 12 | `keel-deployment` | platform | 14 | 8,339 | 79 | 9.5 | â€” | Kelson enterprise control plane: deployment model — â€¦ |
| 13 | `keel-registry` | platform | 9 | 7,936 | 132 | 16.6 | â€” | Kelson TCB: module manifests (module.toml), Platformâ€¦ |
| 14 | `kernel` | crates | 65 | 6,441 | 75 | 11.6 | â€” | Kelson stable kernel: minimal trusted foundation, erâ€¦ |
| 15 | `keel-jobs` | platform | 4 | 6,424 | 80 | 12.5 | â€” | Kelson framework: durable executions (jobs are execuâ€¦ |
| 16 | `application` | crates | 40 | 5,987 | 27 | 4.5 | â€” | Kelson application composition: manifests, module reâ€¦ |
| 17 | `keel-query` | platform | 11 | 5,827 | 87 | 14.9 | â€” | Kelson framework: query side — pagination contract +â€¦ |
| 18 | `keel-validation` | platform | 5 | 5,639 | 54 | 9.6 | â€” | Kelson framework: boundary validation primitives forâ€¦ |
| 19 | `keel-configuration` | platform | 9 | 5,547 | 90 | 16.2 | â€” | Kelson typed configuration: defaults <- file <- env,â€¦ |
| 20 | `keel-host-worker` | examples | 5 | 5,045 | 30 | 5.9 | â€” | Kelson worker host: durable job runner (claim loop, â€¦ |
| 21 | `keel-core` | platform | 23 | 4,855 | 90 | 18.5 | â€” | Kelson TCB: typed ids, AppError protocol, planes, prâ€¦ |
| 22 | `keel-adapter-kit` | platform | 11 | 4,483 | 43 | 9.6 | â€” | Kelson infrastructure adapter contracts, lifecycle, â€¦ |
| 23 | `keel-testkit` | tooling | 9 | 4,229 | 99 | 23.4 | â€” | Kelson testkit v1: TestApp harness, fakes, time contâ€¦ |
| 24 | `keel-logging` | platform | 9 | 4,141 | 32 | 7.7 | â€” | Kelson framework: Sentinel (S5) telemetry runtime — â€¦ |
| 25 | `keel-contracts` | platform | 12 | 4,102 | 28 | 6.8 | â€” | Kelson TCB: public contract traits — Command, Query,â€¦ |
| 26 | `keel-wasm` | platform | 5 | 3,959 | 41 | 10.4 | â€” | WASM plugin runtime: fuel-metered wasmtime sandbox, â€¦ |
| 27 | `release` | crates | 28 | 3,779 | 35 | 9.3 | â€” | Kelson release & trust: release manifests, artifact â€¦ |
| 28 | `keel-codegen` | other | 6 | 3,471 | 43 | 12.4 | â€” | Kelson codegen: module scaffolding templates (kelsonâ€¦ |
| 29 | `kelson-cli` | tooling | 6 | 3,109 | 17 | 5.5 | â€” | Standalone Kelson product CLI (`kelson new/dev/checkâ€¦ |
| 30 | `keel-engine` | platform | 11 | 2,999 | 26 | 8.7 | â€” | Kelson TCB: ExecutionPlan, execution engine, ports, â€¦ |
| 31 | `keel-analyzer` | other | 4 | 2,997 | 30 | 10.0 | â€” | Kelson architecture analyzer: dependency-matrix enfoâ€¦ |
| 32 | `keel-scheduler` | platform | 3 | 2,640 | 41 | 15.5 | â€” | Kelson scheduling: deterministic recurring-executionâ€¦ |
| 33 | `keel-integrity` | platform | 15 | 2,630 | 25 | 9.5 | â€” | Kelson audit hash-chain primitives (sha2) + HMAC batâ€¦ |
| 34 | `keel-notifications` | platform | 1 | 2,612 | 23 | 8.8 | â€” | Kelson framework: notification ports — SMS / mail / â€¦ |
| 35 | `keel-context` | platform | 2 | 2,379 | 40 | 16.8 | â€” | Kelson TCB: active execution context, untrusted versâ€¦ |
| 36 | `keel-repo-orders` | platform | 12 | 2,373 | 28 | 11.8 | â€” | Host-side contract of the Orders & Invoicing boundedâ€¦ |
| 37 | `keel-sdk-fixture` | other | 9 | 2,313 | 20 | 8.6 | â€” |  |
| 38 | `keel-cache` | platform | 5 | 2,231 | 33 | 14.8 | â€” | Kelson framework: named cache ports (identity/authorâ€¦ |
| 39 | `keel-http-client` | platform | 2 | 2,080 | 27 | 13.0 | â€” | Kelson services: outbound HTTP client port (timeout,â€¦ |
| 40 | `keel-lifecycle` | platform | 1 | 1,765 | 30 | 17.0 | â€” | Kelson TCB: ApplicationHost, Provider lifecycle, typâ€¦ |
| 41 | `multi-tenant-saas` | examples | 2 | 1,754 | 10 | 5.7 | â€” | Kelson Multi-Tenant SaaS Reference Application: Clinâ€¦ |
| 42 | `keel-identity` | platform | 3 | 1,734 | 17 | 9.8 | â€” | Kelson security: Principal / Actor / Membership / Crâ€¦ |
| 43 | `keel-tokens` | platform | 4 | 1,486 | 32 | 21.5 | â€” | Kelson security: hashed single-use TTL tokens (api/râ€¦ |
| 44 | `keel-sdk` | platform | 5 | 1,445 | 2 | 1.4 | â€” | Guest-side SDK for WASM application modules: host-baâ€¦ |
| 45 | `app-appointments` | examples | 1 | 1,437 | 20 | 13.9 | â€” | Clinic appointments: book, cancel, list |
| 46 | `keel-export` | platform | 10 | 1,361 | 10 | 7.3 | â€” | Kelson Sentinel: exporter fabric (console, file, OTLâ€¦ |
| 47 | `keel-templates` | tooling | 3 | 1,346 | 11 | 8.2 | â€” | Kelson project templates: the files `kelson new` matâ€¦ |
| 48 | `keel-composition` | platform | 7 | 1,264 | 11 | 8.7 | â€” | Kelson Application Composition Manifest (ACM), deterâ€¦ |
| 49 | `keel-pipeline` | platform | 5 | 1,256 | 10 | 8.0 | â€” | Kelson Sentinel: telemetry processing DAG (normalizeâ€¦ |
| 50 | `keel-events` | platform | 3 | 1,222 | 16 | 13.1 | â€” | Kelson framework: event model + listener declarationâ€¦ |
| 51 | `keel-tenancy` | platform | 2 | 1,188 | 12 | 10.1 | â€” | Kelson enterprise control plane: tenancy service (reâ€¦ |
| 52 | `keel-storage` | platform | 2 | 1,186 | 13 | 11.0 | â€” | Kelson framework: storage port (documents, images, eâ€¦ |
| 53 | `build` | crates | 4 | 1,110 | 15 | 13.5 | â€” | Kelson semantic change planning and build-observatioâ€¦ |
| 54 | `keel-repo-appointments` | platform | 3 | 1,082 | 9 | 8.3 | â€” | Host-side contract of the appointments module: recorâ€¦ |
| 55 | `testkit` | crates | 20 | 1,077 | 11 | 10.2 | â€” | Kelson testkit: reusable test fixtures, deterministiâ€¦ |
| 56 | `keel-telemetry` | platform | 6 | 1,056 | 13 | 12.3 | â€” | Kelson Sentinel: telemetry event model (envelopes, sâ€¦ |
| 57 | `keel-contract` | platform | 2 | 1,053 | 6 | 5.7 | â€” | The module seam's data contract: argument shapes, thâ€¦ |
| 58 | `app-orders` | examples | 1 | 1,050 | 14 | 13.3 | â€” | Orders & Invoicing: place, pay, invoice, list, get |
| 59 | `keel-runtime-data-plane` | platform | 3 | 959 | 14 | 14.6 | â€” | Kelson runtime data plane: the pinned RuntimeSnapshoâ€¦ |
| 60 | `keel-policies` | platform | 1 | 941 | 13 | 13.8 | â€” | Kelson security: capability model, AccessSnapshot, Aâ€¦ |
| 61 | `keel-repo-consents` | platform | 2 | 917 | 5 | 5.5 | â€” | MNC-022: the consent ledger — grants, revocations, aâ€¦ |
| 62 | `keel-feature-flags` | platform | 1 | 865 | 10 | 11.6 | â€” | Kelson enterprise control plane: feature flags with â€¦ |
| 63 | `keel-sessions` | platform | 1 | 861 | 17 | 19.7 | â€” | Kelson security: opt-in server sessions (REQUEST lifâ€¦ |
| 64 | `keel-metrics` | platform | 5 | 798 | 14 | 17.5 | â€” | Kelson Sentinel: metrics registry, cardinality proteâ€¦ |
| 65 | `keel-command` | platform | 2 | 781 | 10 | 12.8 | â€” | Kelson framework: command bus — registry + dispatch â€¦ |
| 66 | `app-oauth2` | examples | 1 | 776 | 0 | 0.0 | â€” | OAuth2 authorization server: authorize, token, revokâ€¦ |
| 67 | `keel-agents` | platform | 1 | 756 | 6 | 7.9 | â€” | Kelson agent runtime (item 33, L48): agent -> tool -â€¦ |
| 68 | `keel-realtime` | platform | 1 | 731 | 9 | 12.3 | â€” | Kelson services: realtime broadcasting hub with WebSâ€¦ |
| 69 | `keel` | framework | 2 | 674 | 8 | 11.9 | yes | Kelson framework umbrella: the one dependency an appâ€¦ |
| 70 | `keel-search` | platform | 1 | 651 | 6 | 9.2 | â€” | Kelson search contract (item 32, L45/L46): Searchablâ€¦ |
| 71 | `keel-application-host` | platform | 1 | 642 | 10 | 15.6 | â€” | The public boot path: ApplicationHost::builder() oveâ€¦ |
| 72 | `keel-buffer` | platform | 4 | 557 | 7 | 12.6 | â€” | Kelson Sentinel: bounded buffers, durability classesâ€¦ |
| 73 | `keel-example-reference` | examples | 3 | 548 | 2 | 3.6 | â€” | Kelson reference application (S6): appointments domaâ€¦ |
| 74 | `keel-elevation` | platform | 1 | 485 | 12 | 24.7 | â€” | Kelson security: elevation leases (P4/P5) — explicitâ€¦ |
| 75 | `app-counter` | examples | 1 | 484 | 7 | 14.5 | â€” | Counter module: increment, decrement, get with storaâ€¦ |
| 76 | `keel-scopes` | platform | 1 | 419 | 12 | 28.6 | â€” | Kelson security: scope graph + effective-scope compuâ€¦ |
| 77 | `keel-repo-oauth2` | platform | 1 | 369 | 0 | 0.0 | â€” | Host-side contract of the oauth2 module: client recoâ€¦ |
| 78 | `keel-transaction` | platform | 1 | 324 | 8 | 24.7 | â€” | Kelson execution contracts: transaction options/isolâ€¦ |
| 79 | `keel-example-minimal` | examples | 3 | 299 | 1 | 3.3 | â€” | Kelson golden path: host boot -> module registrationâ€¦ |
| 80 | `keel-client` | platform | 1 | 240 | 3 | 12.5 | â€” | Kelson AI client contract (item 33, L47, D-67): AiClâ€¦ |
| 81 | `keel-tracing` | platform | 3 | 221 | 4 | 18.1 | â€” | Kelson Sentinel: span model, causality, W3C traceparâ€¦ |
| 82 | `keel-module-marker` | tooling | 1 | 187 | 0 | 0.0 | â€” |  |
| 83 | `keel-tools` | platform | 1 | 186 | 3 | 16.1 | â€” | Kelson AI tool contract (item 33/34): tools bind namâ€¦ |
| 84 | `keel-ownership` | platform | 1 | 165 | 2 | 12.1 | â€” | Kelson security: ownership graph — who owns the resoâ€¦ |
| 85 | `keel-audit` | platform | 1 | 146 | 2 | 13.7 | â€” | Kelson Sentinel: audit event schema, retention policâ€¦ |
| 86 | `keel-mcp` | platform | 1 | 120 | 3 | 25.0 | â€” | Kelson MCP surface (item 34, L49): tool manifests geâ€¦ |
| 87 | `app-echo` | examples | 1 | 96 | 3 | 31.2 | â€” | Echo module: returns input unchanged (Phase 5 third-â€¦ |
| 88 | `keel-host-fixture` | other | 2 | 76 | 0 | 0.0 | â€” |  |
| 89 | `keel-arch-validation` | other | 1 | 67 | 3 | 44.8 | â€” | Kelson architecture validation: CI-enforced gate assâ€¦ |
| 90 | `upgrade-fixture` | other | 1 | 28 | 1 | 35.7 | â€” |  |

## Package README coverage

1 of 90 crates carry a README.

## Reproducing

```bash
python tools/audit/repo_audit.py
```

