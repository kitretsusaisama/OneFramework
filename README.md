# EGHIL / EGHIL

EGHIL is a Rust application-framework and platform workspace. The repository contains a public framework facade, application/runtime primitives, platform capabilities, infrastructure adapters, developer tooling, examples, and conformance material.

> **Repository status (28 November 2026):** the current KF-00 repository-integrity preflight passes with zero blockers (79 workspace members; 100 non-template Cargo manifests parsed). The run records warnings because Git metadata, Cargo and rustc are unavailable in this environment, so no commit-bound or compile/test evidence is available. KF-01 architecture governance is currently blocked by unreviewed dependency-policy edges and ownership/canonicality decisions. Passing KF-00 does not mean the workspace builds or is production-certified.

## Full project documentation

Start with the [EGHIL Project and Framework Handbook](docs/handbook/README.md). It covers the project architecture, package map, developer and operator journeys, runtime execution, security, data adapters, AI/MCP, deployment, qualification and KF00–KF23 workstreams.

## Architecture at a glance

```text
Application code
    |
    v
framework/eghil                 Public, re-export-oriented facade
    |
    +-- Application composition / lifecycle
    +-- Execution / command / query / transaction
    +-- HTTP / validation / views / API
    +-- Identity / policy / scope / tenancy
    +-- Jobs / events / storage / cache / search / realtime
    +-- WASM / AI / MCP (feature- and policy-gated)
    |
    v
Adapters and infrastructure
    PostgreSQL / MySQL / Redis / SMTP / S3 / external providers
    |
    v
Control and release systems
    Candidate validation / activation / provenance / deployment
```

The repository currently contains both granular `platform/eghil-*` packages and higher-level `crates/*` umbrellas. Their coexistence is part of the current migration state; package presence does not establish that all paths are consolidated or exposed through the public facade.

## Repository layout

| Path | Responsibility |
|---|---|
| `framework/eghil` | Public application-facing facade |
| `crates/kernel` | Kernel primitives and shared contracts |
| `crates/runtime` | Runtime umbrella |
| `crates/application` | Application umbrella |
| `crates/platform-services` | Platform-services umbrella |
| `crates/adapters` | Infrastructure adapter umbrella |
| `crates/control` | Control-plane umbrella |
| `crates/release` | Release and provenance umbrella |
| `platform/` | Granular framework capabilities and implementation packages |
| `tooling/`, `xtask/` | Developer and repository tooling |
| `conformance/` | Contract, security, compatibility and evidence fixtures |
| `database/` | Database migrations, RLS policies and seeds |
| `examples/`, `your-app/` | Examples and standalone consumer application |
| `docs/`, `specs/`, `runbooks/` | Architecture, decisions, specifications and operations |

## Toolchain policy

The checked-in workspace declares Rust `1.92` as its minimum supported Rust version and pins `rust-toolchain.toml` to `1.92.0`, including `rustfmt`, `clippy`, and the `wasm32-wasip1` target. Keep the MSRV and toolchain pin aligned. Qualification against a newer stable compiler should be a separate CI lane rather than an undocumented MSRV change.

Python 3.11 or newer is required for the independent KF-00 repository audit (standard-library `tomllib`).

## Repository-integrity preflight

Run before Cargo commands:

```bash
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
```

The audit checks declared workspace members, local path dependencies, workspace-inherited dependency references, Cargo.lock local-package correspondence, package README paths, template exclusions, and toolchain/MSRV alignment. It is intentionally independent of Cargo so it can diagnose a broken workspace before dependency resolution.

Run its unit tests with:

```bash
python -m unittest discover -s scripts/tests -v
```

A non-zero audit exit code is a repository-integrity failure. Do not bypass it by removing a missing package reference unless the package has been deliberately retired, its consumers have been migrated, the relevant architecture decision has been updated, and the lockfile and package/evidence registries have been regenerated.

## Architecture governance preflight (KF-01)

Run the source-to-policy architecture check before Cargo:

```bash
python scripts/kf01_architecture_guard.py \
  --report target/kf01/architecture-report.json \
  --dot target/kf01/dependency-graph.dot
```

This guard reconciles workspace members, package manifests, `deps-policy.toml`, the human package-ownership register, historical P00/P02 findings and transitional dependency exceptions. It detects missing local dependency targets and cycles in the scanned shipped internal dependency graph. It does **not** duplicate the topology-class matrix: `automation/eghil-analyzer` remains its authority.

Read `docs/architecture/constitution/v2/README.md` before changing package ownership or dependency boundaries. The constitution and ADRs are draft until reviewed and ratified. Inferred package domains are not human ownership assignments; unassigned owners, unapproved package dispositions and pending exceptions are never counted as accepted architecture.

The combined phase runner is:

```bash
bash scripts/kf01-verify.sh
# Windows PowerShell:
.\scripts\kf01-verify.ps1
```

The runner executes KF-00 and KF-01 pre-Cargo checks and all Python regression tests even when one audit is blocked, preserves their reports, and only proceeds to Cargo/Rust qualification when the prerequisite gates pass.

## Cargo qualification sequence

After the repository audit reports zero blockers and the required toolchain is installed, run:

```bash
cargo metadata --locked --format-version 1
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

Database-backed and platform-specific qualification is separate. Follow the relevant `docker-compose.test.yml`, database, security, recovery and conformance runbooks; missing external services must be reported as `NOT_RUN`, never `PASS`.

## Evidence rules

1. Source code and executable tests are the evidence base. Markdown claims, CSV matrices, lockfiles, generated inventories and comments are leads, not proof of behavior.
2. Every gate must identify the source revision, toolchain, command, environment, raw result and artifact digest.
3. `NOT_RUN`, `BLOCKED`, `SKIPPED`, `FAIL` and `PASS` are distinct states.
4. A unit-test pass does not imply integration, concurrency, security, performance or production certification.
5. No-rebuild claims require observed compiler/linker process evidence and artifact identity checks.

## KF-00 and KF-01 current preflight snapshot (28 November 2026)

The current checkout contains `crates/build` with its manifest and source. The KF-00 repository-integrity audit was run against this checkout and passed with zero blockers, 79 workspace members and 100 parsed non-template Cargo manifests. It recorded environment warnings because the archive has no `.git` metadata and Cargo/rustc are unavailable. No Rust compilation or runtime tests were performed.

KF-01 architecture governance remains blocked. The current run detected 22 unreviewed dependency-policy blockers and 181 warnings, including unreviewed internal/external dependency edges, pending exceptions, unassigned package owners and unapproved canonicality decisions. See `docs/engineering/KF00-REPOSITORY-INTEGRITY.md`, `docs/engineering/KF01-ARCHITECTURE-GOVERNANCE.md` and `docs/handbook/16-testing-and-qualification.md` for the evidence boundary.

## KF10 tenant isolation candidate

KF10 is currently **NOT_ACCEPTED**. The candidate contains tenant-bound ownership/scope checks, PostgreSQL session-principal RLS, MySQL tenant schema/principal pool routing, and PostgreSQL/MySQL durable lifecycle/elevation repositories. The serving host composes durable administration façades and SecretProvider-backed MySQL drain/migrate/enroll orchestration. MySQL tenant schema fan-out uses the dedicated SHA-256-manifested `eghil-tenant-data-plane-v2` shipment; it does not invoke workspace/control-plane migrations. The shipment includes 11 relations from a static inventory of 64 migration-derived workspace relations; 53 remain outside the tenant shipment pending ownership/dependency review.

KF10.09 adds a context-minted MySQL tenant-pool handle and tenant-bound model/read-model/transaction adapters; a tenant queue facade over the shared row-partitioned job table; and verified-context cache and object-storage resolvers. Cache keys use the tenant shard namespace, and storage object keys use the tenant storage prefix. The host publishes these resolvers, but application and worker consumers have not completed migration. The platform-global MySQL model/read-model wrappers fail closed for tenant access rather than using a shared-pool fallback. The worker explicitly disables job execution until its authenticated `JobClaimBroker` bootstrap is configured.

KF10.10 replaces the graph route's deprecated raw dispatch path with host-owned Ed25519 context attestation: the Engine receives a boot-pinned verifier, and `DispatchBus` rechecks the live principal and tenant membership immediately before signing, verifies the signed envelope/replay nonce, then calls `dispatch_handler_verified`. Production requires a protected PKCS#8 key file plus a separate PostgreSQL replay URL authenticated directly as `eghil_platform` on a writable primary; the URL must use `sslmode=verify-full`. Startup verifies the role's insert/update/delete path under forced RLS. A `JoinSet`-owned supervisor runs bounded expired-nonce cleanup and restarts a failed worker with capped backoff; Dev/Test alone may use process-local replay. This closes the raw handler-dispatch gap, but the principal/membership check is not yet atomically fenced with each protected side effect; KF05 remains a required dependency.

Important integration gaps remain: the worker still fails closed because a production `WorkerAuthenticator`/`JobClaimBroker` bootstrap is not configured. Tenant-plane downloads, upload intake and graph multipart still fail closed with HTTP 501 until trusted ingress supplies `VerifiedTenantStorageHandle` and quota/cleanup semantics. Tenant model/read-model/cache/storage/queue consumers are not fully migrated; event/outbox, idempotency, search, read-replica, audit/analytics and other resource surfaces remain open. Key rotation/overlap and independent trust-root distribution are not implemented. The current checkout contains `crates/build`; however, KF-01 remains blocked by dependency-policy and ownership/canonicality findings, and native Rust qualification remains unavailable until the pinned toolchain is installed and Cargo gates are executed. No live PostgreSQL/MySQL adversarial or multi-replica replay qualification has been completed. See [`docs/engineering/KF10_INCREMENT_10_TRUSTED_EXECUTION_INGRESS.md`](docs/engineering/KF10_INCREMENT_10_TRUSTED_EXECUTION_INGRESS.md), [`docs/engineering/KF10_INCREMENT_09_QUALIFICATION.md`](docs/engineering/KF10_INCREMENT_09_QUALIFICATION.md), [`database/tenant-migrations-mysql/README.md`](database/tenant-migrations-mysql/README.md), [`docs/engineering/KF10_MYSQL_RELATION_INVENTORY.json`](docs/engineering/KF10_MYSQL_RELATION_INVENTORY.json) and [`docs/engineering/KF10_TENANT_AUTHORITY_ISOLATION_LIFECYCLE.md`](docs/engineering/KF10_TENANT_AUTHORITY_ISOLATION_LIFECYCLE.md) for exact implementation boundaries and remaining acceptance gates.

## Development posture

EGHIL is under active architecture consolidation and qualification. Avoid claims of complete Laravel parity, no-rebuild guarantees, multi-tenant certification, cryptographic supply-chain compliance, or production readiness unless the corresponding executable acceptance evidence exists for the current source revision.


## KF06 CONT-05-04-01 — Governed operator recovery ledger

The current source candidate adds an authenticated, policy-pinned, dual-control operator recovery request ledger with PostgreSQL/MySQL persistence, database-clock expiry, append-only hash-chained audit and reversible migration v11. It does not execute recovery actions. Native Rust/live database qualification and the fenced recovery executor remain open; see `docs/engineering/KF06_CONT05_04_01_GOVERNED_OPERATOR_RECOVERY.md` and `docs/engineering/KF06_CONT05_04_01_QUALIFICATION.md`.

## KF09 — Identity, authentication, sessions and delegated authority

KF09 source work, adversarial findings, remaining blockers and qualification commands are tracked in `docs/engineering/KF09_IDENTITY_AUTH_DELEGATION_CLOSURE.md`; the machine-readable source audit is `conformance/kf09/identity-audit.json`. The source now includes durable per-principal grants and a Redis-backed, peer-aware distributed rate limiter shared by admission, named routes and credential endpoints. Production authorization remains default-deny until real grants are provisioned. KF09 remains `NOT_ACCEPTED_BLOCKED` pending secure bootstrap/enrollment, delegated effect fencing, credential-reset concurrency, complete federation wiring, live Redis/PostgreSQL/MySQL qualification and native Rust qualification.


### KF12 managed-runtime shutdown continuation (2026-11-23)

The managed adapter runtime now has an atomic admission gate shared with operation leases. Drain and close stop new admissions before waiting for accepted work under the declared drain deadline; provider drain precedes close, and an interrupted `Draining` transition can be resumed through an idempotent provider drain. Two additional concurrency tests and two provider-independent shutdown fixtures are authored but remain `NOT_RUN` until native Rust execution. KF12 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.

### KF12 host supervision and managed reference adapter continuation (2026-11-23)

`AdapterHostSupervisor` now owns unique long-lived runtime registrations, ordered startup, reverse-order rollback after partial startup, and reverse-order shutdown. `ManagedInMemoryBlobStore` is the first concrete adapter routed through `AdapterOperationRuntime` for `put`, `get` and `delete`; its separate manifest explicitly declares process-local volatile durability, single-tenant-instance scope and no provider secrets. The integration is a local reference adapter, not persistent storage or a cloud-provider implementation. Current static evidence: KF12 source guard 42/42, Python regression suite 88/88, Draft 2020-12 manifests 15/15. The 23 shared fixtures and 223 failure-mode rows remain `NOT_RUN`; 20 Rust tests are authored but not compiled/executed. External provider implementations, native Rust qualification and shutdown-under-load remain outstanding. KF12 remains `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`.

## KF13 durable async execution — full 13.01–13.07 implementation candidate (2026-11-24)

KF13 source has been continued through all seven engineering packages. The implementation now includes PostgreSQL/MySQL recovery-operation commit stores with durable receipts and authenticated uncertain-commit reconciliation; ordered inbox aggregate cursors and a migrated notification producer; database-backed scheduler definitions/occurrences with unique stable job IDs, lease tokens, fencing epochs and bounded misfire policies; workflow version/checkpoint restart tests; supervised saga compensation discovery/runner integration; and restart-supervised scheduler, outbox, handoff, wake-up, workflow and compensation loops. The `crates/build` package now contains topology/planning APIs; its process-trace capability remains honestly `NOT_RUN` until a qualified OS observer is available.

This is **`IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`**, not production-ready. Python/source guards validate code structure, not Rust compilation or SQL runtime behavior. Cargo/rustc/rustfmt are unavailable; live PostgreSQL/MySQL migrations, transaction races, RLS, lease/fencing, crash/replay, two-process failover, performance/SLO and security qualification remain `NOT_RUN`. Application modules still need to register their actual schedule definitions through `jobs.schedule_registry`; production recovery authorization/provider/evidence adapters and active recovery heartbeat/cancellation also require application composition. KF10/KF11 predecessor acceptance remains unresolved. See [`docs/engineering/KF13_FULL_13_01_TO_13_07_IMPLEMENTATION.md`](docs/engineering/KF13_FULL_13_01_TO_13_07_IMPLEMENTATION.md) for the per-package implementation and acceptance boundaries.
"# OneFramework" 
