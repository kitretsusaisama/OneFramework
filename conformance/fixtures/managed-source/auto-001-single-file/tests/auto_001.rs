//! AUTO-001 end-to-end: the fixture builds and runs through a real Cargo flow.

#[test]
fn import_free_single_file_app_builds_and_runs() {
    let outcome = managed_source_auto_001::kelson_run();
    assert_eq!(outcome.method, "GET");
    assert_eq!(outcome.path, "/");
    assert_eq!(outcome.operation, "greet");
    assert_eq!(outcome.response, "Hello, world!");
}
