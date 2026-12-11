---
doc_id: KELSON-DX-019
title: Run Your First Endpoint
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
  - docs/APP-AUTHORING.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Run Your First Endpoint

Start the generated application, call its routes, and see the responses.

Every command below was executed against the application generated in
`create-first-app.md`, and the real responses are quoted.

## 1. Start the server

The generated `src/main.rs` reads `APP_ADDR` and defaults to `127.0.0.1:8080`:

```powershell
cd clinic-probe
$env:APP_ADDR = "127.0.0.1:18081"
cargo run --offline
```

Measured stdout:

```
clinic-probe listening on http://127.0.0.1:18081
```

The server blocks and serves until interrupted. Note the `APP_ADDR` override in
this walkthrough: port `8080` may already be in use on your machine, and picking a
high port makes the output unambiguous.

## 2. Call the endpoints

The generated route table has exactly two routes
(`src/routes.rs`): `GET /` and `GET /health`.

### 2.1 `GET /`

```powershell
PS> Invoke-WebRequest http://127.0.0.1:18081/ -UseBasicParsing
```

Measured:

```
STATUS=200
{"application":"clinic-probe","message":"Edit src/routes.rs to add your own routes.","status":"ok"}
```

### 2.2 `GET /health`

```powershell
PS> Invoke-WebRequest http://127.0.0.1:18081/health -UseBasicParsing
```

Measured:

```
STATUS=200 BODY={"status":"healthy"}
```

### 2.3 An unknown path

```powershell
PS> Invoke-WebRequest http://127.0.0.1:18081/nope -UseBasicParsing
```

Measured:

```
STATUS=404
```

Axum's default 404 — there is no KELSON error envelope on this route, because the
generated app does not use the framework's HTTP layer.

## 3. Add your own route

Edit `src/routes.rs`. The pattern the generator established:

```rust
use axum::{routing::get, Json, Router};
use serde_json::{json, Value};

pub fn router() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/api/v1/patients", get(list_patients))   // add this
}

async fn list_patients() -> Json<Value> {
    Json(json!({ "patients": [] }))
}
```

Rebuild and the route is served. This is plain Axum; nothing KELSON-specific
happens yet.

## 4. What this does *not* demonstrate

This is the section the page exists for. A first endpoint that returns `200` is
easy to over-read.

| Not demonstrated | Why |
|---|---|
| The KELSON facade boot path | the generated crate has **no KELSON dependency** (`Cargo.toml` lists only `tokio`, `axum`, `serde`, `serde_json`) |
| `application.toml` capabilities being enforced | nothing reads `application.toml` at runtime |
| Persistence through `keel.persistence.postgres` | no PostgreSQL is installed here, and the app never connects to one |
| The framework's reserved host routes | `ApplicationHost::router_with` composes them; the generated app uses `axum::serve` directly |
| Error envelopes / security headers | the generated app has no `CsrfGuard`, `SecurityHeaders` or `AppError` mapping |
| Graceful shutdown / provider teardown | the generated `main` has no lifecycle host to shut down |

When task **T4** lands and the generated app depends on the facade, the
equivalent page will boot through `Kelson::app(...).prepare().serve()` and most of
this table becomes reachable. Today it is not.

## 5. A related trap: `kelson serve` is not a server

If you reach for the CLI instead of the generated app:

```powershell
PS> kelson serve
{
  "schema": "kelson.cli.output/v1",
  "command": "serve",
  "dry_run": false,
  "ok": true,
  "data": { "host": "127.0.0.1", "port": 8000, "status": "running", "url": "http://127.0.0.1:8000" }
}
```

Measured: the process **exits immediately** and **binds no socket**. A TCP connect
to `127.0.0.1:8000` fails; the JSON says `"status": "running"` and it is not.

`kelson serve` is one of the 28 commands that emit a hardcoded response regardless
of input. Do not use it as a dev server; run the generated application with
`cargo run`.

This is being addressed under **T2** (honest stubs: emit
`"implementation_status": "NOT_IMPLEMENTED"` and exit `3`).

## 6. Shut down

`Ctrl+C` in the terminal running `cargo run`. The generated app has no signal
handling, so the process terminates without draining in-flight requests — another
consequence of not using the lifecycle host.

## 7. What was not verified

| Claim | Status |
|---|---|
| "The app serves through the KELSON HTTP edge" | **No** — it serves through plain `axum::serve` |
| "`kelson serve` starts a dev server" | **No** — measured: exits immediately, binds nothing |
| "`GET /health` reflects framework health" | **No** — it returns a literal `{"status":"healthy"}` |
| "The server drains on shutdown" | **No** — no signal handling in the generated `main` |

Port note: all measurements used `127.0.0.1:18081` via `APP_ADDR`. A
`Get-NetTCPConnection` query for the port returned an empty result while a plain
TCP connect to the same port succeeded; the connect test and the HTTP responses
are the reliable evidence here, not the listener enumeration.

## Next

You have a running skeleton. To make it a KELSON application, you need:

- `docs/APP-AUTHORING.md` — the facade's real authoring surface;
- `specs/public-api/PUBLIC-API-POLICY.md` — what is public and what may change;
- `specs/public-api/COMPATIBILITY-MATRIX.md` — the current, mostly `DESIGN_ONLY`,
  compatibility status.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Server started on `127.0.0.1:18081`; `GET /`, `GET /health` and a 404 measured; `kelson serve` no-socket behaviour measured |
