//! RFC-DX-001 §61 — the testkit door: an external consumer can test its
//! application with `eghil-testkit` and no other test dependency.
//!
//! The claim under test is narrow and worth stating precisely: a crate outside
//! the workspace obtains a **working HTTP harness** and the port fakes from the
//! testkit, over a router the facade composed. It is not a claim that every
//! testkit feature works from outside — see README.md, "What this does not
//! prove", for the two that do not.

use eghil_framework::prelude::*;
use eghil_framework::serde_json::json;
use eghil_framework::tokio;
use eghil_testkit::{sample_job, FakeQueue, TestApp};

/// The testkit harness serves the facade-composed router in-process.
///
/// `TestApp::new` takes any `axum::Router`; the router here was built by
/// `PreparedEghilApplication::router()` and never touched by hand, which is the
/// part that makes this an external-consumer test rather than a unit test of
/// the harness.
#[tokio::test]
async fn the_testkit_serves_the_facade_composed_router() {
    let prepared = eghil_external_consumer::prepared().await.expect("prepares");
    let app = TestApp::new(prepared.router());

    app.get("/")
        .send()
        .await
        .assert_status(200)
        .assert_json_contains(json!({ "application": "external-consumer", "status": "ok" }));

    app.get("/hello")
        .send()
        .await
        .assert_status(200)
        .assert_see("hello from the external consumer");

    app.get("/api/v1/echo/from-the-testkit")
        .send()
        .await
        .assert_status(200)
        .assert_see("echo: from-the-testkit");

    // The host's reserved paths are visible through the harness too, because the
    // harness received the composed router rather than the app router alone.
    app.get("/healthz").send().await.assert_status(200);
    app.get("/no/such/route").send().await.assert_status(404);
}

/// The testkit's port fakes work for an external consumer: a job enqueued into
/// the fake queue is observable, in order, without a broker.
#[test]
fn the_testkit_fakes_record_side_effects_for_an_external_consumer() {
    let queue = FakeQueue::new();

    queue.enqueue(sample_job("mail.send"));
    queue.enqueue(sample_job("mail.send"));
    queue.enqueue(sample_job("report.build"));

    let claimed = queue.assert_enqueued("mail.send");
    assert_eq!(claimed.name, "mail.send");
    assert_eq!(queue.count("mail.send"), 2);
    assert_eq!(queue.count("report.build"), 1);

    // The "nothing else happened" half: a fake that only records is half a
    // fake, and the count is what lets a consumer assert absence.
    assert_eq!(queue.count("never.enqueued"), 0);
    assert_eq!(queue.jobs().len(), 3);
}

/// `TestApp::boot` wraps a booted host and exposes the plan — reachable from
/// outside only because the facade publishes `Host` and `ApplicationHost`.
///
/// This is the furthest the fixture goes into the host: it boots a host through
/// the facade's own builder, hands it to the testkit harness, and asserts the
/// reserved surface. Nothing here is reached through an internal crate.
#[tokio::test]
async fn the_testkit_wraps_a_host_booted_through_the_facade() {
    let graph = eghil_framework::PlatformGraph::compile(Vec::new()).expect("the empty graph compiles");
    let plan = eghil_framework::ApplicationPlan::from_graph(
        &graph,
        &eghil_framework::MiddlewareCatalog::builtin(),
    )
    .expect("the plan derives from the graph");

    let host = eghil_framework::ApplicationHost::builder()
        .with_plan(plan)
        .boot()
        .await
        .expect("the empty-graph host boots through the facade");

    let app = TestApp::boot(host);
    let hash = app.host().plan_hash().expect("the plan is attached");

    app.get("/healthz").send().await.assert_status(200);
    app.get("/_host/plan")
        .send()
        .await
        .assert_status(200)
        .assert_json_path("hash", json!(hash));
}

/// `PreparedEghilApplication::shutdown()` is the documented teardown for an
/// externally hosted router, and it is reachable from outside.
///
/// The assertion is intentionally weak — shutdown is `Ok` and does not hang.
/// A stronger claim (providers stop in reverse order) would need a provider the
/// fixture can observe, and registering one would mean depending on the
/// lifecycle types in a way the README records as unverified.
#[tokio::test]
async fn a_prepared_application_shuts_down_cleanly() {
    let prepared: PreparedEghilApplication =
        eghil_external_consumer::prepared().await.expect("prepares");

    // Build the router first, as a caller hosting its own server would, then
    // drain and tear down.
    let _router = prepared.router();
    prepared.shutdown().await.expect("shutdown succeeds");
}
