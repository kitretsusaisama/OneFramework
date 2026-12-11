# EGHIL — RUNTIME ARCHITECTURE ALL-TO-ALL MASTER PLAN

**Document class:** Runtime-architecture master plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Runtime architecture - canonical serving runtime `crates/runtime`; execution TCB `platform/eghil-engine`; host `platform/eghil-application-host`; lifecycle `platform/eghil-lifecycle`; composition `platform/eghil-composition`; data plane `platform/eghil-runtime-data-plane`; control `platform/eghil-runtime-control`; transport `platform/eghil-http`; WASM `platform/eghil-wasm` + `crates/runtime::wasm`; SDK `platform/eghil-sdk`; client `platform/eghil-client`; `crates/application` (legacy lifecycle); `crates/platform-services` runtime parts.
**Phase:** R3 (G2/G3) + R7 (G6); see also `DEEP-PLATFORM-RUNTIME.md`, `NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`, `CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md`, `CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`.
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| Two runtime layers | `crates/runtime` (kernel-based, immutable Generation, ServingPlane) vs `eghil-*` (eghil_foundation-based, ExecutionPlan pipeline, SnapshotCell) - separate, not converged |
| crates/runtime | 48 src + 26 tests, 118 test-fns; Generation(14-state)/GenerationRegistry/EpochRegistry/ServingPlane/RadixRouter/RequestPipeline/RateLimiter; lightweight wasm; Job*/Agent*/Query* (query no executor) |
| ServingPlane::handle | publication gate, AdmissionLeaseDeadline, pin (Arc), handler table clone, router lookup, capability check, ServingContext, cancellation, timeout select, stamp generation/correlation |
| eghil-engine | ExecutionPlan + compiler; execute_attested->verify_context->execute_verified_context[_with_fence]; authz->fence->concurrency->idempotency->ExecutionPermit->ExecutionBackend; KER-03 guard; InMemoryBackend; deprecated execute() no-op |
| eghil-lifecycle | LifecycleBoot boot topo->init->boot->ready->freeze; rollback; shutdown; ServiceRegistry; Provider (is_optional IGNORED); ModuleRegistry |
| application::LifecycleEngine | second lifecycle machine (honors is_optional); separate ApplicationBuilder legacy |
| eghil-composition | resolve pure; to_application_plan returns EMPTY plan |
| eghil-runtime-data-plane | RuntimeSnapshot+SnapshotCell CAS+PinGuard+retain/drain; no I/O |
| eghil-runtime-control | Activator+Candidate+Journal+Rollout; feature-gated serving-bridge/fleet |
| eghil-http | transport-only axum; own admission/middleware; no generation pinning |
| eghil-wasm | WasmHost/WasmPlugin; fuel+epoch; guest ABI v1/v2; fail-closed imports |
| counts | ~407 files, ~1058 tests in scope |

## 2. Disposition

| Area | Decision | Tasks |
|---|---|---|
| Serving runtime | keep crates/runtime canonical; single generation pin + sealed activation | RT-01..RT-04 |
| Execution TCB | keep eghil-engine; preserve KER-03/D-53 | RT-05..RT-07 |
| Lifecycle | converge to ONE lifecycle (kernel-backed eghil-lifecycle); retire second machine | RT-08..RT-10 |
| Composition | fix to_application_plan empty; converge application vs eghil | RT-11..RT-12 |
| Data plane | keep SnapshotCell; wire it to serving; retire unused EpochRegistry | RT-13 |
| Control bridge | wire eghil-runtime-control serving-bridge; durable activation | RT-14 |
| Transport | eghil-http fed by ServingPlane admission | RT-15 |
| WASM | converge to eghil-wasm; drop stubs in crates/runtime::wasm | RT-16 |
| Agent/job/query | fill reachable states; wire job worker; query executor | RT-17..RT-19 |
| SDK/client | guest ABI + real provider | RT-20 |

## 3. Task register (RT-01..RT-20)

| ID | Task | Acceptance | Gate |
|---|---|---|---|
| RT-01 | ServingPlane single-pin + admission hardening | per-request one generation; lease TTL | G6 |
| RT-02 | Sealed activation authority | claim once; CAS publish | G6 |
| RT-03 | Handler table lifecycle + prune | drained removed; no orphan | G6 |
| RT-04 | Request pipeline + capability boundary | fail-closed; cancellation | G3 |
| RT-05 | eghil-engine pipeline conformance | KER-03; D-53 | G3/G5 |
| RT-06 | Idempotency + concurrency | reserve/complete/abandon; FIFO | G3/G5 |
| RT-07 | Backend parity (InMemory vs Postgres) | same invariants | G3/G5 |
| RT-08 | ONE lifecycle | eghil-lifecycle canonical; no second machine | G2 |
| RT-09 | Provider::is_optional honored | RF10 optional degradation | G2 |
| RT-10 | Boot/shutdown symmetry + leak_report | reverse dispose; one-shot | G2 |
| RT-11 | eghil-composition to_application_plan real | no empty plan | G2/G3 |
| RT-12 | ApplicationBuilder vs host convergence | single composition root | G2/G3 |
| RT-13 | SnapshotCell canonical pinning | serving uses it; EpochRegistry retired | G6 |
| RT-14 | Durable activation control bridge | journal+CAS+fencing; reconcile | G6 |
| RT-15 | Transport fed by serving | admission consistent | G3/G6 |
| RT-16 | WASM convergence | eghil-wasm canonical; no stubs | G3/G6 |
| RT-17 | Agent state reachability + checkpoint | persist + verify | G3 |
| RT-18 | Job scheduler worker + retry | durable fencing | G5 |
| RT-19 | Query executor | plan->execute | G5 |
| RT-20 | SDK guest ABI + real AI client | no stub provider | G3 |

## 4. Exit criteria

- One lifecycle; one serving runtime; one pinning mechanism; real composition plan.
- KER-03 + D-53 + no-rebuild chain hold; rejected candidate leaves active generation unchanged.
- No stubs in runtime hot path; all counts green at execution (currently NOT_RUN).

---

**End of runtime architecture all-to-all master plan.**
