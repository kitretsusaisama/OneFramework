---
doc_id: KELSON-QA-005
title: "DX-001 07 — Testing Evidence"
document_type: audit-report
domain: quality

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - qa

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
related_evidence:
  - tools/dx001/receipts/
  - docs/documentation-audit/build-evidence.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# DX-001 07 — Testing Evidence

RFC §16 opens with the rule this page exists to honour: *a framework is not
production-ready because its individual crates compile.*

## The receipt mechanism

`tools/dx001/test_receipts.py` runs a named lane and writes
`tools/dx001/receipts/<lane>.json`:

```json
{ "lane": "L-CLI", "status": "PASS", "command": "cargo test -p kelson-cli …",
  "exit_code": 0, "passed": 20, "failed": 0, "ignored": 0,
  "host": "x86_64-pc-windows-msvc", "toolchain": "rustc 1.92.0",
  "commit": "4f97196", "free_gb": 6.1, "captured_at": "…" }
```

`tools/dx001/capability_inventory.py` will not mark anything `VERIFIED` without
one. The point of the mechanism is that the receipt can be absent — and in this
session, it largely is.

## Two rules baked into the runner

1. **Disk guard.** A lane that needs a build refuses to start below 6 GiB free
   and records `NOT_RUN` with the reason. This is not politeness: the repository's
   own build evidence records that 91 "failures" in a prior audit were
   `Os { kind: StorageFull }`, and the framework was blamed for the disk. A bare
   `FAILED` would repeat that.
2. **No silent skip.** A lane that cannot run still writes a receipt.

## Lanes

| Lane | What it runs | Needs |
|---|---|---|
| `L-CLI` | `cargo test -p kelson-cli` | build |
| `L-CORE` | `cargo check --workspace --all-targets` | build |
| `L-FACADE` | `cargo test -p keel` | build |
| `L-GEN` | generated-app build, serve, health check, shutdown (RFC §17.4) | build + network port |
| `L-CONSUMER` | `qualification/external-consumer` tests | build |

## What ran in this session

| Lane | Status | Reason |
|---|---|---|
| `L-FACADE` | `NOT_RUN` | 3.63 GiB free, floor is 6 GiB |
| `L-CLI` | not attempted | same |
| `L-CORE` | not attempted | same |
| `L-GEN` | not attempted | depends on the generated-app test, not yet written |
| `L-CONSUMER` | not attempted | the fixture is being created under this programme |

**No lane produced a green receipt.** Consequently `capability_inventory.py`
reports **zero `VERIFIED`** capabilities, and that is the correct output rather
than a disappointing one. The inventory is doing exactly the job it was built
for: it is the one register in this tree that cannot be made green by assertion.

## Runs that did complete, by other means

These were executed directly and are recorded here because they are real, even
though they are not lane receipts:

| Run | Result | Where |
|---|---|---|
| `cargo check -p kelson-cli --target-dir target/k` | exit 0, 1m50s | this session |
| `cargo metadata --locked --format-version 1 --no-deps` | exit 0 | this session |
| `cargo test -p kelson-cli` | 20 passed, 0 failed | this session |
| `kelson new clinic-probe` then `cargo build --offline` inside it | exit 0, 1m06s | this session |
| out-of-tree facade consumer build | 273 crates compiled; consumer failed on crate name | this session |
| `conformance/sdk-fixture` test run | **unknown** — aborted on disk exhaustion | this session |

## The historical baseline

`docs/documentation-audit/build-evidence.md` records the only prior aggregate
run: **3,314 passed, 85 failed, 19 ignored** across 338 test targets, captured
after five triage rounds on a machine that had run out of disk. Those 85 failures
were recorded as "none environmental". That assessment has not been re-verified
and this session did not reproduce it.

## RFC §17 layer coverage

| Layer | Required | Present | Verified here |
|---|---|---|---|
| 17.1 Unit | yes | 3,981 test functions across the workspace | **no** |
| 17.2 API contract | yes | `conformance/sdk-fixture` (20 tests) | **no** |
| 17.3 Integration | yes | present in `crates/adapters`, `platform/*` | **no** — needs a database |
| 17.4 Generated-application | mandatory | **did not exist**; being added under T4 | **no** |
| 17.5 Contract compatibility | yes | `conformance/upgrade-fixture` depends on an unpublished package | **no** |
| 17.6 Security | yes | `conformance/threat-control-test-map.csv` (10 KB) | **no** |
| 17.7 Fault injection | yes | `xtask/src/fault.rs` | **no** |
| 17.8 Property-based | yes | no `proptest` in `Cargo.lock` | **no** |
| 17.9 Fuzz | yes | `fuzz/` directory exists | **no** |
| 17.10 Performance | yes | `benchmarks/`, `conformance/performance-ledger.toml` | **no** |

Nine of ten layers have never executed in this tree. That is the honest state.

## Status

`SOURCE_PRESENT`. One lane receipt exists and it says `NOT_RUN`, which is the
truth. The mechanism is now in place for the next session with disk to produce
real ones.
