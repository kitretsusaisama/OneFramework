# EGHIL — PLATFORM LAYER DEEP PLAN: RUNTIME / COMPOSITION / OPS

**Document class:** Deep platform plan
**Date:** 2026-12-02
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** Platform runtime crates: eghil-composition, eghil-application-host, eghil-engine, eghil-http, eghil-http-client, eghil-sdk, eghil-runtime-control, eghil-runtime-data-plane, eghil-agents, eghil-tools, eghil-mcp, eghil-wasm, eghil-client, ops crates (telemetry/tracing/metrics/logging/deployment/notifications/repos)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)

---

## 1. Deep task map

| Task | Scope | Anchors | Exit evidence | Gate |
|---|---|---|---|---|
| DPR-D3-S1 | Real composition plan | eghil-composition resolver `src\resolver.rs:76`, `to_application_plan :231` | plan contains modules/routes/services | G2/G3 |
| DPR-D3-S2 | Host boot wiring | eghil-application-host lib `src\lib.rs:105,119,161` | boot = config+composition+adapters | G2/G3 |
| DPR-D3-S3 | Durable engine backend | eghil-engine `src\memory.rs:52 InMemoryBackend` | PG/MySQL backend contract | G2/G3 |
| DPR-D3-S4 | HTTP inversion + body | eghil-http `src\lib.rs:84,181; guard.rs:81; middleware.rs:783; signed.rs:102`; platform-services dep | no platform-services dep | G2/G3 |
| DPR-D3-S5 | SDK | eghil-sdk `src\lib.rs:495,263,685; model.rs:43; token.rs:32` | unsafe reviewed; futures reactor; 2 tests + suite | G3 |
| DPR-D3-S6 | Runtime-control / data-plane | runtime-control `activation.rs:150; journal.rs:449; serving_bridge.rs:140; fleet_management.rs:19`; data-plane `snapshot.rs:47,173; cell.rs:92` | distributed journal; CAS proof | G6 |
| DPR-D3-S7 | WASM write ABI | eghil-wasm `src\lib.rs:855,1055,1294,1603,1846` | read+write profiles | G6 |
| DPR-D3-S8 | Ops surface | telemetry/tracing/metrics/logging/deployment/notifications/repos | cross-crate conformance | G8-G12 |

---

## 2. Deep task register (DPR-D3-S1 … DPR-D3-S8)

| Task | Content |
|---|---|
| DPR-D3-S1 | `to_application_plan` returns empty `modules/routes/services` → replace with real graph-derived plan; `plan_bridge` stub closed |
| DPR-D3-S2 | Host boot must wire composition → registry → modules → adapters; reserved routes only today |
| DPR-D3-S3 | InMemoryBackend → durable port impl (adapter-level) |
| DPR-D3-S4 | Remove `platform-services` dep from eghil-http; membership port move; request-body round-trip |
| DPR-D3-S5 | SDK: 10 registered unsafe sites, futures reactor, smoke tests |
| DPR-D3-S6 | Distributed activation journal; ServingBridge atomicity; data-plane pin/CAS proof |
| DPR-D3-S7 | WASM write ABI (read-only default) |
| DPR-D3-S8 | Observability single init; deployment adapters; repo conformance |

---

## 3. Exit criteria (R3/R7/R8)

- Composition produces a non-empty, hash-verified plan.
- Engine durable backend present; HTTP has no services-crate inversion; SDK clean.
- Runtime-control distributed; WASM write policy; ops conformance.

**End of deep runtime plan.**
