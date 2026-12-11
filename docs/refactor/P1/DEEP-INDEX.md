# EGHIL — MNC-GRADE REFACTOR DEEP IMPLEMENTATION PLANS INDEX AND COMPLETENESS AUDIT

**Document class:** Deep implementation plan index + audit (living)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored R1-R8); cross-artifact audit and 13-delta closure linked (`AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md`, `DELTA-CLOSURE-PLAN.md`)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Why the deep layer exists

The phase implementation plans (R0-R8) prescribe *what* must be true. The deep layer prescribes *how at function granularity*: which file, which function, which contract, which test, which acceptance evidence.

Deep plans translate each phase-plan sub-task (Sx.y) into concrete implementation tasks:

```
Phase plan task (Sx.y)
    -> Deep task(s) (Dx.y.z: file-level action / function-level contract / test / acceptance)
    -> Work package (WP-...)
    -> Gate (G... / W... / EPIC)
```

## 1. Deep plan inventory

| Phase | Deep plan | Content depth | Status |
|---|---|---|---|
| R0 | none (execution complete; deep layer not required) | - | COMPLETE |
| R1 | `DEEP-R1-GOV.md` | Governance decision -> owner register fn-level audit, exception log fn-level checks | COMPLETED (deep layer authored) |
| R2 | `DEEP-R2-KERNEL.md` | Kernel module disposition -> fn-level splits | COMPLETED (deep layer authored) |
| R3 | `DEEP-R3-COMPOSITION.md` | Composition root fn-level wiring | COMPLETED (deep layer authored) |
| R4 | `DEEP-R4-FACADE.md` | Facade profile fn-level wiring | COMPLETED (deep layer authored) |
| R5 | `DEEP-R5-AUTH.md` | Authority type fn-level sealing | COMPLETED (deep layer authored) |
| R6 | `DEEP-R6-DURABLE.md` | Durable subsystem fn-level contracts | COMPLETED (deep layer authored) |
| R7 | `DEEP-R7-NR.md` | CAS fn-level, WASM fn-level | COMPLETED (deep layer authored) |
| R8 | `DEEP-R8-QUAL.md` | Release fn-level gates | COMPLETED (deep layer authored) |

Full code-verified register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](CODE-ANCHORS-AND-CORRECTIONS.md) — 18 plan-vs-code discrepancies (DCODE-01..DCODE-18) with exact file:line anchors, and the phase plan rows patched accordingly.

## 2. Deep task anatomy (normative shape for all deep plans)

Every deep task record contains exactly these fields:

1. Deep task ID: `Dx.y.z` (phase -> sub-phase -> task)
2. Source task: `Sx.y` (from phase plan) with requirement IDs
3. File-level implementation targets: exact file paths + function names
4. Function-level contract: signature/behavior/behavioural constraint
5. Implementation steps: ordered, atomic, testable
6. Tests: UT/PT/CF/MC/SIM/PG/ADV/LOAD/DRILL/REVIEW/FIT-Fnn mapping
7. Acceptance: gate linkage
8. Evidence: artifacts

## 3. Completeness audit method

For each phase: phase-plan task list ∩ deep task coverage = covered; phase-plan task items with NO deep task = flagged as **MISSING** and added below.

### 3.1 Phase R0 — BASELINE TRUTH
- Phase tasks S0.1-S0.5 executed; deep layer not required (execution done); audit: all five tasks evidenced in ledger.

### 3.2 Phase R1 — GOVERNANCE AND ARCHITECTURE RATIFICATION
- Phase tasks S1.1-S1.5.
- Deep tasks authored: S1.1 owner registry fn audit; S1.2 umbrella reconciliation fn-level manifest checks; S1.3 facade policy fn checks; S1.4 exception log fn checks; S1.5 findings disposition fn checks; plus delta tasks S1.6 (approval model), S1.7 (spec registry), S1.8 (conformance ownership).

### 3.3 Phase R2 — KERNEL MINIMIZATION AND TCB
- Phase tasks S2.1-S2.3.
- Deep tasks authored in `DEEP-R2-KERNEL.md`; audit shows S2.1-S2.3 fully covered at fn level.

### 3.4 Phase R5 — IDENTITY/AUTHORIZATION/TENANCY
- Phase tasks S5.1-S5.3.
- Deep tasks authored in `DEEP-R5-AUTH.md`; audit shows fn-level coverage.

### 3.5 Phase R6 — DURABLE EXECUTION
- Phase tasks S6.1-S6.4.
- Deep tasks authored in `DEEP-R6-DURABLE.md`; audit shows fn-level coverage.

### 3.6 Phases R3, R4, R7, R8 — deep layer
- Deep plans authored (`DEEP-R3-COMPOSITION.md`, `DEEP-R4-FACADE.md`, `DEEP-R7-NR.md`, `DEEP-R8-QUAL.md`); audit status changed from MISSING to COVERED; cross-artifact audit and delta closure tracked in `AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md` and `DELTA-CLOSURE-PLAN.md`.

## 4. MISSING-ITEMS REGISTER (added during deep audit)

1. **R1-S1.2 (owner register coverage):** KF01 `OWNER-UNASSIGNED` subjects enumerated 79 packages (including `eghil-sdk`, `eghil-search`, `eghil-sessions`, `eghil-storage`, `eghil-telemetry`, `eghil-templates`, `eghil-tenancy`, `eghil-testkit`, `eghil-tokens`, `eghil-tools`, `eghil-tracing`, `eghil-transaction`, `eghil-validation`, `eghil-views`, `eghil-wasm`, `eghil-cli`, `kernel`, `platform-services`, etc.) — deep owner-assign task must produce an owner register covering every such package. **ADDED TO DEEP TASK S1.2-DEEP-01.**
2. **R2-S2.2 (kernel closure):** deep task must diff `cargo tree -e normal -p kernel` against allowlist fn by fn; forbidden framework/application/vendor edges. **COVERED IN DEEP-R2.**
3. **R5-S5.1 (authority types):** deep task must cover compile-fail suites per type (`serde_json::from_str` forging) — authored in DEEP-R5.
4. **R6-S6.4 (job fencing):** deep task must cover lease-epoch fn-level checks - authored in DEEP-R6.
5. **W7 unmapped:** Wave W7 has no owning phase plan / deep task in the R0-R8 execution chain - **CLOSED-BY-PLAN:** owned by new task R7-S7.0 / deep task D7.0.1 (per-requirement conformance registry, headless runner, evidence) before no-rebuild testing; see `DELTA-CLOSURE-PLAN.md` DELTA-01.
6. **R7-S7.1 (CAS):** deep task must cover CAS fn-level invariants — **COVERED IN DEEP-R7** (`Deep S7.1-01`).
7. **Cross-artifact audit deltas DELTA-01..DELTA-13:** findings in `AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md`; each mapped to a new phase task + deep task + tests + acceptance in `DELTA-CLOSURE-PLAN.md`; **13/13 CLOSED-BY-PLAN** (execution evidence NOT_RUN).
8. **Delta-mapped phase tasks (new, binding):** R1-S1.6 (approval model), R1-S1.7 (spec registry), R1-S1.8 (conformance ownership), R3-S3.5 (configuration contract), R4-S4.4 (DX1-DX6), R4-S4.5 (adoption journey), R4-S4.6 (analyzer/codegen), R4-S4.7 (support-area classification), R7-S7.0 (W7 qualification enablement), R8-S8.7 (observability/verification), R8-S8.8 (evidence registry), R8-S8.9 (distribution artifacts), R8-S8.10 (documentation qualification).
9. **Plan-vs-code discrepancies DCODE-01..DCODE-18:** recorded in [`CODE-ANCHORS-AND-CORRECTIONS.md`](CODE-ANCHORS-AND-CORRECTIONS.md) with exact file:line anchors; patched in R2/R3/R4/R5/R6/R7/R8 plan rows and deep plans. Key truths: no crate attribute (workspace lint forbids unsafe), no Cedar/Biscuit, no `ArcSwap`, no `OpCtx`, no `TenantTx`, no facade feature groups, `eghil_*` DB naming, `external_call` absent, evidence/distribution dirs absent, `tests/` empty scaffold, `specs/ADR` missing. **OPEN at execution level** (verification/implementation not started).
10. **RF01-RF18 traceability:** [`RF-TRACEABILITY-AND-WORK-PACKAGES.md`](RF-TRACEABILITY-AND-WORK-PACKAGES.md) maps all 18 RFs to phases/tasks/gates; RF13 closed by R7-S7.5, RF17 by R8-S8.11, RF18 by R8-S8.12; RF09/10/14 now explicit.
11. **Capability register:** [`CAPABILITY-WORK-PACKAGES.md`](CAPABILITY-WORK-PACKAGES.md) maps all 76 workspace units to layer/phase/status; CAP-01..08 bound to R4-S4.8/S4.9, R6-S6.5, R8-S8.13/S8.14/S8.15, R1-S1.7, R8-S8.10.
12. **Kernel all-to-all:** [`R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md`](R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md) covers all 56 kernel files, item invariants, 13 dependents and 115 external test files with tasks K2-01..K2-42 and waves K0-K4.
13. **Platform all-to-all:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) covers all 58 platform crates, the verified dependency graph, 8 layering inversions, status register and tasks P2-01..P2-60.
14. **Platform deep — data:** [`DEEP-PLATFORM-DATA.md`](DEEP-PLATFORM-DATA.md) — DP-DATA-S1..S6 (outbox/inbox/fence, jobs fencing, scheduler lock, storage/cache/transaction, search/export/realtime/buffer/pipeline); gate G5.
16. **Deep application:** [`DEEP-CRATES-APPLICATION.md`](DEEP-CRATES-APPLICATION.md) — AA-01-01..AA-09-01 (builder/engine/lifecycle/module/plan/outbox/SDK/host); exit gates G2/G3.
17. **Crates/application all-to-all:** [`CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md`](CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md) — 36 source files, 8 test files, 63 tests, two-lifecycle convergence decision, tasks AA-01..AA_20; execution NOT_RUN.
18. **No-rebuild all-to-all:** [`NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`](NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md) — NR-01..NR-20 (release/build/serving/registry/activation/integrity/deployment/evidence); deep [`DEEP-NO-REBUILD.md`](DEEP-NO-REBUILD.md) — DN7-S1..DN7-S6 (artifact/signing, delta, serving, activation/fleet/rollback, evidence, host/CLI); exit gates G6/G12.
19. **Deep no-rebuild:** [`DEEP-NO-REBUILD.md`](DEEP-NO-REBUILD.md) - DN7-S1..DN7-S6 deep tasks; gates G6/G12; execution NOT_RUN.

## 5. Close-out rule

No phase may enter EXECUTION until its deep plan exists, its audit shows zero MISSING items for that phase, and the phase exit gate is reachable.

### Additional deep plans

- **Runtime architecture deep:** [`DEEP-RUNTIME-ARCHITECTURE.md`](DEEP-RUNTIME-ARCHITECTURE.md) - DRT-S1..DRT-S10 (serving, generation, TCB, lifecycle, composition, runtime-control, transport, WASM, request pipeline, agent/job/query/SDK); G2/G3/G6.
- **Tenancy deep:** [`DEEP-TENANCY.md`](DEEP-TENANCY.md) - DT-S1..DT-S10 (authority, store, plan/quota, sessions, model, storage, jobs/outbox/scheduler, lifecycle/elevation, PG/MySQL, authz/extension); G4.
- **Data architecture deep:** [`DEEP-DATA-ARCHITECTURE.md`](DEEP-DATA-ARCHITECTURE.md) - DD-S1..DD-S12 (data-plane, storage, transaction, jobs, scheduler, outbox, idempotency/inbox, cache, query, search/realtime, buffer/pipeline/adapters, PG/MySQL/migrations/fencing); G5.
- **Control architecture deep:** [`DEEP-CONTROL-ARCHITECTURE.md`](DEEP-CONTROL-ARCHITECTURE.md) - DC-S1..DC-S12 (activation, fencing, fleet, reconciliation, deployment, governance, rollout, remediation, extension/marketplace, command/ownership/lifecycle, regions/infra, persistence/CLI/split); G6/G12.
- **Governance architecture deep:** [`DEEP-GOVERNANCE-ARCHITECTURE.md`](DEEP-GOVERNANCE-ARCHITECTURE.md) - DG-S1..DG-S12 (policy, authority, revision, membership, ownership, package-ownership, constitution/analyzer, contracts/API, validation, audit, dual-control, workflow/channel/release, elevation/delegation); G1/G4/G8/G12.

---

**End of deep implementation plans index.**
