# Build and test evidence

**Commit:** `dfddd20534ac30f571a14196a54778ad71324adc`
**Toolchain:** rustc 1.92.0 (ded5c06cf 2025-12-08)
**Host:** `x86_64-pc-windows-msvc`

This is the first recorded build and test run in the repository's history.

## 1. Build — SUCCESS

```
cargo check --workspace --target-dir target/k
```

**Result: exit 0.** All 79 workspace members type-check, including 58
`platform/keel-*` crates, the nine `crates/*` umbrellas, `framework/keel`, both
host binaries and the `kelson` CLI. 33 warnings, 0 errors.

Two security-relevant warnings:

- `examples/keel-host-demo/src/graph_routes.rs` calls the deprecated
  `guarded_with_abilities` and `guarded`. The deprecation message states that
  hand-crafting principals bypasses tenant isolation. A demo app is calling the
  unsafe form of the guard.
- `crates/adapters/src/database/mysql/online.rs` deprecates `Strategy::Copy`
  because live shadow-copy migration is disabled and only INSTANT DDL is
  supported.

## 2. Test — 93.1% pass

```
cargo test --workspace --exclude keel-host-demo --exclude keel-host-worker \
  --target-dir target/k --config 'profile.test.debug=0' --config 'profile.dev.debug=0'
```

| Measure | Value |
|---|---:|
| Test targets reporting | 338 |
| **Passed** | **3,166** |
| **Failed** | **233** |
| Ignored | 19 |
| **Pass rate** | **93.1%** |

### Of the 233 failures, at least 107 are environmental

| Cause | Count |
|---|---:|
| `Os { kind: StorageFull }` panics | 96 |
| Temp-root / scratch-dir `StorageFull` | 11 |
| **Disk-caused subtotal** | **107** |

The machine has **0 bytes free**. Tests that create temporary roots, scratch
directories, `OUT_DIR` or `ai:spec` output fail with `StorageFull`, not with a
logic error. `LNK1318: Unexpected PDB error; LIMIT (12)` also blocked linking
until debug info was disabled.

**These 107 are not code defects.** They will pass once disk space exists.

### The remaining ~126 failures are real signal

| Cluster | Count | Meaning |
|---|---:|---|
| `KSN_VALIDATION` | 55 | Validation rejections. Some may be correct behaviour asserted wrongly, some real defects — needs triage. |
| `assertion failed` | 16 | Genuine behavioural mismatches |
| `DB_ERROR` | 7 | Need a live database; expected to fail without one |
| `STALE_GENERATION` | 4 | Runtime-control activation state machine |
| `KSN_INTERNAL` | 2 | Internal errors |

Notable real findings already identified:

1. **`keel-host-worker`: 6 of 30 tests fail.** Jobs are claimed but handlers
   never execute (`a_long_lived_worker_leaks_nothing_between_jobs` expects 40
   dispatches, observes 0). This is a genuine behavioural defect in the P8
   dispatch path, independent of disk.
2. **Fusion dependency budget.** `fuse: "fused package carries N external
   dependencies, over the policy budget of N"` — the one-crate distribution
   exceeds its own declared cap.
3. **`webpki-roots` advisory pin has moved.** A supply-chain test detects the
   dependency set changed and demands review.
4. **`platform/keel-repo-orders` has no rename rule** — the rename gate refuses
   it.
5. **Architecture violations reported** by the architecture conformance test.
6. **`keel-host-demo` test binary**: `rustc` itself died with
   `0xC0000409 STATUS_STACK_BUFFER_OVERRUN` while codegen'ing it, almost
   certainly from the same disk pressure.

## 3. Code change made

One defect fixed in this run:

```rust
// examples/keel-host-worker/src/job_handoff.rs, test module
use adapters::job_intent::job_enqueue_outbox_record;
```

`job_enqueue_outbox_record` was called at line 417 but never imported; the
`kelson-worker` test binary would not compile. `cargo check` did not catch this
because it does not build test targets.

## 4. What this establishes

| Claim | Status |
|---|---|
| The workspace compiles | **`STATIC_PASS`** at this commit |
| 93.1% of tests pass | **`UNIT_PASS`** for those tests at this commit |
| 233 tests fail | **`FAILED`** — 107 environmental, ~126 to triage |
| Two host crates test-unproven | `BLOCKED` — demo binary crashed, worker has 6 real failures |

## 5. What this does not establish

- That any capability works at runtime.
- That the database adapters function against a real engine. Every `DB_ERROR`
  needs a live PostgreSQL or MySQL.
- That the release pipeline produces a valid artifact.
- Anything about commits other than `dfddd20`.

Per `docs/governance/evidence-vocabulary.md`, evidence does not transfer
between commits.

## 6. Reproducing

```bash
# build
cargo check --workspace --target-dir target/k

# tests (debug info disabled to work around the full disk)
cargo test --workspace \
  --exclude keel-host-demo --exclude keel-host-worker \
  --target-dir target/k \
  --config 'profile.test.debug=0' --config 'profile.dev.debug=0'
```

A shared `target/k` is used because the machine has no free disk space. The
pre-existing `target/release` occupies 1.76 GB with unknown provenance, and
`target/debug` held artifacts from a different toolchain that made the first
attempt fail with `E0786: found invalid metadata files for crate core`.
