# EGHIL — CAPABILITY WORK-PACKAGE REGISTER (ALL CRATES)

**Document class:** Capability/crate work-package register
**Date:** 2026-12-02
**Status:** INVENTORY COMPLETE (76 workspace units mapped); capability gaps recorded; execution NOT_RUN
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Code anchors:** [`CODE-ANCHORS-AND-CORRECTIONS.md`](CODE-ANCHORS-AND-CORRECTIONS.md)
**RF traceability:** [`RF-TRACEABILITY-AND-WORK-PACKAGES.md`](RF-TRACEABILITY-AND-WORK-PACKAGES.md)

---

## 0. Purpose

The phase plans describe *what the refactor changes*. This register describes *what exists*, crate by crate, and binds every workspace unit to:

- an architecture layer (L0/L1/L2/L3/tooling),
- a refactor phase and task,
- a verified implementation status,
- a gap/work package where the code is partial, stub, duplicate or absent.

Counts verified from the tree: **58 `platform/eghil-*`**, **9 `crates/*`**, **1 `framework/eghil`**, **5 `tooling/*`**, **2 `automation/*`**, **1 `xtask`** = 76 workspace units (79 members including test/example crates).

Status vocabulary: `IMPLEMENTED` (types/paths verified; qualification NOT_RUN), `PARTIAL` (verified functional gap), `SURFACE` (contract/types only), `STUB` (placeholder), `DUPLICATE` (to consolidate/retire), `TOOLING`.

---

## 1. L0 — Kernel

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `crates/kernel` | PARTIAL | R2 | `src\lib.rs:10-64`; ids, clock, lifecycle, limits, digest, error | No crate attribute (workspace lint forbids unsafe); wall-clock `SystemClock`; policy in kernel; serde_json details (DCODE-01/02/03) |
| `framework/eghil` | PARTIAL | R4 | `src\lib.rs:29-135`; `builder.rs:16-275` | Feature groups absent (DCODE-11) |

## 2. L1 — Foundation / contracts / composition

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `eghil-core` | PARTIAL | R2 | kernel-adjacent foundation | Overlaps kernel (RF04); disposition in S2.1 |
| `eghil-contract`, `eghil-contracts` | IMPLEMENTED | R2 | contract types | Boundary review; no IO |
| `eghil-context` | IMPLEMENTED | R3 | context primitives | Feeds `OpCtx` consolidation (DCODE-08) |
| `eghil-command`, `eghil-query`, `eghil-views` | IMPLEMENTED | R2/R3 | CQRS surfaces | Golden-path coverage |
| `eghil-entities` | IMPLEMENTED | R2 | entity base | — |
| `eghil-validation` | PARTIAL | R2 | validation contracts | Test coverage stub; add conformance |
| `eghil-elevation` | IMPLEMENTED | R5 | elevation grants | Bind to policy engine |
| `eghil-ownership` | IMPLEMENTED | R1/R2 | ownership records | Feeds 79-owner approval (S1.6) |
| `eghil-lifecycle` | IMPLEMENTED | R3 | providers | Unify with `ApplicationState` (DCODE-10) |
| `eghil-composition` | PARTIAL | R3 | composition contracts | Second composition path in `crates/application` |
| `eghil-configuration` | PARTIAL | R3 | config loader | Only `production` profile verified; add profiles + validation (S3.5) |
| `eghil-feature-flags` | IMPLEMENTED | R8 | flags | Runtime evaluation evidence |
| `eghil-registry` | IMPLEMENTED | R7 | `ModuleManifest` ~640 | ABI v2 / component model |

## 3. L1 — Identity / authorization / tenancy

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `eghil-identity` | IMPLEMENTED | R5 | `lib.rs:28-190`; `authorization.rs:91-335`; `store.rs:23-54` | Adopt sealed `VerifiedPrincipal` mint (DCODE-04) |
| `eghil-policies` | IMPLEMENTED | R5 | `lib.rs:113-427` | No Cedar/Biscuit; harden `decide` (DCODE-05) |
| `eghil-tenancy` | IMPLEMENTED | R5 | `lib.rs:260-410` | `TenantScope` is service, not tx; add `TenantTx` facade (DCODE-06) |
| `eghil-tokens` | IMPLEMENTED | R5 | token issue/verify | Bind to revision + tenant |
| `eghil-sessions` | IMPLEMENTED | R5 | session descriptors | Ingress re-auth matrix |
| `eghil-audit` | SURFACE | R5/R8 | audit payloads | Hash chain lives in `eghil-integrity`; complete writer/query path |

## 4. L2 — Data / durable execution

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `eghil-transaction` | IMPLEMENTED | R6 | tx contracts | `TenantTx` facade; PG/MySQL parity |
| `eghil-storage` | IMPLEMENTED | R6 | tenant shards/keys | Key-prefix leak tests |
| `eghil-cache` | IMPLEMENTED | R6 | tenant cache | Prefix isolation proof |
| `eghil-events` | IMPLEMENTED | R6 | outbox/inbox ports | `external_call` absent (DCODE-14) |
| `eghil-jobs` | IMPLEMENTED | R6 | `lib.rs:100-725`; `claim_broker.rs:309-474` | Fencing matrix + sweeper evidence |
| `eghil-scheduler` | IMPLEMENTED | R6 | `durable.rs:92-94` | Fence 245-268 crash tests |
| `eghil-pipeline` | IMPLEMENTED | R6 | pipeline stages | Ordered delivery proof |
| `eghil-buffer` | IMPLEMENTED | R6 | WAL buffer | Replay/crash evidence |
| `eghil-search` | PARTIAL | R6 (new S6.5) | in-memory only | **No pgvector/OpenSearch; tenant filter** |
| `eghil-export` | PARTIAL | R8 (new S8.15) | `ManagedExporter` | Does not implement `Exporter`; add sink runtime |
| `eghil-realtime` | PARTIAL | R8 (new S8.13) | single-node hub | **No multi-node adapter** |

## 5. L2 — Runtime / host

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `crates/runtime` | PARTIAL | R3/R7 | `serving\mod.rs:45-531`; `generation\pinning.rs:12-125` | `VerifiedPrincipal` forgeable; no `OpCtx`; no ArcSwap |
| `crates/application` | DUPLICATE | R3 | `app.rs:14-195`; `state_machine.rs:16-131` | Retire parallel composition/lifecycle (DCODE-10) |
| `crates/platform-services` | IMPLEMENTED | R6 | `events\outbox.rs:53-238`; `worker.rs:51-212`; `inbox.rs:62-78` | external_call; inbox ordered cursor |
| `eghil-runtime-data-plane` | IMPLEMENTED | R3 | data-plane ports | Single authority map (RF05) |
| `eghil-runtime-control` | IMPLEMENTED | R7 | control bridge | Cutover + serving linkage |
| `eghil-application-host` | IMPLEMENTED | R3 | `lib.rs:108-185` | Single boot path; optional-provider degradation |
| `eghil-engine` | IMPLEMENTED | R3/R7 | execution engine | Route->handler E2E (RF11) |
| `eghil-http`, `eghil-http-client` | IMPLEMENTED | R3/R4 | HTTP surfaces | Golden path + client contracts |
| `eghil-agents` | PARTIAL | R7 | agent runtime | Delegation/capability enforcement |
| `eghil-tools` | SURFACE | R4/R7 | tool specs | Execution + MCP exposure |
| `eghil-mcp` | PARTIAL | R4 (new S4.8) | manifest generation | **No server/transport** |
| `eghil-wasm` | PARTIAL | R7 | wasm host | Component model not wired (DCODE-13 scope) |
| `eghil-sdk` | IMPLEMENTED | R4 | SDK surface | External consumer fixture |
| `eghil-client` | STUB | R8 (new S8.14) | stub AI client | No live provider implementation |
| `eghil-adapter-kit` | IMPLEMENTED | R8 | adapter contract kit | Adapter conformance suite |

## 6. L2/L3 — Control, build, release

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `crates/control` | PARTIAL | R7 | `fencing\fencing_token.rs:4`; `activation\*`; `durable_recovery.rs:37-180`; `fleet\fleet_generation.rs:50-118` | No `active_head`; add S7.5 recovery (RF13) |
| `crates/build` | IMPLEMENTED | R7/R8 | `planner.rs:12-204`; `trace.rs:23` | Determinism evidence |
| `crates/release` | PARTIAL | R8 | `manifest\release_manifest.rs:38-171`; `trust_root.rs:189-604`; `sbom.rs:264` | `ring` contradiction (DCODE-16) |

## 7. L2 — Operations / observability

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `eghil-telemetry` | IMPLEMENTED | R8 | `lib.rs:15-320`; `envelope.rs:65-87` | Live pipeline evidence |
| `eghil-tracing` | IMPLEMENTED | R8 | `traceparent.rs:8-62`; `sampler.rs:9-50` | Propagation matrix |
| `eghil-metrics` | IMPLEMENTED | R8 | `registry.rs`, `slo.rs`, `cost.rs` | SLO/burn alerts (S8.3) |
| `eghil-logging` | IMPLEMENTED | R8 | logging pipeline | Secret redaction proof |
| `eghil-integrity` | IMPLEMENTED | R8 | `chain.rs:119,145` | Hash-chain verification |
| `eghil-deployment` | IMPLEMENTED | R8 | deployment contracts | DR/canary (S8.4) |
| `eghil-notifications` | IMPLEMENTED | R8 | notification adapters | Delivery guarantees |
| `eghil-repo-appointments` | IMPLEMENTED | R8 | reference vertical | Reference-app journey (S8.6) |
| `eghil-repo-consents` | IMPLEMENTED | R8 | reference vertical | Reference-app journey |
| `eghil-repo-oauth2` | IMPLEMENTED | R8 | reference vertical | Reference-app journey |
| `eghil-repo-orders` | IMPLEMENTED | R8 | reference vertical | Reference-app journey |
| `crates/adapters` | PARTIAL | R5/R6 | `postgres\mod.rs:424-554`; `tx.rs:57-220`; `jobstore.rs:132-285` | PG/MySQL parity; external_call |
| `crates/testkit` | IMPLEMENTED | R4 | `fixtures\app_fixture.rs:90`; `clock\deterministic_clock.rs:20` | Golden-path fixtures |

## 8. Tooling / automation

| Unit | Status | Owning phase | Key anchors | Gap / work package |
|---|---|---|---|---|
| `tooling/eghil-cli` | PARTIAL | R4 | `main.rs:23-211`; `lib.rs:29-832` | Demo JSON; consolidate with console (DCODE-12) |
| `tooling/eghil-console` | DUPLICATE | R4 | `main.rs:31-39` (~90 variants) | Merge/retire (S4.9) |
| `tooling/eghil-module-marker` | IMPLEMENTED | R7 | `lib.rs:34-175` | ABI v1 freeze/v2 |
| `tooling/eghil-templates` | IMPLEMENTED | R4 | `lib.rs:26-77` | Golden templates |
| `tooling/eghil-testkit` | IMPLEMENTED | R4 | harness | External fixture |
| `automation/eghil-analyzer` | IMPLEMENTED | R4 | `lib.rs:123-709`; `devloop.rs:108` | Policy coverage (S4.6) |
| `automation/eghil-codegen` | IMPLEMENTED | R4 | `lib.rs:28-324`; `generators.rs:7-78` | Deterministic generation proof |
| `xtask` | IMPLEMENTED | R0/R8 | `main.rs:158-244`; `dist/sbom/provenance/evidence/unsafe_inventory` | Wire all gates into CI (S8.12) |

## 9. Capability gaps (new binding work packages)

| ID | Gap | Phase task | Acceptance |
|---|---|---|---|
| CAP-01 | Search has no scalable backend | R6-S6.5 | pgvector/OpenSearch adapter; tenant filter; hybrid query conformance |
| CAP-02 | Realtime is single-node | R8-S8.13 | Multi-node pub/sub adapter; ordering; reconnect; tenant isolation |
| CAP-03 | MCP has no server/transport | R4-S4.8 | MCP server over stdio/HTTP; auth; tool manifest parity |
| CAP-04 | AI client is a stub | R8-S8.14 | Live provider adapter; deadline/cancel; tenant-safe prompt/response |
| CAP-05 | Export has no sink runtime | R8-S8.15 | `Exporter` implementation; durable export jobs; redaction |
| CAP-06 | Two CLIs | R4-S4.9 | One CLI; console commands migrated; exit/JSON contract |
| CAP-07 | Docs security/compatibility empty | R8-S8.10 | Profiles, compatibility matrix, threat model populated |
| CAP-08 | `specs/ADR` missing | R1-S1.7 | ADR registry created; `eghil explain` path valid |

## 10. Coverage accounting

- 76 workspace units listed; every unit has an owning phase and a task or an explicit "no change" status.
- 8 capability gaps (CAP-01..08) bound to phase tasks.
- 18 plan-vs-code discrepancies (DCODE) cross-referenced.
- No build/test result is claimed; all `IMPLEMENTED` statuses mean "code surface verified", not "qualified".

---

**End of capability work-package register.**
