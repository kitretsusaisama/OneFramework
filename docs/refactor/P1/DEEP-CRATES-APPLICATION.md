# EGHIL — APPLICATION LAYER DEEP PLAN: CRATES/APPLICATION + APPLICATION HOST

**Document class:** Deep application-layer plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** `crates/application` (builder/container/providers/lifecycle/manifests/modules/plans/outbox/validation/sdk) + `platform/eghil-application-host` (boot delegation)

---

## 1. Deep task map

| Task | Deep task | Anchors | Exit |
|---|---|---|---|
| AA-01-01 | Builder state → `LifecycleEngine` | `app.rs:64-136`, `lifecycle/engine.rs:53,304,365` | single lifecycle |
| AA-01-02 | Engine start/stop contract | `engine.rs:304,365`, `lifecycle/mod.rs:31 wait_cancelled` | green tests |
| AA-02-01 | Retire legacy state machine | `lifecycle/state_machine.rs:16-148`, `lifecycle/errors.rs:25,200`, `lifecycle/contract.rs:28,103` | 63 tests |
| AA-03-01 | DI graph validation deep | `container.rs:42,79-99`, `provider.rs:66` | tests |
| AA-05-01 | Module/plan deep | `composition/module_resolver.rs:10, module_trait.rs:7, module_manifest.rs:32, plan/route_table.rs:28, plan/service_graph.rs:7` | tests |
| AA-06-01 | Outbox coordinator deep | `outbox.rs:34,40,92`, tests `outbox_coordinator_tests.rs:271` | G5 |
| AA-08-01 | SDK deep | `sdk/client.rs:13,67,107`, `sdk/config.rs`, tests | G3 |
| AA-09-01 | Host deep | `eghil-application-host/src/lib.rs:105,119,161,178,214,249,257,277` | G2/G3 |

## 2. Deep task register (AA-01-01 … AA-09-01)

| Task | Content | Gate |
|---|---|---|
| AA-01-01/02 | Converge lifecycle paths; retire legacy | G2/G3 |
| AA-02-01 | Retire second state machine | G2/G3 |
| AA-03-01 | DI hardening | G2/G3 |
| AA-05-01 | Module/plan tests | G2/G3 |
| AA-06-01 | Outbox semantics | G5 |
| AA-08-01 | SDK | G3 |
| AA-09-01 | Host boot | G2/G3 |

---

**End of deep application layer plan.**
