---
doc_id: KELSON-QA-001
title: Quality and Verification Index
document_type: index
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - quality
  - engineering
  - auditor

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - conformance/acceptance-matrix.csv
  - docs/documentation-audit/traceability-report.md
related_releases: []

implementation_status: NOT_RUN
review_cycle: on-change
---

# Quality and Verification Index

What verification exists in this repository, what its results actually are, and
the one artifact that must not be trusted until it is fixed.

## 1. The state in one table

Measured at commit `dfddd20` — the first recorded run in the repository:

| Measure | Value | Term |
|---|---|---|
| Workspace builds | **passes**, all 79 members | `STATIC_PASS` |
| Test functions in source | 4,022 | `SOURCE_PRESENT` |
| Test targets executed | 338 | — |
| **Tests passed** | **3,166** | `UNIT_PASS` |
| **Tests failed** | **233** | `FAILED` |
| Tests ignored | 19 | — |
| Failures caused by the full disk | ≥107 | environmental |
| Failures needing triage | ~126 | mixed |
| Conformance results with evidence | 0 | `NOT_RUN` |
| Live database qualifications | 0 | `NOT_RUN` |
| Benchmarks with a recorded baseline | 0 | `NOT_RUN` |
| Chaos scenarios executed | 0 | `NOT_RUN` |

The gap between test functions written and tests passing has narrowed sharply:
93.1% of the executed suite is green. The gap that remains is triage, then
databases, then everything operational.

## 2. The acceptance matrix must not be trusted

`conformance/acceptance-matrix.csv` has 69 rows. All 69 read `PASSED`. It is
named as the acceptance-gate authority in
`docs/governance/source-authority-register.md`.

It cannot serve that role:

- No row records a commit, command, toolchain, timestamp or signer.
- Six of the evidence files it names do not exist:
  `activation.json`, `http.json`, `observability.json`, `plan.json`,
  `rls-tenancy.json`, `wasm-ext.json`.
- `docs/documentation-audit/evidence-reference-matrix.csv` resolves each named
  artifact and shows which are present.

Its 69 gates cover architecture, activation, security, RLS, persistence and
release supply chain. Every one is `NOT_RUN` in fact.

**This programme does not edit the file.** Rewriting another team's gate
register to say `NOT_RUN` is a substantive engineering act with release
consequences; it needs an owner. The defect is recorded as `CONFLICT-001`.

## 3. What verification infrastructure genuinely exists

The tree is not short of verification *machinery*:

| Tool | What it verifies | State |
|---|---|---|
| `cargo xtask gates` | The acceptance matrix | `SOURCE_PRESENT` |
| `cargo xtask claims` | Each claim names a real check/test | `SOURCE_PRESENT` |
| `cargo xtask dep-rules` | Dependency posture, tautology scan, env lint | `SOURCE_PRESENT` |
| `cargo xtask unsafe-inventory` | Unsafe sites vs the reviewed register | `SOURCE_PRESENT` |
| `cargo xtask graph-coverage` | Every package is member or categorised | `SOURCE_PRESENT` |
| `cargo xtask migration-pairs` | Up/down migration pairing | `SOURCE_PRESENT` |
| `cargo xtask rls-sync` | RLS policy coverage | `SOURCE_PRESENT` |
| `cargo xtask docs-test` | Adopter examples compile | **`FAILED` by construction** |
| `python scripts/kf*-guard.py` | Per-milestone source guards | `SOURCE_PRESENT` |

That last-but-one deserves attention. `xtask/src/docs_test.rs` declares a corpus
of three documents: `docs/APP-AUTHORING.md`, `docs/API-STABILITY.md` and
`README.md`. The first two **do not exist**. The lane refuses with
`DOCS-TEST-CORPUS-MISSING` before compiling anything, and its own unit test
`the_live_corpus_is_fully_classified` cannot pass. Recorded as `CONFLICT-003`.

## 4. Test inventory by layer

Measured across the tree (`SOURCE_PRESENT` throughout):

| Layer | Location | Note |
|---|---|---|
| Unit tests | Co-located `#[cfg(test)]` modules | The bulk of the 4,022 |
| Integration tests | `*/tests/*.rs` | Includes graceful-shutdown, boot matrix, consent gate |
| Conformance | `conformance/` | Gate definitions, fixtures, compile-fail corpus |
| Contract fixtures | `conformance/host-fixture`, `sdk-fixture`, `upgrade-fixture` | Out-of-tree consumer builds |
| Fuzz | `fuzz/` | Needs nightly toolchain |
| Benchmarks | `benchmarks/`, `xtask/src/bench.rs` | Requires a recorded baseline |
| Python guards | `scripts/`, `scripts/tests/` | Per-milestone source checks |

## 5. The qualification ladder

To move a capability from `SOURCE_PRESENT` to `QUALIFIED` requires, in order:

1. `cargo check` succeeds at a named commit â€” log retained.
2. Unit tests pass â€” count and commit recorded.
3. Integration tests pass against the real dependency (database, Redis).
4. Conformance suite passes per adapter, independently.
5. Security tests pass, including adversarial cross-tenant.
6. Failure injection produces the designed outcome.
7. Performance meets a stated target on stated hardware.
8. An owner signs the acceptance record.

Every rung requires a run. None has been climbed at a recorded commit.

## 6. What would produce the most information per unit of effort

1. **`cargo check --workspace`** â€” establishes whether 363,438 lines compile.
2. **`cargo xtask dep-rules`** â€” exercises the dependency, tautology and env
   gates in one command.
3. **`cargo test -p kernel`** â€” 75 tests, small blast radius.
4. **PostgreSQL up, run migrations, run the persistence lane** â€” converts the
   largest block of `NOT_RUN` rows into facts.
5. **`cargo xtask gates`** â€” regenerates the acceptance register honestly.

## 7. Pages in this directory

| Page | Status |
|---|---|
| This index | authored |
| Master test strategy | gap |
| Conformance standard | gap |
| Chaos and failure injection | gap â€” see `docs/subsystems/durable-execution.md` Â§2 |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Index authored at `7bf91e3`; all results NOT_RUN |
