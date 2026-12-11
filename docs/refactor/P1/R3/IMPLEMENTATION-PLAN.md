# EGHIL — PHASE R3 IMPLEMENTATION PLAN — FRAMEWORK CONTRACT CONSOLIDATION AND SINGLE BOOT/RUNTIME PATH

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R3 executes **V8-03 / Wave W3 / EPIC K3** of the MNC-grade refactor: consolidate the framework into a single composition root, one typed host lifecycle, one operation envelope, and one serving handle.

---

## 1. Source anchors

- V8 Production Architecture Spec — Phase V8-03 (framework contract consolidation)
- V6 Master Plan — Wave W3, §V4.2.4 module contract
- V9 Production Engineering Spec — §20 no-rebuild, §21-25 self-heal/perf/distribution
- RF traceability: RF05 (runtime authority), RF06 (composition), RF10 (host lifecycle), RF11 (plan->request).

---

## 2. Sub-phase task breakdown (S3.1-S3.4)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S3.1 | One composition root | Public facade -> application host + composition root -> capability APIs -> owned ports -> provider adapters | Single composition root; no duplicate composition roots | Composition root contract |
| S3.2 | Typed host lifecycle state machine | `Created -> Configured -> Validated -> Prepared -> Starting -> Ready -> Draining -> Stopping -> Stopped` (+`Failed/Degraded/RecoveryRequired/Quarantined`) with consuming transitions | Full state machine implemented and consumed | Lifecycle state machine |
| S3.3 | Operation envelope | **Verified 2026-12-02: no `OpCtx` exists.** Consolidate the three real contexts — `ServingContext` (`runtime\src\serving\context.rs:26`), `RequestContext` (`request\request_context.rs:11`), `RuntimeInvocationContext` (`engine\execution_context.rs:10`) — into one `OpCtx` (op, deadline, cancel, generation pin, fence, trace; trace = correlation only) with a per-call-site migration map and deprecation shims | Envelope implemented with migration map; trace correlation only | OpCtx contract |
| S3.4 | Serving handle | **Verified 2026-12-02: no `ArcSwap`.** Publication uses `EpochRegistry { current_epoch: AtomicU64, active_set: RwLock<Arc<ActivationSet>> }` (`generation\pinning.rs:12-16`; acquire 81, swap 115, CAS 125) plus `ServingPlane` (`serving\mod.rs:266`, publish 377, prune 491, handle 531). Decide explicitly: (a) add `arc-swap` and migrate with loom proof, or (b) formalize the epoch-RwLock as the mechanism; no partial generation mix | Decision recorded (a/b); pins/drain correct; no partial mix | Serving handle |

---

## 3. Module-wise work package mapping

- WP-RUNTIME-01 (lifecycle/state) through WP-RUNTIME-08 (shutdown/drain).

---

## 4. Features delivered

- Composition / host / execution contracts; capability module contracts (§V4.2.4 full checklist).

---

## 5. Enterprise double-checks

- **W3 exit**; **G2** build; **G3** functional.

---

## 6. Exit gate and evidence

- **Exit gate:** W3 exit; G2; G3.
- **Evidence prerequisites:** single-boot integration tests, lifecycle state tests, OpCtx tests, serving handle loom proof.

---

## 7. Risks and open prerequisites

- None beyond R0 exit evidence; runtime work is R2/R3-class and may be gated by kernel phase outcomes.

---

## 8. Delta-closure task (audit DELTA-03 — binding)

### S3.5 Configuration contract (V6 §13)
- **Actions:** typed config schema in `platform/eghil-configuration`; precedence `env > file > default`; unknown-key fail-closed; profile-aware validation bound to lifecycle `Configured -> Validated`; secret redaction in `Debug`/dump; config drift check; canonical samples in `config/`.
- **Tests:** UT precedence; CF unknown key; PG profile matrix; DRIFT config-vs-schema.
- **Acceptance:** no runtime start without `Validated` config; unknown keys fail closed; secrets absent from dumps; drift check in CI.
- **Deep task:** D3.5.1.

---

## 9. Platform layer all-to-all (binding)

- **Detail:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) — 58 crates, 8 layering inversions, P2-01..P2-60.
- **R3 scope:** P2-06..P2-27 — remove inversions (`http -> platform-services`, `command -> engine`, `jobs -> engine`, `contracts -> context`, `context -> data-plane`, `views -> http`), real composition plan bridge (P2-18), host boot wiring (P2-23), durable engine backend (P2-24), HTTP body/inversion fixes (P2-25/26).
- **Exit additions:** zero orphan crates; every port has a production impl or compile-time marker; composition produces non-empty plan.

---

## 10. Application layer all-to-all (binding)

- **Detail:** [`CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md`](../CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-CRATES-APPLICATION.md`](../DEEP-CRATES-APPLICATION.md).
- **Scope:** `crates/application` (36 src / 8 tests / 63 tests) + `platform/eghil-application-host` boot delegation.
- **Tasks:** AA-01..AA-20; deep AA-01-01..AA-09-01.
- **Exit additions:** single application composition/lifecycle path; module/plan/host evidence.

---

## 11. Runtime architecture all-to-all (binding)

- **Detail:** [`RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](../RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-RUNTIME-ARCHITECTURE.md`](../DEEP-RUNTIME-ARCHITECTURE.md).
- **Tasks:** RT-01..RT-20; deep DRT-S1..DRT-S10. **Exit additions:** one lifecycle; one serving runtime; one pinning; real composition; KER-03/D-53/no-rebuild.

---

**End of Phase R3 implementation plan.**
