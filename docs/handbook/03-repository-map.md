# 3. Repository map and source-of-truth hierarchy

## 3.1 Top-level layout

| Path | What belongs there | Who normally changes it |
|---|---|---|
| `framework/eghil/` | Public Rust facade and builder | Framework/API maintainers |
| `crates/kernel/` | Minimal trusted primitives and contracts | Kernel maintainers |
| `crates/runtime/` | Runtime execution umbrella | Runtime maintainers |
| `crates/application/` | Application composition umbrella | Application maintainers |
| `crates/platform-services/` | Higher-level platform service umbrella | Platform service maintainers |
| `crates/adapters/` | Concrete database, identity, cache, storage, messaging and workflow adapters | Adapter maintainers |
| `crates/control/` | Control-plane orchestration, fleet, rollout, desired state | Control-plane maintainers |
| `crates/release/` | Release manifests, signatures, provenance, compatibility and SBOM | Supply-chain/security maintainers |
| `crates/build/` | Semantic change planning and build-observation primitives | Build-system maintainers |
| `crates/testkit/` | Cross-package testing and failure fixtures | Test infrastructure maintainers |
| `platform/` | Granular capability packages such as identity, HTTP, storage, jobs, runtime control, WASM | Capability owners |
| `tooling/` | CLI, console, templates, testkit and module marker | Developer tooling maintainers |
| `automation/` | Analyzer and code-generation tools | Architecture/tooling maintainers |
| `conformance/` | Architecture validation packages and fixtures | Conformance maintainers |
| `examples/` | Small applications, reference implementations and host/worker demos | Application/module authors |
| `your-app/` | Standalone example consumer workspace | Application developers |
| `database/` | SQL migrations, paired dialect migrations, role bootstrap and tenant shipments | Database/platform maintainers |
| `config/` | Development TOML configuration | Application/runtime maintainers |
| `routes/`, `resources/`, `storage/` | App-facing route/view/storage resources where used by examples | Application developers |
| `fixtures/` | Reusable manifest, schema, policy, release and event fixtures | Test/conformance maintainers |
| `tests/` | Integration, end-to-end, upgrade and failure-injection tests | All maintainers |
| `fuzz/` | Fuzz targets and corpora | Security/runtime maintainers |
| `scripts/` | Python and shell preflight, source guards and qualification scripts | Engineering/CI maintainers |
| `tools/` | Validators, generators, benchmarks, analyzers | Engineering/CI maintainers |
| `specs/` | Runtime, security, API, build and release specifications | Architecture/security owners |
| `docs/` | Architecture, engineering, operation, security and handbook documentation | All maintainers |
| `runbooks/` | On-call and operational procedures | SRE/security/platform owners |
| `trust/` | Example trust policies/manifests; never place real secrets here | Security/platform operators |
| `.github/workflows/` | CI qualification workflows | CI maintainers |
| `xtask/` and `justfile` | Repository-level task runner and command aliases | Build/repository maintainers |

## 3.2 How to navigate source

Start from the public facade if you are writing an app: `framework/eghil/src/lib.rs`. Follow the `pub use` path to the capability package, then inspect that package's contract and implementation. For concrete infrastructure, follow the port into `crates/adapters`. For control-plane features, follow the `crates/control` and `platform/eghil-runtime-control` paths. For release trust, inspect `crates/release` and `platform/eghil-deployment`.

A practical trace for a feature is:

1. API declaration in `platform/eghil-contracts` or the relevant capability package.
2. Public re-export in `framework/eghil` (if intended for application use).
3. Application wiring in `platform/eghil-application-host`, `crates/application` or a host example.
4. Runtime implementation in `crates/runtime` or `platform/*`.
5. Infrastructure implementation in `crates/adapters`.
6. Persistence contract and migration under `database/`.
7. Tests in package tests, `tests/`, or `conformance/`.
8. Static/CI guards in `scripts/` and `.github/workflows/`.
9. Operational procedure in `docs/operations`, `docs/runbooks` or `runbooks`.

## 3.3 Workspace package catalogue

The complete 79-member source inventory is in [Workspace package catalogue](20-workspace-package-catalogue.md). That document includes Cargo package names, paths, policy classes, descriptions, feature flags, top-level public modules and direct local dependency aliases.

The package inventory is intentionally generated from checked-in manifests; it does not use folder names as a substitute for Cargo package identity. Some dependency aliases differ from package names (for example, `eghil-execution` is a manifest alias for package `eghil-engine`). Always check the exact Cargo manifest.

## 3.4 Important configuration and governance files

| File | Purpose | Caution |
|---|---|---|
| `Cargo.toml` | Workspace membership, shared package metadata and dependencies | Workspace count is not the same as all manifests in the archive |
| `Cargo.lock` | Locked dependency resolution | Does not prove source compiles or tests pass |
| `rust-toolchain.toml` | Pins Rust toolchain | Current pin is 1.92.0; match MSRV policy |
| `deps-policy.toml` | Per-package external/internal dependency allowlist and class | KF-01 currently reports policy drift/blockers |
| `packages.toml` | Package/module index including WASM artifacts and sidecars | Paths are workspace-root-relative; missing or drifted artifacts must fail closed |
| `claims.toml` | Claims/contract registry | Interpret through the corresponding implementation and guards |
| `conformance/` | Acceptance and threat-control maps, inventories and fixtures | Historic evidence is not live runtime proof |
| `database/migrations-pairs/manifest.toml` | Paired migration inventory | Check dialect parity and reverse migration semantics |
| `trust/` | Example trust policy files | Examples are not production keys or operator-specific trust policy |
| `.github/workflows/` | CI jobs and qualification gates | A configured job is not a passing observed run |

## 3.5 Source versus generated output

Directories such as `graphify-out/`, `target/`, report folders and cached outputs may contain generated or derived artifacts. They must not become the source of truth for package ownership, runtime behavior or acceptance. Regenerate them from current source and retain provenance where required.

## 3.6 Repository archive caveats

At the time this handbook was written the working tree was an archive with no Git
metadata, so the KF-00 audit could compute a source fingerprint but could not
bind the result to a commit hash.

**That is no longer true of the current checkout (re-measured 2026-12-10).** The
tree is a Git worktree: `git rev-parse` resolves and HEAD is `4f97196`. So the
commit binding the November audit could not make is now possible — and the
residual caution is narrower, not gone: binding to a commit does not make a run
reproducible if the tree is dirty, and this one is. Record `git status` alongside
the commit when citing evidence, and rerun checks in the canonical repository's
history rather than trusting an archive digest.
