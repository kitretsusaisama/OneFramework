# 4. Getting started and environment setup

## 4.1 Toolchain

The workspace pins Rust **1.92.0** in `rust-toolchain.toml` and declares Rust 1.92 as the MSRV. Install the pinned toolchain with the components and target declared in that file (currently `rustfmt`, `clippy` and `wasm32-wasip1`). Python 3.11+ is used by repository audit scripts; Python 3.13 was available during the documented preflight. Docker or Podman is useful for local database/storage services.

Do not silently use a newer compiler as the only qualification lane. A newer stable toolchain can be an additional compatibility lane, not an undocumented MSRV change.

## 4.2 Verify the repository before invoking Cargo

From the workspace root:

```bash
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
python scripts/kf01_architecture_guard.py \
  --report target/kf01/architecture-report.json \
  --dot target/kf01/dependency-graph.dot
```

KF-00 checks workspace completeness, local path dependencies, manifest and lockfile correspondence, package README paths, template exclusions and toolchain/MSRV alignment. KF-01 checks dependency policy, package classification, ownership/canonicality decisions and architecture exceptions.

Current documented snapshot: KF-00 passed with zero blockers and three environment warnings; KF-01 was blocked by 22 unreviewed dependency edges/policy blockers and 181 warnings. Resolve those architecture-policy decisions before treating the architecture gate as accepted.

Run Python tests:

```bash
python -m unittest discover -s scripts/tests -v
python -m pytest -q scripts/tests
```

The two test runners collect different test styles; use the command required by each workflow rather than assuming `unittest discover` collects top-level pytest functions.

## 4.3 Start local infrastructure

The repository `docker-compose.yml` provides local services:

- PostgreSQL 16 on `localhost:5432`;
- MySQL 8.4 on `localhost:3306`;
- MinIO object storage on `localhost:9000` and its console on `localhost:9001`.

Start them with:

```bash
docker compose up -d
```

The checked-in development usernames/passwords and buckets are explicitly development-only. Do not reuse them in staging or production. The test compose configuration may differ; use `docker-compose.test.yml` for integration test topology.

## 4.4 Development configuration

`config/dev.toml` is a starting point. It demonstrates:

- `[app]` identity, environment and listen address;
- `[database]` connection and migration behavior;
- `[auth]` development-only secret and password policy;
- `[identity]` Argon2id work factors;
- `[otp]` provider and attempt limits;
- `[storage]` local MinIO endpoint and bucket;
- `[views]` template roots and compiled-AST cache;
- `[http]` problem response and cookie options;
- `[security.headers]` and `[security.csrf]` settings;
- `[limits]` operation limits;
- `[telemetry]` logging/telemetry exporters.

Read [Configuration reference](19-configuration-reference.md) before changing settings. Secret-bearing production settings must be supplied through a secret-management channel and asserted at boot; they must not receive development defaults.

## 4.5 A minimal facade bootstrap

The `eghil` facade exposes the `Eghil` and `Eghil` builders. The following is the shape shown by the checked-in builder tests:

```rust
use eghil::prelude::*;
use axum::routing::get;

#[tokio::main]
async fn main() -> Result<(), AppError> {
    let app = Eghil::app("hello-eghil")
        .configuration("config")
        .with_routes(|router| {
            router.route("/hello", get(|| async { "hello" }))
        });

    app.run().await
}
```

> **Correction — the documented crate spelling in this snippet does not
> compile.** `framework/eghil` declares `[package] name = "eghil"` but `[lib]
> name = "eghil_framework"`, and Cargo links the *lib* name. An out-of-tree crate
> that writes `use eghil::prelude::*;` gets
> `error[E0433]: failed to resolve: use of unresolved module or unlinked crate
> 'eghil'` (measured in the DX-0 baseline; see
> `docs/engineering/dx-001/02-public-api-inventory.md`). The shape of the
> builder chain below is correct; only the crate name in the `use` line is
> wrong. The spelling that compiles today is:
>
> ```toml
> eghil_framework = { package = "eghil", path = "…/framework/eghil" }
> ```
> ```rust
> use eghil_framework::prelude::*;
> ```
>
> `docs/APP-AUTHORING.md` §0 carries the same three-spelling table. This note
> is a verdict correction; the builder snippet itself has not been re-executed
> here.

This is a **facade/builder example**, not by itself a production qualification. The P0 composition fix wires `discover_modules(application_root)` into `prepare()`: it discovers manifests through `eghil_registry::discover_manifests`, compiles the `PlatformGraph`, derives the canonical plan and refuses malformed or conflicting declarations. The path is the application root (containing `modules/`, `applications/`, `packages.toml` and/or `routes/`), not the `modules/` subdirectory. The old `with_http()` and `with_observability()` methods are deprecated compatibility no-ops: HTTP is already enabled by the host, and telemetry providers must be registered explicitly with `with_provider()`.

## 4.6 Use the reference examples

| Example | Best for | Limitation to remember |
|---|---|---|
| `examples/eghil-example-minimal` | Golden-path boot and execution concepts | Example scope only |
| `examples/eghil-example-reference` | Manifest → graph → policy-gated command/query → in-memory execution, mutation/outbox intent and search | Uses in-memory storage and policy fixtures; it does not prove durable PostgreSQL delivery |
| `examples/eghil-host-demo` | API host, auth routes, runtime status, uploads, views, realtime, secure WASM and observability wiring | Demonstration host; verify each route/provider before adopting for production |
| `examples/eghil-host-worker` | Worker claim/handler/outbox structure | Production worker trust bootstrap has documented gaps |
| `examples/app-appointments`, `app-orders`, `app-oauth2`, `app-counter`, `app-echo` | Domain/module examples | Check current artifact build and module sidecar before assuming binaries are current |
| `your-app/` | Example consumer workspace and tenant-aware app structure | The patient module is compile-time composed today; dynamic module loader is stated as a target, not current behavior |

## 4.7 Cargo qualification sequence

Only after preflight prerequisites are resolved:

```bash
cargo metadata --locked --format-version 1
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

Then execute relevant DB-backed suites, WASM target builds, TPM/SoftHSM qualification, fuzzing and deployment tests. A missing service or hardware device is `NOT_RUN`, not `PASS`.

## 4.8 First contribution workflow

1. Identify the public contract and owning package.
2. Read the corresponding ADR/spec and package manifest.
3. Add or update tests at the layer where the guarantee belongs.
4. Keep new features behind explicit Cargo feature flags when appropriate.
5. Update `deps-policy.toml`, package/ownership registers and migration manifests when the architecture changes.
6. Run KF-00/KF-01, affected package tests and full CI gates available to you.
7. Update handbook and subsystem docs with actual integration status, failure behavior and operator instructions.
8. Preserve raw evidence: toolchain, command, environment, test result, report and artifact digest.
