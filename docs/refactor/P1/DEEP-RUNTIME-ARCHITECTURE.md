# EGHIL — RUNTIME ARCHITECTURE DEEP PLAN

**Document class:** Deep runtime-architecture plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Deep tasks DRT-S1..DRT-S10 for runtime architecture.
**Maps:** RT-01..RT-20 in `RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`; deep `DEEP-PLATFORM-RUNTIME.md`.

---

## 1. Deep task map

| Task | Deep task | Anchors | Gate |
|---|---|---|---|
| DRT-S1 | ServingPlane deep | `crates/runtime/src/serving/mod.rs:266,332,377,399,491,531`, `port.rs:26`, `context.rs:26`, `http.rs:178` | G6 |
| DRT-S2 | Generation deep | `generation.rs`,`generation_registry.rs:33`,`generation_lease.rs:9`,`activation_set.rs`,`lifecycle.rs`,`pinning.rs`,`resource_graph.rs` | G6 |
| DRT-S3 | Execution TCB deep | `eghil-engine/src/engine.rs`,`plan.rs`,`plan_compiler.rs`,`unit.rs`,`memory.rs`,`concurrency.rs`,`idempotency.rs`,`ports.rs` | G3/G5 |
| DRT-S4 | Lifecycle deep | `eghil-lifecycle/src/lib.rs:427,532,585,637,703,905`, `application::lifecycle/engine.rs`, `state_machine.rs`,`contract.rs` | G2 |
| DRT-S5 | Composition deep | `eghil-composition/src/resolver.rs:76,188`, `schema.rs`, `extensions.rs`,`delta.rs`, `application::app.rs`, `container.rs`,`provider.rs`,`composition/*` | G2/G3 |
| DRT-S6 | Runtime-control deep | `eghil-runtime-control/src/activation.rs`,`candidate.rs`,`journal.rs`,`rollout.rs`,`distributed_serving.rs`,`serving_bridge.rs`,`fleet*`, `eghil-runtime-data-plane` | G6 |
| DRT-S7 | Transport + HTTP deep | `eghil-http/src/middleware*.rs`,`ingress`,`guard`,`jwt`,`session_mw`,`csrf`,`middleware_catalog`,`security_headers`, `crates/runtime/src/serving/http.rs` | G3/G6 |
| DRT-S8 | WASM deep | `eghil-wasm/src/lib.rs`, `crates/runtime/src/wasm/*`, `eghil-sdk`, `eghil-contract` | G3/G6 |
| DRT-S9 | Request pipeline deep | `crates/runtime/src/request/*`, `routing/radix_router.rs`, `component/*`, `engine/dispatcher.rs`,`executor.rs` | G3 |
| DRT-S10 | Agent/job/query + SDK deep | `crates/runtime/src/agent/*`,`job/*`,`query/*`, `eghil-application-host`, `eghil-client`, `eghil-sdk`, `platform-services` runtime | G3/G5 |

## 2. Exit criteria

- One lifecycle; one serving runtime; one pinning; real composition; no runtime stubs.
- KER-03, D-53, no-rebuild, admission/fencing preserved; all evidence recorded at execution (currently NOT_RUN).

---

**End of runtime architecture deep plan.**
