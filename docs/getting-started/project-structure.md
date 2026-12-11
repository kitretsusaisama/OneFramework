---
doc_id: EGHIL-DX-018
title: Project Structure
document_type: tutorial
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - external-developer
  - engineering

classification: public

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196fa90b1cafc3ebcefda0243a5e8a0472ec

related_adrs:
  - ADR-0031
related_specs: []
related_packages:
  - eghil
  - eghil-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - docs/APP-AUTHORING.md
  - framework/eghil/src/lib.rs
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Project Structure

Two different trees share the name "project structure" in this documentation, and
confusing them is the easiest mistake to make:

1. the **generated application** — the 10 files `eghil new` writes;
2. the **framework repository** — the 79-member workspace you are reading.

This page covers both, because you will move between them: edit your app, read
the framework to understand what a type does.

## 1. The generated application

Measured from an actual `eghil new clinic-probe --profile starter` run:

```
clinic-probe/
├── .env.example
├── .gitignore
├── .eghil/
│   └── starter.lock
├── application.toml
├── Cargo.toml
├── README.md
├── src/
│   ├── lib.rs
│   ├── main.rs
│   └── routes.rs
└── tests/
    └── smoke.rs
```

Ten files, one of them under `.eghil/`. Every path below was read after
generation.

### 1.1 What each file is for

| Path | Purpose | Who reads it |
|---|---|---|
| `Cargo.toml` | the crate manifest; an empty `[workspace]` makes this project its own workspace root | Cargo |
| `src/main.rs` | binary entry point; builds the router and calls `axum::serve` | Cargo, you |
| `src/routes.rs` | the route table — **start here** | you |
| `src/lib.rs` | a library target so `tests/` can reach the router | Cargo |
| `tests/smoke.rs` | one test asserting the router builds | `cargo test` |
| `application.toml` | the EGHIL application declaration: schema, profile, capabilities, adapters | **nothing in the generated app** (see §1.3) |
| `.eghil/starter.lock` | pins the starter identity, version, channel and digest | the generator |
| `.env.example` | `APP_ADDR`, `DATABASE_URL`, `APP_KEY` placeholders | you |
| `.gitignore` | standard Rust ignores | git |
| `README.md` | quickstart and a layout table | you |

### 1.2 The empty `[workspace]` table — why it is there

`Cargo.toml` carries:

```toml
# An empty [workspace] table makes this application its own workspace root.
# Without it, generating into a directory that sits inside another Cargo
# workspace makes cargo report "current package believes it's in a workspace
# when it's not" -- which is exactly what happened when this scaffold was first
# tested inside the EGHIL repository itself.
[workspace]
```

Leave it in place. If you generate inside another Cargo workspace and delete this
table, `cargo` will refuse to build with the error the comment names.

### 1.3 The gap: `application.toml` is declared but unread

`application.toml` is the only artifact with real EGHIL semantics:

```toml
schema = "eghil.application/v1"

[capabilities]
required = ["http", "validation", "persistence", "migrations"]

[adapters.persistence]
provider = "eghil.persistence.postgres"
```

No code in the generated crate parses this file. The generated `src/main.rs` does
not reference it; the generated `Cargo.toml` has no dependency that could. So
editing it today changes nothing at runtime.

That will change when task **T4** lands (generated app must consume the `eghil`
facade). Treat `application.toml` as the **intended** declaration, not an active
one.

### 1.4 The `config/` directory — documented, not generated

The generated `README.md` layout table mentions a `config/` directory:

> `config/` — Add `app.toml`, `database.toml` here as you grow

**That directory is not created.** Measured: the ten generated files listed above
do not include `config/`. The `README.md` describes the project you are expected
to grow into, not the one you received.

This matters because `docs/APP-AUTHORING.md` shows `.configuration("config")` in
the boot path — the facade looks for a config path that the generator does not
create. When you wire the real facade in, you will need to create it.

## 2. Where application code goes once the facade is connected

Until T4 lands, the generated app has no EGHIL dependency, so the following is
the **documented** shape from `docs/APP-AUTHORING.md`, not what the generator
emits. It is included because it is where the project is headed.

`docs/APP-AUTHORING.md:46-65` gives the facade boot path:

```rust
use eghil_framework::prelude::*;

#[tokio::main]
async fn main() -> Result<(), AppError> {
    let app = Eghil::application("clinic-mgmt")
        .configuration("config")
        .discover_modules(".");

    let prepared = app.prepare().await?;
    prepared.serve().await
}
```

> The example above is written with `eghil_framework::` rather than `eghil::`
> because `framework/eghil/Cargo.toml` declares `[package] name = "eghil"` but
> `[lib] name = "eghil_framework"`. In this repository the root you write is
> `eghil_framework::` unless you alias the package. See
> `specs/public-api/PUBLIC-API-POLICY.md` §2.

The builder methods that shape an application
(`docs/APP-AUTHORING.md:69-80`):

| Call | Effect |
|---|---|
| `Eghil::application(name)` / `Eghil::app(name)` | establishes identity; config path `config`, application root `.` |
| `.configuration(path)` | config file or directory to load |
| `.with_config(PlatformConfig)` | supply configuration programmatically |
| `.discover_modules(root)` | the **application root** discovery runs against |
| `.with_provider(P)` | register a lifecycle provider |
| `.with_routes(\|router\| …)` | attach the Axum router |
| `.prepare().await` | validate config, discover manifests, compile the graph, boot |
| `.run().await` | `prepare()` then serve until Ctrl+C |

### 2.1 The `modules/` layout

`prepare()` discovers `module.toml` manifests under the application root. The
facade's own tests show the expected shape
(`framework/eghil/src/lib.rs:229-239`): a module is a directory containing
`module.toml`:

```toml
[module]
name = "patients"
api = 1
version = "1.2.0"
maturity = "L0"
plane = "tenant"

[capabilities]
list = { profile = "READ" }
```

and discovery walks both `modules/<name>/module.toml` and
`applications/<name>/module.toml`. Two conflicting declarations of one module are
**refused**, not silently resolved
(`framework/eghil/src/lib.rs:302-321`).

Measured from the facade's tests rather than from a generated project: the
generator does not create a `modules/` directory either.

## 3. The framework repository

If you are reading the framework itself, the top level is:

| Directory | Contents |
|---|---|
| `framework/eghil/` | **the facade** — the one dependency an application takes. Re-exports only. |
| `platform/` | the port and contract crates the facade re-exports (40+ directories) |
| `crates/` | the 9 principal packages (`kernel`, `runtime`, `application`, …) |
| `adapters/` | persistence engines and adapters — **never** reachable from the facade |
| `tooling/` | `eghil-cli`, `eghil-console`, `eghil-testkit`, `eghil-templates` |
| `xtask/` | repository automation and gates |
| `database/` | migrations, RLS policies, seeds (314 `.sql` files) |
| `conformance/` | the 69-gate acceptance matrix and its evidence |
| `specs/` | architecture, contracts, release schemas — and `specs/public-api/` for the governance set |
| `docs/` | documentation, including `docs/getting-started/` (this directory) |
| `tools/` | Python gate tooling (`tools/docs/`, `tools/dx001/`) |

Measured workspace size: **79 members** (`cargo metadata --no-deps`, exit `0`),
of which **67 are publishable** and **12 are gated** with `publish = false`
(`eghil-arch-validation`, `eghil-audit`, `eghil-contract`, `eghil-host-demo`,
`eghil-module-marker`, `eghil-repo-appointments`, `eghil-repo-consents`,
`eghil-repo-oauth2`, `eghil-repo-orders`, `eghil-sdk`, `eghil-wasm`, `xtask`).

### 3.1 The facade's re-export set

`framework/eghil/src/lib.rs` is 42 `pub use` statements: 35 `eghil_*` modules (all
tiered in the registry as `experimental`), 4 feature-gated AI crates behind
`experimental-ai`, and 7 third-party pass-throughs (`axum`, `serde`,
`serde_json`, `time`, `tokio`, `tower`, `uuid`) that carry no tier.

The full module-to-tier table is in
`specs/public-api/API-STABILITY-MATRIX.md` §3.1.

## 4. What was not verified

| Claim | Status |
|---|---|
| "`config/` is part of a generated project" | **No** — documented in the generated README, not created |
| "`modules/` is part of a generated project" | **No** — the layout comes from the facade's tests, not the generator |
| "`application.toml` affects runtime behaviour" | **No** — nothing reads it today |
| "The facade boot path runs in a generated app" | **No** — the generated crate cannot name the facade |

## Next

Continue to `run-first-endpoint.md`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Generated tree and workspace counts measured; documented layout cross-checked against `docs/APP-AUTHORING.md` and the facade's tests |
