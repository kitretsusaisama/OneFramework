---
doc_id: KELSON-QA-007
title: "DX-001 12 — Verification Log"
document_type: test-report
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - qa
  - architecture

classification: internal

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196

related_adrs: []
related_specs: []
related_packages: []
related_requirements:
  - RFC-DX-001
related_tests:
  - tools/dx001/test_receipts.py
  - tools/dx001/gate_evidence.py
  - tools/dx001/capability_inventory.py
related_evidence:
  - tools/dx001/receipts
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 12 — Verification Log

Every command run in this session that produced a result, with its actual exit
code. Nothing here is summarised from memory; each line is a run.

## Gates

| Command | Exit | Result |
|---|---:|---|
| `python tools/dx001/gate_evidence.py` (before T3) | **2** | 69 rows, **69 PASSED**, 21 citing evidence that does not exist |
| `python tools/dx001/gate_evidence.py` (after T3) | **0** | 69 rows, **48 PASSED**, 21 `NOT RUN` with owners |
| `python tools/dx001/capability_inventory.py` | **0** | 76 capabilities, self-consistent |
| `python tools/dx001/check_consumer.py` (before T5) | **3** | fixture absent |
| `python tools/dx001/check_consumer.py` (self-test on a deliberately bad fixture) | **2** | caught all 7 defect classes |
| `python tools/docs/validate_metadata.py` | **0** | 99 governed docs, 0 errors, 99 warnings (all `owner: UNASSIGNED`) |
| `cargo xtask dep-rules` (before the env-lint fix) | **1** | `lint [!!] tooling/kelson-cli/src/lib.rs:718: environment read outside the sanctioned boot paths` |
| `cargo xtask dep-rules` (after) | **0** | dep-rules, sql, claims, api-adaptations, classes, surface, dep-aliases all clean |

The `dep-rules` finding is worth recording precisely: it was **caused by the
fix**, not by pre-existing code. `kelson doctor` previously read no environment
because it was a static stub; making it real (RFC §9.1 requires it to detect
`DATABASE_URL`/`APP_KEY` and report remediation without echoing values) put a
legitimate `std::env::var` into a crate the lint did not allow. The allowlist in
`xtask/src/main.rs` gained one entry with a justification comment. The guard was
not weakened: every other path is still scanned.

## Test lanes

| Lane | Command | Status | Passed | Failed |
|---|---|---|---:|---:|
| `L-FACADE` | `cargo test -p keel` | **PASS** | **8** | 0 |
| `L-CLI` | `cargo test -p kelson-cli` | **FAIL** | 18 | 1 |

`L-FACADE` is the first green receipt in the programme's history. It exercises
the facade's re-export surface, the builder, module discovery, fail-closed
prepare behaviour, and the router construction — the API the CLI and any
consumer call into.

`L-CLI`'s single failure was `appname::tests::rejects_traversal_before_the_character_set`,
a genuine ordering bug in new code: the path-separator guard ran before the `..`
guard, so `../EVIL` was reported as `ERR_UNSAFE_NAME` rather than
`ERR_PATH_TRAVERSAL`. Both guards rejected the input; only the diagnostic code
differed. The owner fixed it by moving `..` ahead of the separator check and
extending the separator cases so neither branch was orphaned.

### A defect in this programme's own tooling, found and fixed

The first `L-FACADE` receipt read **`PASS` with 0 tests passed**. The cause:
`test_receipts.py` took the *last* `test result:` line in cargo's output, and
for a crate with no doc examples the last line is the doc-test summary —
`0 passed`. The receipt was technically true and completely misleading.

Two corrections followed, and they are the reason this log exists:

1. **Sum every `test result:` line**, not just the last. `targets` is recorded so
   a reader can see how many binaries contributed.
2. **A run that executes zero tests is `EMPTY`, not `PASS`.** `cargo test` on a
   crate with no tests exits 0 and prints `0 passed; 0 failed`. Calling that a
   pass is exactly the failure mode this programme was created to stop, so the
   lane records `EMPTY` and `capability_inventory.py` refuses to mark anything
   `VERIFIED` on it.

A tool that audits honesty has to survive its own audit. This one did not, on the
first run, and the fix is in the tool rather than in the report.

## Environment facts measured

| Fact | Method |
|---|---|
| No Linux host | `wsl --list --quiet` → empty; `wsl -- uname -a` → "no installed distributions" |
| No container runtime | `docker` not on `PATH` |
| No database | no `psql`/`mysql`/`redis-server`/`sqlite3`; no listener on 5432/3306/6379/9000 |
| No signing toolchain | no `signtool`, no `openssl` |
| `clap` available offline | `Cargo.toml:303` workspace dep; vendored in the registry; already in `Cargo.lock` |
| Facade closure builds out of tree | 273 crates compiled; consumer failed only on the crate-name alias |
| Disk | started ~4 GB free, fell to **0.07 GB**, recovered to ~9 GB |

### The disk episode, recorded because it nearly invalidated the work

Three builds ran concurrently and free space fell to 0.07 GB. The cause was **not**
the builds: it was **1,843 orphaned `rustc`/`cargo` scratch directories** in
`C:\Users\Victo\AppData\Local\Temp`, 2,966 MB of `TMP` output left by sessions
going back a day. Removing them restored 8.7 GB.

This matters twice over. First, an earlier audit in this repository recorded 91
"test failures" that were `Os { kind: StorageFull }` and blamed the framework —
the same trap, one directory over. Second, `test_receipts.py` has a disk guard
that refuses to start a build lane below 6 GiB and records `NOT_RUN` instead of a
failure. That guard fired once during this session and was correct to fire.

## What was NOT run

Named so silence is not read as success: `cargo check --workspace`, `cargo test
--workspace`, `cargo clippy`, `cargo fmt --check`, `cargo xtask surface`,
`cargo xtask semver`, `cargo deny`, the fuzz targets, the benchmarks, all six
GitHub workflows, and every lane that needs a database.

## Status

`SOURCE_PRESENT`. Every line in the tables above is a command that ran in this
session. The two receipts are in `tools/dx001/receipts/` and are the only
authority for pass counts — if this page and a receipt disagree, the receipt wins.
