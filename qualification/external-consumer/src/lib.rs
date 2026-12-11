//! RFC-DX-001 §61: the external consumer of the Eghil public facade.
//!
//! This crate is outside the repository workspace (`Cargo.toml` carries an empty
//! `[workspace]` table) and declares exactly two dependencies: the facade and
//! the testkit. Everything it uses below — the builder, the prelude, the HTTP
//! layer, the async runtime, JSON — arrives through those two doors. If a type
//! or function is not reachable from `eghil_framework::`, this crate cannot use
//! it, which is what makes the fixture evidence rather than decoration.
//!
//! # The crate-name trap (read this before copying the manifest)
//!
//! `framework/eghil/Cargo.toml` declares
//!
//! ```toml
//! [package] name = "eghil"
//! [lib]     name = "eghil_framework"
//! ```
//!
//! Cargo links the **lib** name. A consumer that writes
//! `eghil = { path = "../../framework/eghil" }` and then `use eghil::prelude::*;`
//! gets
//!
//! ```text
//! error[E0433]: failed to resolve: unresolved module or unlinked crate `eghil`
//! ```
//!
//! because the extern crate in scope is `eghil_framework`. The working spelling
//! is the dependency-key alias in this fixture's `Cargo.toml`:
//!
//! ```toml
//! eghil_framework = { package = "eghil", path = "../../framework/eghil" }
//! ```
//!
//! # The configuration-path trap
//!
//! `Eghil::configuration`'s doc comment says the path may be a "file or
//! directory", and `docs/APP-AUTHORING.md` §1 repeats that "a missing path falls
//! back to the default configuration". The implementation in
//! `framework/eghil/src/builder.rs` calls `PlatformConfig::load(Some(path))` — and
//! `PlatformConfig::load` opens the path with `std::fs::read_to_string`, which
//! requires a **file**. Handing it the `config/` directory therefore does not
//! fall back to defaults; it fails with "failed to load config at …". The
//! fixture boots with the file (`config/app.toml`) and `tests/boot.rs` pins the
//! directory behaviour so the discrepancy cannot silently change.
//!
//! # What this crate does when booted
//!
//! [`prepared`] is the whole documented path, in the documented order:
//! `Eghil::app(name)` → `.configuration(file)` → `.with_routes(..)` →
//! `.prepare().await`. Callers get a [`PreparedEghilApplication`] they can turn
//! into a router, or [`boot`] which prepares and hands back the router for
//! in-process requests.

use eghil_framework::axum::extract::Path as AxumPath;
use eghil_framework::axum::{routing::get, Json, Router};
use eghil_framework::prelude::*;
use eghil_framework::serde_json::{json, Value};

/// The application identity this fixture boots under.
pub const APPLICATION_NAME: &str = "external-consumer";

/// The configuration directory (repository-relative). Present, and real — but
/// see the module docs: `configuration()` cannot take it as-is.
pub const CONFIG_DIR: &str = "config";

/// The configuration **file** the fixture actually hands to the builder.
pub const CONFIG_FILE: &str = "config/app.toml";

/// `GET /` — application identity, proving the app router is mounted.
async fn index() -> Json<Value> {
    Json(json!({
        "application": APPLICATION_NAME,
        "status": "ok",
    }))
}

/// `GET /hello` — a plain-text route. Kept as text rather than JSON so the
/// route test asserts an exact body, not a re-serialised document.
async fn hello() -> &'static str {
    "hello from the external consumer"
}

/// `GET /api/v1/echo/{word}` — one path parameter, so the fixture exercises
/// routing (not only a static match) through the facade's axum re-export.
///
/// The `{word}` spelling is axum 0.8's; the older `:word` form is a *literal*
/// segment in 0.8 and would answer 404 for every real value.
async fn echo(AxumPath(word): AxumPath<String>) -> String {
    format!("echo: {word}")
}

/// The application's own routes, composed by the builder.
pub fn routes() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/hello", get(hello))
        .route("/api/v1/echo/{word}", get(echo))
}

/// The builder, exactly as the documentation describes it — one chain, no
/// privileged access. Returned un-prepared so a caller can inspect identity
/// before booting.
pub fn app() -> Eghil {
    Eghil::app(APPLICATION_NAME)
        .configuration(CONFIG_FILE)
        .with_routes(|base| base.merge(routes()))
}

/// Run the documented boot sequence and return the prepared application.
///
/// `prepare()` fails closed: a missing application root, a malformed module
/// manifest or an invalid config is an `AppError`, never a booted host with
/// silently missing pieces.
pub async fn prepared() -> Result<PreparedEghilApplication, AppError> {
    app().prepare().await
}

/// Prepare the application and hand back only the composed router.
///
/// This uses `host.router_with(app)`, i.e. `PreparedEghilApplication::router()`,
/// which keeps the lifecycle owner alive; the tests that use this therefore
/// also assert the reserved operational paths (`/healthz`, `/readyz`,
/// `/_host/plan`) that the host mounts in front of the application's fallback.
pub async fn boot() -> Result<Router, AppError> {
    let prepared = prepared().await?;
    Ok(prepared.router())
}
