---
doc_id: KELSON-DX-017
title: Create Your First Application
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
  - keel
  - kelson-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - tooling/kelson-cli/src/scaffold.rs
  - tooling/kelson-cli/src/starter.rs
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Create Your First Application

Run `kelson new`, see exactly what it writes, and understand **what the generated
project is not**.

Every command on this page was executed. The generated files are quoted verbatim.

## 1. The command

```powershell
kelson new clinic-probe --profile starter
```

Measured output, exactly:

```json
{
  "schema": "kelson.cli.output/v1",
  "command": "new",
  "dry_run": false,
  "ok": true,
  "data": {
    "app_id": "clinic-probe",
    "profile": "starter",
    "starter": "minimal@stable",
    "files_planned": [
      "application.toml", ".kelson/starter.lock", "Cargo.toml",
      "src/main.rs", "src/routes.rs", "tests/smoke.rs", "src/lib.rs",
      ".env.example", ".gitignore", "README.md"
    ],
    "files_written": [
      "application.toml", ".kelson/starter.lock", "Cargo.toml",
      "src/main.rs", "src/routes.rs", "tests/smoke.rs", "src/lib.rs",
      ".env.example", ".gitignore", "README.md"
    ]
  }
}
EXIT=0
```

(The `files_planned` and `files_written` arrays are shown one-per-line in the real
output; they are wrapped here for width. The values are unchanged.)

**10 files, 0 failures, exit `0`.**

## 2. The honest part: what you actually got

The generated `Cargo.toml` is:

```toml
[package]
name = "clinic_probe"
version = "0.1.0"
edition = "2021"
rust-version = "1.92"

# An empty [workspace] table makes this application its own workspace root.
# Without it, generating into a directory that sits inside another Cargo
# workspace makes cargo report "current package believes it's in a workspace
# when it's not" -- which is exactly what happened when this scaffold was first
# tested inside the KELSON repository itself.
[workspace]

[dependencies]
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net"] }
axum = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

**There is no KELSON dependency in it.** Not `keel`, not `keel_framework`, not
`kelson`. The generated project is a plain two-route axum application.

This is a real gap in the generator, not a documentation problem:

| Expectation | Reality |
|---|---|
| The app depends on the framework facade | **It does not.** `[dependencies]` is `tokio`, `axum`, `serde`, `serde_json` only. |
| `use keel_framework::prelude::*;` works | **It would not compile** — the crate is not a dependency. |
| The app boots through `Kelson::app(...)` | **It boots `axum::serve` directly**; `src/main.rs` builds `routes::router()` and serves it. |
| `application.toml` declares capabilities that are used | It declares them; **nothing reads them** at runtime in the generated app. |

**Status of the fix:** this is being corrected under task **T4** (generator must
consume the `keel` facade). Until that lands, treat the generated project as a
starting skeleton, not as a KELSON application.

The fact that `--profile starter` echoes `"starter": "minimal@stable"` is also
worth noting: the flag is parsed, but `tooling/kelson-cli/src/scaffold.rs` writes
the same ten files regardless of profile.

## 3. What the ten files contain

### 3.1 `src/main.rs`

```rust
//! clinic-probe — a KELSON application.
//!
//! Boots an HTTP server and serves a single route, so that the generated
//! project is runnable the moment it is created. Replace `routes()` with your
//! own.

mod routes;

use std::net::SocketAddr;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = routes::router();

    let addr: SocketAddr = std::env::var("APP_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8080".to_string())
        .parse()?;

    println!("clinic-probe listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
```

The doc comment says "a KELSON application". It is an axum application. That
mismatch is the gap above, stated by the generator's own output.

### 3.2 `src/routes.rs`

```rust
//! Route table for clinic-probe.

use axum::{routing::get, Json, Router};
use serde_json::{json, Value};

pub fn router() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
}

async fn index() -> Json<Value> {
    Json(json!({
        "application": "clinic-probe",
        "status": "ok",
        "message": "Edit src/routes.rs to add your own routes."
    }))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "healthy" }))
}
```

### 3.3 `application.toml` — the part that *is* KELSON-shaped

```toml
schema = "keel.application/v1"

[application]
id = "clinic-probe"
name = "clinic-probe"
profile = "starter"

[capabilities]
required = ["http", "validation", "persistence", "migrations"]

[domain_packs]
enabled = []

[adapters.persistence]
provider = "keel.persistence.postgres"

[adapters.cache]
provider = "keel.cache.memory"

[adapters.storage]
provider = "keel.storage.local"

[security]
tenant_isolation = "database-rls-and-application-scope"

[runtime]
staleness_deadline_secs = 300

[secret_references]
app_key = "env:APP_KEY"

[deployment]
topology = "modular-monolith"
availability_class = "standard"

[extensions]
hooks = []
custom_fields = []
```

This file is the most KELSON-aware artifact the generator produces. Note what it
asks for versus what you can run here:

- `[capabilities].required` includes `persistence` and `migrations`.
- `[adapters.persistence].provider = "keel.persistence.postgres"`.
- `[secret_references].app_key = "env:APP_KEY"`.

Nothing in the generated crate reads this file, and there is no PostgreSQL on
this host (see `prerequisites.md` §4).

### 3.4 `.kelson/starter.lock`

```json
{
  "schema": "keel.starter-lock/1",
  "starter": "minimal",
  "version": "0.1.0",
  "channel": "stable",
  "digest": "f91b8c54b8e72883e031d4b9987ded545eff0bb0777be36bf8822960cb5695e3",
  "generator_version": "0.1.0"
}
```

The lock records starter identity, version, channel and a digest — the shape
RFC §10 requires. Whether the digest corresponds to a real template archive is
**unverified**: there is no published starter to compare it against.

### 3.5 The rest

| File | Content |
|---|---|
| `src/lib.rs` | 3 lines: a doc comment and `pub mod routes;` |
| `tests/smoke.rs` | one test, `the_router_builds`, which builds the router |
| `.env.example` | `APP_ADDR`, `DATABASE_URL`, `APP_KEY` placeholders |
| `.gitignore` | standard Rust ignores |
| `README.md` | a `cargo run` / `cargo test` quickstart and a layout table |

## 4. Verify it: build and test

The generated project is its own workspace root (the empty `[workspace]` table),
so it builds independently:

```powershell
cd clinic-probe
$env:TMP = "$PWD\.tmp\build"; $env:TEMP = $env:TMP
cargo build --offline
```

Measured:

```
   Compiling axum v0.8.9
   Compiling clinic_probe v0.1.0
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 22s
BUILD_EXIT=0
```

```powershell
cargo test --offline
```

Measured:

```
running 0 tests
test result: ok. 0 passed; 0 failed; ...

running 1 test
test the_router_builds ... ok
test result: ok. 1 passed; 0 failed; ...

running 0 tests
test result: ok. 0 passed; 0 failed; ...

TEST_EXIT=0
```

It compiles and its one test passes. That is genuinely useful — the skeleton is
sound — but it proves the axum skeleton, not a KELSON application.

## 5. CLI behaviours you will notice

These are measured and are being addressed under **T2** (CLI hardening):

| Behaviour | Measured result |
|---|---|
| `kelson bogus` | prints the usage line and exits **`0`** — a usage error is not an error |
| `kelson --help` | no help text; `--help` is swallowed by the dispatcher |
| `kelson new --help` | still performs a full `new`, emitting JSON — it does not print help |
| `kelson new` with no name | not validated the way you would expect; see `scaffold.rs` for the current rules |
| `kelson make:module` (no arguments) | wrote files into the **current working directory** (`orders/`, `migrations/*.sql`) using a default name |

The last row is a real hazard and it was hit while writing this page: running
`kelson make:module` from a directory that is not your application root writes
into that directory. The files were removed afterwards. Until T2 lands, run
`make:*` only from inside the project you intend to modify.

## 6. What was not verified

| Claim | Status |
|---|---|
| "The generated app is a KELSON application" | **No** — it has no KELSON dependency |
| "`--profile starter` selects a template" | **No** — the profile is echoed, the output is identical |
| "The starter digest is meaningful" | **unverified** — no published starter exists to check it against |
| "The generated app connects to PostgreSQL" | **No** — and no PostgreSQL is available here |

## Next

Continue to `project-structure.md`, then `run-first-endpoint.md`.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | `kelson new`, `cargo build` and `cargo test` executed; generated files quoted verbatim |
