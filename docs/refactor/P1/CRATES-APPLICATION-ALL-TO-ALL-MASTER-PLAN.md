# EGHIL — APPLICATION LAYER ALL-TO-ALL MASTER PLAN

**Document class:** Application-layer master plan
**Date:** 2026-12-02
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** `crates/application` (36 src files, ~3,237 LOC, 8 test files, ~2,390 LOC, 63 tests) + `platform/eghil-application-host` (production composition root)
**Phase:** R3 (V8-03 / Wave W3 / EPIC K3)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Register:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| Source files | **36** (incl. `lib.rs`, `app.rs`, `container.rs`, `provider.rs`, `outbox.rs`, `validation.rs`; `composition/*`; `lifecycle/*`; `manifest/*`; `modules/*`; `plan/*`; `sdk/*`) |
| LOC | ≈3,237 |
| Test files | **8** (`composition, container_and_validation, kaf001_lifecycle_engine, lifecycle, outbox_coordinator, provider_lifecycle, reference_saas, sdk_client`) |
| Tests | **63** `#[test]` fns |
| Builder | `ApplicationBuilder` (`app.rs:14-18` name/container/route_table/provider_registry; build 64) |
| Instance | `ApplicationInstance` (`app.rs:144-203`; clone; state; drain; shutdown) |
| Container | `Container` (`container.rs:42`; freeze; graph validate; tenant scopes) |
| Providers | `ServiceProvider` trait + `ProviderRegistry` (`provider.rs:13,43`) |
| Lifecycle | TWO parallel implementations: legacy builder path (`ApplicationState`, `ApplicationLifecycle`, `TransactionalBootCoordinator`) vs kernel-backed `LifecycleEngine` (`lifecycle/engine.rs:53`) + `LifecyclePolicy` (`contract.rs:28`) |
| Plans/modules | `Composer`, `DependencyResolver`, `ModuleResolver`, `ApplicationPlan`, `RouteTable`, `ServiceGraph`, manifests, `Module`/`ModuleLifecycle`/`ModuleContext` |
| Outbox | `TransactionalOutboxCoordinator` + `OutboxSink` + `UnitOfWorkContext` (`outbox.rs`) |
| Validation | `Validate`, `ValidationError`, `FieldViolation`, `Rules` (`validation.rs`) |
| SDK | `KelsonClient`, `TenantClient`, `SdkConfig`, `SdkError` (`sdk/*`) |

---

## 2. Disposition

| Area | Decision | Task |
|---|---|---|
| Builder + instance | **Keep** the public shape (`ApplicationBuilder::build -> ApplicationInstance`) | AA-01 |
| Legacy lifecycle (state machine + coordinator) | **Retire** in favour of kernel-backed `LifecycleEngine` (converge) | AA-02 |
| Container | Keep (DI); graph validate + tenant scope | AA-03 |
| ProviderRegistry | Keep (Kahn topo order); `async Provider` contract (ADR 0053 §3) | AA-04 |
| Module/plan composition | Keep; tests missing for module resolver/plan module-level | AA-05 |
| Outbox coordinator | Keep; tests strong (4) | AA-06 |
| Validation | Keep; tests partial (no `ModuleResolver` coverage) | AA-07 |
| SDK | Keep; client tests thin (1) | AA-08 |
| Host (platform) | ApplicationHost delegates boot to `eghil_lifecycle::LifecycleBoot` (`lib.rs:161-178`) | AA-09 |

---

## 3. Task register (AA-01 … AA-20)

| ID | Task | Acceptance | Gate |
|---|---|---|---|
| AA-01 | Converge lifecycle: builder path → `LifecycleEngine` or engine path → builder | single source of truth; 63 tests green | G2/G3 |
| AA-02 | Retire legacy `ApplicationState` user surface | `kernel::lifecycle` owned by kernel; no second state machine | G2/G3 |
| AA-03 | Container graph validation hardening | cycle/missing/circular errors | G2/G3 |
| AA-04 | Async Provider contract conformance (`Provider::boot/shutdown async`) | ADR 0053 | G2/G3 |
| AA-05 | Module resolution + plan completeness tests | `ModuleResolver::discover_from_dir`, `Composer` full matrix | G2/G3 |
| AA-06 | Outbox coordinator semantics | 4 tests already; extend rollback paths | G5 |
| AA-07 | Validation surface | rules/eval/report; module-level coverage | G5 |
| AA-08 | SDK client | tenant scoping, retries, health | G3 |
| AA-09 | Host boot wiring | application-host → lifecycle boot | G2/G3 |
| AA-10..AA-20 | Supporting (risk register, audit, evidence) | — | — |

---

## 4. Exit criteria (R3 / G2 / G3)

- One application composition path (`ApplicationBuilder` → single lifecycle) end-to-end.
- 63 tests + new module/plan/SDK tests green.
- No second DI or lifecycle state machine.

---

**End of application layer all-to-all master plan.**
