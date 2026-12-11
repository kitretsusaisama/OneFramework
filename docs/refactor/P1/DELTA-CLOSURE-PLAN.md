# EGHIL — DELTA CLOSURE PLAN (AUDIT DELTA-01..DELTA-13 -> PLAN TASKS)

**Document class:** Delta closure plan (audit remediation)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** CLOSED-BY-PLAN (13/13 deltas mapped to phase task + deep task; execution pending)
**Source audit:** [`AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md`](AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md)
**Coverage matrix:** [`DEEP-COVERAGE-MATRIX.md`](DEEP-COVERAGE-MATRIX.md)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Rule

A delta is CLOSED-BY-PLAN only when it has: new phase task ID, new deep task ID, file/function-level actions, tests, acceptance criteria, owning gate. Execution evidence is NOT claimed here.

| Delta | Phase task (new) | Deep task (new) | Gate | Status |
|---|---|---|---|---|
| DELTA-01 W7 unmapped | R7-S7.0 | D7.0.1 | W7/G6 entry | CLOSED-BY-PLAN |
| DELTA-02 DX1-DX6 unmapped | R4-S4.4 | D4.4.1 | G2/G3 | CLOSED-BY-PLAN |
| DELTA-03 V6 §13 config | R3-S3.5 | D3.5.1 | G2/G3 | CLOSED-BY-PLAN |
| DELTA-04 V3.8 adoption | R4-S4.5 | D4.5.1 | G3 | CLOSED-BY-PLAN |
| DELTA-05 V9 §19 approval model | R1-S1.6 | D1.6.1 | G1/G12 | CLOSED-BY-PLAN |
| DELTA-06 V8 §32-34 observability/verification | R8-S8.7 | D8.7.1 | G7/G9 | CLOSED-BY-PLAN |
| DELTA-07 automation/* (analyzer/codegen) | R4-S4.6 | D4.6.1 | G2/G3 | CLOSED-BY-PLAN |
| DELTA-08 specs/ governance | R1-S1.7 | D1.7.1 | G1 | CLOSED-BY-PLAN |
| DELTA-09 conformance/ ownership | R1-S1.8 | D1.8.1 | G1/G3 | CLOSED-BY-PLAN |
| DELTA-10 evidence/ absent | R8-S8.8 | D8.8.1 | G0/G12 | CLOSED-BY-PLAN |
| DELTA-11 distribution/ absent | R8-S8.9 | D8.9.1 | G8 | CLOSED-BY-PLAN |
| DELTA-12 G11 documentation | R8-S8.10 | D8.10.1 | G11 | CLOSED-BY-PLAN |
| DELTA-13 support areas | R4-S4.7 | D4.7.1 | G2/G3 | CLOSED-BY-PLAN |

---

## 1. DELTA-01 — Wave W7 qualification enablement (R7-S7.0 / D7.0.1)

**Finding:** W7 had no owning phase between W6 (durable) and W8-W9 (no-rebuild).

**Actions (file/function level):**
- `conformance/` — define per-requirement case registry keyed by requirement ID (`REQ-*`), with must-pass and must-fail fixtures.
- `xtask/` — add `xtask conformance` entry that enumerates registered suites, runs headless, emits machine-readable JSON (`{req_id, suite, status, evidence_hash}`).
- `automation/eghil-analyzer` — register static checks that are preconditions of no-rebuild (authority imports, generation pinning, CAS call sites).
- `crates/testkit` — expose `HarnessBuilder::headless()`, deterministic clock/entropy injection for W7 rehearsal.
- `specs/` — link each conformance suite to the spec section it verifies.

**Tests:** CF (harness config), UT (registry completeness), MC (missing case = fail), SIM (headless run).
**Acceptance:** every V9 §2-§20 requirement has a registered conformance case or an owner-signed waiver with expiry; `xtask conformance` runs clean headless and emits evidence; W7 gate recorded in ledger before R7 no-rebuild tests start.
**Gate:** W7 entry to G6.

## 2. DELTA-02 — DX1-DX6 explicit mapping (R4-S4.4 / D4.4.1)

**Actions:**
- DX1 scaffold: `tooling/eghil-cli` (`new`), `tooling/eghil-templates` (template manifests) -> R4 deep D4.1.
- DX2 dev loop: `eghil dev`, reload/watch path, diagnostics channel.
- DX3 codegen: `automation/eghil-codegen` deterministic generation; `tooling/eghil-module-marker` marker parsing.
- DX4 diagnostics: `eghil doctor`, `automation/eghil-analyzer` rule surfaces, typed error rendering (V8 §25.3).
- DX5 testing: `crates/testkit` fixtures; `eghil test` contract.
- DX6 deploy/ops: `install/`, `docker/`, `tooling/eghil-console`.

**Tests:** UT per command, PT golden path, FIT (docs compile), MC (missing template/config).
**Acceptance:** every DX1-DX6 phase has a named deliverable, acceptance criterion and evidence row in the R4 plan; no DX phase is implicit.
**Gate:** G2/G3.

## 3. DELTA-03 — Configuration contract (R3-S3.5 / D3.5.1)

**Actions:**
- `platform/eghil-configuration` — typed config schema; precedence `env > file > default`; unknown-key fail-closed.
- `config/` — canonical sample/production config files; schema version field.
- `framework/eghil` — profile-aware validation bound to lifecycle `Configured -> Validated` transition.
- `platform/eghil-logging` / config dump — secret redaction on `Debug` and dump output.

**Tests:** UT (precedence), CF (unknown key), PG (profile matrix), DRIFT (config vs schema).
**Acceptance:** no runtime start without `Validated` config; unknown keys fail closed; secrets absent from all dumps; drift check in CI.
**Gate:** G2/G3.

## 4. DELTA-04 — Adoption journey (R4-S4.5 / D4.5.1)

**Actions:**
- `examples/` + `your-app/` — canonical zero-to-running app; `docs/` quickstart; no private knowledge.
- `tooling/eghil-cli` — error messages that name the fix, not internal IDs.
- External-tester protocol: clean machine, published docs only, measured time budget.

**Tests:** FIT (docs-only walkthrough), PT (clean build), REVIEW (tester transcript).
**Acceptance:** an external tester completes the golden path from clean environment using published docs only; friction points either fixed or recorded as owned backlog with expiry.
**Gate:** G3.

## 5. DELTA-05 — Approval model (R1-S1.6 / D1.6.1)

**Actions:**
- `.github/CODEOWNERS` — owner + backup per package path, aligned to the 79-package register.
- Governance register — approval matrix per phase/gate G0-G12; two-person rule for R3-risk changes.
- Enforcement — approver identity != author identity; automation/AI identities cannot approve; signed decision records linked to gate evidence.

**Tests:** REVIEW (approval audit), MC (self-approval rejected), FIT (owner coverage = 100%).
**Acceptance:** every gate has a named approver role; no gate evidence accepted without a valid approval record; audit trail complete.
**Gate:** G1/G12.

## 6. DELTA-06 — Observability and verification split (R8-S8.7 / D8.7.1)

**Actions:**
- `platform/eghil-telemetry`, `eghil-metrics`, `eghil-tracing`, `platform/eghil-logging` — signal registry (metric/log/trace/audit) per capability; golden signals; trace = correlation only (never authority).
- `platform/eghil-audit` — audit event schema and retention.
- Verification harness — conformance assertions over emitted telemetry; redaction tests (no PII/secrets).
- `docs/operations` — runbooks linked to signals and alerts.

**Tests:** UT (registry), ADV (redaction/injection), LOAD (signal overhead), DRILL (alert/runbook).
**Acceptance:** every capability emits registered signals; verification suite asserts on them; zero secret/PII leakage in ADV tests; runbooks resolve.
**Gate:** G7/G9.

## 7. DELTA-07 — Analyzer and codegen (R4-S4.6 / D4.6.1)

**Actions:**
- `automation/eghil-analyzer` — rules mapped to fitness functions F1-F16; must-fail fixtures per rule.
- `automation/eghil-codegen` — deterministic output (same input -> byte-identical), golden tests, version pinning.
- Integration — analyzer runs in `eghil check` and CI; codegen output compiles in fixture crate.

**Tests:** FIT (seeded violation caught), REPRO (byte-identical output), UT (rule coverage).
**Acceptance:** every F-rule has a must-fail fixture the analyzer catches; codegen reproducible and pinned.
**Gate:** G2/G3.

## 8. DELTA-08 — Spec registry (R1-S1.7 / D1.7.1)

**Actions:**
- `specs/` — spec ID registry; owner per spec; links spec <-> requirement <-> conformance case; staleness check on spec change.

**Tests:** FIT (every spec has owner+links), MC (orphan spec fails).
**Acceptance:** no orphan spec; change to a spec surfaces impacted conformance cases.
**Gate:** G1.

## 9. DELTA-09 — Conformance ownership (R1-S1.8 / D1.8.1)

**Actions:**
- `conformance/` + `xtask/` — suite registry, runner integration, must-fail/must-pass fixtures, waiver expiry enforced by build.

**Tests:** FIT (waiver expiry fails build), UT (runner), MC (missing suite).
**Acceptance:** runner executes 100% of registered suites; expired waiver fails CI.
**Gate:** G1/G3.

## 10. DELTA-10 — Evidence registry (R8-S8.8 / D8.8.1)

**Actions:**
- Create `evidence/` with schema: `{gate, phase, requirement_ids, inputs_closure_digest, signer, timestamp, artifact_hashes}`.
- CI collection + retention; staleness invalidation when input closure digest changes; index resolvable per gate.

**Tests:** FIT (schema), MC (stale evidence rejected), REVIEW (signer).
**Acceptance:** G0-G12 evidence resolvable; stale or unsigned evidence rejected; retention defined.
**Gate:** G0/G12.

## 11. DELTA-11 — Distribution artifacts (R8-S8.9 / D8.9.1)

**Actions:**
- Create `distribution/` layout: TUF repository metadata, SBOM, signatures, provenance, verification policy.
- `crates/release` + `trust/` — signing/verification pipeline; deterministic packaging.

**Tests:** ADV (tampered artifact rejected), FIT (policy completeness), DRILL (key rotation).
**Acceptance:** verification policy accepts valid signed artifacts and rejects tampered/unsigned; reproducible package digests.
**Gate:** G8.

## 12. DELTA-12 — Documentation qualification (R8-S8.10 / D8.10.1)

**Actions:**
- `docs/` — build + link check; API docs coverage; runbooks, upgrade guide, versioned docs.
- `framework/eghil` — rustdoc examples compile (F16 extension).

**Tests:** FIT (docs build/link), MC (broken link fails), REVIEW (accuracy).
**Acceptance:** G11 evidence produced: docs build clean, zero broken links, reviewed accuracy, versioned.
**Gate:** G11.

## 13. DELTA-13 — Support-area classification (R4-S4.7 / D4.7.1)

**Actions:**
- Classify each top-level support dir (`storage`, `routes`, `fixtures`, `lang`, `reports`, `artifacts`, `docker`, `tools`, `xtask`) as product / test / docs / generated / obsolete; assign owner; disposition keep/retire/generate; map into architecture register.

**Tests:** REVIEW (classification), FIT (no unowned dir).
**Acceptance:** classification register complete; every dir has owner + disposition; build/test-relevant paths documented.
**Gate:** G2/G3.

---

## 14. Execution ordering of deltas

1. R1: DELTA-05, DELTA-08, DELTA-09 (governance preconditions).
2. R3: DELTA-03.
3. R4: DELTA-02, DELTA-04, DELTA-07, DELTA-13.
4. R7: DELTA-01 (W7 entry).
5. R8: DELTA-06, DELTA-10, DELTA-11, DELTA-12.

---

**End of delta closure plan.**
