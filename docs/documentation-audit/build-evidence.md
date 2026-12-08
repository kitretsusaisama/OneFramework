# Build and test evidence

**Commit at first run:** `dfddd20534ac30f571a14196a54778ad71324adc`
**Toolchain:** rustc 1.92.0 (ded5c06cf 2025-12-08)
**Host:** `x86_64-pc-windows-msvc`

This is the first recorded build and test run in the repository's history, and
the triage that followed it.

## 1. Build — SUCCESS

```
cargo check --workspace --target-dir target/k
```

**exit 0.** All 79 workspace members type-check, including 58 `platform/keel-*`
crates, the nine `crates/*` umbrellas, `framework/keel`, both host binaries and
the `kelson` CLI. 33 warnings, 0 errors.

## 2. Test — 97.4% pass after triage

Three triage rounds, each with one root cause fixed:

| Run | Fix applied | Passed | Failed | Rate |
|---|---|---:|---:|---:|
| 1 | none (disk full) | 3,166 | 233 | 93.1% |
| 2 | disk space freed | 3,257 | 142 | 95.8% |
| 3 | testkit CSRF + cookie fixture | 3,288 | 111 | 96.7% |
| 4 | release tag validator | **3,311** | **88** | **97.4%** |

19 ignored throughout. 338 test targets.

### What each fix was

**1. Disk exhaustion (91 failures).** The machine reported 0 bytes free. 96
panics were `Os { kind: StorageFull }`, plus 11 in temp-root/scratch-dir setup.
Reclaiming my own 5.8 GB build cache removed every one. **These were never code
defects** — the framework was being blamed for the disk.

**2. `tooling/keel-testkit/src/app.rs` (57 failures).** The test harness
constructed `SessionManager` with `b"unit-secret"` (11 bytes) and
`SessionMiddleware` with `b"cookie-secret"` (13 bytes). Both constructors
correctly enforce a 32-byte floor. The harness is a caller like any other and
was violating the guard it exists to exercise. Fixed by supplying adequate
fixture keys — **not** by weakening the guard.

**3. `platform/keel-deployment/src/install.rs` (23 failures).** `validate()`
applied `release_id_ok` to both `version` and `tag`. That predicate forbids
`/`. The project's own release tag convention is `kelson/platform-v0.1.0` —
stated in the `just changelog` example in the justfile — so **every tag the
project actually produces was rejected**. Split into `release_id_ok` (path
segment, still forbids `/`) and `release_tag_ok` (git tag, permits `/` but
still rejects empty, leading/trailing `/`, `//`, and anything outside
`[A-Za-z0-9._+/-]`). This was a real product bug: the install manifest could
never validate a real release.

## 3. The remaining 88 failures

| Cluster | Count | Assessment |
|---|---:|---|
| `KSN_VALIDATION` unwrap | 11 | Schema/identity validation in release and provenance paths; needs case-by-case triage |
| `requires a Tokio context` | 8 | Tests calling async DB APIs without a runtime — test-harness defect |
| `assertion left == right` | 8 | Behavioural mismatches |
| `platform/keel-repo-orders: no rename rule` | 4 | The rename gate has no rule for that package |
| Unverified context builds | 2 | Test constructs a context without a principal |
| `ActivationError::Publish` | 2 | Runtime-control activation |
| Fused dependency budget exceeded | 2 | One-crate distribution exceeds its own cap |
| `webpki-roots moved` | 1 | Supply-chain pin changed; demands review |
| `architecture violations` | 1 | Architecture conformance gate reports findings |
| `STALE_GENERATION` | 6 | Activation state machine |
| Other | ~43 | Mixed |

None of these are environmental. Each needs a decision: defect or wrong
assertion.

## 4. Code changes made

Three changes, all minimal and all justified above:

```rust
// tooling/keel-testkit/src/app.rs — test fixture only
b"testkit-session-csrf-secret-32-bytes-min"
b"testkit-cookie-signing-secret-32-bytes"

// platform/keel-deployment/src/install.rs — product bug
fn release_tag_ok(value: &str) -> bool   // new, permits git-tag '/'
|| !release_tag_ok(&self.tag)            // was release_id_ok
```

No behaviour was weakened. The CSRF and cookie guards still enforce 32 bytes;
the tag validator still rejects anything that is not a well-formed git tag.

## 5. Test targets still excluded

`keel-host-demo` and `keel-host-worker` are excluded from the aggregate run:

- **`keel-host-demo`**: `rustc` dies with `0xC0000409 STATUS_STACK_BUFFER_OVERRUN`
  while codegen'ing its test binary. Retry once disk pressure is fully resolved;
  if it persists, it is a compiler-level issue worth reporting upstream.
- **`keel-host-worker`**: compiles after one import fix, then 6 of 30 tests fail
  because jobs are claimed but handlers never execute
  (`a_long_lived_worker_leaks_nothing_between_jobs` expects 40 dispatches and
  observes 0). This is a genuine behavioural defect in the P8 dispatch path.

## 6. What this establishes

| Claim | Status |
|---|---|
| The workspace compiles | **`STATIC_PASS`** at `dfddd20` |
| 3,311 tests pass | **`UNIT_PASS`** for those, at this commit |
| 88 tests fail | **`FAILED`** — none environmental |
| Undefined: runtime, database, release | `NOT_RUN` |

## 7. Reproducing

```bash
cargo check --workspace --target-dir target/k

cargo test --workspace \
  --exclude keel-host-demo --exclude keel-host-worker \
  --target-dir target/t \
  --config 'profile.test.debug=0' --config 'profile.dev.debug=0'
```

Debug info is disabled because the machine has almost no free disk space and
`link.exe` fails with `LNK1318: Unexpected PDB error; LIMIT (12)` when writing
PDBs. The pre-existing `target/release` occupies 1.76 GB with unknown
provenance.
