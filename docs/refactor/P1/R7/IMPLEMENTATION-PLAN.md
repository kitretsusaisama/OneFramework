# EGHIL — PHASE R7 IMPLEMENTATION PLAN — NO-REBUILD D0/D1/D2

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R7 executes **V8-07 / Waves W8-W9 / RF16, RF11, RF12 closure** of the MNC-grade refactor: activation CAS, formal simulation, D2 WASM runtime, no-rebuild guarantees.

---

## 1. Source anchors

- V9 Production Engineering Spec — §3 activation CAS (Tab 1 L134-248); §4 simulation/determinism (L250-290); §9 WASM (L661-728); §20 no-rebuild (L1253-1313)
- V8-07 phase mapping; RF16 executable no-rebuild loading; RF12 serving bundle; RF13 activation recovery.

---

## 2. Sub-phase task breakdown (S7.1-S7.4)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S7.1 | Activation ledger + CAS | **Verified 2026-12-02: no `active_head` symbol exists;** primitives are `FencingToken` (`control\src\fencing\fencing_token.rs:4`), `ActivationProtocol` (`activation\activation_protocol.rs:27`), `CutoverCoordinator` (`cutover_coordinator.rs:24`), `DurableActivationJournal` (`durable_recovery.rs:37`), `FleetGenerationCoordinator` (`fleet\fleet_generation.rs:50`), and four scattered `active_generation` fields. Define canonical `ActiveHead`; map A1-A7; CAS commit; controller procedure; serving-node procedure | Canonical ActiveHead defined; single CAS commit; fence predicate; pinning; rollback = new activation; idempotent | CAS qualification record |
| S7.2 | Formal spec + simulation | TLA+/Quint/P; determinism (seed runs twice, trace hash equal else `NON_DETERMINISTIC`); ports for time/entropy; nemesis menu; oracles A1-A7; spec-to-code trace validation; change coupling | A1-A7 model-checked/simulated; failing seeds are artifacts | Formal spec + simulation record |
| S7.3 | D2 WASM runtime | pooling allocator/InstancePre/COW/import resolution per (artifact digest, grant set); WIT world `eghil:extension@2.0.0`; trust tiers; ABI v1 frozen/v2 experimental; hostile module suite; isolation | Hostile module suite passes; isolation holds | WASM runtime qualification record |
| S7.4 | No-rebuild guarantees | `NR-BUILD`, `NR-RESTART`, `NR-INTERRUPTION`, `NR-FLEET`, `NR-ROLLBACK` measured separately | Rejected candidate leaves active generation unchanged | No-rebuild evidence |

---

## 3. Module-wise work package mapping

- WP-AUTH-01..03 (authorities); WP-RUNTIME-05 (WASM runtime); WP-DX-06 (package/distribution).

---

## 4. Features delivered

- D0/D1/D2 dynamic update capability (D3 always normal build).

---

## 5. Enterprise double-checks

- **W8/W9 exits**; **G6** no-rebuild; release owner; canary waves.

---

## 6. Exit gate and evidence

- **Exit gate:** W8/W9 exits; G6.
- **Evidence prerequisites:** A1-A7 model check/simulation; hostile module suite; `NR-BUILD`/`NR-RESTART` measured; rejected candidate leaves active generation unchanged.

---

## 7. Risks and open prerequisites

- D2 WASM ABI v2 experimental; ABI v1 frozen — compatibility discipline required.

---

## 8. Delta-closure task (audit DELTA-01 — binding)

### S7.0 W7 qualification enablement (entry to no-rebuild)
- **Actions:** per-requirement conformance registry under `conformance/` (requirement ID -> suite, must-pass + must-fail fixtures); `xtask conformance` headless runner emitting JSON `{req_id, suite, status, evidence_hash}`; analyzer preconditions (authority imports, generation pinning, CAS call sites); `testkit` headless harness with deterministic clock/entropy; spec links.
- **Tests:** CF harness config; UT registry completeness; MC missing case fails; SIM headless run.
- **Acceptance:** every V9 §2-§20 requirement has a registered case or owner-signed waiver with expiry; headless run clean; W7 gate recorded before R7 tests.
- **Deep task:** D7.0.1.

---

## 9. RF13 / capability completion tasks (binding)

### S7.5 Control-plane activation recovery (RF13; closes the RF gap)
- **Actions:** one activation authority in `crates/control` with a single persisted journal `{candidate, artifact_digest, epoch, fence, phase}`; monotonic fencing across restart; boot-time reconciliation of in-flight candidates; crash matrix before-stage / after-stage / after-commit / after-publish; multi-host ack convergence; PG/MySQL parity for the journal.
- **Code anchors:** `control\activation\durable_recovery.rs:37,65,92,150,180`; `cutover_coordinator.rs:24,41,61,85`; `fleet\fleet_generation.rs:36,50,90,118`; `fencing\fencing_token.rs:4`; `adapters\src\database\postgres\{outbox_storage,scheduler_store,jobstore}.rs`.
- **Tests:** crash injection at each phase boundary; restart proves fence strictly increases; two hosts cannot both commit; journal replay idempotent; PG/MySQL parity.
- **Acceptance:** A1-A7 hold across crash/restart; no dual-active generation; recovery emits evidence record.
- **Deep task:** D7.1 (extended).

---

## 10. Platform runtime execution (binding)

- **Detail:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) — P2-44/45/47/58.
- **Tasks:** data-plane CAS proof (P2-44), agents transport/budgets (P2-45), WASM write ABI (P2-47), runtime-control multi-node journal (P2-58; overlaps S7.5).
- **Exit additions:** one activation authority; distributed journal; hostile-WASM suite includes write profiles.

---

## 11. No-rebuild architecture all-to-all (binding)

- **Detail:** [`NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`](../NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-NO-REBUILD.md`](../DEEP-NO-REBUILD.md).

- **Scope:** no-rebuild chain - release signing/verification, zero-rebuild delta planning, serving, module registry/activation, integrity, deployment, CLI/evidence (`NR-BUILD`, `NR-RESTART`, `NR-INTERRUPTION`, `NR-FLEET`, `NR-ROLLBACK`).

- **Tasks:** NR-01..NR-20; deep DN7-S1..DN7-S6.

- **Exit additions:** executable artifact -> activation -> serving -> request chain with per-request generation pin; NR gates measurable on the same commit.

---
## 12. Control architecture all-to-all (binding)

- **Detail:** [`CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](../CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-CONTROL-ARCHITECTURE.md`](../DEEP-CONTROL-ARCHITECTURE.md).
- **Tasks:** C-01..C-22; deep DC-S1..DC-S12. **Exit additions:** durable control-plane; real reconciliation/fencing/rollout; unified canary; real approval; control/data-plane split; no `eghil-ops`/`eghil-admin` (note gap).

---

**End of Phase R7 implementation plan.**
