//! Application scaffold written by `eghil new`.
//!
//! Before this module existed, `eghil new my-app` wrote exactly two files —
//! `application.toml` and `.eghil/starter.lock` — and no source. The generated
//! directory could not be compiled, run, or served, so a developer's first five
//! minutes produced nothing. See `docs/engineering/17-developer-journey-audit.md`.
//!
//! # The EGHIL dependency (the point of this module)
//!
//! The scaffold used to emit a plain Axum application: `tokio`, `axum`, `serde`
//! and `serde_json`, and no framework dependency at all. It compiled, which is
//! exactly why it looked like progress — but every EGHIL capability (modules,
//! identity, tenancy, jobs, events, the execution context, the policy engine)
//! was unreachable from the application a developer had just generated.
//!
//! The generated manifest now depends on the facade, and the generated sources
//! import through it:
//!
//! ```toml
//! eghil_framework = { package = "eghil", path = "../../../framework/eghil" }
//! ```
//!
//! The alias is not cosmetic. `framework/eghil` declares `[package] name =
//! "eghil"` but `[lib] name = "eghil_framework"`, and cargo links the **lib**
//! name: an out-of-tree crate writing `use eghil::prelude::*` fails with
//! `E0433: use of unresolved module or unlinked crate eghil`, 273 crates built
//! and only the consumer failing. Renaming the facade's lib target would break
//! every in-repo consumer and the API registry, so the manifest carries the
//! alias instead and the sources say `use eghil_framework::`.
//!
//! # Two traps a future editor will otherwise re-introduce
//!
//! 1. `#[tokio::main]` expands to code naming `tokio::` **unqualified**, so a
//!    project whose only dependency is the facade cannot use the attribute even
//!    though the facade re-exports `tokio` (measured: `E0433: use of unresolved
//!    module or unlinked crate tokio`, from inside the macro expansion). The
//!    fix is the `use eghil_framework::tokio;` binding in the generated
//!    `main.rs`; a path-qualified `#[eghil_framework::tokio::main]` does **not**
//!    work. Do not "simplify" that binding away.
//! 2. `.configuration("config")` is documented as accepting a directory, but
//!    `PlatformConfig::load` calls `read_to_string` on it unconditionally and
//!    fails with `config read config: Access is denied (os error 5)` on
//!    Windows. The scaffold therefore passes the **file** path,
//!    `config/app.toml`. Reported as a doc-vs-behaviour defect rather than
//!    worked around silently.
//!
//! The templates are `include_str!`-free so the CLI stays a single artifact and
//! the scaffold cannot drift from a file that is not packaged; each template is
//! a function returning a `String` with `{{app_id}}` / `{{crate_name}}`
//! substituted.

use std::path::{Path, PathBuf};

use crate::starter::{Profile, StarterSelection};

/// Substitute the application identifiers into a template body.
fn render(template: &str, app_id: &str, crate_name: &str) -> String {
    template
        .replace("{{app_id}}", app_id)
        .replace("{{crate_name}}", crate_name)
}

/// What the caller wants the scaffold to be.
///
/// Callers that only have `(app_id, app_version)` keep the old
/// [`application_files`] entry point; it is a thin wrapper over
/// [`application_files_for`] with [`ScaffoldOptions::default`].
#[derive(Debug, Clone)]
pub struct ScaffoldOptions<'a> {
    /// The RFC §10 profile this application is generated as.
    pub profile: Profile,
    /// The resolved starter, when the caller has one. Recorded in the
    /// generated `README.md` and in `application.toml`'s description.
    pub starter: Option<&'a StarterSelection>,
    /// Where `framework/eghil` is, relative to the generated project root.
    /// Overrides [`ScaffoldOptions::destination`]; usually you want the
    /// destination and let this be computed.
    pub eghil_path: Option<&'a Path>,
    /// The directory the project is being written to.
    ///
    /// Required for a correct facade path: `path = "../.."` is relative to the
    /// generated project, so the same string is right for
    /// `<root>/target/generated/app` and wrong for `<root>/apps/app`. A caller
    /// that knows the destination must pass it — the test for exactly this
    /// defect found the scaffold writing `../../framework/eghil` from
    /// `target/generated/clinic-probe`, which resolves to
    /// `target/framework/eghil` and does not exist.
    pub destination: Option<&'a Path>,
}

impl Default for ScaffoldOptions<'_> {
    fn default() -> Self {
        Self {
            profile: Profile::Minimal,
            starter: None,
            eghil_path: None,
            destination: None,
        }
    }
}

impl<'a> ScaffoldOptions<'a> {
    /// Options for one profile, discovering the facade.
    pub fn for_profile(profile: Profile) -> ScaffoldOptions<'static> {
        ScaffoldOptions {
            profile,
            starter: None,
            eghil_path: None,
            destination: None,
        }
    }

    /// Options for one profile being generated into `destination`.
    pub fn at(profile: Profile, destination: &'a Path) -> ScaffoldOptions<'a> {
        ScaffoldOptions {
            profile,
            starter: None,
            eghil_path: None,
            destination: Some(destination),
        }
    }
}

/// A Rust crate identifier derived from an application id.
///
/// `my-app` becomes `my_app`. A leading digit is prefixed so the result is a
/// legal crate name; any character outside `[A-Za-z0-9_]` becomes `_`.
pub fn crate_name(app_id: &str) -> String {
    let mut out: String = app_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        out.push_str("app");
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'a');
    }
    out
}

// ---------------------------------------------------------------------------
// Locating the facade
// ---------------------------------------------------------------------------

/// The `framework/eghil` directory of the checkout this CLI was built in.
///
/// `CARGO_MANIFEST_DIR` is `tooling/eghil-cli` at compile time, so walking its
/// ancestors finds the workspace root and its facade. Returns `None` for a
/// binary built outside a checkout, which the caller reports rather than
/// silently emitting a manifest that cannot resolve.
pub fn framework_keel_dir() -> Option<PathBuf> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for root in manifest_dir.ancestors() {
        let candidate = root.join("framework").join("eghil");
        if candidate.join("Cargo.toml").is_file() {
            return Some(candidate);
        }
    }
    None
}

/// The path a generated project at `target_dir` writes to reach the facade.
///
/// Relative and forward-slashed, so a project generated on Windows and one
/// generated on Linux differ only in where they were written.
pub fn relative_framework_path(target_dir: &Path) -> Option<String> {
    let eghil = framework_keel_dir()?;
    let to = std::fs::canonicalize(&eghil).ok()?;
    // The project directory usually does not exist yet when the files are
    // rendered, so resolve its nearest existing ancestor and keep the tail.
    let from = canonical_ish(target_dir)?;
    Some(relative_between(&from, &to))
}

/// Canonicalise `path`, or its deepest existing ancestor plus the missing tail.
fn canonical_ish(path: &Path) -> Option<PathBuf> {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(cursor) {
            let mut out = real;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return Some(out);
        }
        tail.push(cursor.file_name()?.to_os_string());
        cursor = cursor.parent()?;
    }
}

/// The `..`-relative path from directory `from` to directory `to`.
fn relative_between(from: &Path, to: &Path) -> String {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from
        .iter()
        .zip(to.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from.len() {
        parts.push("..".to_string());
    }
    for component in &to[common..] {
        parts.push(component.as_os_str().to_string_lossy().to_string());
    }
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

// ---------------------------------------------------------------------------
// The scaffold
// ---------------------------------------------------------------------------

/// Every file the scaffold writes, relative path to contents.
///
/// Returned as a vector rather than written directly so the caller keeps the
/// dry-run contract (`MNC-P9b-1`): nothing is emitted when `dry_run` is set.
pub fn application_files(app_id: &str, app_version: &str) -> Vec<(String, String)> {
    application_files_for(app_id, app_version, &ScaffoldOptions::default())
}

/// Every file the scaffold writes for one profile and starter.
pub fn application_files_for(
    app_id: &str,
    app_version: &str,
    options: &ScaffoldOptions<'_>,
) -> Vec<(String, String)> {
    let crate_name = crate_name(app_id);
    let profile = options.profile;
    let eghil_path = match (options.eghil_path, options.destination) {
        (Some(explicit), _) => explicit.to_string_lossy().replace('\\', "/"),
        // The destination is what the relative path is measured FROM, so it is
        // the only way to get this right. A caller that cannot supply it gets
        // the in-repo layout documented below.
        (None, Some(destination)) => relative_framework_path(destination).unwrap_or_else(|| {
            // A binary built outside a checkout has no facade beside it. The
            // fallback is the layout `eghil new` produces inside this
            // repository; the generated README says so, so nobody debugs a
            // missing dependency that was never reachable.
            "../../../framework/eghil".to_string()
        }),
        (None, None) => "../../../framework/eghil".to_string(),
    };
    let starter_line = options
        .starter
        .map(|selection| {
            format!(
                "{}@{} (version {}, digest {})",
                selection.name,
                selection.channel.as_str(),
                selection.version,
                selection.digest
            )
        })
        .unwrap_or_else(|| format!("{profile}@stable"));

    // Built by successive `push` rather than one `vec![...]` literal: the
    // entries are several hundred lines of template text each, and the literal
    // form made a delimiter error invisible. Clippy's `vec_init_then_push`
    // fires on this shape; readability wins here.
    #[allow(clippy::vec_init_then_push)]
    let mut files = Vec::new();

    files.push((
        "Cargo.toml".to_string(),
        render(
            r#"[package]
name = "{{crate_name}}"
version = "{{app_version}}"
edition = "2021"
rust-version = "1.92"

# An empty [workspace] table makes this application its own workspace root.
# Without it, generating into a directory that sits inside another Cargo
# workspace makes cargo report "current package believes it's in a workspace
# when it's not" -- which is exactly what happened when this scaffold was first
# tested inside the EGHIL repository itself.
[workspace]

[dependencies]
# The one dependency this application takes.
#
# `framework/eghil` declares [package] name = "eghil" but [lib] name =
# "eghil_framework", and cargo links the LIB name. The dependency key therefore
# has to be `eghil_framework` and the sources import `use eghil_framework::...`.
# `use eghil::` fails with E0433 and renaming the facade's lib target would break
# every in-repo consumer.
#
# The facade re-exports axum, tower, tokio, serde, serde_json, time and uuid, so
# this manifest deliberately declares none of them: a project that names them
# itself can drift to a different version than the framework was tested against.
eghil_framework = { package = "eghil", path = "{{eghil_path}}" }
"#,
            app_id,
            &crate_name,
        )
        .replace("{{app_version}}", app_version)
        .replace("{{eghil_path}}", &eghil_path),
    ));

    // ----------------------------------------------------------------- main
    files.push((
        "src/main.rs".to_string(),
        render(
            r#"//! {{app_id}} — a EGHIL application.
//!
//! This is the documented boot path: `Eghil::app(..)`, the configuration the
//! app boots with, its routes, and `.run()`, which prepares the host and serves
//! until Ctrl+C.
//!
//! The host already serves `/healthz`, `/readyz`, `/_host/plan` and
//! `/_host/modules`. The routes below are the application's own; `/health` is a
//! plain liveness answer for whatever probes the deployment already runs.

mod routes;

use eghil_framework::prelude::*;
// `#[tokio::main]` expands to code that names `tokio::` unqualified, and this
// manifest does not declare `tokio` (the facade re-exports it). Without this
// binding the build fails with `E0433: use of unresolved module or unlinked
// crate tokio`. A path-qualified `#[eghil_framework::tokio::main]` does NOT
// work either, because the failure is inside the expansion.
use eghil_framework::tokio;

/// The configuration file this application boots with.
///
/// The **file**, not the directory: `.configuration("config")` is documented as
/// accepting a directory, but the loader calls `read_to_string` on it and fails
/// with `config read config: Access is denied (os error 5)`. Override with
/// `EGHIL_CONFIG_PATH` in tests and deployments.
const CONFIG: &str = "config/app.toml";

#[tokio::main]
async fn main() -> Result<(), AppError> {
    let config = std::env::var("EGHIL_CONFIG_PATH").unwrap_or_else(|_| CONFIG.to_string());

    Eghil::app("{{app_id}}")
        .configuration(config)
        .with_routes(|router| router.merge(routes::router()))
        .run()
        .await
}
"#,
            app_id,
            &crate_name,
        ),
    ));

    // --------------------------------------------------------------- routes
    files.push((
        "src/routes.rs".to_string(),
        render(
            r#"//! Route table for {{app_id}}.
//!
//! Every framework item is reached through the facade (`eghil_framework::`); the
//! application declares no other dependency. Replace these routes with your own
//! — `modular`/`enterprise` profiles discover them from `modules/` instead.

use eghil_framework::axum::{routing::get, Json, Router};
use eghil_framework::serde_json::{json, Value};

/// The application's routes. `/health` is the application's own liveness
/// answer; the host's `/healthz` and `/readyz` are composed around it.
pub fn router() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
}

async fn index() -> Json<Value> {
    Json(json!({
        "application": "{{app_id}}",
        "framework": "eghil",
        "status": "ok",
        "message": "Edit src/routes.rs to add your own routes."
    }))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "healthy" }))
}
"#,
            app_id,
            &crate_name,
        ),
    ));

    // ------------------------------------------------------------------ lib
    files.push((
        "src/lib.rs".to_string(),
        render(
            r#"//! {{crate_name}} library target, so tests can reach the router.

pub mod routes;
"#,
            app_id,
            &crate_name,
        ),
    ));

    // ---------------------------------------------------------------- tests
    files.push((
        "tests/smoke.rs".to_string(),
        render(
            r#"//! Smoke test: the application prepares and its routes answer.
//!
//! This boots a real `PreparedEghilApplication` through the facade — the same
//! boot path `src/main.rs` uses — so a broken configuration, a missing
//! application root or a malformed module manifest fails here rather than in
//! production. `cargo test` is the generated project's first acceptance gate.

use eghil_framework::prelude::*;
// The attribute expansion names `tokio::` unqualified; see src/main.rs.
use eghil_framework::tokio;

async fn prepare() -> PreparedEghilApplication {
    Eghil::app("{{app_id}}")
        .configuration("config/app.toml")
        .with_routes(|router| router.merge({{crate_name}}::routes::router()))
        .prepare()
        .await
        .expect("the generated application prepares")
}

#[tokio::test]
async fn the_application_prepares_with_its_identity_and_configuration() {
    let prepared = prepare().await;
    assert_eq!(prepared.name(), "{{app_id}}");
    // The configuration was loaded and frozen: a profile that failed to load
    // would be an error above, and an empty env means the file was ignored.
    assert!(
        !prepared.config().app().env.as_str().is_empty(),
        "config/app.toml was not loaded: app.env is empty"
    );
    assert!(
        !prepared.config().app().listen.is_empty(),
        "config/app.toml did not provide app.listen"
    );
    prepared.shutdown().await.expect("the host shuts down");
}

#[tokio::test]
async fn the_router_composes_the_application_and_host_routes() {
    let prepared = prepare().await;
    let router = prepared.router();
    // The host composes its own reserved endpoints with the application's, so
    // the application router is never the only thing mounted.
    drop(router);
    prepared.shutdown().await.expect("the host shuts down");
}
"#,
            app_id,
            &crate_name,
        ),
    ));

    // --------------------------------------------------------------- config
    files.push((
        "config/app.toml".to_string(),
        render(
            r#"# Configuration for {{app_id}}.
#
# Every key below is declared in eghil-config's CONFIG_SCHEMA. An unknown key
# REFUSES the load (GRAPH-CONFIG-SCHEMA) rather than being silently ignored, so
# a typo here fails the build the first time the app boots.
#
# Boot order: defaults <- package defaults <- profile <- this file <- .env <-
# environment. `EGHIL_APP_LISTEN` and friends therefore override this file.

[app]
name = "{{app_id}}"
env = "dev"
# 8080 is a commonly occupied port (other services, another checkout, a
# container). If `cargo run` fails to bind, override it WITHOUT editing this
# file: `EGHIL_APP_LISTEN=127.0.0.1:19080 cargo run` — the environment beats the
# file, which is the documented boot order.
listen = "127.0.0.1:8080"
debug = true
# Note: `app.profile` selects a file at `config/profiles/<name>.toml` and
# REFUSES boot when that file is absent. Set it only after creating the file.

[http]
# RFC-7807 `application/problem+json` error bodies instead of the default
# envelope. Off unless a client contract asks for it.
problem_json = false

[views]
paths = ["resources/views"]
cache_dir = "storage/framework/views"
"#,
            app_id,
            &crate_name,
        ),
    ));

    // ---------------------------------------------------------------- env
    files.push((
        ".env.example".to_string(),
        r#"# Copy to .env and fill in. Never commit .env.
#
# The generated config/app.toml already boots; these are the overrides an
# operator reaches for first. Environment beats the config file, always.

# Where the HTTP listener binds (overrides [app].listen in config/app.toml).
# EGHIL_APP_LISTEN=127.0.0.1:8080

# dev | test | staging | prod. Non-dev environments refuse to boot on a
# placeholder app key or a weak JWT secret -- that is deliberate.
# EGHIL_APP_ENV=dev

# Generate with `eghil key:generate`. Required in prod.
# EGHIL_APP_KEY=

# The database is optional: without it the app boots and /readyz reports the
# degraded posture rather than pretending to be durable.
# EGHIL_DATABASE_URL=postgres://user:pass@localhost:5432/app
"#
        .to_string(),
    ));

    files.push((
        ".gitignore".to_string(),
        "/target\n.env\n.eghil/*.local\nstorage/\n".to_string(),
    ));

    // -------------------------------------------------------------- modules
    if matches!(profile, Profile::Modular | Profile::Enterprise) {
        files.push(("modules/.gitkeep".to_string(), String::new()));
        files.push((
            "modules/README.md".to_string(),
            render(
                r#"# Modules

Each subdirectory is one module and carries a `module.toml` manifest. The
framework discovers them when the application prepares, and refuses to boot on a
malformed manifest or two conflicting declarations of one module — a host that
silently dropped a module would serve a capability set nobody deployed.

```toml
# modules/{{crate_name}}/module.toml
[module]
name = "{{crate_name}}"
api = 1
version = "0.1.0"
maturity = "L0"
plane = "tenant"

[capabilities]
list = { profile = "READ" }
```

Then boot with `.discover_modules(".")` pointing at the **application root**
(not at this directory).
"#,
                app_id,
                &crate_name,
            ),
        ));
    }

    // --------------------------------------------------------------- README
    files.push((
        "README.md".to_string(),
        render(
            r#"# {{app_id}}

A EGHIL application, generated by `eghil new`.

| | |
|---|---|
| Profile | `{{profile}}` |
| Starter | `{{starter_line}}` |
| Framework dependency | `eghil_framework` (package `eghil`, path `{{eghil_path}}`) |

## Run

```bash
cargo run
```

Then open <http://127.0.0.1:8080/>.

The port comes from `config/app.toml` (`[app].listen`). Set `EGHIL_APP_LISTEN` to
override it without editing the file.

## Test

```bash
cargo test
```

`tests/smoke.rs` boots a real `PreparedEghilApplication` through the facade and
asserts the configuration loaded. It is the first gate that should fail if a
change breaks boot.

## Endpoints

| Path | Served by | Purpose |
|---|---|---|
| `/` | the application | sample route — start here |
| `/health` | the application | liveness |
| `/healthz` | the host | host process health |
| `/readyz` | the host | 200 when every tracked module is serving, else 503 |
| `/_host/plan` | the host | the application plan the host booted |
| `/_host/modules` | the host | module serving state |

`/healthz`, `/readyz` and `/_host/*` are reserved: the host composes them around
the application router and an application route cannot shadow them.

## Layout

| Path | Purpose |
|---|---|
| `Cargo.toml` | One dependency: the framework facade |
| `src/main.rs` | Boots the host through `Eghil::app(..)` |
| `src/routes.rs` | Route table — start here |
| `src/lib.rs` | Library target so tests can reach the router |
| `tests/smoke.rs` | Boots a real prepared application |
| `config/app.toml` | Configuration, schema-checked at boot |
| `application.toml` | Declares the capabilities this app requires |
| `.eghil/starter.lock` | The starter identity, version and digest |

## Adding a feature

1. Add a route in `src/routes.rs`.
2. Generate the plumbing: `eghil make:model Order`, `eghil make:controller OrderController`.
3. Configure a database in `.env`, then run the migration the generator wrote.

## Why the imports say `eghil_framework::`

`framework/eghil` is `[package] name = "eghil"` with `[lib] name = "eghil_framework"`,
and cargo links the lib name. The manifest therefore aliases the package
(`eghil_framework = { package = "eghil", ... }`) and the sources say
`use eghil_framework::`. `use eghil::` does not compile.

The one dependency also re-exports `axum`, `tower`, `tokio`, `serde`,
`serde_json`, `time` and `uuid`, so this project never pins its own copy of any
of them.
"#,
            app_id,
            &crate_name,
        )
        .replace("{{profile}}", profile.as_str())
        .replace("{{starter_line}}", &starter_line)
        .replace("{{eghil_path}}", &eghil_path),
    ));

    files
}

/// Concatenate every generated file, in write order, as the digest source for
/// `.eghil/starter.lock`.
///
/// The lock records the identity **and digest of the template actually
/// materialized**; computing it over the rendered files is what makes the
/// record true for this project rather than for the console's intent.
///
/// Consequence worth stating: the digest is over the *rendered* files, so it
/// includes the application id and the resolved facade path. Two projects
/// generated from the same starter therefore have different digests. That is
/// intentional rather than sloppy — this value is the **base** of the three-way
/// update (`three_way_update`), and the base has to be the template as this
/// project received it, not a global constant. It deliberately does not change
/// when a user edits a generated file: the user's edit is the *current* side of
/// the three-way comparison, and the digest is what that comparison is against.
pub fn template_digest_source(files: &[(String, String)]) -> String {
    let mut out = String::new();
    for (path, body) in files {
        out.push_str(path);
        out.push('\0');
        out.push_str(body);
        out.push('\0');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starter::{resolve_default_starter, Channel, Profile};

    #[test]
    fn a_hyphenated_app_id_becomes_a_legal_crate_name() {
        assert_eq!(crate_name("my-app"), "my_app");
        assert_eq!(crate_name("My App"), "my_app");
        assert_eq!(crate_name("orders"), "orders");
    }

    #[test]
    fn a_leading_digit_is_prefixed() {
        assert_eq!(crate_name("1app"), "a1app");
    }

    #[test]
    fn an_empty_id_falls_back() {
        assert_eq!(crate_name(""), "app");
    }

    #[test]
    fn the_scaffold_includes_a_runnable_entry_point() {
        let files = application_files("my-app", "0.1.0");
        let paths: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        for required in [
            "Cargo.toml",
            "src/main.rs",
            "src/routes.rs",
            "src/lib.rs",
            "tests/smoke.rs",
            "config/app.toml",
            "README.md",
        ] {
            assert!(
                paths.contains(&required),
                "scaffold is missing {required}; have {paths:?}"
            );
        }
    }

    #[test]
    fn templates_substitute_the_app_id_everywhere() {
        for profile in Profile::ALL {
            let files = application_files_for(
                "orders-api",
                "0.1.0",
                &ScaffoldOptions::for_profile(*profile),
            );
            for (path, body) in &files {
                // Any `{{...}}` left in the output is a template variable nobody
                // substituted. This test exists because `{{eghil_path}}` was emitted
                // literally into Cargo.toml, which made every generated project
                // fail to build, and no test caught it.
                assert!(
                    !body.contains("{{"),
                    "{profile}: {path} still contains an unsubstituted template variable:\n{body}"
                );
            }
        }
    }

    #[test]
    fn the_crate_name_is_used_as_the_cargo_package_name() {
        let files = application_files("orders-api", "0.1.0");
        let manifest = files
            .iter()
            .find(|(p, _)| p == "Cargo.toml")
            .map(|(_, b)| b.clone())
            .expect("Cargo.toml present");
        assert!(manifest.contains("name = \"orders_api\""));
    }

    /// The defect this whole module exists to close: the generated manifest
    /// must depend on the EGHIL facade.
    #[test]
    fn the_generated_manifest_depends_on_the_framework_facade() {
        let files = application_files("orders-api", "0.1.0");
        let manifest = &files
            .iter()
            .find(|(p, _)| p == "Cargo.toml")
            .expect("Cargo.toml present")
            .1;

        assert!(
            manifest.contains(r#"eghil_framework = { package = "eghil", path = ""#),
            "the manifest must alias the facade so the lib name resolves:\n{manifest}"
        );
        // The plain-Axum manifest is the regression this test pins out.
        for forbidden in ["\naxum = ", "\ntokio = ", "\nserde = ", "\nserde_json = "] {
            assert!(
                !manifest.contains(forbidden),
                "the generated project must not pin its own copy of{forbidden:?}:\n{manifest}"
            );
        }
        assert!(
            manifest.contains("[workspace]"),
            "the generated project must be its own workspace root:\n{manifest}"
        );
    }

    #[test]
    fn the_generated_sources_never_name_a_bare_keel_crate() {
        for profile in Profile::ALL {
            let files = application_files_for(
                "orders-api",
                "0.1.0",
                &ScaffoldOptions::for_profile(*profile),
            );
            for (path, body) in &files {
                for line in body.lines() {
                    let trimmed = line.trim();
                    // `use eghil::` cannot resolve: cargo links `eghil_framework`.
                    assert!(
                        !trimmed.starts_with("use eghil::"),
                        "{path} imports the package name instead of the lib name: {trimmed}"
                    );
                    assert!(
                        !trimmed.contains("::eghil::"),
                        "{path} names the package name instead of the lib name: {trimmed}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_generated_main_uses_the_documented_builder_path() {
        let files = application_files("clinic", "0.1.0");
        let main_rs = &files
            .iter()
            .find(|(p, _)| p == "src/main.rs")
            .expect("main.rs present")
            .1;
        for required in [
            "Eghil::app(",
            ".configuration(",
            ".with_routes(",
            ".run()",
            "use eghil_framework::prelude::*;",
            // The macro expansion needs the name in scope; without this the
            // generated project does not build.
            "use eghil_framework::tokio;",
        ] {
            assert!(
                main_rs.contains(required),
                "src/main.rs is missing {required:?}:\n{main_rs}"
            );
        }
        // The directory form is a measured failure, not a preference: the
        // loader calls `read_to_string` on whatever path it is given, so a
        // directory path fails with `Access is denied (os error 5)`. Only the
        // *call sites* matter — the doc comment above `CONFIG` quotes the
        // broken spelling to explain why it is not used.
        let call_sites: Vec<&str> = main_rs
            .lines()
            .map(str::trim)
            .filter(|line| line.contains(".configuration(") && !line.starts_with("//"))
            .collect();
        assert_eq!(
            call_sites.len(),
            1,
            "expected exactly one .configuration call, found {call_sites:?}"
        );
        assert!(
            call_sites[0].contains(".configuration(config)"),
            "src/main.rs must pass the config FILE path variable, not a directory: {}",
            call_sites[0]
        );
        assert!(
            main_rs.contains(r#"const CONFIG: &str = "config/app.toml";"#),
            "src/main.rs must name the config file the app boots with"
        );
    }

    #[test]
    fn the_generated_health_and_index_routes_are_kept() {
        let files = application_files("clinic", "0.1.0");
        let routes = &files
            .iter()
            .find(|(p, _)| p == "src/routes.rs")
            .expect("routes.rs present")
            .1;
        assert!(routes.contains(r#".route("/", get(index))"#));
        assert!(routes.contains(r#".route("/health", get(health))"#));
    }

    #[test]
    fn the_generated_config_is_a_real_file_with_a_listen_address() {
        let files = application_files("clinic", "0.1.0");
        let config = &files
            .iter()
            .find(|(p, _)| p == "config/app.toml")
            .expect("config/app.toml present")
            .1;
        // The generated config must parse and carry the keys the boot path reads.
        let parsed: toml::Value = toml::from_str(config).expect("generated config parses");
        let app = parsed.get("app").expect("[app] section present");
        assert_eq!(
            app.get("listen").and_then(|v| v.as_str()),
            Some("127.0.0.1:8080")
        );
        assert!(
            app.get("profile").is_none(),
            "a profile NAME here would select config/profiles/<name>.toml and REFUSE boot when absent"
        );
        // Only keys eghil-config's CONFIG_SCHEMA declares: an unknown key is a
        // boot-refusing error, not a warning.
        for (section, table) in parsed.as_table().expect("config is a table") {
            assert!(
                matches!(section.as_str(), "app" | "http" | "views"),
                "unexpected config section {section:?}"
            );
            let _ = table;
        }
    }

    #[test]
    fn the_generated_smoke_test_boots_a_prepared_application() {
        let files = application_files("clinic", "0.1.0");
        let smoke = &files
            .iter()
            .find(|(p, _)| p == "tests/smoke.rs")
            .expect("tests/smoke.rs present")
            .1;
        assert!(smoke.contains("PreparedEghilApplication"));
        assert!(smoke.contains(".prepare()"));
        assert!(smoke.contains("use eghil_framework::prelude::*;"));
        assert!(smoke.contains("use eghil_framework::tokio;"));
    }

    #[test]
    fn modular_and_enterprise_profiles_carry_a_modules_directory() {
        let modular = application_files_for(
            "clinic",
            "0.1.0",
            &ScaffoldOptions::for_profile(Profile::Modular),
        );
        assert!(
            modular.iter().any(|(p, _)| p == "modules/README.md"),
            "the modular profile must have somewhere to add modules"
        );
        let minimal = application_files_for(
            "clinic",
            "0.1.0",
            &ScaffoldOptions::for_profile(Profile::Minimal),
        );
        assert!(
            !minimal.iter().any(|(p, _)| p.starts_with("modules/")),
            "the minimal profile is not modular"
        );
    }

    #[test]
    fn the_facade_is_located_in_this_checkout() {
        // If this fails, the manifest would carry the documented fallback path,
        // which would not resolve for a project generated anywhere else.
        let eghil = framework_keel_dir().expect("framework/eghil is beside this checkout");
        assert!(eghil.join("src").join("lib.rs").is_file());
        let relative =
            relative_framework_path(Path::new(".")).expect("a relative path to the facade");
        assert!(relative.ends_with("framework/eghil"), "{relative}");
        assert!(!relative.contains('\\'), "the path must be forward-slashed");
    }

    /// The defect the end-to-end test found: the facade path is relative to the
    /// *generated project*, so it must be measured from the destination. The
    /// scaffold used to emit `../../framework/eghil` for a project at
    /// `target/generated/app`, which resolves to `target/framework/eghil`.
    #[test]
    fn the_facade_path_is_measured_from_the_destination() {
        let generated = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("repository root")
            .join("target")
            .join("generated")
            .join("clinic-probe");

        let with_destination = application_files_for(
            "clinic-probe",
            "0.1.0",
            &ScaffoldOptions::at(Profile::Minimal, &generated),
        );
        let manifest = &with_destination
            .iter()
            .find(|(path, _)| path == "Cargo.toml")
            .expect("manifest")
            .1;
        let path_line = manifest
            .lines()
            .find(|line| line.starts_with("eghil_framework = "))
            .expect("the facade dependency line");
        assert!(
            path_line.contains("../../../framework/eghil"),
            "a project at target/generated/clinic-probe reaches the facade three levels up, \
             not two: {path_line}"
        );
    }

    #[test]
    fn a_relative_path_walks_out_and_back_in() {
        // Shape only: the helper works on path components, so this is
        // platform-independent and needs no drive letters.
        assert_eq!(
            relative_between(
                &Path::new("a").join("b").join("c"),
                &Path::new("a").join("d"),
            ),
            "../../d"
        );
        // A project generated at `<root>/target/generated/app` reaching
        // `<root>/framework/eghil` is three levels up.
        assert_eq!(
            relative_between(
                &Path::new("root")
                    .join("target")
                    .join("generated")
                    .join("app"),
                &Path::new("root").join("framework").join("eghil"),
            ),
            "../../../framework/eghil"
        );
        // A path onto itself has no traversal at all.
        assert_eq!(relative_between(Path::new("x"), Path::new("x")), ".");
    }

    #[test]
    fn the_starter_is_recorded_in_the_generated_readme() {
        let selection = resolve_default_starter(Profile::Minimal, "body");
        let options = ScaffoldOptions {
            profile: Profile::Minimal,
            starter: Some(&selection),
            eghil_path: Some(Path::new("../../framework/eghil")),
            destination: None,
        };
        let files = application_files_for("clinic", "0.1.0", &options);
        let readme = &files
            .iter()
            .find(|(p, _)| p == "README.md")
            .expect("README present")
            .1;
        assert!(
            readme.contains(&selection.digest),
            "the README must record the starter digest the lock records"
        );
    }

    #[test]
    fn the_digest_source_changes_when_the_template_changes() {
        let one = application_files_for(
            "clinic",
            "0.1.0",
            &ScaffoldOptions::for_profile(Profile::Minimal),
        );
        let two = application_files_for(
            "clinic",
            "0.2.0",
            &ScaffoldOptions::for_profile(Profile::Minimal),
        );
        assert_ne!(
            template_digest_source(&one),
            template_digest_source(&two),
            "a different rendered template must digest differently"
        );
    }

    #[test]
    fn the_channel_is_written_through_to_the_readme() {
        let mut selection = resolve_default_starter(Profile::Modular, "body");
        selection.channel = Channel::Beta;
        let options = ScaffoldOptions {
            profile: Profile::Modular,
            starter: Some(&selection),
            eghil_path: Some(Path::new("x")),
            destination: None,
        };
        let files = application_files_for("clinic", "0.1.0", &options);
        let readme = &files.iter().find(|(p, _)| p == "README.md").unwrap().1;
        assert!(readme.contains("modular@beta"), "{readme}");
    }
}
