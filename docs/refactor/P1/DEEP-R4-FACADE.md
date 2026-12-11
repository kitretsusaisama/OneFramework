# EGHIL — PHASE R4 DEEP IMPLEMENTATION PLAN — FACADE AND EXTERNAL GOLDEN-PATH DX

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored; delta tasks appended)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S4.1 (curated facade profiles), S4.2 (external consumer fixture), S4.3 (CLI foundation).

## 1. Deep task authoring status

| Deep task | Status |
|---|---|
| Deep S4.1-01 — facade profiles fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S4.2-01 — external fixture fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S4.3-01 — CLI command contracts fn-level | AUTHORED (contracts below; tests/acceptance defined) |

## 2. Deep task contracts (authed, to be formalised)

- S4.1: feature groups `minimal`, `web`, `data-postgres`, `data-mysql`, `enterprise`, `wasm`, `agents`; feature-combination isolation; resolver-2 + unification tests.
- S4.2: clean external dir; only `eghil` + documented third-party deps; no private crate/path deps; F15 build outside workspace; F16 docs compile; clean install/run/serve/dump via facade only.
- S4.3: `eghil new/dev/check/test/doctor/...` stable contracts, exit codes, JSON, diagnostics.

## 3. Missing items audit (R4)

- **None flagged** at deep layer authoring.

## 4. Exit linkage

- Deep exit -> phase exit (W4, G2, G3).

---

## 4. Deep delta tasks (DELTA-02, DELTA-04, DELTA-07, DELTA-13)

### Deep S4.4-01 — DX1-DX6 mapping
- **Targets:** `tooling/eghil-cli` (`new`, `dev`, `doctor`, `test`); `tooling/eghil-templates`; `automation/eghil-codegen`; `automation/eghil-analyzer`; `tooling/eghil-module-marker`; `crates/testkit`; `install/`; `docker/`; `tooling/eghil-console`.
- **Contract:** each DX phase -> command surface, exit-code table, JSON output schema, diagnostic rendering.
- **Acceptance:** every DX phase has named deliverable + evidence row.

### Deep S4.5-01 — Adoption journey
- **Targets:** `examples/`, `your-app/`, `docs/` quickstart; CLI error rendering.
- **Tests:** FIT docs-only walkthrough; PT clean build; REVIEW external tester transcript.
- **Acceptance:** external tester completes golden path from clean environment using published docs only.

### Deep S4.6-01 — Analyzer/codegen determinism
- **Targets:** `automation/eghil-analyzer` rule set -> F1-F16; `automation/eghil-codegen` emission.
- **Contract:** `analyze(input) -> Findings`; `generate(input) -> bytes` byte-identical for identical input + pinned version.
- **Tests:** FIT seeded violation caught per rule; REPRO byte-identical output; UT rule coverage.
- **Acceptance:** every F-rule has a must-fail fixture caught; codegen reproducible and pinned.

### Deep S4.7-01 — Support-area classification
- **Targets:** `storage`, `routes`, `fixtures`, `lang`, `reports`, `artifacts`, `docker`, `tools`, `xtask`.
- **Contract:** `AreaRecord { path, class: Product|Test|Docs|Generated|Obsolete, owner, disposition: Keep|Retire|Generate }`.
- **Acceptance:** no unowned top-level dir; disposition register complete.

---

## 5. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- Facade features: `framework\eghil\Cargo.toml:18-21` only `default`, `realtime`, `experimental-ai` — the seven profile groups are a creation task.
- Facade surface: `framework\eghil\src\lib.rs:29-68` (32 crates), `:76-82`, `:122-135`; `builder.rs:119,192,208,275`.
- CLI #1: `tooling\eghil-cli\src\main.rs:23-211` string dispatch; `lib.rs:29 CLI_OUTPUT_SCHEMA`, `:54 CliDiagnostic`, exit 221/229; demo JSON `lib.rs:478-832`.
- CLI #2: `tooling\eghil-console\src\main.rs:31 Cli`, `:39 Cmd` (~90 variants, 12,426 lines).
- Analyzer: `automation\eghil-analyzer\src\lib.rs:709 analyze_workspace`, `:123 Class` (23), `:501 Violation`; `name_inventory.rs:255`; `devloop.rs:108`.
- Codegen: `automation\eghil-codegen\src\lib.rs:28,71,294,324`; `generators.rs:7` (27 kinds), `:78`.
- Testkit: `crates\testkit\src\fixtures\app_fixture.rs:90 AppTestHarness`; `clock\deterministic_clock.rs:20`.

---

**End of Phase R4 deep implementation plan.**
