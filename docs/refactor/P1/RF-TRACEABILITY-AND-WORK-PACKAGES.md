# EGHIL — RF01-RF18 TRACEABILITY AND WORK-PACKAGE PLAN

**Document class:** RF traceability + work-package plan (P0 -> P1 closure)
**Date:** 2026-12-02
**Status:** TRACEABILITY COMPLETE (all 18 RFs mapped); 3 gaps closed by new tasks; execution NOT_RUN
**P0 source:** `docs\refactor\P0\` (RF01-RF18, acceptance matrix, integration plan, final status)
**P1 harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Code anchors:** [`CODE-ANCHORS-AND-CORRECTIONS.md`](CODE-ANCHORS-AND-CORRECTIONS.md)

---

## 0. Purpose

The P0 programme defined RF01-RF18. The P1 programme defined phases R0-R8. Until now the mapping between them was implicit and several RFs had no owning task. This document makes the mapping explicit, closes the gaps, and binds each RF to a phase task, deep task, code anchor, gate and evidence requirement.

## 1. Status conflict notice (P0 vs P1)

P0 claims (`RF08-RF18-FINAL-STATUS.md`, `IMPLEMENTATION-STATUS.md`) and the P1 re-run (`R0/BASELINE-TRUTH-REPORT.md`) disagree:

| Signal | P0 claim | P1 re-run (2026-12-02) |
|---|---|---|
| KF01 architecture guard | `0 blockers / 181 warnings, REVIEW_REQUIRED` | **BLOCKED**: 2 external-dependency blockers (`eghil-host-worker -> uuid`, `release -> ring`) |
| KF02 contract guard | `43/49, 0 blockers, 6 warnings` | **BLOCKED**: 6 blockers, gate `KF-P02-G03: BLOCKED`, 5 false source claims |
| P0 refactor contract suite | `37/37 PASS` | **22/23 PASS**, 1 FAIL (`test_release_does_not_retain_unused_direct_ring_dependency`) |
| Rust execution | not performed | `NOT_RUN` |
| Live PostgreSQL | not performed | `NOT_RUN` (no server) |

**Rule:** the P1 baseline is the authoritative current-tree evidence. P0 static claims are superseded until re-executed on the current commit. Every RF status below uses P1 vocabulary (`COVERED`, `PARTIAL`, `GAP-CLOSED`, `OPEN`, `NOT_RUN`, `BLOCKED`).

## 2. RF01-RF18 traceability matrix

| RF | Scope | P0 owner doc | P1 phase | P1 tasks (incl. deep) | Gate | Status |
|---|---|---|---|---|---|---|
| RF01 | Source audit / repository intelligence | `RF01/SOURCE-AUDIT.md` | R0 | S0.1-S0.5, D0.* | G0/W0 | COVERED (executed; final sign-off pending) |
| RF02 | Architecture ratification (Constitution v3 + 8 ADRs) | `RF02/*`, `ADRs/ADR-P0-01..08` | R1 | S1.1-S1.5 + S1.6 approval model | G1 | COVERED (execution BLOCKED: authority) |
| RF03 | Package disposition (79 members, 9 umbrellas) | `RF03/*` | R1 | S1.2, D1.2 | G1 | COVERED |
| RF04 | Kernel ownership / foundation boundary | `RF04/KERNEL-OWNERSHIP.md` | R2 | S2.1, D2.1 | G1/G4 | COVERED |
| RF05 | Runtime authority map | `RF05/RUNTIME-AUTHORITY.md` | R3/R7 | S3.1, S7.1, D3.1/D7.1 | G2/G6 | COVERED (implicit -> explicit below) |
| RF06 | Application composition / facade | `RF06/APPLICATION-COMPOSITION.md` | R3/R4 | S3.1, S4.2, D3.1/D4.2 | G2/G3 | COVERED |
| RF07 | KF01 dependency-edge reconciliation | `RF07/*` | R1/R2 | S1.4, S2.2 | G1 | COVERED (KF01 BLOCKED -> remediation) |
| RF08 | Package authority & consumer evidence | `RF08/*` | R1/R2 | S1.1, S1.7, D1.1 | G1 | COVERED (0/79 owners) |
| RF09 | Kernel/foundation contract convergence | `RF09/README.md` | R2 | S2.1-S2.3 + new RF09 work package | G1/G4 | **PARTIAL -> CLOSED (WP-RF09)** |
| RF10 | Host lifecycle & provider integration | `RF10/README.md` | R3 | S3.1-S3.4 + new RF10 work package | G2/G3 | **PARTIAL -> CLOSED (WP-RF10)** |
| RF11 | Plan -> executable request path | `RF11/README.md` | R3/R4/R7 | S3.1, S4.2, S7.3 | G2/G3/G6 | PARTIAL (route->handler E2E open) |
| RF12 | Serving generation & executable bundle | `RF12/README.md` | R7 | S7.1, S7.3 | G6 | COVERED (plan); execution NOT_RUN |
| RF13 | Control-plane activation/fencing/recovery | `RF13/README.md` | R7 | S7.1 + **new S7.5** | G6 | **GAP-CLOSED (WP-RF13)** |
| RF14 | Persistence / transactions / event delivery | `RF14/README.md` | R6 | S6.1-S6.4 + explicit RF14 tags | G5 | COVERED (implicit -> explicit) |
| RF15 | Identity / tenant / policy enforcement | `RF15/README.md` | R5 | S5.1-S5.3 | G4 | COVERED (SECURITY_BLOCKER -> sealing tasks) |
| RF16 | Facade & no-rebuild module integration | `RF16/README.md` | R4/R7 | S4.2, S7.3, S7.4 | G6 | PARTIAL (loader/rollback open) |
| RF17 | Compatibility & migration conformance | `RF17/README.md` | R2/R7/R8 | S2.3, S7.4 + **new S8.11** | G10 | **GAP-CLOSED (WP-RF17)** |
| RF18 | CI, qualification & release operations | `RF18/README.md` | R8 | S8.1-S8.6 + **new S8.12** | G8/G9/G12 | **GAP-CLOSED (WP-RF18)** |

## 3. Closed gaps (new binding work packages)

### WP-RF09 — Kernel/foundation contract convergence (R2)

- **RF09 requirements:** call-site map, versioned lifecycle mapping, golden vectors, deadline property tests, approved semantic owner, no clock aliasing.
- **Code anchors:** `kernel\src\clock\monotonic.rs:8,21,31`; `kernel\src\deadline.rs:16,23,30,40,45`; `kernel\src\lifecycle\state.rs:7,28,77`; `kernel\src\lifecycle\transition.rs:13,28,62,69`.
- **Tasks:** (1) produce call-site map for `Clock`/`Deadline`/`LifecycleState` across crates; (2) define versioned lifecycle mapping table (kernel vs application vs runtime vs control); (3) golden vectors for deadline arithmetic; (4) property tests: monotonicity, expiry, overflow; (5) assign semantic owner; (6) forbid clock aliasing (one clock source per operation).
- **Acceptance:** call-site map complete; lifecycle mapping approved; deadline property tests pass; no crate defines a parallel deadline type.

### WP-RF10 — Host lifecycle & provider integration (R3)

- **RF10 requirements:** compile/tests; optional-provider degradation; concurrency/drain; parallel `LifecycleEngine`; teardown/async `Drop` gap.
- **Code anchors:** `platform\eghil-application-host\src\lib.rs:108,161-185`; `crates\application\src\lifecycle\engine.rs:53,304,345,365`; `crates\application\src\lifecycle\state_machine.rs:16,79`; `crates\application\src\provider.rs:66`.
- **Tasks:** (1) optional provider failure => `Degraded`, not `Failed`; (2) concurrent start/shutdown tests; (3) drain deadline + in-flight accounting; (4) remove parallel `ApplicationState` (DCODE-10); (5) explicit async teardown (no blocking `Drop`); (6) lifecycle state transition table test.
- **Acceptance:** one lifecycle; optional provider degradation proven; no blocking teardown; concurrency tests green.

### WP-RF13 — Control-plane activation recovery (R7, new S7.5)

- **RF13 requirements:** one authority; durable monotonic fencing/leases; persist candidate/artifact/epoch/fence; restart reconciliation; multi-host/crash tests; PG/MySQL parity.
- **Code anchors:** `control\activation\durable_recovery.rs:37,65,92,150`; `cutover_coordinator.rs:24,41,61,85`; `fleet\fleet_generation.rs:36,50,90,118`; `fencing\fencing_token.rs:4`; `adapters\...\postgres\outbox_storage.rs`, `scheduler_store.rs`, `jobstore.rs`.
- **Tasks:** (1) single activation authority (control) with one persisted journal; (2) monotonic fence across restart; (3) reconcile in-flight candidates at boot; (4) crash matrix: before-stage / after-stage / after-commit / after-publish; (5) multi-host ack convergence; (6) PG/MySQL parity.
- **Acceptance:** A1-A7 hold across crash/restart; no dual-active generation; ledger/journal replay idempotent.

### WP-RF17 — Compatibility & migration conformance (R8, new S8.11)

- **RF17 requirements:** API/schema/ABI/event/job/checkpoint mixed-version matrix; expand/contract migrations; downgrade/forward-fix; minimum skew; PG/MySQL.
- **Code anchors:** `crates\release\src\manifest\release_manifest.rs`; `database\migrations-pairs\*.up/down.sql`; `database\migrations-mysql\*`; `platform\eghil-registry\src\lib.rs:640 ModuleManifest`; `platform\eghil-jobs\src\lib.rs:100 DurableJob`; `crates\build\src\planner.rs:12`.
- **Tasks:** (1) compatibility matrix definition per axis (API/schema/ABI/event/job/checkpoint); (2) expand/contract migration rehearsal on PG/MySQL; (3) downgrade + forward-fix procedures; (4) minimum supported skew tests; (5) G10 evidence record.
- **Acceptance:** mixed-version matrix passes within declared skew; downgrade path proven; no destructive migration.

### WP-RF18 — CI qualification & release operations (R8, new S8.12)

- **RF18 requirements:** commit-bound GitHub run; pinned Rust 1.92 fmt/check/test/clippy; live DB/chaos/load; signed artifacts/SBOM/provenance; deployment health/rollback.
- **Code anchors:** `.github\workflows\kf00-integrity.yml`, `kf02-contracts.yml`, `kf15-release-gates.yml`, `kf20-production-qualification.yml`, `kf21-native-evidence-qualification.yml`, `kf22-tpm2-qualification.yml`; `scripts\kf*.py`; `xtask\src\{gates,gate_evidence,dist,sbom,provenance}.rs`.
- **Tasks:** (1) commit-bound workflow run recorded; (2) pinned toolchain enforcement; (3) live DB matrix; (4) chaos/load lanes; (5) signed artifact + SBOM + provenance verification; (6) deployment health/rollback drill.
- **Acceptance:** one commit-bound green run covering G2/G3/G5/G8/G9; all artifacts verified; rollback drill recorded.

## 4. Explicit RF tags for implicit phases

| RF | Phase task to tag |
|---|---|
| RF05 | R3-S3.1, R7-S7.1 |
| RF06 | R3-S3.1, R4-S4.2 |
| RF09 | R2-S2.1..S2.3 |
| RF10 | R3-S3.1..S3.4 |
| RF11 | R3-S3.1, R4-S4.2, R7-S7.3 |
| RF14 | R6-S6.1..S6.4 |
| RF16 | R4-S4.2, R7-S7.3..S7.4 |
| RF17 | R2-S2.3, R7-S7.4, R8-S8.11 |
| RF18 | R8-S8.1..S8.6, R8-S8.12 |

## 5. RF-level evidence requirements

| Gate | RFs that must evidence it |
|---|---|
| G0 | RF01, RF08, RF18 |
| G1 | RF02, RF03, RF04, RF07, RF08, RF09 |
| G2 | RF05, RF06, RF10, RF11, RF18 |
| G3 | RF06, RF10, RF11, RF18 |
| G4 | RF04, RF09, RF15 |
| G5 | RF14, RF17 |
| G6 | RF12, RF13, RF16 |
| G7 | RF18 |
| G8 | RF18 |
| G9 | RF18 |
| G10 | RF17 |
| G11 | R8-S8.10 (docs) |
| G12 | RF02, RF18, R1-S1.6 |

## 6. Honest close-out

- All 18 RFs are now traced to a P1 phase, task, gate and evidence requirement.
- 3 RFs had no owning task and are closed by binding work packages (RF09/10 explicit; RF13/17/18 new tasks).
- No execution evidence is claimed; every status remains `NOT_RUN`/`BLOCKED` until re-executed on the current commit.

---

**End of RF01-RF18 traceability and work-package plan.**
