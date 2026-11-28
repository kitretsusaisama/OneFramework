//! AUTO-002 end-to-end: multi-file layouts survive the real Cargo flow.

#[test]
fn multi_file_app_builds_and_runs() {
    let outcome = managed_source_auto_002::kelson_run();
    assert_eq!(outcome.method, "GET");
    assert_eq!(outcome.path, "/hello");
    assert_eq!(outcome.operation, "hello");
    assert_eq!(outcome.response, "Hello, multi-file!");
}
