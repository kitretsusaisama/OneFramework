//! RFC-DX-001 §61 — boot: the application prepares and exposes a router.
//!
//! Every assertion here is reached through `eghil_framework::` only. If the
//! facade stops publishing one of these items, this file stops compiling, which
//! is the failure mode a qualification fixture is supposed to have.
//!
//! The tests are in-process: no socket is bound and no port is claimed, so the
//! suite is safe on a machine running the rest of the repository's servers.

use eghil_framework::axum::body::to_bytes;
use eghil_framework::axum::http::{Request, StatusCode};
use eghil_framework::axum::Router;
use eghil_framework::prelude::*;
use eghil_framework::tower::ServiceExt;
use eghil_framework::tokio;

/// Drive one request through a router that has not been moved into a server.
async fn get(router: Router, path: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .uri(path)
        .body(eghil_framework::axum::body::Body::empty())
        .expect("request builds");
    let response = router.oneshot(request).await.expect("router serves");
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body collects");
    (status, String::from_utf8(body.to_vec()).expect("body is utf-8"))
}

/// The documented builder path prepares an application and yields a router.
///
/// This is the claim the fixture exists to test: `Kelson::app(..)` →
/// `.configuration(..)` → `.with_routes(..)` → `.prepare().await` works from
/// outside the workspace, against a manifest whose only framework dependency is
/// the alias `eghil_framework = { package = "keel", .. }`.
#[tokio::test]
async fn the_documented_builder_path_prepares_and_yields_a_router() {
    let prepared = eghil_external_consumer::prepared()
        .await
        .expect("the application prepares through the public facade");

    // Identity survives the round trip through the builder.
    assert_eq!(prepared.name(), eghil_external_consumer::APPLICATION_NAME);

    // The frozen configuration is the one on disk, not the compiled defaults:
    // `config/app.toml` sets this name, and a missing/unread/file-backed load
    // would leave it at the `kelson` default.
    assert_eq!(
        prepared.config().app().name,
        eghil_external_consumer::APPLICATION_NAME,
        "the builder must load config/app.toml, not fall back to defaults"
    );
    assert_eq!(prepared.config().app().env.as_str(), "dev");
    assert_eq!(prepared.config().app().listen, "127.0.0.1:8180");

    // The host booted: the plan is attached before traffic is accepted.
    let host = prepared.host();
    assert!(
        host.plan().is_some(),
        "prepare() attaches an application plan before serving"
    );
    assert!(
        host.plan_hash().is_some(),
        "the attached plan carries its domain-separated hash"
    );

    // The composed router answers: the host's reserved paths are mounted and
    // the application's own route is behind them as the fallback.
    let router = prepared.router();
    assert_eq!(get(router.clone(), "/healthz").await, (StatusCode::OK, "ok".to_string()));
    let (status, body) = get(router.clone(), "/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "hello from the external consumer");
    assert_eq!(get(router, "/no/such/route").await.0, StatusCode::NOT_FOUND);
}

/// The builder alone (before `.prepare()`) carries the name — `prepare()`
/// consumes the builder, so `name()` is the only thing observable before boot.
#[test]
fn the_builder_reports_identity_before_preparing() {
    let app = eghil_external_consumer::app();
    assert_eq!(app.name(), eghil_external_consumer::APPLICATION_NAME);
}

/// `prepare()` fails closed rather than booting a plausible-looking host.
///
/// A qualification fixture that only ever tests the happy path would not be
/// evidence; this pins the documented failure posture from the outside.
///
/// Note the `match` rather than `.expect_err(..)`: `PreparedKeelApplication`
/// does not implement `Debug` (see README.md §3.4), so `Result::expect_err` —
/// which requires `T: Debug` — does not compile against `prepare()`'s return
/// type. Matching on the variant is the spelling that works.
#[tokio::test]
async fn a_missing_application_root_refuses_preparation() {
    let result = Kelson::app("external-consumer")
        .configuration(eghil_external_consumer::CONFIG_FILE)
        .discover_modules("this/root/does/not/exist")
        .prepare()
        .await;

    let error = match result {
        Ok(_) => panic!("a missing application root must refuse preparation"),
        Err(error) => error,
    };

    assert!(
        error.to_string().contains("application root does not exist"),
        "unexpected refusal message: {error}"
    );
}

/// The configuration trap, pinned.
///
/// `Keel::configuration`'s doc comment says "the path to the configuration file
/// **or directory**", and `docs/APP-AUTHORING.md` §1 says a missing path falls
/// back to defaults. The implementation does neither for a directory: it hands
/// the path to `PlatformConfig::load`, which calls `std::fs::read_to_string` and
/// therefore needs a file.
///
/// This test would start failing the day `configuration()` learns to take a
/// directory — which is the point: the trap is documented as *observed
/// behaviour*, not as an opinion, and the day it is fixed this test says so.
#[tokio::test]
async fn the_configuration_directory_does_not_load() {
    let result = Kelson::app("external-consumer")
        .configuration(eghil_external_consumer::CONFIG_DIR)
        .prepare()
        .await;

    let error = match result {
        Ok(_) => panic!(
            "`.configuration(\"config\")` accepted a DIRECTORY; the trap documented in \
             README.md is fixed and this fixture's config path must be revisited"
        ),
        Err(error) => error,
    };

    // The refusal names the path it could not read, so an operator can act on it.
    assert!(
        error.to_string().contains("config"),
        "the refusal should name the path it failed to load: {error}"
    );
}
