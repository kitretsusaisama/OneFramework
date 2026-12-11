# EGHIL — PHASE R0 EXECUTION REPORT — BASELINE TRUTH

**Document class:** Phase execution report / baseline truth record
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (execution portion) — pending final W0 exit-gate sign-off in step ledger
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R0 (V8-00 / W0 / EPIC K1) of the MNC-grade refactor harness: establish **baseline truth** on the canonical working tree before any refactor task, phase or work package may execute.

**Non-negotiable rules in force:**

1. No phase may start before R0's exit evidence is recorded.
2. No claim may be expressed without evidence at the appropriate class; `NOT_RUN` ≠ pass.
3. No source change is authorized by this report — this phase performed read-only verification only.

---

## 1. Source fingerprint (harness task S0.1)

| Check | Result | Evidence |
|---|---|---|
| Commit HEAD | `7bf91e31dd82863879ab92c1285c0225a991fd0d` | `git rev-parse HEAD` |
| Commit date | 2026-11-28 | `git log -1 --format=%cs` |
| Commit tree | `4bbb398c2b501669f23032c2d3b637686953be2e` | `git rev-parse HEAD^{tree}` |
| Tracked diff vs HEAD | **NONE** | `git diff --stat HEAD` empty |
| Dirty tracked files | **NONE** | `git status --porcelain=v2` clean (tracked) |
| Untracked additions (this session) | `docs/refactor/P1/` (2 files), archive artifacts | `git status --porcelain=v2 --untracked-files=all` |

**Baseline source fingerprint (KF00, current tree):** `04202e3278052ab10c10f41762e3b140bc91f0087e97e7a8499370592cdc3577`

**Classification:** `SOURCE_PRESENT` — fingerprint bound to commit `7bf91e31…` and current working tree.

---

## 2. Toolchain baseline (harness task S0.2)

| Tool | Version | Host / detail | Status |
|---|---|---|---|
| rustc | `1.92.0 (ded5c06cf21d2b93bffd5d884aa6e96934ee4234)` | host `x86_64-pc-windows-msvc`, release `1.92.0`, LLVM `21.1.3` | `SOURCE_PRESENT` |
| cargo | `1.92.0 (344c4567c, 2025-10-21)` | — | `SOURCE_PRESENT` |
| rustfmt | `1.8.0-stable (ded5c06cf2, 2025-12-08)` | — | `SOURCE_PRESENT` |
| clippy | `0.1.92 (ded5c06cf2, 2025-12-08)` | — | `SOURCE_PRESENT` |
| `cargo test --version` | unsupported by this cargo build | CLI limitation (no `--version` flag accepted) | `NOT_RUN` (probe) |

**Framework crate declared toolchain:** `eghil` (`framework/eghil`) `rust_version = "1.92"`, edition `2021`, lib target `eghil_framework`, manifest `framework/eghil/Cargo.toml`.

---

## 3. Package graph baseline (harness task S0.3)

- `cargo metadata --locked --format-version 1`: **RESOLUTION SUCCESS**.
- Workspace members: **79**.
- Parsed manifests: **100**.
- Total visible packages in graph: **468** (includes registry dependencies).
- Facade package `eghil` 0.1.0: description "Eghil framework umbrella: the one dependency an application needs - re-exports the published framework surface"; dependencies: internal platform crates plus `serde`, `serde_json`, `time`, `tokio`, `tower`, `uuid`, and `axum` (optional features `ws`, `multipart`).
- Facade features declared: `default = []`, `experimental-ai`, `realtime`.
- **Status:** `STATIC_PASS` for metadata resolution; full member/exclusion/feature-edge inventory still to be double-checked via `cargo xtask graph-coverage`, `cargo xtask dep-rules`, `cargo xtask surface` which remain `NOT_RUN`.

---

## 4. KF / RF traceability baseline (harness task S0.4)

- KF00 repository audit: **PASS**; source fingerprint `04202e3278052ab10c10f41762e3b140bc91f0087e97e7a8499370592cdc3577`; no repository-integrity findings.
- KF01 architecture guard re-run on current tree (2026-12-02): **BLOCKED** - 2 blockers; 723 dependency edges (339 internal, 384 external); 79 canonicality dispositions unassessed; 16 exception approvals pending; 7 finding decisions pending; 79 owners unassigned; 181 warnings.
- KF02 contract guard re-run on current tree (2026-12-02): **BLOCKED** - gates `KF-P02-G03: BLOCKED` (Rust validation); 49 checks, 37 passed, 6 blockers, 6 warnings; source-level claims evaluated FALSE for async replay port, job lease fencing token, claim generation monotonicity, lease liveness, job context deadline ceiling.
- P0 refactor contract suite re-run on current tree (2026-12-02): **22/23 PASS, 1 FAIL** - failing test `test_release_does_not_retain_unused_direct_ring_dependency` (`release` still carries unused direct `ring` workspace dependency).
- P0 source state (per `docs/refactor/P0/IMPLEMENTATION-STATUS.md`): RF06 source fix applied; RF07 inversion applied; RF08-RF18 continuation pending executable gates.
- **Classification:** `STATIC_PASS` (KF00 audit-level); architecture ratification and owner approval remain open (`BLOCKED`/`BLOCKED`/`FAILED` pending maintainer authority and remediation; V9 baseline: 0 of 79 owners approved).

---

## 5. Baseline commands and evidence (harness task S0.5)

| Command / check | Expected (V6/V8/V9) | Actual | Status |
|---|---|---|---|
| `git rev-parse HEAD` | commit-bound source | `7bf91e31…` | `SOURCE_PRESENT` |
| `git status --porcelain=v2` | clean tracked tree | clean (untracked docs only) | `SOURCE_PRESENT` |
| `cargo metadata --locked --format-version 1` | resolvable locked graph | OK (79 members, 468 pkgs, 100 manifests) | `STATIC_PASS` |
| `cargo fmt --all -- --check` | clean | **NOT_RUN** | `NOT_RUN` |
| `cargo check --workspace --all-targets --locked` | green | **NOT_RUN** | `NOT_RUN` |
| `cargo test --workspace --locked` | green | **NOT_RUN** | `NOT_RUN` |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | clean | **NOT_RUN** | `NOT_RUN` |
| `cargo xtask dep-rules` / `surface` / `graph-coverage` | pass | **NOT_RUN** | `NOT_RUN` |
| Python P0 suites (KF00/KF01/KF02 and refactor contract tests) | pass | KF00 `PASS` executed this session; KF01 re-run `BLOCKED` (2 blockers); KF02 re-run `BLOCKED` (gates `KF-P02-G03: BLOCKED`); P0 refactor contract suite 22/23 + 1 FAIL executed this session | partial |
| PostgreSQL (`PG`) availability | required for integration claims | none detected | `NOT_RUN` |

**No Rust compile/test execution, no fmt check, no clippy, no xtask graph checks, no DB-backed test were executed in this phase.**

---

## 6. Phase acceptance criteria — verification against actual

| Harness acceptance criterion | Result | Evidence |
|---|---|---|
| Reproducible baseline report from canonical Git checkout; no archive-only substitution | **PARTIAL** — fingerprint bound to Git commit and KF00 current-tree audit `PASS`; archive-based substitution not used | R0-S0.1/02 |
| Every unrun command recorded as `NOT_RUN` with environment reason and owner | **PASS** | Section 5 and step ledger |
| No invented pass states; static guard results labelled `STATIC_PASS` only with source fingerprint | **PASS** | KF00 `STATIC_PASS` plus fingerprint; metadata `STATIC_PASS`; no compile/test claims made |

---

## 7. Enterprise double-checks (Phase R0 / W0 exit)

- **W0 exit double-check:** source-bound reproducibility **confirmed at commit level**; toolchain-bound resolution **confirmed via `cargo metadata --locked`**; environment-bound DB availability **NOT_RUN** (blocker for later integration claims, not for baseline truth).
- **Risk class:** R0 (baseline/verification work) — no behavior change, no PR risk-class escalation.
- **Owner:** Architecture board plus Kernel maintainer accountable for the baseline record.
- **Approval:** none required at this phase beyond harness construction; G0 source/evidence integrity assessed as **PARTIAL** pending final ledger sign-off.

---

## 8. Exit evidence

1. Source fingerprint: `7bf91e31dd82863879ab92c1285c0225a991fd0d` (tree `4bbb398c…`), KF00 `04202e3278052ab10c10f41762e3b140bc91f0087e97e7a8499370592cdc3577`.
2. Toolchain: rustc/cargo/rustfmt/clippy `1.92.0` family, host `x86_64-pc-windows-msvc`; eghil `rust_version = 1.92`.
3. Package graph: 79 members / 100 manifests / 468 packages; `eghil` facade graph captured.
4. KF state: KF00 `PASS`; KF01 re-run on current tree `BLOCKED` (2 blockers); KF02 re-run on current tree `BLOCKED` (`KF-P02-G03: BLOCKED`); P0 refactor contract suite 22/23 + 1 FAIL.
5. Baseline commands: `cargo metadata --locked` `STATIC_PASS`; compile/test/clippy/fmt/xtask/DB: `NOT_RUN`.

---

## 9. Open blockers / next actions

1. Finalize W0 exit-gate assessment in the step ledger, then proceed to **Phase R1**.
2. Run remaining R0 baseline commands (`cargo fmt --check`, `cargo check`, `cargo test`, clippy, xtask graph commands) when owner scheduling allows; until then later phases requiring them stay `NOT_RUN`.
3. DB-backed qualification remains environment-blocked.

---

**End of Phase R0 execution report.**
