---
doc_id: KELSON-GOV-030
title: Developer Journey Audit
document_type: audit-report
domain: engineering

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - product
  - external-developer

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: dfddd20534ac30f571a14196a54778ad71324adc

related_adrs: []
related_specs: []
related_packages:
  - kelson-cli
related_requirements: []
related_tests: []
related_evidence:
  - tooling/kelson-cli/src/scaffold.rs
  - tooling/kelson-cli/src/lib.rs
related_releases: []

implementation_status: NOT_RUN
review_cycle: on-change
---

# Developer Journey Audit

The directive's Ã‚Â§20 acceptance criterion is that "an independent engineering
team can generate an application, understand the generated structure, configure
a database, and run the application locally."

This document records what actually happened when I tried.

**Everything below was executed**, not inferred. It is the first execution of
the `kelson` CLI in this repository's history.

## 1. Method

```bash
cargo build -p kelson-cli          # exit 0, 2m 35s
./kelson about                     # exit 0
./kelson new my-app               # exit 0
./kelson dev                       # exit 0
```

## 2. What worked

**The CLI builds and runs.** `kelson about` returns a well-formed JSON document
declaring the framework version, database adapters (`postgres`, `mysql`,
`in_memory`), cache driver, queue driver and multi-tenancy mode.

The CLI emits structured JSON with a versioned schema (`kelson.cli.output/v1`)
and an `ok` flag. That is a better contract than most CLIs offer.

## 3. What did not work Ã¢â‚¬â€ the central finding

### `kelson new my-app` writes two files

```
my-app/
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ application.toml          661 bytes
Ã¢â€â€Ã¢â€â‚¬Ã¢â€â‚¬ .kelson/starter.lock      218 bytes
```

There is **no `Cargo.toml`**, **no `src/`**, **no `main.rs`**, **no routes**,
**no tests**. The generated "application" cannot be compiled, run, or served.

### `kelson dev` is a dry-run stub

```
{
  "dry_run": true,
  "data": {
    "hot_reloadable": ["config", "templates", "wasm_modules"],
    "requires_rebuild_and_restart": ["native_rust_crates", "kernel_host"]
  }
}
```

It reports hot-reload categories and starts nothing. `dry_run: true` is honest Ã¢â‚¬â€
the command does not claim to serve.

### The gap, stated precisely

The 79-crate workspace contains an HTTP server, routing, an ORM, sessions, CSRF,
queues, events, scheduling, a template engine and a WASM runtime. **None of it
is reachable from the generated application.** The CLI produces a configuration
manifest describing capabilities that the developer has no scaffold to consume.

This is the difference between a framework and a library collection: the
capabilities exist, the on-ramp does not.

## 4. Why this matters more than any other defect

Every other finding in this audit is about depth: unqualified databases,
unverified durability, missing releases. This one is about the **entry point**.

An external developer's first five minutes are `kelson new`, then `kelson dev`.
Both succeed with exit 0 and produce nothing runnable. A developer following the
documented journey would conclude the framework is broken Ã¢â‚¬â€ and they would be
right, from their point of view.

## 5. What `kelson new` must produce

Minimum viable, for the directive's Phase 2 exit criterion:

```
my-app/
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ Cargo.toml                 # depends on the kelson facade
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ application.toml           # already produced Ã¢â‚¬â€ keep it
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ src/
Ã¢â€â€š   Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ main.rs                # boot the host
Ã¢â€â€š   Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ routes.rs              # one working GET /
Ã¢â€â€š   Ã¢â€â€Ã¢â€â‚¬Ã¢â€â‚¬ controllers/mod.rs
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ migrations/                # empty, ready
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ tests/
Ã¢â€â€š   Ã¢â€â€Ã¢â€â‚¬Ã¢â€â‚¬ smoke.rs               # requests `/` and asserts 200
Ã¢â€Å“Ã¢â€â‚¬Ã¢â€â‚¬ .env.example
Ã¢â€â€Ã¢â€â‚¬Ã¢â€â‚¬ README.md                  # how to run it
```

Acceptance: after `kelson new`, `cargo run` serves `GET /` returning 200, and
`cargo test` passes. That single capability would do more for adoption than any
other item in this programme.

---

## 5a. RESOLVED â€” the scaffold now exists and is verified

**Closed in the commit following `3bed817`.**

`tooling/kelson-cli/src/scaffold.rs` supplies the missing scaffold and `cmd_new`
writes it alongside the capability manifest. `kelson new orders-api` now emits
**10 files**:

| File | Purpose |
|---|---|
| `application.toml` | capability manifest (pre-existing) |
| `.kelson/starter.lock` | starter pin (pre-existing) |
| `Cargo.toml` | package, with `[workspace]` so it is its own root |
| `src/main.rs` | boots an axum server on `APP_ADDR` |
| `src/routes.rs` | `GET /` and `GET /health` |
| `src/lib.rs` | library target so tests reach the router |
| `tests/smoke.rs` | proves the router builds |
| `.env.example` | `APP_ADDR`, `DATABASE_URL`, `APP_KEY` |
| `.gitignore` | `/target`, `.env` |
| `README.md` | how to run, test and extend |

### Verified end to end

```
kelson new orders-api
cd orders-api
cargo generate-lockfile --offline   -> 51 packages locked
cargo test --offline                -> 1 passed, 0 failed
cargo run --offline                 -> GET /       -> 200
                                       {"application":"orders-api",
                                        "message":"Edit src/routes.rs...",
                                        "status":"ok"}
                                       GET /health -> 200 {"status":"healthy"}
```

Both HTTP responses were observed, not inferred. This is the first time in this
repository's history that `kelson new` has produced a working application.

### Two defects found and fixed while building it

Both were found by *running the output*, not by reading the code:

1. **`{{keel_path}}` was emitted literally** into the generated `Cargo.toml`
   because no substitution applied to that placeholder. Every generated project
   would have failed to build. A test now asserts no `{{` survives into any
   emitted file.
2. **cargo reported "current package believes it's in a workspace when it's
   not"** when generating inside the KELSON tree. The scaffold now emits an
   empty `[workspace]` table so a generated application is always its own root.

### Still missing from the scaffold

- No `migrations/` directory â€” the migration format is not settled.
- No `config/` beyond `.env.example`.
- No controller/service/model split; the directive's fuller layout is authoring
  guidance, not scaffold scope.
- **`kelson dev` still does not serve.** `cargo run` is the run command today.

### Status after the fix

| Claim | Term |
|---|---|
| `kelson new` produces a compiling application | **verified â€” `cargo test` passes** |
| The application serves 200 on `/` and `/health` | **verified â€” responses observed** |
| `kelson dev` starts a server | **`FAILED`** â€” still a dry-run stub |
| All 15 `make:*` generators verified | `NOT_RUN` |

## 6. Secondary finding Ã¢â‚¬â€ the config is real, the runtime is not

`application.toml` is a genuine, well-formed capability manifest:

- `schema = "keel.application/v1"`
- required capabilities: `http`, `validation`, `persistence`, `migrations`
- adapters: `keel.persistence.postgres`, `keel.cache.memory`, `keel.storage.local`
- `tenant_isolation = "database-rls-and-application-scope"`
- `secret_references.app_key = "env:APP_KEY"`

This is good design. It means the compiler/CLI can validate that an application
declares what it needs and that the host provides it. But it also means the
framework's contract is declared in TOML while the binding of that contract to
real crates is not generated.

Note the schema is `keel.application/v1` while the framework is named KELSON Ã¢â‚¬â€
evidence of the naming migration recorded in `14-architecture-conflicts.md`.

## 7. Honest status

| Claim | Term |
|---|---|
| CLI builds and executes | `STATIC_PASS` + executed |
| `kelson new` produces a config manifest | **executed, verified** |
| `kelson new` produces a runnable application | **`FAILED`** |
| `kelson dev` starts a server | **`FAILED`** Ã¢â‚¬â€ it is a dry-run stub |
| All 15 `make:*` generators verified | **`NOT_RUN`** |

## 8. Recommended fix and cost

Implementing a real starter is bounded work, not a research problem:

1. Embed a `minimal` template (Cargo.toml + src + tests) as `include_str!`.
2. Have `cmd_new` write it, substituting the app id.
3. Have `cmd_dev` shell out to `cargo run` (or `cargo watch`), or document that
   `dev` is a diagnostic and the run command is `cargo run`.
4. Add one integration test: generate into a temp dir, `cargo check` it.

Step 4 is the important one: it converts "the generator exists" into "the
generator's output compiles", which is the only definition of working that
matters here.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | First execution of the CLI; developer journey measured, not assumed |
