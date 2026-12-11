# EGHIL REFACTOR — DOCUMENTATION ENTRY POINT

**Status:** plans complete and code-verified; execution `NOT_RUN` (no build/test/live-DB evidence yet)
**Baseline commit:** `7bf91e31dd82863879ab92c1285c0225a991fd0d` (2026-11-28), tracked tree clean
**Toolchain:** Rust 1.92.0, host `x86_64-pc-windows-msvc`
**Last updated:** 2026-12-02

---

## 1. What is in this tree

| Directory | Programme | Content |
|---|---|---|
| `P0/` | RF01-RF18 source-backed workstreams | Source audit, architecture constitution + ADRs, package disposition, ownership, status matrices |
| `P1/` | MNC-grade execution programme | Harness, phase plans R0-R8, deep function-level plans, audit, delta closure, code anchors, RF traceability, capability register |

P0 defines **what must be true**. P1 defines **how it will be executed and proven**. P1 is the authoritative execution plan; P0 static claims are superseded where they conflict with the P1 baseline re-run.

## 2. P1 document map (read in this order)

| # | Document | Purpose | Status |
|---|---|---|---|
| 1 | [`P1/MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](P1/MNC-GRADE-REFRACTOR-MASTER-PLAN.md) | Harness: phase/deep/audit indexes, gates, rules | COMPLETE |
| 2 | [`P1/MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](P1/MNC-GRADE-REFRACTOR-STEP-LEDGER.md) | Executed-step ledger, blockers 1-11, gate table | LIVE |
| 3 | [`P1/R0/BASELINE-TRUTH-REPORT.md`](P1/R0/BASELINE-TRUTH-REPORT.md) | Executed baseline: metadata, KF00/KF01/KF02, P0 suite | COMPLETED (execution) |
| 4 | [`P1/R1/IMPLEMENTATION-PLAN.md`](P1/R1/IMPLEMENTATION-PLAN.md) … [`P1/R8/IMPLEMENTATION-PLAN.md`](P1/R8/IMPLEMENTATION-PLAN.md) | Phase plans: sub-phases, tasks, acceptance, features, double-checks, exit evidence | COMPLETE |
| 5 | [`P1/DEEP-INDEX.md`](P1/DEEP-INDEX.md) | Deep-plan inventory + missing-items register | COMPLETE |
| 6 | [`P1/DEEP-R1-GOV.md`](P1/DEEP-R1-GOV.md) … [`P1/DEEP-R8-QUAL.md`](P1/DEEP-R8-QUAL.md) | Function-level deep tasks, tests, acceptance, code anchors | COMPLETE |
| 7 | [`P1/CODE-ANCHORS-AND-CORRECTIONS.md`](P1/CODE-ANCHORS-AND-CORRECTIONS.md) | Plans verified against real file:line; DCODE-01..18 | VERIFIED (read-only) |
| 8 | [`P1/AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md`](P1/AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md) | Artifact + code coverage matrices; DELTA-01..13 | COMPLETE |
| 9 | [`P1/DELTA-CLOSURE-PLAN.md`](P1/DELTA-CLOSURE-PLAN.md) | Every delta → phase task + deep task + tests + gate | 13/13 CLOSED-BY-PLAN |
| 10 | [`P1/DEEP-COVERAGE-MATRIX.md`](P1/DEEP-COVERAGE-MATRIX.md) | Requirement → phase → deep → gate | COMPLETE |
| 11 | [`P1/RF-TRACEABILITY-AND-WORK-PACKAGES.md`](P1/RF-TRACEABILITY-AND-WORK-PACKAGES.md) | RF01-RF18 → phases/tasks/gates; RF gaps closed | COMPLETE |
| 12 | [`P1/CAPABILITY-WORK-PACKAGES.md`](P1/CAPABILITY-WORK-PACKAGES.md) | All 76 workspace units → layer/phase/status; CAP-01..08 | COMPLETE |
| 13 | [`P1/R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md`](P1/R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md) | 56 kernel files, item invariants, 13 consumers, K2-01..K2-42 | COMPLETE |
| 14 | [`P1/PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](P1/PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) | 58 platform crates, 8 inversions, P2-01..P2-60 | COMPLETE |
| 15 | [`P1/DEEP-PLATFORM-DATA.md`](P1/DEEP-PLATFORM-DATA.md) | DP-DATA-S1..S6 (outbox/jobs/scheduler/storage/search/export/realtime/buffer/pipeline) | COMPLETE |
| 16 | [`P1/DEEP-PLATFORM-RUNTIME.md`](P1/DEEP-PLATFORM-RUNTIME.md) | DPR-D3-S1..S8 (composition/host/engine/http/sdk/runtime-control/WASM/ops) | COMPLETE |
| 17 | [`P1/DEEP-CRATES-APPLICATION.md`](P1/DEEP-CRATES-APPLICATION.md) | AA-01-01..AA-09-01 (builder/engine/lifecycle/module/plan/outbox/SDK/host) | COMPLETE |
| 18 | [`P1/CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md`](P1/CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md) | 36 application source files, 63 tests, two-lifecycle convergence, AA-01..AA_20 | COMPLETE |
| 19 | [`P1/NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`](P1/NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md) | NR-BUILD..NR-ROLLBACK all-to-all (release/build/serving/registry/activation/integrity/deployment/evidence) | COMPLETE |
| 20 | [`P1/DEEP-NO-REBUILD.md`](P1/DEEP-NO-REBUILD.md) | DN7-S1..DN7-S6 (artifact/signing, delta, serving, activation/fleet/rollback, evidence, host/CLI) | COMPLETE |

## 3. Coverage dashboard

| Dimension | Coverage |
|---|---|
| Controlling artifacts | RFC Index, V6 (6169 lines), V9/Tab 1 (2612), V8 (3143) — read in full |
| Workstreams | RF01-RF18 — all traced; 3 had no owner and are closed (RF13/17/18) |
| Phases | R0-R8 — each with plan + deep plan + exit gate |
| Workspace units | 76 (58 `platform/eghil-*`, 9 `crates/*`, `framework/eghil`, 5 tooling, 2 automation, xtask) |
| Plan-vs-code deltas | 18 (DCODE) — recorded and patched |
| Plan-vs-artifact deltas | 13 (DELTA) — CLOSED-BY-PLAN |
| Capability gaps | 8 (CAP) — bound to phase tasks |
| Gates | G0-G12, W0-W9 |

## 4. Execution order and gates

```
R0 baseline (executed)
  -> G0/W0 sign-off
R1 governance (approvals, spec registry, conformance ownership)
  -> G1
R2 kernel minimisation
  -> G4 (kernel/foundation)
R3 composition / lifecycle / OpCtx / serving
  -> G2/G3
R4 facade / CLI / DX
  -> G3 (external consumer)
R5 identity / authz / tenancy
  -> G4 (security)
R6 durable execution
  -> G5 (data)
R7 control / no-rebuild / WASM
  -> G6
R8 build / release / observability / distribution / PRR
  -> G8/G9/G10/G11/G12
```

Dependency rule: each phase gate closes only with signed evidence bound to the exact candidate commit. `CLOSED-BY-PLAN` is not execution evidence.

## 5. Status vocabulary (strict)

| Term | Meaning |
|---|---|
| `SOURCE_PRESENT` | Code exists; no behavioural claim |
| `STATIC_PASS` | Static/analysis result; not runtime |
| `NOT_RUN` | Not executed on this candidate |
| `BLOCKED` | Cannot proceed (authority, environment, dependency) |
| `FAILED` | Executed and failed |
| `CLOSED-BY-PLAN` | Gap has a binding task/test/gate; evidence still owed |
| `PASS` | Executed with signed evidence on the exact commit |

## 6. Current blockers

1. G0/W0 final sign-off pending (ledger).
2. Rust compile/test/fmt/clippy/xtask: `NOT_RUN`.
3. Live PostgreSQL/MySQL qualification: `NOT_RUN` (no server).
4. Owner approval / architecture ratification: `BLOCKED` (0/79 owners approved).
5. KF01 `BLOCKED` (2 dependency blockers), KF02 `BLOCKED` (6 blockers, 5 false claims).
6. P0 suite: 22/23 pass; `release` `ring` contradiction open (DCODE-16).
7. 13 DELTA + 8 CAP tasks: closed by plan, execution evidence owed.

## 7. How to use by role

- **CTO / programme lead:** read sections 2-6 here, then master plan and ledger gate table.
- **Architect:** read `AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md`, `DEEP-COVERAGE-MATRIX.md`, `RF-TRACEABILITY-AND-WORK-PACKAGES.md`.
- **Implementer:** open the phase plan, then its deep plan, then `CODE-ANCHORS-AND-CORRECTIONS.md` for exact file:line.
- **Auditor:** read `CODE-ANCHORS-AND-CORRECTIONS.md` (DCODE), `DELTA-CLOSURE-PLAN.md` (DELTA), `CAPABILITY-WORK-PACKAGES.md` (CAP), and the ledger blockers.

## 8. Evidence rule

No gate may be claimed without: exact commit, command, timestamp, toolchain, artifact hash, signer, and result. Plans and anchors in this tree assert **intent and mapping only**. Where a status is not backed by a recorded run, it is `NOT_RUN` or `BLOCKED` - never `PASS`.

### Additional all-to-all layers

| # | Path | Content | Status |
|---|---|---|---|
| 21 | [`P1/RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](P1/RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Runtime architecture all-to-all; RT-01..RT-20 | COMPLETE |
| 22 | [`P1/DEEP-RUNTIME-ARCHITECTURE.md`](P1/DEEP-RUNTIME-ARCHITECTURE.md) | DRT-S1..DRT-S10 | COMPLETE |
| 23 | [`P1/TENANCY-ALL-TO-ALL-MASTER-PLAN.md`](P1/TENANCY-ALL-TO-ALL-MASTER-PLAN.md) | Tenancy all-to-all; T-01..T-20 | COMPLETE |
| 24 | [`P1/DEEP-TENANCY.md`](P1/DEEP-TENANCY.md) | DT-S1..DT-S10 | COMPLETE |
| 25 | [`P1/DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](P1/DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Data architecture all-to-all; DA-01..DA-22 | COMPLETE |
| 26 | [`P1/DEEP-DATA-ARCHITECTURE.md`](P1/DEEP-DATA-ARCHITECTURE.md) | DD-S1..DD-S12 | COMPLETE |
| 27 | [`P1/CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](P1/CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Control architecture all-to-all; C-01..C-22 | COMPLETE |
| 28 | [`P1/DEEP-CONTROL-ARCHITECTURE.md`](P1/DEEP-CONTROL-ARCHITECTURE.md) | DC-S1..DC-S12 | COMPLETE |
| 29 | [`P1/GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](P1/GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Governance architecture all-to-all; GV-01..GV-22 | COMPLETE |
| 30 | [`P1/DEEP-GOVERNANCE-ARCHITECTURE.md`](P1/DEEP-GOVERNANCE-ARCHITECTURE.md) | DG-S1..DG-S12 | COMPLETE |

---

**End of documentation entry point.**
