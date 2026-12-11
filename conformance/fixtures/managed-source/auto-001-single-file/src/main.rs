fn main() {
    let outcome = managed_source_auto_001::eghil_run();
    println!(
        "{} {} {} {}",
        outcome.method, outcome.path, outcome.operation, outcome.response
    );
}
