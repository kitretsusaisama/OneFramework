# eghil rename + monolith — verification status

Branch `docs/engineering-programme`. Verified through commit `e9d80cd`.
Baseline for every "pre-existing" claim below: `7962b4d` (pre-rename).

## Green (exits 0)

| lane | command | result |
|---|---|---|
| workspace build | `cargo check --workspace` | 0 |
| clippy (lib) | `cargo clippy --workspace --lib -- -D warnings` | 0 — **was 31 errors at baseline, all pre-existing** |
| clippy (all features) | `cargo clippy --workspace --all-features --lib -- -D warnings` | 0 |
| library tests | `cargo test --workspace --lib` | 75 suites, **2506 tests, 0 failed** |
| integration tests | per-package, `-j 1` (see below) | **0 failed** |
| xtask gates | `dep-rules`, `surface`, `graph-coverage`, `classes`, `dep-aliases`, `gates`, `claims`, `publish-surface`, `rename-plan`, `wasm-sync`, `msrv-check`, `kernel-async-free`, `move-couplings` | all 0 |
| fused distribution | `cargo xtask fuse --check` | deterministic; fused `eghil` compiles |
| publish shape | `cargo xtask publish --dry-run` | single `eghil` package from `target/fuse/eghil` |

Integration suites verified individually (the workspace-wide run cannot link on
this 7.8 GB host — see "host limits"):

`adapters` (db_contract, with `postgres,mysql`), `application`, `control`,
`eghil-adapter-kit`, `eghil-analyzer`, `eghil-audit`, `eghil-codegen`,
`eghil-console` (137), `eghil-contracts`, `eghil-context`, `eghil-deployment`,
`eghil-elevation`, `eghil-engine`, `eghil-http`, `eghil-identity`,
`eghil-integrity`, `eghil-registry`, `eghil-scheduler`, `eghil-templates`,
`eghil-tokens`, `kernel`, `platform-services` (57 suites / 287),
`release`, `runtime` (27 suites).

## Fixed in this round

Behavioural defects, not style:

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

Rename-completeness defects (all introduced by my own sweep commits, all found
by tests that are not in CI):

6. Committed WASM guest artifacts were stale — rebuilt at `3460110`, then guest
   sources changed at `4a74433` without a re-sync. The demo's
   `login_then_run_dispatches_under_principal` failed with `KSN_NO_EFFECT`
   because it dispatches through the bytes on disk. Regenerated with
   `xtask wasm-sync`.
7. `Dockerfile` was missed entirely: built `--package keel-host-demo`, copied
   `/app/kelson-demo`, ran `USER kelson`. None of those exist, so the image
   could not have built.
8. `classify_deps_root` had two identical `Some("eghil")` match arms after the
   rename, making `UmbrellaPath` unreachable — the fused package and the
   in-tree umbrella were indistinguishable. Now told apart by the
   `[package.metadata.eghil]` marker the fusion step emits.
9. Console fixture literals still wrote `kelson = { ... }` into project
   manifests while the code searched for `eghil`; ten `config_optimize` /
   `upgrade` cases failed. `KelsonDep` (28 refs) renamed to `EghilDep`.

Test-only defects:

10. `platform-services` used `#[tokio::test(start_paused = true)]` without
    tokio's `test-util` feature — the whole integration target never compiled.
11. `eghil-templates` scanned template *comments* for `use eghil::`. At baseline
    it asserted `use kelson::` while the comment said `use keel::`, so it passed
    by accident and never guarded the pitfall it documents.

Regressions I introduced and repaired (caught by tests, not by the lints):
`ValidatedShipment.profile` initializer, `PathBuf` in the pair-manifest tests,
`InstanceVersion` in the dispatcher tests.

Renamed goldens re-pinned: tenant schema length 41→40 (`kelson_t_`→`eghil_t_`),
two SHA-256-of-`"eghil"` digests (independently verified).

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

## Host limits (environmental, not code)

This host has 7.8 GB RAM with typically <1 GB free, and the disk holding the
target directory fluctuates between 0.4 and 2.8 GB free. Consequences:

- `cargo test --workspace --tests` cannot link the full set at once:
  `link.exe` exits 1102/1140 (out of memory) and `rustc` exits with
  `STATUS_STACK_BUFFER_OVERRUN` / `STATUS_STACK_OVERFLOW`. Per-package runs with
  `-j 1` work, which is how every suite above was verified.
- `cargo fmt --all` hits the path-length limit (os error 206).
- Target-dir `.pdb` files must be pruned periodically to stay under ~1 GB free.

## Suggested follow-ups

- Add a freshness gate to `wasm-sync --check`: fail when a committed artifact is
  older than the newest source of the package that builds it. That is what let
  defect 6 stay invisible.
- Wire `eghil-console` and `eghil-host-demo` tests into a workflow. Defects 6–9
  were all found by suites no lane runs.
- Wire `name-inventory` into CI, or record the 36 baseline violations in an
  allowlist so new ones fail.
