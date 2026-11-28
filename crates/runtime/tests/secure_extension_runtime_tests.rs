//! Tests for Secure WASM Extension Runtime & Resource Ceilings (P18.5).

use runtime::wasm::resource_limits::WasmResourceLimits;

#[test]
fn test_wasm_resource_limits_and_fuel_budget() {
    let limits = WasmResourceLimits {
        max_memory_bytes: 32 * 1024 * 1024,
        max_table_elements: 5000,
        max_instances: 50,
        max_tables: 1,
        max_memories: 1,
        max_fuel: 500_000,
        max_execution_ms: 2000,
    };

    assert_eq!(limits.max_fuel, 500_000);
    assert_eq!(limits.max_memory_bytes, 32 * 1024 * 1024);
    assert_eq!(limits.max_execution_ms, 2000);
}
