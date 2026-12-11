//! The external consumer's binary: boot through the public facade and serve.
//!
//! This is the whole point of RFC-DX-001 §61 in executable form — a `main()`
//! that a generated, out-of-tree application would ship, using nothing but the
//! two documented doors. There is no `use axum::`, no `use tokio::`, no
//! `use keel_*::` other than `eghil_framework`.
//!
//! # The `#[tokio::main]` trap
//!
//! `#[eghil_framework::tokio::main]` does **not** compile. The macro's expansion
//! names its own crate unqualified (`use tokio::runtime::Builder;`,
//! `tokio::pin!(body)`), so it resolves against a `tokio` in *scope*, not
//! against the path the attribute was written with. Result:
//!
//! ```text
//! error[E0433]: failed to resolve: use of unresolved module or unlinked crate `tokio`
//! ```
//!
//! The fix is to bind the re-export at the crate root, where the expansion's
//! unqualified `tokio::` will find it:
//!
//! ```ignore
//! use eghil_framework::tokio;   // a real `use`, not an aliased attribute path
//! #[tokio::main]
//! async fn main() { .. }
//! ```
//!
//! This keeps the fixture at exactly two dependencies: the facade re-exports
//! `tokio`, so the consumer never declares it.

use eghil_framework::prelude::*;

// Binds `tokio` at this crate's root for the attribute macro's expansion.
// See the module docs: `#[eghil_framework::tokio::main]` alone does not compile.
use eghil_framework::tokio;

#[tokio::main]
async fn main() -> Result<(), AppError> {
    let prepared = eghil_external_consumer::prepared().await?;

    println!(
        "prepared: name={} env={} listen={}",
        prepared.name(),
        prepared.config().app().env.as_str(),
        prepared.config().app().listen,
    );

    // `serve()` owns the lifecycle: it drains ingress, then tears the host's
    // providers down in reverse startup order.
    prepared.serve().await
}
