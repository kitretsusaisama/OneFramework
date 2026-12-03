# RF18 — CI, Qualification and Release Operations

**Status:** qualification workflow sources exist; current source changes are not compiled or run here.

## WP-CACHE — bounded build cache (R2 deps / R8 release)

The build cache (`target/`) is a working directory, not an artifact, so nothing bounded it: several profiles, the `target/fuse`, `target/kf` and `target/w23` staging trees, and stale artifacts accumulate without a ceiling. WP-CACHE makes the ceiling explicit and enforced:

- the check lane fits: `cargo clean` + one `cargo check --workspace` = **950 MB apparent → passes with 74 MB headroom**, with zero dependency cuts. The 1.7–1.8 GB readings were stale retention plus duplicate metadata hashes from repeated `-p crate --features …` probes (~236 MB: `syn` ×4, `cranelift_codegen` ×3), not a floor a fresh build reproduces;
- the test lane does **not** fit and cannot be made to: measured full-workspace test builds are **1.9 GB with PDBs** and **1.9 GB with `/DEBUG:NONE`** (PDBs gone); even three crates are **1.54 GB**. rlibs alone are ~960 MB, so no profile or flag brings an rlib+exe test tree under 1 GiB. `[profile.dev] debug = 0` does **not** suppress MSVC PDBs (that sets `-C strip=debuginfo` for rlibs; `link.exe` still receives `/DEBUG` and emits ~2 GB of `.pdb` unless `-C link-arg=/DEBUG:NONE` is passed). WP-CACHE therefore bounds **`target/` as the check cache** and the test lane builds into its own persistent dir (`KELSON_TEST_TARGET`, default `~/.cache/kelson/test`), the same out-of-tree lever `fuse-verify` uses — test binaries are not this gate's budget;
- the gate builds `xtask` out-of-tree (`KELSON_XTASK_TARGET`) because `cargo run` would link `xtask.exe` and force full codegen of its closure INTO `target/` (+~230 MB → a false 1.18 GB failure); the gate still measures `<root>/target` because `CARGO_MANIFEST_DIR` is compile-time;
- `[profile.dev]` sets `debug = 0` and `incremental = false`; Cargo's `release` profile already defaults to both, and `test` inherits `dev`, so no other profile needs a block;
- `cargo xtask cache-size` (also `just cache-size`, run from `just check`) measures `target/` recursively, prints the eight largest children, and fails when the total exceeds **1 GiB**; `--max` overrides the budget;
- `panic = "abort"` is deliberately not set — tower-http `catch-panic` and wasmtime's unwinder require unwinding; `lto`/`codegen-units` stay at Cargo defaults because they change build time, not cache size.

The gate is local, not a CI job: CI checks out a fresh tree with an empty `target/`, so a cache-size step there always passes and proves nothing. The measurement and the failure belong on the machine that holds the cache.

Reuse: the D23 cache lane (`platform/keel-deployment/src/cache.rs`, `cargo xtask optimize`) keys records on profile, target, features, toolchain and source digest; WP-CACHE bounds the directory those records describe rather than adding a second cache.

**Acceptance:** a `target/` over 1 GiB fails `cargo xtask cache-size` with a non-zero exit and a named space consumer; a `target/` at exactly 1 GiB passes.

## Existing workflow evidence

`.github/workflows/` contains KF00 integrity, KF02 contract, KF15 release gates, KF20 production qualification, KF21 native evidence and KF22 TPM2 qualification workflows. The newer native evidence workflow provisions PostgreSQL 16 and MySQL 8, installs pinned Rust 1.92.0, runs format/check/test/clippy commands, and invokes live database tests. KF22 installs software TPM tooling and runs TPM quote/enrollment qualification.

## Current local limit

This archive has no `.git` metadata, Cargo, rustc or rustfmt. The RF10 Rust edits are therefore source changes with authored tests, not compiler-verified changes. No GitHub workflow has been triggered by this archive; workflow YAML presence is not evidence that the workflow is green.

## Required gates

- pinned toolchain and locked dependency graph;
- metadata, format, all-target/all-feature compile, tests, clippy and dependency/surface analyzers;
- migration smoke and behavioral qualification against each supported database;
- property/state-machine, concurrency, crash injection, chaos, load and soak tests;
- signed artifact, SBOM, provenance and release manifest verification;
- deployment health/readiness gate, rollback and recovery rehearsal;
- commit-bound source fingerprint and immutable CI result attestation.

## Acceptance

The release pipeline must refuse a release on any missing proof, failed test, unapproved exception, source/evidence fingerprint mismatch, unsafe migration or incomplete rollback plan. A green static Python guard is not sufficient for Rust or production claims.
