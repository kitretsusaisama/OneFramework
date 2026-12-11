# KELSON — PHASE R1 IMPLEMENTATION PLAN — GOVERNANCE AND ARCHITECTURE RATIFICATION

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R1 executes **V8-01 / Wave W1 / EPIC K2** of the MNC-grade refactor: convert the controlling architecture posture into owner-bound governance decisions, reconcile package disposition, and close the architecture gate **G1**.

No source change is authorized by this plan alone. Every task requires its exit evidence before the phase gate may close.

---

## 1. Source anchors

- V8 Production Architecture Spec — Phase V8-01 (governance closure)
- V6 Consolidated Master Plan — Wave W1, EPIC K2, authority boundaries, ADR process
- V9 Production Engineering Spec — sections on readiness/evidence/risk classes, approval model, owners
- Tab 1 — L2612 (whole file) and V9 increment material

---

## 2. Sub-phase task breakdown (S1.1-S1.5)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S1.1 | Assign accountable owner + backup reviewer per package | V9 §19.3 / V8 §21.3 | Every package has a named accountable owner plus backup reviewer; no AI or system approval substitutes maintainer authority | Owner decision register |
| S1.2 | Reconcile nine umbrella packages with all workspace members/exclusions | V8-01, V6 package disposition | Umbrella set equals workspace members minus exclusions, with no drift | Package reconciliation record |
| S1.3 | Resolve public/private facade policy | V8-01, V6 §V4.2 | `framework/keel` is the sole normal application dependency; no private crate re-export leakage | Facade policy decision |
| S1.4 | Resolve 16 transitional dependency exceptions | V8-01, V6 §23.4 | Each exception carries owner, approving ADR, expiry milestone, threat impact, removal test | Exception decision log |
| S1.5 | Resolve 7 historical findings; ratify constitution v2 | V8-01, V6 ADRs | Findings (DISC-01, DISC-02, DUP-01..03, LEAK-01, ORPH-01) have approved decisions; constitution v2 ratified by authorized maintainers | Findings disposition + ADR ratification records |

---

## 3. Module-wise work package mapping

- WP-GOV-01 (registries) through WP-GOV-10 (fuzz/bench) map onto R1 governance closure tasks per capability owner.

---

## 4. Features delivered

None new — governance-only phase.

---

## 5. Enterprise double-checks

- **G1 architecture:** ratified ADRs; ownership; dependency policy; graph checks; unapproved critical boundary or cycle fails.
- **Owner:** architecture board + accountable owner groups.
- **Risk:** R3-class governance/approval changes carry extra controls.

---

## 6. Exit gate and evidence

- **Exit gate:** W1 exit; **G1** — `PASS` / `RISK_ACCEPTED_WITH_EXPIRY` AND not expired.
- **Evidence prerequisites:** owner decision register; package reconciliation record; facade policy record; exception decision log; ratified constitution v2; ADR ratification records; KF01 re-run must transition from current `BLOCKED` to `PASS`.

---

## 7. Risks and open prerequisites

- **S1.1 is `BLOCKED`** pending maintainer authority — Phase R1 cannot exit before owner assignment completes.

---

## 8. Delta-closure tasks (audit DELTA-05, DELTA-08, DELTA-09 — binding)

Source: [`DELTA-CLOSURE-PLAN.md`](../DELTA-CLOSURE-PLAN.md). These tasks extend S1.1-S1.5 and are required for G1 exit.

### S1.6 Approval model (§19)
- **Actions:** `.github/CODEOWNERS` aligned to the 79-package owner register; approval matrix per gate G0-G12; two-person rule for R3-risk changes; approver identity must differ from author; automation/AI identities cannot approve; signed decision record linked to gate evidence.
- **Tests:** REVIEW approval audit; MC self-approval rejected; FIT owner coverage 100%.
- **Acceptance:** every gate has a named approver role; no gate evidence accepted without valid approval record.

### S1.7 Spec registry
- **Actions:** spec ID registry under `specs/`; owner per spec; spec <-> requirement <-> conformance links; staleness check on spec change.
- **Tests:** FIT every spec has owner+links; MC orphan spec fails.
- **Acceptance:** no orphan spec; spec change surfaces impacted conformance cases.

### S1.8 Conformance ownership
- **Actions:** `conformance/` suite registry + `xtask` runner; must-fail/must-pass fixtures; waiver expiry enforced by build.
- **Tests:** FIT waiver expiry fails build; UT runner; MC missing suite.
- **Acceptance:** runner executes 100% of registered suites; expired waiver fails CI.

---

## 11. Governance architecture all-to-all (binding)

- **Detail:** [`GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](../GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-GOVERNANCE-ARCHITECTURE.md`](../DEEP-GOVERNANCE-ARCHITECTURE.md).
- **Tasks:** GV-01..GV-22; deep DG-S1..DG-S12. **Exit additions:** one authority model; `keel-policies` canonical + tests fixed; `A-01..A-10` + `kelson-analyzer`; `specs/ADR`; `package-ownership` ratified; `CLOSED-BY-PLAN` != execution.

---

**End of Phase R1 implementation plan.**
