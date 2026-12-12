# eghil rename + monolith — verification status

Branch `docs/engineering-programme`. Verified at commit `a5e923a`
(`fix(wasm): rebuild the guest artifacts after the rename sweep`).
Baseline for every "pre-existing" claim below: `7962b4d` (pre-rename).

## Green (exits 0)

| lane | command | result |
|---|---|---|
| workspace build | `cargo check --workspace` | 0 |
| clippy (lib) | `cargo clippy --workspace --lib -- -D warnings` | 0 — **was 31 errors at baseline, all pre-existing** |
| clippy (all features) | `cargo clippy --workspace --all-features --lib -- -D warnings` | 0 |
| library tests | `cargo test --workspace --lib` | 75 suites, **2506 tests, 0 failed** |
| xtask gates | `dep-rules`, `surface`, `graph-coverage`, `classes`, `dep-aliases`, `gates`, `claims`, `publish-surface`, `rename-plan`, `wasm-sync`, `msrv-check`, `kernel-async-free`, `move-couplings` | all 0 |
| fused distribution | `cargo xtask fuse --check` | deterministic; fused `eghil` package compiles |
| publish shape | `cargo xtask publish --dry-run` | single `eghil` package from `target/fuse/eghil` |

## Fixed this round

Behavioural defects (not style):

1. `platform-services::get_by_slug` held a `std::sync::RwLock` guard across
   `.await` → the future was not `Send`. Guard now scoped and dropped first.
2. `AtomicDomainContext::mutate_and_enqueue` held a write guard across the
   outbox `.await`. Now serialises the read-modify-commit cycle through a
   `tokio::sync::Mutex` and takes the `RwLock` only for snapshot + commit.
   This also closes a lost-update window between two concurrent callers.
3. `distributed_serving::reconcile` returned `kernel::error::AppError` into a
   foundation-`AppError` surface. Restated as `AppError::conflict(...)`.
4. `chunked_aead` had lost its `plaintext_size > MAX_PLAINTEXT_SIZE` bound
   during an earlier edit. Restored.
5. **`--all-features` did not compile at all**: WIT package was still
   `kelson:plugin@0.2.0`, so `wit-bindgen` emitted `kelson::plugin` while the
   Rust paths asked for `eghil::plugin`. Renamed to `eghil:plugin@0.2.0`.
6. Committed WASM guest artifacts were stale — rebuilt at `3460110`, then guest
   sources changed at `4a74433` without a re-sync. The demo's
   `login_then_run_dispatches_under_principal` failed with `KSN_NO_EFFECT`
   because it dispatches through the bytes on disk. Regenerated with
   `xtask wasm-sync`; test passes.

Regressions I introduced and repaired (caught by tests, not by the lints):
`ValidatedShipment.profile` initializer, `PathBuf` in the pair-manifest tests,
`InstanceVersion` in the dispatcher tests.

Renamed goldens re-pinned: tenant schema length 41→40 (`kelson_t_`→`eghil_t_`),
two SHA-256-of-`"eghil"` digests (independently verified), and one test that
scanned template comments for `use eghil::` and could never have been checking
what it claimed.

## Not green, with reason

- `xtask name-inventory`: 36 violations (2 NAME-BAN, 24 NAME-SHADOW-DEP,
  10 NAME-DUP-PUBLIC). **Identical count at baseline `7962b4d` — zero
  regressions.** Not wired to any CI workflow or justfile recipe.
- `xtask semver`: **SKIP**, not a pass — no `eghil/platform-v*` tag exists yet,
  so there is no API baseline to compare against. Deliberate and documented in
  the gate's own output.
- six Python CI guards (`kf18`–`kf22`, `kf00`) fail at the same pass counts as
  baseline `7962b4d`, except `KF20-IMPLEMENTATION-REPORT.md` which is absent at
  baseline too.
- `cargo fmt --all -- --check` cannot run on this host: git reports
  "filename or extension is too long (os error 206)" for long fixture paths.
  Environmental, unrelated to the rename.
- `main-file/` (0.9 GB, 148k files, gitignored foreign checkout) makes
  `kf00_repo_audit.py` raise `MemoryError`. Pre-existing.
