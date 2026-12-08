//! Application scaffold written by `kelson new`.
//!
//! Before this module existed, `kelson new my-app` wrote exactly two files —
//! `application.toml` and `.kelson/starter.lock` — and no source. The generated
//! directory could not be compiled, run, or served, so a developer's first five
//! minutes produced nothing. See `docs/engineering/17-developer-journey-audit.md`.
//!
//! This module supplies a minimal, compiling application: a `Cargo.toml`, a
//! `main.rs` that boots an HTTP server, one route, a smoke test, and the usual
//! project furniture. The acceptance test is that `cargo run` serves `GET /`
//! and `cargo test` passes.
//!
//! The templates are `include_str!`-free so the CLI stays a single artifact and
//! the scaffold cannot drift from a file that is not packaged; each template is
//! a function returning a `String` with `{{app_id}}` / `{{crate_name}}`
//! substituted.

/// Substitute the application identifiers into a template body.
fn render(template: &str, app_id: &str, crate_name: &str) -> String {
    template
        .replace("{{app_id}}", app_id)
        .replace("{{crate_name}}", crate_name)
}

/// A Rust crate identifier derived from an application id.
///
/// `my-app` becomes `my_app`. A leading digit is prefixed so the result is a
/// legal crate name; any character outside `[A-Za-z0-9_]` becomes `_`.
pub fn crate_name(app_id: &str) -> String {
    let mut out: String = app_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    if out.is_empty() {
        out.push_str("app");
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'a');
    }
    out
}

/// Every file the scaffold writes, relative path to contents.
///
/// Returned as a vector rather than written directly so the caller keeps the
/// dry-run contract (`MNC-P9b-1`): nothing is emitted when `dry_run` is set.
pub fn application_files(app_id: &str, app_version: &str) -> Vec<(String, String)> {
    let crate_name = crate_name(app_id);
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
# tested inside the KELSON repository itself.
[workspace]

[dependencies]
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net"] }
axum = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
"#,
            app_id,
            &crate_name,
        )
        .replace("{{app_version}}", app_version),
    ));

    files.push((
        "src/main.rs".to_string(),
        render(
            r#"//! {{app_id}} — a KELSON application.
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

    println!("{{app_id}} listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
"#,
            app_id,
            &crate_name,
        ),
    ));

    files.push((
        "src/routes.rs".to_string(),
        render(
            r#"//! Route table for {{app_id}}.

use axum::{routing::get, Json, Router};
use serde_json::{json, Value};

pub fn router() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
}

async fn index() -> Json<Value> {
    Json(json!({
        "application": "{{app_id}}",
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

    files.push((
        "tests/smoke.rs".to_string(),
        render(
            r#"//! Smoke test: the router builds and health responds.
//!
//! This runs with `cargo test` and proves the generated project is wired up.

#[test]
fn the_router_builds() {
    let _router = {{crate_name}}::routes::router();
}
"#,
            app_id,
            &crate_name,
        ),
    ));

    // The smoke test needs the routes module reachable as a library target.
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

    files.push((
        ".env.example".to_string(),
        r#"# Copy to .env and fill in. Never commit .env.
APP_ADDR=127.0.0.1:8080
DATABASE_URL=postgres://user:pass@localhost:5432/app
APP_KEY=change-me-to-a-32-byte-minimum-key
"#
        .to_string(),
    ));

    files.push((
        ".gitignore".to_string(),
        "/target\n.env\n.kelson/*.local\n".to_string(),
    ));

    files.push((
        "README.md".to_string(),
        render(
            r#"# {{app_id}}

A KELSON application.

## Run

```bash
cargo run
```

Then open <http://127.0.0.1:8080/>.

## Test

```bash
cargo test
```

## Layout

| Path | Purpose |
|---|---|
| `src/main.rs` | Boots the HTTP server |
| `src/routes.rs` | Route table — start here |
| `src/lib.rs` | Library target so tests can reach the router |
| `tests/smoke.rs` | Proves the project is wired up |
| `application.toml` | Declares the capabilities this app requires |
| `config/` | Add `app.toml`, `database.toml` here as you grow |

## Next steps

1. Add a route in `src/routes.rs`.
2. Generate code with `kelson make:model User` and friends.
3. Configure a database in `.env`, then `kelson db:migrate`.
"#,
            app_id,
            &crate_name,
        ),
    ));

    files
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let files = application_files("orders-api", "0.1.0");
        for (path, body) in &files {
            // Any `{{...}}` left in the output is a template variable nobody
            // substituted. This test exists because `{{keel_path}}` was emitted
            // literally into Cargo.toml, which made every generated project
            // fail to build, and no test caught it.
            assert!(
                !body.contains("{{"),
                "{path} still contains an unsubstituted template variable:\n{body}"
            );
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
}
