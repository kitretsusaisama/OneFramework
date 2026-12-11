# EGHIL — PHASE R1 DEEP IMPLEMENTATION PLAN — GOVERNANCE AND ARCHITECTURE RATIFICATION

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored) — execution pending phase exit
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S1.1-S1.5 (governance and architecture ratification package).

## 1. Deep tasks

### Deep S1.1-01 — Owner assignment fn-level audit
- Targets: owner register fn-level coverage over all workspace packages; backup reviewer assignment; AI/system approval substitution prohibition.

### Deep S1.2-01 — Umbrella reconciliation fn-level audit
- Targets: nine umbrella packages vs workspace members/exclusions; fn-level manifest membership checks; duplicate/unknown umbrella detection.

### Deep S1.3-01 — Facade policy fn-level audit
- Targets: `framework/eghil` sole normal app dependency; no private crate re-export leakage; fn-level facade wiring checks.

### Deep S1.4-01 — Exception log fn-level audit
- Targets: 16 transitional dependency exceptions; each: owner, approving ADR, expiry milestone, threat impact, removal test.

### Deep S1.5-01 — Findings disposition fn-level audit
- Targets: DISC-01, DISC-02, DUP-01..03, LEAK-01, ORPH-01; constitution v2 ratification via authorized maintainers.

## 2. Missing items audit (R1)

- **ADDED (deep-found):** owner-register fn-level coverage must include every KF01 `OWNER-UNASSIGNED` subject (79 packages enumerated incl. `eghil-sdk`, `eghil-search`, `eghil-sessions`, `eghil-storage`, `eghil-telemetry`, `eghil-templates`, `eghil-tenancy`, `eghil-testkit`, `eghil-tokens`, `eghil-tools`, `eghil-tracing`, `eghil-transaction`, `eghil-validation`, `eghil-views`, `eghil-wasm`, `eghil-cli`, `kernel`, `platform-services`); this becomes deep task **S1.2-DEEP-01**.

## 3. Exit linkage

- Deep exit -> phase exit (W1, G1).

---

## 4. Deep delta task — approval model (DELTA-05)

### Deep S1.6-01 — Approval model enforcement
- **Targets:** `.github/CODEOWNERS`; governance register; gate evidence records; `MNC-GRADE-REFRACTOR-STEP-LEDGER.md`.
- **Function contract:** `ApprovalRecord { gate, phase, requirement_ids, approver_identity, approver_role, author_identity, timestamp, decision_sha }`; validator rejects `approver_identity == author_identity`, rejects automation/AI identities, rejects unsigned evidence.
- **Steps:** (1) generate CODEOWNERS from the 79-package registry; (2) define approval matrix G0-G12 with R3-risk two-person rule; (3) wire validator into evidence collection; (4) add negative fixtures.
- **Tests:** REVIEW approval audit; MC self-approval; FIT owner coverage.
- **Acceptance:** no G1/G12 evidence accepted without a valid approval record.

### Deep S1.7-01 — Spec registry (DELTA-08)
- **Targets:** `specs/`; registry mapping `spec_id -> {owner, requirement_ids, conformance_case_ids, last_reviewed_digest}`.
- **Tests:** FIT owner+links; MC orphan spec.
- **Acceptance:** no orphan spec; spec change surfaces impacted conformance cases.

### Deep S1.8-01 — Conformance ownership (DELTA-09)
- **Targets:** `conformance/` suite manifest; `xtask` runner; waiver file.
- **Contract:** `ConformanceCase { req_id, suite, must_pass, must_fail, waiver: Option<Waiver { owner, expiry, justification }> }`; expired waiver fails build.
- **Tests:** FIT waiver expiry; UT runner; MC missing suite.
- **Acceptance:** 100% of registered suites execute; expired waiver fails CI.

---

**End of Phase R1 deep implementation plan.**
