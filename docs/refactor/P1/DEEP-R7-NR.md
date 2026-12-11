# EGHIL — PHASE R7 DEEP IMPLEMENTATION PLAN — NO-REBUILD D0/D1/D2

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored; delta tasks appended)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S7.1 (activation CAS), S7.2 (formal spec + simulation), S7.3 (D2 WASM runtime), S7.4 (no-rebuild guarantees).

## 1. Deep task authoring status

| Deep task | Status |
|---|---|
| Deep S7.1-01 — activation CAS fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S7.2-01 — formal spec/simulation fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S7.3-01 — D2 WASM runtime fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S7.4-01 — NR guarantees fn-level | AUTHORED (contracts below; tests/acceptance defined) |

## 2. Deep task contracts (authed, to be formalised)

### Deep S7.1-01 — Activation CAS fn-level
- Targets: `control.fence`, `control.generation`, `control.activation`, `control.active_head`, `control.node_ack`.
- Contract: single CAS commit; fence predicate; pinning; rollback = new activation; idempotent activation.

### Deep S7.2-01 — Formal spec + simulation fn-level
- TLA+/Quint/P; determinism (seed runs twice, trace hash equal else `NON_DETERMINISTIC`); ports for time/entropy; nemesis menu; oracles A1-A7; spec-to-code trace validation; change coupling.

### Deep S7.3-01 — D2 WASM runtime fn-level
- Pooling allocator/InstancePre/COW/import resolution per (artifact digest, grant set); WIT world `eghil:extension@2.0.0`; trust tiers; ABI v1 frozen/v2 experimental; hostile module suite; isolation.

### Deep S7.4-01 — NR guarantees fn-level
- `NR-BUILD`, `NR-RESTART`, `NR-INTERRUPTION`, `NR-FLEET`, `NR-ROLLBACK` measured separately; rejected candidate leaves active generation unchanged.

## 3. Missing items audit (R7)

- **None flagged** at deep layer authoring.

## 4. Exit linkage

- Deep exit -> phase exit (W8/W9, G6).

---

## 4. Deep delta task — W7 qualification enablement (DELTA-01)

### Deep S7.0-01 — W7 conformance harness
- **Targets:** `conformance/` registry; `xtask/` runner; `automation/eghil-analyzer` preconditions; `crates/testkit` headless harness; `specs/` links.
- **Contract:** `ConformanceCase { req_id, suite, must_pass, must_fail, waiver }`; runner emits `{req_id, suite, status, evidence_hash}`; `HarnessBuilder::headless()` injects deterministic clock/entropy.
- **Steps:** (1) enumerate V9 §2-§20 requirement IDs; (2) register must-pass/must-fail fixtures per requirement; (3) implement headless runner + JSON evidence; (4) analyzer preconditions (authority imports, generation pinning, CAS call sites); (5) waiver expiry enforcement.
- **Tests:** CF harness config; UT registry completeness; MC missing case fails; SIM headless run.
- **Acceptance:** no no-rebuild (W8) test starts before W7 harness evidence exists; unregistered requirement fails the gate.

---

## 5. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- Fencing: `crates\control\src\fencing\fencing_token.rs:4` (`new` 9, `next` 13, `is_newer_than` 19); `stale_writer_guard.rs:14,29`.
- Activation: `control\activation\activation_protocol.rs:5 ActivationPhase`, `:27 ActivationProtocol` (`prepare` 30, `commit` 39, `abort` 48); `cutover_coordinator.rs:24` (`begin_cutover` 41, `drain_tick` 61, `finalize` 85).
- Durable recovery: `control\activation\durable_recovery.rs:37 DurableActivationJournal`, `:65 stage_candidate`, `:92 commit_activation`, `:150 recover_from_crash`, `:180 active_generation()`.
- Fleet: `control\fleet\fleet_generation.rs:36 EnvironmentGenerationState`, `:50 FleetGenerationCoordinator`, `:90 propose_candidate`, `:118 promote_active`.
- **No `active_head` symbol** — four scattered `active_generation` fields; canonicalize in S7.1.
- WASM: `runtime\src\wasm\*` (`WasmEngine` 8, `WasmSandbox` 43, `ExtensionGovernanceEngine` 110, `HostCallMediator` 11).

---

**End of Phase R7 deep implementation plan.**
