//! Performance & Scale Qualification for Extensions (P18.18).

use kernel::extension::{ExtensionCapability, ExtensionId, ExtensionPermission, PermissionScope};
use kernel::identity::TenantId;
use runtime::wasm::host_call::HostCallMediator;
use std::time::Instant;

#[test]
fn test_host_call_authorization_latency_benchmark() {
    let mut mediator = HostCallMediator::new();
    let tenant = TenantId::new();
    let ext_id = ExtensionId::new("kelson.perf.extension").unwrap();

    mediator.grant_permission(ExtensionPermission::new(
        ext_id.clone(),
        ExtensionCapability::DatabaseRead,
        PermissionScope::Tenant(tenant),
        true,
    ));

    let start = Instant::now();
    let iterations = 10_000;
    for _ in 0..iterations {
        assert!(mediator
            .authorize_call(&ext_id, Some(&tenant), &ExtensionCapability::DatabaseRead)
            .is_ok());
    }
    let elapsed = start.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;

    println!(
        "Host call authorization benchmark: {} iterations took {:.3} ms ({:.4} us/call)",
        iterations,
        elapsed_ms,
        (elapsed_ms * 1000.0) / iterations as f64
    );

    // 10,000 host call authorisations must take well below 50.0 ms (< 5 us per call)
    assert!(
        elapsed_ms < 50.0,
        "Host call authorization too slow: {:.2} ms",
        elapsed_ms
    );
}
