fn main() {
    let outcome = managed_source_auto_001::kelson_run();
    println!(
        "{} {} {} {}",
        outcome.method, outcome.path, outcome.operation, outcome.response
    );
}
