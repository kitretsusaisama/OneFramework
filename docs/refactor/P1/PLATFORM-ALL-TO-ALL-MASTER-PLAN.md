# EGHIL — PLATFORM LAYER ALL-TO-ALL MASTER PLAN

**Document class:** Exhaustive platform-layer plan (crate -> item -> dependency -> consumer -> gate)
**Date:** 2026-12-02
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** `platform/` — **58 crates**, 320 source files, 21 integration test files, ~? inline tests
**Phases:** R3 (foundation/composition), R4 (SDK/DX), R5 (security), R6 (data/durable), R7 (runtime/control), R8 (ops/verticals)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Kernel plan:** [`R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md`](../R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md)
**Anchors:** [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md)

---

## 0. Mandate and "all-to-all" definition

This plan covers **every one of the 58 platform crates**, their public surfaces, their real dependency edges (including workspace aliases), their implementation status, their known gaps, their tests, and their owning phase. "All-to-all" means:

- **crate -> class -> phase** (no orphan crate),
- **crate -> dependency edges -> layering verdict** (every inversion named),
- **crate -> status -> gap -> task** (every stub/in-memory/partial gets a task),
- **task -> test -> evidence -> gate** (no claim without proof).

Verified read-only from the working tree at HEAD `7bf91e31`; no source modified.

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| Platform crates | **58** |
| Source `.rs` under `platform/` | **320** |
| Integration test files under `platform/*/tests` | **21** (concentrated in query, views, integrity, runtime-control, wasm, repo-orders/appointments/consents, sdk, composition, contract) |
| Crates with **zero** integration tests | 46 (inline `#[cfg(test)]` exists in most) |
| Real package name vs alias | 12 aliases (see §3) |
| Layering inversions | **8** verified edges (see §4) |
| In-memory-only or stub capabilities | 15+ (search, realtime, mcp, client, tenancy store, elevation, ownership, scopes, feature flags, audit, notifications, storage/cache backends, oauth2, composition plan bridge) |
| Strongest crates | query, views, entities, validation, registry, sdk, wasm, runtime-control, integrity, logging |
| Weakest crates | eghil-search, eghil-realtime, eghil-mcp, eghil-client, eghil-audit, eghil-tenancy, eghil-composition (plan bridge) |

---

## 2. Layer model and crate classes

```
L1 foundation   core, contract, contracts, context, entities, query, views,
                validation, elevation, ownership, lifecycle, registry,
                configuration, feature-flags, adapter-kit
L2 security     identity, policies, tenancy, tokens, sessions, audit, integrity, scopes
L2 data         transaction, storage, cache, events, jobs, scheduler, pipeline,
                buffer, search, export, realtime
L2 runtime      composition, application-host, engine, http, http-client, sdk,
                runtime-control, runtime-data-plane, agents, tools, mcp, wasm, client
L3 ops/vertical telemetry, tracing, metrics, logging, deployment, notifications,
                repo-appointments, repo-consents, repo-oauth2, repo-orders
```

Rule: dependencies point **downward only** (ops/vertical -> runtime/data/security -> foundation -> kernel). Any edge that violates this is a named inversion with a task.

---

## 3. Workspace aliases (verified)

| Alias in manifests | Real package | Direction |
|---|---|---|
| `eghil-foundation` | `eghil-core` | foundation base |
| `eghil-models` | `eghil-entities` | data model |
| `eghil-execution` | `eghil-engine` | execution |
| `eghil-module-contract` | `eghil-contract` | module ABI |
| `eghil-ai` | `eghil-client` | AI port |
| `eghil-ai-tools` | `eghil-tools` | tools |
| `eghil-policy` | `eghil-policies` | policy |
| `eghil-caching` | `eghil-cache` | cache |
| `eghil-event` | `eghil-events` | events |
| `eghil-scheduling` | `eghil-scheduler` | scheduler |
| `eghil-session` | `eghil-sessions` | sessions |
| `eghil-scope` | `eghil-scopes` | scopes |

**Decision:** keep aliases for one release (compatibility), then normalize to canonical names. Add a CI check that the alias map is intentional and no crate mixes alias + canonical of the same package.

---

## 4. Dependency graph and layering verdicts

Verified edges (from manifests, aliases resolved):

| Edge | Expected direction | Verdict | Fix |
|---|---|---|---|
| `eghil-http -> platform-services` | presentation -> application | **INVERSION** | inject a `MembershipGuard` port; remove crate dependency |
| `eghil-command -> eghil-engine` | foundation -> runtime | **INVERSION** | define `CommandDispatcher` port in command/contracts; engine implements |
| `eghil-jobs -> eghil-engine` | data -> runtime | **INVERSION** | move `engine_adapter` to engine or invert via runner port |
| `eghil-contracts -> eghil-context` | contracts -> runtime | **INVERSION** | move context value types to contracts; context depends on contracts |
| `eghil-context -> eghil-runtime-data-plane` | foundation -> runtime | **INVERSION** | move snapshot/generation value types to contracts/data-plane-port |
| `eghil-events -> eghil-registry` | data -> foundation | **ACCEPTABLE but heavy** | move `ListenerSpec` to contracts; registry stays for manifests |
| `eghil-tenancy -> cache/events/jobs/scheduler/storage` | security -> data | **INVERSION** | tenancy defines ports; data adapters implement |
| `eghil-views -> eghil-http` | foundation -> presentation | **INVERSION** | move HTTP view adapters into eghil-http; views keep pure models |
| `eghil-http-client -> eghil-storage` | client -> storage | **BORDERLINE** | document object-body coupling or use a body port |
| `eghil-sdk -> engine/entities/tokens` | SDK -> runtime | **ACCEPTABLE** | guest ABI needs execution types; document |
| `eghil-runtime-control -> runtime (crates)` | control -> runtime | **INTENDED** | bridge adapter only |

**INTENDED high-fan-in:** `eghil-core` (23 files), `eghil-contracts`, `eghil-context`, `eghil-registry`, `eghil-identity`, `eghil-entities`.
**INTENDED high-fan-out:** `eghil-logging` (8 internal), `eghil-http` (8), `eghil-tenancy` (6), `eghil-views` (2 + http).

---

## 5. Crate-by-crate register (all 58)

Legend status: **I** implemented, **P** partial, **M** in-memory default, **S** stub, **D** duplicate/overlap. Phase = owning refactor phase.

| Crate | Files | Status | Phase | Key anchors | Gap / task |
|---|---|---|---|---|---|
| eghil-core | 23 | I | R3 | `error.rs:372`, `profile.rs:84`, `plane.rs:7`, `clock.rs:5`, `delta.rs:64` | 2 registered unsafe sites; `Secret`/`Sealer` overlaps contracts (P2-06) |
| eghil-contract | 2 | I | R4 | `lib.rs:72,328,394,489,780` | WASM seam only; no internal consumers (P2-07) |
| eghil-contracts | 12 | P | R3 | `lib.rs:38,47,53,59,65,117`; `runtime_activation.rs:122` | trait/DTO surface; few impls (P2-08) |
| eghil-context | 2 | I | R3 | `lib.rs:126,206,463`; `attestation.rs:180,424` | in-memory replay guard (P2-09) |
| eghil-command | 2 | I | R3 | `lib.rs:19,138,156,186`; `typed.rs:72` | depends on engine (inversion) (P2-10) |
| eghil-query | 11 | I | R3 | `select.rs:402`; `dialect.rs:89,157,259` | compile-only by design; naming overlap (P2-11) |
| eghil-views | 16 | I | R3 | `engine.rs:174`; `ast.rs:11`; `live.rs:52` | duplicates validation rules; depends HTTP (P2-12) |
| eghil-entities | 10 | I | R3 | `lib.rs:388,490`; `store.rs:299`; `runtime.rs:266` | in-memory reference store (P2-13) |
| eghil-validation | 5 | I | R3 | `validator.rs:1366,31,1074,1653`; `probe.rs:18` | global custom-rule registry; overlap views (P2-14) |
| eghil-elevation | 1 | P/M | R5 | `lib.rs:16,183,416,443` | process-local store only (P2-15) |
| eghil-ownership | 1 | P/M | R3 | `lib.rs:14,23,63,94` | in-memory graph; snapshot in context (P2-16) |
| eghil-lifecycle | 1 | I | R3 | `lib.rs:637,532,427,208,15` | in-process registries; overlaps host (P2-17) |
| eghil-composition | 7 | P | R3 | `schema.rs:14`; `resolver.rs:76,231`; `delta.rs:86` | **plan bridge returns empty modules/routes/services** (P2-18) |
| eghil-configuration | 9 | I | R3 | `lib.rs:984,1213,1437`; `runtime.rs:158` | secrets env/file/fake only (P2-19) |
| eghil-feature-flags | 1 | I/M | R8 | `lib.rs:26,123,180,269,478` | no shared store (P2-20) |
| eghil-registry | 9 | I | R3/R7 | `lib.rs:640,1071`; `application_plan.rs:72,109` | strong; plan derived (P2-21) |
| eghil-adapter-kit | 11 | I | R8 | `manifest.rs:14`; `lifecycle.rs:118`; `host.rs:35`; `resilience.rs:203` | no concrete adapters; `block_on` shim (P2-22) |
| eghil-application-host | 1 | I | R3 | `lib.rs:105,119,161,214,249,277` | thin; reserved routes only (P2-23) |
| eghil-engine | 11 | I | R3 | `engine.rs:44`; `plan.rs:74`; `memory.rs:52`; `idempotency.rs:65` | in-memory backend only (P2-24) |
| eghil-http | 23 | I | R3 | `lib.rs:84,181`; `guard.rs:81`; `middleware.rs:783`; `signed.rs:102` | inversion to platform-services; large middleware (P2-25) |
| eghil-http-client | 2 | I | R4 | `lib.rs:193,217,33,84`; `egress.rs:30` | request body lossy (`lib.rs:74-79`) (P2-26) |
| eghil-sdk | 5 | I | R4 | `lib.rs:495,263,685`; `model.rs:43`; `token.rs:32` | 10 registered unsafe; 2 tests; sync futures (P2-27) |
| eghil-identity | 3 | I/M | R5 | `lib.rs:55,94,118,149`; `authorization.rs:259,308` | in-memory revision (process-local) (P2-28) |
| eghil-policies | 1 | I/M | R5 | `lib.rs:116,233,366,422,113` | no revision reader -> stale revocations (P2-29) |
| eghil-tenancy | 2 | P/M | R5 | `lib.rs:260,272,302,410`; `scoped.rs:36` | **no DB TenantStore** (P2-30) |
| eghil-tokens | 4 | I/M | R5 | `lib.rs:200,277,289`; `jwt_revocation.rs:16`; `seal.rs:23` | token lacks tenant_id + authz revision (P2-31) |
| eghil-sessions | 1 | I/M | R5 | `lib.rs:103,206,423,544` | no membership/revision recheck (P2-32) |
| eghil-audit | 1 | P (models) | R5/R8 | `lib.rs:13,28,46,78` | writes nowhere; chain in integrity (P2-33) |
| eghil-integrity | 15 | I | R5/R8 | `chain.rs:21,35,96,119,145`; `signature.rs:117` | HMAC head optional (P2-34) |
| eghil-scopes | 1 | M | R5 | `lib.rs:36,61,104,189` | no persistence; revision not validated (P2-35) |
| eghil-transaction | 1 | I | R6 | `lib.rs:15,26,56,66,107` | contract only; no tenant key (P2-36) |
| eghil-storage | 2 | P | R6 | `lib.rs:55,68,137,179,236` | ports only; adapters are manifests (P2-37) |
| eghil-cache | 5 | P | R6 | `lib.rs:20,47,70,95`; `service.rs:45` | ports/registry only; no store (P2-38) |
| eghil-events | 3 | I/M | R6 | `domain.rs:29,85,191`; `lib.rs:314` | in-memory outbox; no inbox; no fencing port (P2-39) |
| eghil-jobs | 4 | I/M | R6 | `lib.rs:100,622,725`; `claim_broker.rs:440` | in-memory default; single-node unique lock (P2-40) |
| eghil-scheduler | 3 | P | R6 | `lib.rs:28,380,643`; `durable.rs:92` | process-local lock; durable store port (P2-41) |
| eghil-pipeline | 5 | I | R6 | `graph.rs:7`; `processors.rs:22,102,294`; `policy.rs:442` | dedupe process-local (P2-42) |
| eghil-buffer | 4 | I | R6 | `wal.rs:22,74`; `memqueue.rs:9`; `backpressure.rs:9` | single-node disk WAL (P2-43) |
| eghil-search | 1 | M | R6 | `lib.rs:20,114,127` | **in-memory only; no pgvector/OpenSearch** (S6.5) |
| eghil-export | 10 | I | R8 | `console.rs:17`; `file.rs:56`; `otlp.rs:16`; `managed.rs:32` | no tenant isolation; sync retries (CAP-05) |
| eghil-realtime | 1 | I (single) | R8 | `lib.rs:48,69,132,441` | **single-node only** (CAP-02) |
| eghil-runtime-control | 20 | I | R7 | `activation.rs:150`; `journal.rs:449`; `serving_bridge.rs:140`; `fleet_management.rs:19` | multi-node deferred; local JSONL journal (S7.5) |
| eghil-runtime-data-plane | 3 | I/M | R3 | `snapshot.rs:47,173`; `cell.rs:92` | in-process CAS cell only (P2-44) |
| eghil-agents | 1 | I | R7 | `lib.rs:61,108,119` | in-process; legacy `run` always denied (P2-45) |
| eghil-tools | 1 | I/M | R4 | `lib.rs:15,102,109` | contract + in-memory registry (P2-46) |
| eghil-mcp | 1 | P/S | R4 | `lib.rs:25,45` | **manifest only; no transport** (S4.8) |
| eghil-wasm | 5 | I | R7 | `lib.rs:855,1055,1294,1603,1846` | write ABI partial; component-model off (P2-47) |
| eghil-client | 1 | S | R8 | `lib.rs:132,141,177` | **stub only; no provider** (CAP-04) |
| eghil-telemetry | 6 | I | R8 | `envelope.rs:65`; `event.rs:320`; `plugin.rs:56` | exporter is trait only (P2-48) |
| eghil-tracing | 3 | I | R8 | `traceparent.rs:8,37,62`; `sampler.rs:9` | primitives only (P2-49) |
| eghil-metrics | 5 | I/M | R8 | `registry.rs:36`; `prom.rs:36`; `slo.rs:36` | in-memory; render-only scrape (P2-50) |
| eghil-logging | 9 | I | R8 | `runtime.rs:152`; `bridge.rs:125`; `incident.rs:39` | legacy fmt subscriber can pre-empt bridge (P2-51) |
| eghil-deployment | 14 | P | R8 | `lib.rs:100,176`; `tuf.rs:335`; `rollback.rs:58` | promotion/rollback fakes only (P2-52) |
| eghil-notifications | 1 | P/M | R8 | `lib.rs:16,151,370,414,706` | no real SMS/mail/push adapter (P2-53) |
| eghil-repo-appointments | 3 | I | R8 | `lib.rs:49,172,181,599` | SQL adapter out-of-crate; 9 tests (P2-54) |
| eghil-repo-consents | 2 | I | R8 | `lib.rs:50,137,204,256` | backend host-supplied; 5 tests (P2-55) |
| eghil-repo-oauth2 | 1 | P/S | R8 | `lib.rs:50,138,197,350` | **0 tests; handlers external** (P2-56) |
| eghil-repo-orders | 12 | I | R8 | `order.rs:120`; `store.rs:151`; `events.rs:16` | SQL out-of-crate; 28 tests (P2-57) |

---

## 6. Cross-cutting invariants

| Invariant | Current state | Target | Tasks |
|---|---|---|---|
| Tenant isolation | mostly filter-scoped; cache/storage/export lack keys | every key includes tenant; cross-tenant tests | P2-37/38/58 |
| Authorization freshness | snapshots ≤300s; no revision on tokens/sessions | revision-bound auth artefacts; fail-closed | P2-29/31/32 |
| Durable fencing | jobs fenced; outbox PG claim unfenced | lease+fence on outbox claim | P2-39/40 |
| Idempotency | in-memory gate in events; engine port | durable idempotency in adapters | P2-24/39 |
| Lifecycle | lifecycle + host + composition split | one boot path; composition produces real plan | P2-18/23 |
| Config | layered + fail-closed; secrets env/file/fake | KMS/Vault provider port | P2-19 |
| Feature flags | file store single-node | shared store port | P2-20 |
| Audit | models only; chain in integrity | writer + verifier + retention | P2-33/34 |
| Observability | full runtime; legacy subscriber edge case | one init path; no bypass | P2-51 |
| Persistence | adapters outside platform; in-memory defaults | production adapters required by profile | P2-30/37/38 |

---

## 7. Deep detail — critical crates

### 7.1 eghil-contracts (ports) — R3
- `Command` `:38`, `Query` `:47`, `DomainEvent` `:53`, `Job` `:59`, `Resource` `:65`, `AuthorizationPort` `:117`, `RuntimeActivationAuthority` `runtime_activation.rs:122`.
- Task P2-08: every port has exactly one production impl or a compile-time "unimplemented" marker; no silent in-memory in prod.

### 7.2 eghil-engine — R3
- `Engine` `engine.rs:44`, `ExecutionPlan` `plan.rs:74`, `InMemoryBackend` `memory.rs:52`, `IdempotencyPort` `idempotency.rs:65`.
- Task P2-24: durable backend contract; plan validation; idempotency fencing.

### 7.3 eghil-http — R3
- `Envelope` `:84`, `status_for_error` `:181`, `Guard` `guard.rs:81`, `Admission` `middleware.rs:783`, `SignedGate` `signed.rs:102`.
- Task P2-25: remove `platform-services` dependency via membership port; split `middleware.rs`; fix lossy body.

### 7.4 eghil-identity / policies / tenancy / tokens / sessions — R5
- Identity: `Principal` `:55`, `AuthorizationGrantStore` `authorization.rs:259`, in-memory `:308`; DB impls in adapters.
- Policies: `PolicyEngine::decide` `:233`, `MAX_SNAPSHOT_AGE_SECS` `:113`; no revision reader => `Ok(())` `:164-166`.
- Tenancy: `TenantService` `:260`, `TenantScope` `:410`; only `InMemoryTenantStore` `:92`.
- Tokens: `AuthToken` `:79` lacks tenant/revision; revoke hard-deletes `:352-359`.
- Sessions: `Session` `:103` tenant optional; no revision/membership recheck.
- Tasks P2-28..32: sealed authority, revision binding, DB tenant store, tombstone revocation, session recheck.

### 7.5 eghil-events / jobs / scheduler — R6
- Events: `OutboxStore` `domain.rs:191`, `InMemoryOutbox` `:203`, `OutboxPump` `:314`; PG outbox claim unfenced (`adapters\...\outboxstore.rs:26-37`).
- Jobs: `DurableJob` `:100`, `JobStore` `:622`, fenced renew/complete `:643-853`, `JobClaimBroker` `claim_broker.rs:440`.
- Scheduler: `SchedulerRunner` `:643`, `DurableScheduleStore` `durable.rs:92`, `MemoryScheduleLock` `:330`.
- Tasks P2-39..41: fenced outbox port, inbox type, distributed unique lock, durable scheduler lock.

### 7.6 eghil-runtime-control — R7
- `Activator` `activation.rs:150`, `Journal` `journal.rs:449`, `RolloutStatus` `rollout.rs:81`, `DistributedServingReconciler` `distributed_serving.rs:223`, `ServingBridge` `serving_bridge.rs:140`, fleet trust `fleet_trust.rs:218`.
- Task S7.5 + P2-58: distributed journal, multi-node propagation, single activation authority.

### 7.7 eghil-registry / composition / configuration — R3
- Registry: `ModuleManifest` `:640`, `PlatformGraph::compile` `:1071`, `ApplicationPlan::from_graph` `application_plan.rs:109`.
- Composition: `resolve` `resolver.rs:76`, `to_application_plan` `:231` returns empty plan → P2-18.
- Configuration: `PlatformConfig::load` `:1213`, `assert_secrets` `:1437`, profiles 4 env + named profile.
- Task P2-18/19/21: real plan bridge, secret provider port, profile matrix.

---

## 8. Test and evidence plan

| Layer | Required evidence |
|---|---|
| Unit | per-crate inline tests (exists) + public-item coverage |
| Integration | crate tests where present; add for identity/policies/tenancy/tokens/sessions/engine/http |
| DB | PostgreSQL + MySQL adapter conformance (RLS, fencing, outbox, inbox, jobs, scheduler) |
| Cross-tenant | cache/storage/export/search/realtime key isolation |
| Chaos | outbox crash, job lease expiry, scheduler failover, activation crash matrix |
| Conformance | registry graph gates, query dialect golden, views security, wasm hostile modules |
| Security | forged principal/grant, stale revision, token replay, session fixation |
| Performance | query compile, views render, http admission, telemetry pipeline |

Existing tests: 21 integration files + inline suites (query 2, views 2, integrity 2, runtime-control 4, wasm 2, repos 5, sdk/contract/composition 1 each).

---

## 9. Task register (P2-01 .. P2-60)

### Wave P0 — truth/freeze
| ID | Task | Acceptance |
|---|---|---|
| P2-01 | Freeze public API per crate | baseline snapshots |
| P2-02 | Confirm alias map + canonical names | CI check |
| P2-03 | Crate status register (this doc) signed | owner sign-off |
| P2-04 | Consumer graph (internal edges) recorded | graph artifact |
| P2-05 | Test inventory (21 files + inline) | coverage map |

### Wave P1 — layering
| ID | Task | Acceptance |
|---|---|---|
| P2-06 | Remove core/contracts secret overlap | one owner |
| P2-07 | Contract seam consumer audit | no orphan |
| P2-08 | Port implementation matrix | every port has prod impl or marker |
| P2-09 | Context replay guard durable | no in-memory prod |
| P2-10 | Invert command→engine | port |
| P2-11 | Query naming normalization | one Query contract |
| P2-12 | Views: remove HTTP dep + dedupe validation | pure models |
| P2-13 | Entities store port boundary | adapter-only SQL |
| P2-14 | Validation global registry scoped | no global mutation |
| P2-15 | Elevation durable repo | DB impl |
| P2-16 | Ownership persistence | DB impl |
| P2-17 | Lifecycle vs host boundary | one boot seam |

### Wave P2 — composition/security
| ID | Task | Acceptance |
|---|---|---|
| P2-18 | Real composition plan bridge | plan contains modules/routes/services |
| P2-19 | Secrets provider port (Vault/KMS) | env/file/fake + prod port |
| P2-20 | Shared feature-flag store | cross-node eval |
| P2-21 | Registry plan conformance | graph->plan tests |
| P2-22 | Adapter-kit conformance suite | every adapter passes |
| P2-23 | Host boot wiring | config+composition+adapters |
| P2-24 | Durable engine backend | PG/MySQL contract |
| P2-25 | HTTP inversion removal + body fix | no platform-services dep |
| P2-26 | HTTP client lossless body | round-trip |
| P2-27 | SDK unsafe/async audit | 10 sites reviewed; reactor |
| P2-28 | Identity durable revision | globally monotonic |
| P2-29 | Policy revision reader required | stale = deny |
| P2-30 | DB TenantStore | persisted tenancy |
| P2-31 | Token tenant+revision | bound claims |
| P2-32 | Session recheck | membership+revision |
| P2-33 | Audit writer | durable + retention |
| P2-34 | Integrity head-signing | default on |
| P2-35 | Scopes durable + revision check | DB impl |

### Wave P3 — data/durable
| ID | Task | Acceptance |
|---|---|---|
| P2-36 | Tenant-aware transaction | tenant key |
| P2-37 | Storage production adapters | S3/local/memory conform |
| P2-38 | Cache production adapters | Redis + tenant prefix |
| P2-39 | Outbox fence + inbox type | no double-read |
| P2-40 | Distributed job unique lock | cluster-safe |
| P2-41 | Durable scheduler lock | cluster-safe |
| P2-42 | Pipeline dedupe durable | window persisted |
| P2-43 | WAL replication decision | single-node documented |
| P2-44 | Data-plane CAS proof | loom/integration |
| P2-45 | Agents transport/budgets | in-process documented |

### Wave P4 — runtime/control/DX
| ID | Task | Acceptance |
|---|---|---|
| P2-46 | Tools execution path | registry -> run |
| P2-47 | WASM write ABI | read+write profiles |
| P2-48 | Telemetry exporter boundary | trait-only documented |
| P2-49 | Tracing span lifecycle | collector |
| P2-50 | Metrics scrape endpoint | HTTP/OTLP |
| P2-51 | Logging single init | no subscriber bypass |
| P2-52 | Deployment prod adapters | promotion/rollback |
| P2-53 | Notification adapters | SMTP/SMS/push |
| P2-54 | Appointments SQL conformance | adapter tests |
| P2-55 | Consents conformance | adapter tests |
| P2-56 | OAuth2 tests + handlers | 0 -> suite |
| P2-57 | Orders conformance | adapter tests |
| P2-58 | Runtime-control multi-node | distributed journal |
| P2-59 | Realtime/search/export isolation | tenant keys |
| P2-60 | Platform exit evidence bundle | signed per commit |

---

## 10. Exit gate and evidence

**Phase exits:** R3 (G2/G3), R5 (G4), R6 (G5), R7 (G6), R8 (G8-G12).

**Platform exit requires, on one commit:**

1. 58 crates mapped; zero orphan; alias map resolved.
2. 8 layering inversions closed (or ADR-waived with owner + expiry).
3. Every port has a production implementation or a compile-time marker; no silent in-memory in prod profiles.
4. Tenant isolation proven across cache/storage/export/search/realtime/events/jobs.
5. Auth artefacts bound to tenant + revision + expiry; stale = deny.
6. Outbox/inbox fenced, idempotent, crash-safe; jobs/scheduler cluster-safe.
7. Composition produces a real plan; host boots config+composition+adapters.
8. Observability single init; deployment promotion/rollback adapters.
9. Conformance: PG/MySQL, cross-tenant, chaos, hostile WASM, query golden.
10. Evidence bundle signed and bound to the commit.

---

## 11. Risks

| Risk | Mitigation |
|---|---|
| 58-crate blast radius | wave order P0->P4; per-crate gates |
| In-memory defaults in prod | profile guard that refuses in-memory outside dev/test |
| Layering inversions | ports first, dependency removal second |
| Alias/canonical drift | CI check on alias map |
| DB evidence unavailable | mark `NOT_RUN`; never claim |
| Repos have no SQL adapters | adapter conformance tasks P2-54..57 |

---

**End of platform layer all-to-all master plan.**
