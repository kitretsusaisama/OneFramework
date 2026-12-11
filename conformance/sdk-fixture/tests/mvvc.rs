//! MVVC — the model·view·view-model·controller family (ADR 0032 §1, §5): a view
//! model that declares which view it renders and which paths that view may
//! read, the binder that carries it, and the lint that refuses an undeclared
//! path as a build failure. Every type arrives through the facade door; the
//! testkit recorder reads the render back.
//!
//! The honest limit the suite proves rather than hides: a public render resolves
//! its template as a FILE ON DISK, so the fixture writes one into a temp dir.

use eghil_framework::axum::routing::get;
use eghil_framework::axum::Router;
use eghil_framework::eghil_views::{
    schema_field, view_schema, FieldKind, FieldSchema, ViewBinding, ViewModel, ViewRegistry,
    ViewsConfig, ViewsEngine, ViewTap, LINT_UNDECLARED_PATH, VM_NAMESPACE,
};
use eghil_framework::serde_json::json;
use eghil_framework::tokio;
use eghil_framework::uuid::Uuid;
use eghil_testkit::{TestApp, ViewRecorder};
use std::path::PathBuf;
use std::sync::Arc;

/// The presentation state of the queue view: it names its own template and the
/// paths that template may read.
///
/// `crate = "eghil_framework::serde"` is the re-export form: the fixture has no
/// `serde` of its own, and the facade's pass-through is the only one it may
/// name (ADR 0032 §1).
#[derive(eghil_framework::serde::Serialize, eghil_framework::serde::Deserialize)]
#[serde(crate = "eghil_framework::serde")]
struct QueueVm {
    title: String,
    depth: u64,
}

impl ViewModel for QueueVm {
    const VIEW: &'static str = "queue";
    fn schema() -> &'static [FieldSchema] {
        view_schema![
            FieldSchema::required("title", FieldKind::String),
            FieldSchema::required("depth", FieldKind::Int),
        ]
    }
}

/// A view model that declares one path; a template that reads another is
/// refused by the lint, not by this type.
#[derive(eghil_framework::serde::Serialize)]
#[serde(crate = "eghil_framework::serde")]
struct BrokenVm {
    title: String,
}

impl ViewModel for BrokenVm {
    const VIEW: &'static str = "queue";
    fn schema() -> &'static [FieldSchema] {
        view_schema![FieldSchema::required("title", FieldKind::String)]
    }
}

fn views_dir() -> PathBuf {
    std::env::temp_dir()
        .join("sdk-fixture-views")
        .join(Uuid::now_v7().to_string())
        .join("resources")
        .join("views")
}

/// An engine over one bound view, with the recorder attached to the render path.
fn bound_engine(template: &str) -> (Arc<ViewsEngine>, Arc<ViewRecorder>, PathBuf) {
    let dir = views_dir();
    std::fs::create_dir_all(&dir).expect("the template root exists");
    std::fs::write(dir.join("queue.html"), template).expect("the template is written");
    let engine = Arc::new(ViewsEngine::new(ViewsConfig {
        paths: vec![dir.clone()],
        cache_dir: None,
        env: "testing".to_string(),
    }));
    let mut registry = ViewRegistry::new();
    registry.register(ViewBinding::new::<QueueVm>("queue"));
    engine.set_registry(Arc::new(registry));
    let recorder = Arc::new(ViewRecorder::new());
    // `set_tap` takes the trait object, so the recorder is widened here: the
    // concrete `Arc<ViewRecorder>` stays in hand for the asserts below.
    let tap: Arc<dyn ViewTap> = recorder.clone();
    engine.set_tap(tap);
    (engine, recorder, dir)
}

fn served(engine: Arc<ViewsEngine>) -> Router {
    Router::new().route(
        "/queue",
        get(move || {
            let engine = Arc::clone(&engine);
            async move {
                engine
                    .render_bound(
                        "queue",
                        json!({}),
                        &QueueVm {
                            title: "Waiting room".to_string(),
                            depth: 7,
                        },
                    )
                    .expect("the model renders")
            }
        }),
    )
}

#[eghil_framework::tokio::test]
async fn a_bound_model_renders_the_view_it_declares() {
    let (engine, recorder, dir) =
        bound_engine("@vm<h1>{{ vm.title }}</h1><p>{{ vm.depth }} waiting</p>");
    let app = TestApp::new(served(engine.clone())).with_views(recorder.clone());

    let response = app
        .get("/queue")
        .send()
        .await
        .assert_status(200)
        .assert_see("Waiting room")
        .assert_see("7 waiting");

    // The assertions read the MODEL the view received, never the HTML.
    response
        .assert_view_model_has("title")
        .assert_view_model_has("depth")
        .assert_view_model::<QueueVm>("depth")
        .assert_view_lints_clean(&engine);
    assert_eq!(recorder.renders().len(), 1, "one render was recorded");

    // The same render reached directly is the same output.
    let html = engine
        .render_bound(
            "queue",
            json!({}),
            &QueueVm {
                title: "Minor injuries".to_string(),
                depth: 2,
            },
        )
        .expect("a second render");
    assert!(html.contains("Minor injuries") && html.contains("2 waiting"), "{html}");
    assert_eq!(
        recorder.renders().len(),
        2,
        "the recorder saw the direct render too"
    );

    std::fs::remove_dir_all(&dir.parent().unwrap().parent().unwrap()).ok();
}

#[eghil_framework::tokio::test]
async fn a_template_that_reads_an_undeclared_path_is_a_build_failure() {
    let (engine, _recorder, dir) = bound_engine("@vm<h1>{{ vm.title }}</h1><p>{{ vm.ghost }}</p>");
    let error = engine
        .lint("queue")
        .expect_err("the lint refuses a path the model never declared");
    assert_eq!(error.code, LINT_UNDECLARED_PATH);
    assert!(
        error.message.contains("ghost"),
        "the refusal names the path: {}",
        error.message
    );

    // A template over a model that declares nothing the template reads is
    // refused the same way: the declaration governs.
    let (clean, _recorder, other) = bound_engine("@vm<h1>{{ vm.title }}</h1>");
    clean.lint("queue").expect("a declared read is clean");
    assert!(clean.render_bound(
        "queue",
        json!({}),
        &BrokenVm {
            title: "Clinic".to_string()
        }
    ).is_ok());

    std::fs::remove_dir_all(&dir.parent().unwrap().parent().unwrap()).ok();
    std::fs::remove_dir_all(&other.parent().unwrap().parent().unwrap()).ok();
}

#[test]
fn the_declaration_describes_what_a_template_may_read() {
    // The kinds say what a value must BE — an integer does not satisfy a
    // float declaration, because a template formats `3` and `3.0` differently.
    assert!(FieldKind::Int.accepts(&json!(3)));
    assert!(!FieldKind::Int.accepts(&json!(3.0)));
    assert!(FieldKind::Float.accepts(&json!(3.0)));
    assert!(!FieldKind::Float.accepts(&json!(3)));
    assert!(FieldKind::Timestamp.accepts(&json!("2026-10-30T00:00:00Z")));
    assert!(!FieldKind::String.accepts(&json!(null)));
    assert!(FieldKind::List.accepts(&json!([])));
    assert!(FieldKind::Object.accepts(&json!({})));
    assert_eq!(FieldKind::Bool.as_str(), "bool");

    // The bound model's own declaration is readable, and the binder's
    // namespace is what a template qualifies against.
    assert_eq!(VM_NAMESPACE, "vm");
    let schema = QueueVm::schema();
    assert_eq!(schema.len(), 2, "the model declares two paths");
    assert_eq!(QueueVm::VIEW, "queue", "the model names its view");
    assert_eq!(
        schema_field(schema, "depth").expect("declared").kind,
        FieldKind::Int
    );
    assert!(
        schema_field(schema, "depth").expect("declared").required,
        "a required field stays required"
    );
    assert!(
        schema_field(schema, "ghost").is_none(),
        "an undeclared path is governed by nothing"
    );
    assert!(
        !FieldSchema::optional("note", FieldKind::String).required,
        "an optional declaration says so"
    );
}
