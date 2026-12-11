# `qualification/external-consumer` — RFC-DX-001 §61

An application-shaped crate that lives **outside the repository workspace** and
depends on exactly two published doors:

```toml
[workspace]                                   # mandatory — see below

[dependencies]
eghil_framework = { package = "eghil", path = "../../framework/eghil" }
eghil-testkit = { path = "../../tooling/eghil-testkit" }
```

It boots through the documented builder path and serves routes. This README
states exactly what that proves, what it does not, and the two traps the
fixture had to write around.

---

## 1. What this proves

**P1 — the facade is consumable from outside the workspace.**
The crate's `Cargo.toml` is its own workspace root and names no workspace
member. `cargo build`/`cargo test` in this directory resolves `eghil` and
`eghil-testkit` by path, compiles their closure, and links it. Nothing in
`[workspace].members` participates.

**P2 — the documented boot path is the real one.**
`src/lib.rs` uses, in the documented order:

```rust
Eghil::app(name)                 // `Eghil::app` / `Eghil::application` — same type
    .configuration("config/app.toml")
    .with_routes(|router| router.merge(app_routes()))
    .prepare().await?             // -> PreparedEghilApplication
```

`tests/boot.rs` asserts the prepared application reports the configured
identity, that `host().plan()` / `plan_hash()` are attached **before** traffic is
accepted, and that `prepare()` fails closed on a missing application root.

**P3 — the web layer is reachable through the facade alone.**
The fixture declares no `axum`, `tower`, `tokio`, `serde` or `serde_json`
dependency. Every one of those is used via `eghil_framework::axum`,
`eghil_framework::tower::ServiceExt`, `eghil_framework::tokio`,
`eghil_framework::serde_json`. If the facade stops re-exporting one of them, this
crate stops compiling — which is what makes the re-export part of the contract
and not a convenience.

**P4 — routes actually serve.**
`tests/routes.rs` drives the composed router in-process (no socket, no port) and
asserts: a `Json` handler returns its document with a JSON content type; a text
handler returns its exact body with no envelope added; a path parameter
(`/api/v1/echo/{word}`) is extracted; an unknown path is `404`; and the host's
reserved paths (`/healthz`, `/readyz`, `/_host/plan`) are served **ahead of** the
application fallback, with `/_host/plan` carrying the same hash `plan_hash()`
reports.

**P5 — the testkit door works for an external consumer.**
`tests/testkit.rs` builds a `TestApp` over the facade-composed router, asserts
through its chainable assertions, exercises the port fakes (`FakeQueue`,
`sample_job`) including the "this did not happen" half (`count(...) == 0`), and
wraps a `Host` booted through the facade with `TestApp::boot` to assert the plan
hash through `/_host/plan`.

**P6 — the crate-name mismatch is real, and the alias is the fix.**
See §3.1. The fixture is written with the spelling that compiles, and the gate
`tools/dx001/check_consumer.py` fails a manifest that uses the spelling that
does not.

---

## 2. What this does **not** prove

This section is the reason the fixture is evidence rather than advertising.

**N1 — it does not prove the *published* crates work.**
Both dependencies are `path` dependencies on this checkout. The fixture proves
*this tree* is consumable out of workspace; it does **not** prove that a
`eghil 0.1.0` from a registry is. No `version` requirement, no registry
resolution, no `cargo publish --dry-run` is exercised. RFC §61's claim about
published packages is only half-tested here.

**N2 — it does not prove the facade leaks nothing.**
`check_consumer.py` is a static text gate: it rejects `use keel_<internal>`,
`use kernel::`, `use kelson_*`, and a manifest naming anything beyond the two
doors. It cannot prove that the facade's *public items* do not expose internal
types in their signatures (e.g. a `pub fn` returning a type from an unexported
crate path). That is a different question — ADR 0031's surface registry and
`cargo xtask surface` answer it, not this fixture.

**N3 — no privileged workspace access, by construction, not by audit.**
The crate cannot reach `framework/`, `platform/` or `crates/` as *crates*
because they are not dependencies; but this fixture does not run in a sandbox
that denies filesystem reads of the repository. "Zero privileged access" here
means "no dependency edge", which is a weaker claim than "cannot read".

**N4 — the configuration schema is exercised at one point, not the whole schema.**
Only `[app] name/env/listen/debug` are set. The other ~14 sections
(`database`, `auth`, `security`, `telemetry`, `views`, …) are not loaded from
this fixture's config, so their schema, layering and defaults are unverified
here. Notably `[database]` is absent on purpose — the fixture must not need a
database to boot, and that an *absent* database is tolerated by `.prepare()` is
a property of the dev posture, not a guarantee for staging/prod.

**N5 — no networking.**
Every test is in-process (`tower::ServiceExt::oneshot`). `serve()`,
`serve_until_shutdown()`, TCP binding and graceful drain are **not** exercised.
The only `serve`-adjacent claim is that `config().app().listen` parses as the
address the binary *would* bind.

**N6 — provider teardown is unverified.**
`tests/testkit.rs` asserts `shutdown()` returns `Ok`, nothing more. Registering
an observable provider would require reaching lifecycle types in a way this
fixture deliberately does not, so "providers stop in reverse startup order"
is **unverified** from outside the workspace.

**N7 — `into_router()` semantics are only partly pinned.**
The fixture shows it composes the same router. It cannot verify the documented
caveat (this variant cannot run async provider teardown) because there is no
provider to observe.

**N8 — one platform, one toolchain, one mode.**
Windows, `rustc 1.92.0`, `edition 2021`, `--offline`. No other OS, no MSRV
below 1.92, no `--release` profile, and no incremental-vs-clean comparison.

**N9 — the binary is compiled, not run to completion.**
`src/main.rs` builds and `cargo check`/`build` link it. The suite never executes
it under a real server loop, so a `main()` that panicked after `prepare()` would
not be caught here.

---

## 3. The traps this fixture is built around

### 3.1 The crate-name mismatch (`eghil` vs `eghil_framework`)

`framework/eghil/Cargo.toml` declares:

```toml
[package] name = "eghil"
[lib]     name = "eghil_framework"
```

Cargo links the **lib** name. So this manifest/import pair does not compile:

```toml
eghil = { path = "../../framework/eghil" }   # WRONG
```
```rust
use eghil::prelude::*;                      // E0433: unresolved crate `eghil`
```

and this pair does:

```toml
eghil_framework = { package = "eghil", path = "../../framework/eghil" }   # RIGHT
```
```rust
use eghil_framework::prelude::*;
```

The alias keeps **package** resolution (`package = "eghil"`) while naming the
dependency key after the **lib**. `tools/dx001/check_consumer.py` fails a
manifest that names the key `eghil`, precisely so a fixture cannot be written
against the spelling that does not build.

This is a finding in its own right: the out-of-tree build of the 273-crate
closure succeeded, and the consumer then failed on exactly this mismatch. The
package name and the lib name disagree, and nothing in the workspace catches it
because every workspace member depends on it as `eghil-framework = { package =
"eghil", .. }` — already aliased. Only a consumer writing the *plain* package name
sees the error.

### 3.2 `.configuration(<directory>)` does not load a directory

`framework/eghil/src/builder.rs` documents the parameter as "the path to the
configuration file **or directory**", and `docs/APP-AUTHORING.md` §1 says "a
missing path falls back to the default configuration rather than failing".

The implementation calls `PlatformConfig::load(Some(path))`, and
`PlatformConfig::load` opens the path with `std::fs::read_to_string` — which
requires a **file**. A directory is therefore an error, not a fallback:

```text
ERR_INTERNAL ... failed to load config at config: [KSN_VALIDATION] config read config: ...
```

The fixture therefore boots with `config/app.toml` (the file) and keeps
`config/app.toml` as a real file. `tests/boot.rs::the_configuration_directory_does_not_load`
pins the observed behaviour: it passes today by asserting the directory is
*refused*, and it will fail loudly the day `configuration()` learns to accept a
directory — at which point this README and the constant `CONFIG_DIR` get revisited.

### 3.3 `#[eghil_framework::tokio::main]` does not compile

The `tokio` macros expand to code that names their crate **unqualified**
(`use tokio::runtime::Builder;`, `tokio::pin!(body)`), so the attribute path is
irrelevant to the expansion — it resolves whatever `tokio` is in scope. An
aliased attribute path therefore fails:

```rust
#[eghil_framework::tokio::main]     // E0433: use of unresolved module or unlinked crate `tokio`
```

The working form binds the re-export at the crate root, which keeps the fixture
at exactly two dependencies:

```rust
use eghil_framework::tokio;         // a real `use`, not an aliased attribute path
#[tokio::main]
```

`src/main.rs` documents this at the call site.

### 3.4 `PreparedEghilApplication` does not implement `Debug`

`prepare()` returns `Result<PreparedEghilApplication, AppError>`. `AppError`
implements `Debug`, so the success path is fine — but two ordinary idioms need
`PreparedEghilApplication: Debug` and therefore do not compile:

```rust
let prepared = app.prepare().await.expect_err("must refuse");   // E0277
let prepared = app.prepare().await.expect("must prepare");      // E0277 (T: Debug)
```

```text
error[E0277]: `PreparedEghilApplication` doesn't implement `Debug`
   |
97 |         .expect_err("a missing application root must refuse preparation");
   |          ^^^^^^^^^^ the trait `Debug` is not implemented for `PreparedEghilApplication`
```

`.expect_err()` needs `T: Debug` (it formats the *unexpected success* value), and
`.expect()` needs `T: Debug` too because `Result::expect` prints the whole result
in its panic message on the happy-path branch. Both are the first thing a
consumer writes when testing the documented fail-closed posture. The fixture
uses `match` instead:

```rust
let error = match app.prepare().await {
    Ok(_) => panic!("a missing application root must refuse preparation"),
    Err(error) => error,
};
```

This is a real, if small, ergonomic defect in the public surface: the documented
return type of the documented boot method cannot be used with the standard
assertion idioms. It is recorded here rather than worked around silently, and
`tests/boot.rs` carries the same note at the call site.

### 3.5 A note on the `prelude` import warning

`tests/routes.rs` originally imported `eghil_framework::prelude::*` and never used
it; the compiler said so. The import was **removed** rather than silenced,
because an unused prelude import in a fixture is worse than untidy: it suggests
the file reaches the facade and it does not. `tests/boot.rs` still uses the
prelude (for `Eghil`, `PreparedEghilApplication`), and every file in this fixture
now imports exactly what it exercises.

---

## 4. Files

| Path | What it is |
| --- | --- |
| `Cargo.toml` | Its own workspace root; exactly two dependencies; the alias and why |
| `Cargo.lock` | Committed: this is an application-shaped fixture (RFC §10.1) |
| `src/lib.rs` | The boot path, the routes, the traps documented at the source |
| `src/main.rs` | The `main()` a generated out-of-tree application would ship |
| `config/app.toml` | Real config so `.configuration(..)` resolves to a file |
| `tests/boot.rs` | P2, P6: prepares, identity, plan attached, fails closed, config trap |
| `tests/routes.rs` | P3, P4: routes serve; host reserved paths win |
| `tests/testkit.rs` | P5: harness, fakes, booted-host wrapper, shutdown |

## 5. Locking strategy (RFC §10.1)

`Cargo.lock` **is** committed and must stay committed. Rationale, and why it
differs from the library workspace:

- this crate is an **application**, so its lockfile is a deployment artifact: a
  reproducibility record of the exact 300+ crate closure the facade resolved to;
- it is **not** a workspace member, so it does not perturb the root
  `Cargo.lock` (the library workspace keeps pursuing the usual "libraries do not
  commit" posture for published members);
- the lock is a *consequence* of the fixture, not an input: regenerate it with
  `cargo update --offline` only when intentionally moving the closure, and review
  the diff like any other dependency change.

Because this crate is its own workspace root, cargo does not consult the
repository's `[workspace.dependencies]`, so the versions here are resolved
independently and pinned by this file alone.

## 6. Reproducing

Offline, and with build output kept inside `target/`:

```powershell
$env:TMP  = "$PWD\.tmp\build"
$env:TEMP = $env:TMP
cd qualification\external-consumer
cargo test --offline --target-dir ../../target/qualification-consumer
```

Use `--target-dir` (not `CARGO_TARGET_DIR`) so the artifacts stay under the
repository's gitignored `target/` and never reach the fixture directory.

Then the boundary gate, from the repository root:

```powershell
python tools/dx001/check_consumer.py     # exit 0 = the fixture is facade-only
```

## 7. Status: what was actually observed

Only what a command in this checkout printed is asserted below.

**Build** — `cargo build --offline --target-dir ../../target/qualification-consumer`:

```text
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 13m 25s
EXITCODE=0
```

A cold build of the whole closure — 331 packages locked, the facade and testkit
included — from a crate outside the workspace.

**Tests** — `cargo test --offline --manifest-path qualification/external-consumer/Cargo.toml --target-dir target/qualification-consumer`, exit 0, quoted verbatim:

```text
     Running tests\boot.rs (target/qualification-consumer\debug\deps\boot-b65af6f42c5e54ef.exe)
running 4 tests
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
     Running tests\routes.rs (target/qualification-consumer\debug\deps\routes-2577023266c66712.exe)
running 6 tests
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests\testkit.rs (target/qualification-consumer\debug\deps\testkit-00e3f1701a890613.exe)
running 4 tests
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

14 tests, 0 failed. (The two `running 0 tests` lines cargo also prints are the
`src/lib.rs` and `src/main.rs` unit-test binaries — this fixture is an
integration-test fixture, so they carry none.)

**Gate** — `python tools/dx001/check_consumer.py`, exit **0**:

```text
check_consumer: qualification\external-consumer
  sources inspected  5
  dependencies       {'eghil_framework': 'eghil', 'eghil-testkit': 'eghil-testkit'}

OK: the fixture is facade-only.
```

The gate was also mutation-tested, so that a green result means something: with
`use kernel::error::AppError as _;` appended to `src/lib.rs` and `axum = "0.8"`
added to `[dependencies]` in a scratch copy, it reported 3 violations and exited
**2**. A gate that cannot fail is not a gate.

**Lockfile** — `Cargo.lock` (79,758 bytes) is committed and *not* gitignored
(`git check-ignore` exits 1 for it). See §5.

**Unverified** — stated so it cannot be mistaken for proven: the binary was never
run under a real server (§2 N9); no registry-published package was consumed (N1);
provider teardown ordering was not observed (N6); nothing ran on a non-Windows
platform (N8); `[database]` and the other config sections were not exercised
(N4); the facade's *public items* were not audited for internal types in their
signatures (N2).

**Found by this fixture, reported rather than worked around:**

1. §3.1 — package `eghil` vs lib `eghil_framework`: the plain package name does not
   compile, and nothing in the workspace catches it because every member already
   aliases it.
2. §3.2 — `.configuration(..)` is documented as accepting a directory and does
   not; it needs a file.
3. §3.3 — `#[eghil_framework::tokio::main]` does not compile; the re-export must be
   `use`-bound first.
4. §3.4 — `PreparedEghilApplication` does not implement `Debug`, so `expect()` and
   `expect_err()` on `prepare()`'s documented return type fail with `E0277`.
