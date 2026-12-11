# KELSON — PHASE R2 IMPLEMENTATION PLAN — KERNEL MINIMIZATION AND TCB QUALIFICATION

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R2 executes **V8-02 / Wave W2 / EPIC K5** of the MNC-grade refactor: narrow the kernel TCB, stabilize kernel primitives, split policy/orchestration upward, and qualify the kernel boundary.

---

## 1. Source anchors

- V8 Production Architecture Spec — Phase V8-02 (kernel minimization)
- V6 Master Plan — Wave W2, EPIC K5, §V4.2.4 module contract
- V9 Production Engineering Spec — §16 fitness functions F1-F8, §17 readiness/evidence
- RF traceability: RF04 (kernel ownership), RF09 (kernel/foundation convergence), RF17 (compatibility).

---

## 2. Sub-phase task breakdown (S2.1-S2.3)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S2.1 | File-by-file kernel disposition | Map `identity/*_id` -> L0 subject to type/API review; `identity/principal.rs` -> split principal-ref (L0) vs verified principal (L1); `error/*` -> L0 core + L1 mapping; `clock/deadline/cancellation` -> L0 contracts; `lifecycle/state`/`lifecycle/transition` -> L0 only if generic/policy-free; `lifecycle/ownership`/`lifecycle/resource_envelope` -> split; `limits/*` -> L0 values/enforcement L1; `digest/*` -> L0 identity types or L1 integrity; `version/*` -> L0 primitives/enforcement L1; `domain/*` -> L1 toolkit or L2; `data/*` -> L1 contracts; `extension/*` -> L1 governance; `infra/*` -> L1 contracts; `agent/*` -> L1 capability | Per-file disposition register approved by kernel maintainer | Kernel disposition register |
| S2.2 | Kernel dependency closure allowlist | F2: diff `cargo tree -e normal -p kernel` vs allowlist; F1 deps-policy over `cargo metadata --locked`; F8 unsafe inventory. **Verified 2026-12-02:** no crate attribute, but `[workspace.lints.rust] unsafe_code = "forbid"` is inherited (0 unsafe sites); add `#![forbid(unsafe_code)]` as defence-in-depth and wire `xtask unsafe-inventory`; kernel depends on serde/serde_json/thiserror/time/uuid/sha2 (no tokio/sqlx/axum) | No Framework/Application/vendor I/O in kernel closure; allowlist diff clean; `forbid(unsafe_code)` present | Kernel allowlist + closure report |
| S2.3 | Kernel public API/compat | F3 rustdoc JSON registry diff; F4 semver; property/fuzz/compile-fail/API-compat suites | Kernel public API/TCB gates pass; no forbidden edge | Kernel API/compat qualification record |

---

## 3. Module-wise work package mapping

- WP-KERNEL-01 (inventory+disposition) -> WP-KERNEL-05 (public API/TCB gates).

---

## 4. Features delivered

- Kernel primitive set stabilization (IDs, errors, time/deadline, context, capability refs, budgets).

---

## 5. Enterprise double-checks

- **W2 exit**; **G1** architecture; **G4** security owner for authority-bearing moves.

---

## 6. Exit gate and evidence

- **Exit gate:** W2 exit; G1; G4.
- **Evidence prerequisites:** kernel closure diff (cargo tree), F1-F8 fixtures, rustdoc registry, semver/API-compat evidence.

---

## 7. Risks and open prerequisites

- Policy-orchestration moves are R3-class and require security owner review + extra canary wave.

---

## 8. Kernel all-to-all execution (binding)

- **Detail:** [`R2\KERNEL-ALL-TO-ALL-MASTER-PLAN.md`](KERNEL-ALL-TO-ALL-MASTER-PLAN.md) — 56 files, item-level invariants, 13 consumers, K2-01..K2-42.
- **Waves:** K0 truth/freeze -> K1 non-breaking invariants -> K2 breaking hardening + consumer migration -> K3 module extraction (data/extension/infra/agent/ownership) -> K4 evidence.
- **Verified corrections:** unsafe is already forbidden by `[workspace.lints.rust] unsafe_code = "forbid"` and kernel inherits it; the crate attribute is defence-in-depth, not the primary control. Kernel has 56 src files (not ~40), 9 test files, 13 dependents, 115 external test files.
- **Exit additions:** closure exact (6 externals, 0 internal, 0 async), no wall-clock/entropy IO in L0, authority `Default` removed, delegation sealed, all consumers migrated, API/semver diff approved.

---

**End of Phase R2 implementation plan.**
