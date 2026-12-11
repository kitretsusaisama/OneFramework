# EGHIL — PHASE R4 IMPLEMENTATION PLAN — FACADE AND EXTERNAL GOLDEN-PATH DX

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R4 executes **V8-04 / Wave W4 / EPIC K3+K4** of the MNC-grade refactor: curate the public facade profiles and prove the external golden path.

---

## 1. Source anchors

- V8 Production Architecture Spec — Phase V8-04 (facade / DX)
- V9 Production Engineering Spec — §21-25 (self-heal, performance, distribution, methodology)
- V6 Master Plan — §V3.3 DX, Wave W4
- RF traceability: RF06 (facade/composition), RF11 (plan->request), RF16 (no-rebuild DX).

---

## 2. Sub-phase task breakdown (S4.1-S4.3)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S4.1 | Create facade feature groups | **Verified 2026-12-02: only `default = []`, `realtime`, `experimental-ai` exist** (`framework\eghil\Cargo.toml:18-21`). Create `minimal`, `web`, `data-postgres`, `data-mysql`, `enterprise`, `wasm`, `agents`; feature-combination isolation | Profiles exist and are isolated; resolver-2 + feature unification tests | Facade profile matrix |
| S4.2 | External consumer fixture | Clean dir; only `eghil` + documented third-party deps; no private crate/path deps; F15 build outside workspace; F16 docs compile | Clean external app builds/runs/serves/dumps via facade only | External fixture evidence |
| S4.3 | CLI foundation | `eghil new/dev/check/test/doctor/...` stable contracts, exit codes, JSON, diagnostics | Clean-machine install pass | CLI contract |

---

## 3. Module-wise work package mapping

- WP-DX-01 (CLI command contracts) through WP-DX-07 (docs/golden path).

---

## 4. Features delivered

- Public facade profiles; DX commands.

---

## 5. Enterprise double-checks

- **G2** developer product; **G3** core behavior.

---

## 6. Exit gate and evidence

- **Exit gate:** W4 exit; G2; G3.
- **Evidence prerequisites:** external clean-env build; facade fixture; CLI clean-machine run.

---

## 7. Risks and open prerequisites

- F15/F16 fixtures must run after Rust toolchain execution is available.

---

## 8. Delta-closure tasks (audit DELTA-02, DELTA-04, DELTA-07, DELTA-13 — binding)

### S4.4 DX1-DX6 explicit mapping
- **Mapping:** DX1 scaffold (`tooling/eghil-cli` `new`, `tooling/eghil-templates`); DX2 dev loop (`eghil dev`); DX3 codegen (`automation/eghil-codegen`, `tooling/eghil-module-marker`); DX4 diagnostics (`eghil doctor`, `automation/eghil-analyzer`); DX5 testing (`crates/testkit`, `eghil test`); DX6 deploy/ops (`install/`, `docker/`, `tooling/eghil-console`).
- **Acceptance:** each DX phase has deliverable + acceptance + evidence row; none implicit.

### S4.5 Adoption journey (V6 V3.8)
- **Actions:** zero-to-running app in `examples/`/`your-app/`; quickstart in `docs/`; actionable CLI errors; external-tester protocol.
- **Tests:** FIT docs-only walkthrough; PT clean build; REVIEW tester transcript.
- **Acceptance:** external tester completes golden path from clean environment using published docs only.

### S4.6 Analyzer and codegen
- **Actions:** analyzer rules mapped to F1-F16 with must-fail fixtures; deterministic codegen (byte-identical), golden tests, version pinning; wired into `eghil check` and CI.
- **Acceptance:** every F-rule has a caught must-fail fixture; codegen reproducible and pinned.

### S4.7 Support-area classification
- **Actions:** classify `storage`, `routes`, `fixtures`, `lang`, `reports`, `artifacts`, `docker`, `tools`, `xtask` as product/test/docs/generated/obsolete; assign owner; disposition; map into architecture register.
- **Acceptance:** no unowned top-level dir; build/test-relevant paths documented.

---

## 9. Capability completion tasks (binding)

### S4.8 MCP server/transport (CAP-03)
- **Actions:** `platform/eghil-mcp` today generates manifests only; add a server over stdio/HTTP, auth binding, and tool-manifest parity with `platform/eghil-tools`.
- **Acceptance:** MCP client can list and call tools with tenant/principal binding; manifest parity test.

### S4.9 CLI consolidation (CAP-06, DCODE-12)
- **Actions:** one CLI contract; migrate/retire the overlapping `tooling/eghil-console` commands; remove demo JSON from shipped handlers (`tooling\eghil-cli\src\lib.rs:478-832`); shared `eghil.cli.output/v1`, exit codes, diagnostics.
- **Acceptance:** single documented CLI; no handler returns static demo data; exit/JSON contract tests.

---

**End of Phase R4 implementation plan.**
