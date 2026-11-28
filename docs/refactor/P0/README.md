# KELSON P0 Refactor Programme — RF01 to RF18

**Programme status:** IN PROGRESS — source-audited; architecture approval and Rust qualification remain pending.  
**Source archive:** `KELSON_COMPLETE_PROJECT_DOCUMENTATION_HANDBOOK (1).zip`  
**Pre-refactor source fingerprint (initial KF00 baseline):** `e62a0be9a1f7c3b6a4f8f596fd489f47c9451123691838615d3a95813d666fd7`

## Objective

Consolidate KELSON into one application-facing framework and one monolithic-by-default application composition model while preserving internal capability boundaries, security authority, distributed control-plane separation, and KF13–KF23 behavior.

The public application dependency remains `framework/keel` (Cargo package `keel`, Rust library `keel_framework`). Internal crates remain implementation boundaries; the P0 programme does **not** collapse them into one physical crate.

## P0 workstream status — RF01 to RF07

| Workstream | Status | Evidence / next gate |
|---|---|---|
| RF01 Source audit | STATIC AUDIT COMPLETE; Rust metadata unavailable | KF00 PASS; KF01 has 0 dependency blockers but REVIEW_REQUIRED governance; commit-bound fingerprint needs Git checkout |
| RF02 Architecture ratification | DRAFT PREPARED; NOT RATIFIED | Architecture board/owners must approve constitution and ADRs |
| RF03 Package disposition | PROPOSALS PREPARED; NOT APPROVED | 79 package decisions still require accountable owner and evidence |
| RF04 Kernel ownership | BOUNDARY MAP PREPARED | Kernel/keel-core overlap and wall-clock vs monotonic time need contract review |
| RF05 Runtime authority | AUTHORITY MAP PREPARED; OPEN | Runtime, operation engine, lifecycle host, generation and control authorities need end-to-end qualification |
| RF06 Application composition | SOURCE FIX APPLIED; RUST TESTS NOT RUN | `Keel::prepare()` now discovers and validates manifests; four regression tests added |

## Non-negotiable migration rules

1. No mass crate merge or deletion.
2. No package disposition becomes approved merely because this report proposes it.
3. No historical KF PASS is promoted into current evidence.
4. No Rust compilation, runtime, security, performance or hardware qualification is claimed without execution.
5. The public facade remains the only supported application entry point; internal packages remain private implementation dependencies.
6. The serving runtime and control-plane authority remain separate.
7. All state-machine and transaction semantics must survive migration tests.

## Current audit commands

```bash
python scripts/kf00_repo_audit.py --report target/p0/kf00.json
python scripts/kf01_architecture_guard.py --report target/p0/kf01.json --dot target/p0/kf01.dot
python scripts/kf02_contract_guard.py --report target/p0/kf02.json
python -m unittest scripts.tests.test_p0_refactor_contracts -v
```

Rust qualification, once run in the canonical checkout with the pinned toolchain:

```bash
cargo metadata --locked --format-version 1
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo xtask dep-rules
cargo xtask surface
cargo xtask graph-coverage
```

These commands are a required sequence, not results claimed by this archive-based run.


## RF07 — Dependency blockers

RF07 reconciles all 22 initial KF01 dependency blockers against source usage and the existing class matrix. The initial forbidden `adapters -> keel-runtime-control` edge has been removed through a downward contract inversion. The current pre-Cargo audit reports 0 dependency blockers and 181 governance warnings; see [`RF07/README.md`](RF07/README.md).


## RF08 to RF18 continuation

The uploaded source did not contain RF08–RF18 definitions. The continuation is defined as a source-backed proposal in [`RF08-RF18-INTEGRATION-PLAN.md`](RF08-RF18-INTEGRATION-PLAN.md), with one traceable record per workstream under `RF08/` through `RF18/`. RF08 package evidence and RF10 lifecycle source corrections are applied in this increment. RF09 is a boundary map; RF11–RF18 remain open until their executable integration, governance, Rust, database, security and operational acceptance gates pass. The package inventory does not approve any of the 79 owners or canonicality decisions.
