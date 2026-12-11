# KF-00 — Repository Integrity and Evidence Reset

**Status for the supplied source archive: BLOCKED.** This phase has implemented independent static auditing, package/readme metadata repairs, unit tests for the auditor, local verification entry points, and CI gates. It cannot be marked complete because the archive is missing a workspace package that is referenced by the root manifest, the `xtask` binary, the lockfile, and an example application. Cargo and rustc were also unavailable in the implementation environment.

## 1. Scope

KF-00 establishes a reproducible baseline before architecture refactoring. It is not a framework feature phase and does not authorize changes to runtime semantics.

In scope:

- workspace member and exclusion integrity;
- local path dependency resolution;
- package and workspace README path resolution;
- workspace-inherited dependency references;
- Cargo.lock local-package correspondence;
- Rust MSRV/toolchain pin alignment;
- deterministic source/manifest fingerprinting;
- independent, pre-Cargo audit tooling;
- cross-platform local runner entry points;
- CI checks for metadata, formatting, compilation, tests and Clippy.

Out of scope:

- implementing or recreating the missing `build` crate from comments or historical evidence;
- silently deleting the `build` package from the workspace;
- declaring prior conformance rows passed;
- claiming compilation, test, no-rebuild or database qualification without execution.

## 2. Source-derived blockers

### KF00-B01 — Missing canonical build package

The root `Cargo.toml` declares `crates/build` in `[workspace].members` and `[workspace.dependencies]`.

Consumers found in source:

- `xtask/Cargo.toml` inherits `build = { workspace = true }`;
- `xtask/src/delta.rs` imports `build::planner::SemanticChangeClassifier`;
- `xtask/src/zero_build_trace.rs` imports `build::trace::{KernelProcessSession, TraceError, TraceStatus, ZeroBuildTraceReport}`;
- `examples/multi-tenant-saas/Cargo.toml` points to `../../crates/build`;
- `examples/multi-tenant-saas/src/lib.rs` uses `build::graph::ResourceTopologySnapshot` and `build::planner::{DeltaPlan, DeltaEngine}`;
- `Cargo.lock` has a local `build@0.1.0` entry.

No `crates/build/Cargo.toml` or `crates/build/src/**` is present in the supplied archive. The `xtask` rename map also records a planned/landed mapping from `crates/build` to `crates/tools/build`, but neither source nor target package directory is present in this archive. Therefore the archive does not contain enough implementation material to restore this package safely.

**Required resolution (choose one, via reviewed ADR):**

1. Restore the full `crates/build` source from the exact source revision matching this archive; or
2. Complete a deliberate retirement/migration that replaces the semantic classifier, graph/delta planner, process tracing API, example usage, tests, dependency rules, capability ownership records and conformance references before removing the package.

A stub package with empty modules is prohibited: it would make manifest resolution appear healthier while disabling the semantic classifier and compiler-process evidence.

### KF00-B02 — Missing local path dependencies

The root workspace dependency `build` points to `crates/build`; the multi-tenant SaaS example independently points to the same absent package. Both must resolve to a package manifest and matching package name.

### KF00-B03 — Lockfile source without package source

`Cargo.lock` contains `build@0.1.0` as a local package, but no matching package manifest exists in the archive. Do not hand-edit the lockfile to delete this evidence. Restore or deliberately migrate the source package, then regenerate with Cargo under the pinned toolchain and `--locked` validation.

## 3. Repairs included in KF-00

- Added root `README.md`, matching `[workspace.package].readme`.
- Added `framework/eghil/README.md`, matching that package's explicit `readme = "README.md"`.
- Added `scripts/kf00_repo_audit.py`, which uses Python 3.11+ `tomllib` and runs before Cargo.
- Added nine standard-library unit tests for clean workspaces, missing members, path dependencies, orphan local lock entries, excluded template placeholders, MSRV drift and package README errors.
- Added `scripts/kf00-verify.sh` and `scripts/kf00-verify.ps1`.
- Added `.github/workflows/kf00-integrity.yml` with Linux/Windows static audit lanes and a pinned-MSRV Cargo closure lane.

The facade README accurately describes the current re-export intent and warns that the module-discovery setter must not be treated as proof of module discovery. This is source documentation, not an application boot fix.

## 4. Commands and evidence

### Static audit

```bash
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
python -m unittest discover -s scripts/tests -v
```

### Cargo verification (after B01/B02 are resolved)

```bash
cargo metadata --locked --format-version 1
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
```

### Acceptance criteria

| ID | Acceptance criterion | Evidence required |
|---|---|---|
| KF00-AC-01 | Every declared workspace member has a valid `Cargo.toml` and package target | Static audit + `cargo metadata --locked` |
| KF00-AC-02 | Every local path dependency resolves to a valid package with the expected package name | Static audit + Cargo metadata |
| KF00-AC-03 | Workspace-inherited dependency keys exist in the owning workspace | Static audit |
| KF00-AC-04 | Every explicit/inherited package README resolves | Static audit |
| KF00-AC-05 | Every local lockfile package matches a real manifest | Static audit + Cargo lock validation |
| KF00-AC-06 | All non-template manifests parse; only declared, documented templates may contain markers | Static audit + template materialization test in the template phase |
| KF00-AC-07 | `rust-toolchain.toml` and `workspace.package.rust-version` match | Static audit + `rustup show` |
| KF00-AC-08 | Formatting is clean | `cargo fmt --all -- --check` |
| KF00-AC-09 | All declared workspace targets compile | `cargo check --workspace --all-targets --locked` |
| KF00-AC-10 | All workspace tests pass | `cargo test --workspace --all-features --locked` |
| KF00-AC-11 | Clippy produces no denied warnings | `cargo clippy ... -- -D warnings` |
| KF00-AC-12 | Evidence binds to an actual Git revision and toolchain identity | JSON audit + CI metadata/artifacts |

## 5. Evidence states

- `PASS`: criterion was executed for the source revision and all required assertions succeeded.
- `FAIL`: criterion executed and an assertion failed.
- `BLOCKED`: source or environment prevented execution.
- `NOT_RUN`: the command was not executed.
- `WARNING`: evidence provenance is incomplete but does not by itself describe a repository defect.

No criterion may be inferred as `PASS` from a historical CSV, source comment, `Cargo.lock` entry or prior assistant analysis.

## 6. Exit gate

KF-00 exits only when:

1. all `KF00-AC-*` acceptance criteria are `PASS`;
2. Cargo metadata succeeds with `--locked` on a clean checkout;
3. formatting, all-target check, workspace tests and Clippy pass on the declared MSRV;
4. the evidence report records source revision, Rust/Cargo versions, OS and command outputs;
5. no package has been excluded, stubbed or silently retired to make the audit green.

**Current disposition: BLOCKED by B01/B02/B03; compiler gates NOT_RUN in the implementation environment.**
