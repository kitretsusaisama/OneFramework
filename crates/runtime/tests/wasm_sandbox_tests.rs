//! Verification test for WebAssembly Component Model & Sandboxed Execution (WASM-001, WASM-002, WASM-003).

use kernel::identity::TenantId;
use runtime::wasm::{WasmEngine, WasmGuestContext, WasmResourceLimits, WasmSandbox};
use std::sync::Arc;
use wasmtime::{Instance, Store};

#[test]
fn test_wasm_engine_initialization_with_limits() {
    let limits = WasmResourceLimits {
        max_memory_bytes: 32 * 1024 * 1024,
        max_table_elements: 5_000,
        max_instances: 50,
        max_tables: 1,
        max_memories: 1,
        max_fuel: 1_000_000,
        max_execution_ms: 5_000,
    };
    let engine = WasmEngine::new(limits).expect("engine creation must succeed");
    assert_eq!(engine.limits().max_memory_bytes, 32 * 1024 * 1024);
    assert_eq!(engine.limits().max_table_elements, 5_000);
}

#[test]
fn test_wasm_sandbox_module_compilation_and_fuel() {
    let limits = WasmResourceLimits::default();
    let engine = Arc::new(WasmEngine::new(limits).unwrap());
    let sandbox = WasmSandbox::new(engine);

    // Valid WebAssembly wat computing sum
    let wat = r#"
        (module
            (func (export "add") (param i32 i32) (result i32)
                local.get 0
                local.get 1
                i32.add)
        )
    "#;

    let module = sandbox
        .compile_module(wat.as_bytes())
        .expect("compilation of valid WAT must succeed");

    let tenant = TenantId::new();
    let ctx = WasmGuestContext::new(tenant);
    let mut store: Store<WasmGuestContext> = sandbox
        .create_store(ctx, 10_000)
        .expect("store creation with fuel must succeed");

    let instance = Instance::new(&mut store, &module, &[]).expect("instantiation must succeed");
    let add_func = instance
        .get_typed_func::<(i32, i32), i32>(&mut store, "add")
        .expect("export 'add' must exist");

    let result = add_func.call(&mut store, (40, 2)).unwrap();
    assert_eq!(result, 42);

    // Fuel was consumed during execution!
    let remaining_fuel = store.get_fuel().unwrap();
    assert!(remaining_fuel < 10_000, "execution must have consumed fuel");
}

#[test]
fn test_wasm_fuel_exhaustion_on_infinite_loop() {
    let limits = WasmResourceLimits::default();
    let engine = Arc::new(WasmEngine::new(limits).unwrap());
    let sandbox = WasmSandbox::new(engine);

    // Module with an infinite loop
    let wat = r#"
        (module
            (func (export "infinite_loop")
                (loop br 0)
            )
        )
    "#;

    let module = sandbox.compile_module(wat.as_bytes()).unwrap();
    let tenant = TenantId::new();
    let ctx = WasmGuestContext::new(tenant);
    // Give only 1,000 units of fuel
    let mut store = sandbox.create_store(ctx, 1_000).unwrap();

    let instance = Instance::new(&mut store, &module, &[]).unwrap();
    let loop_func = instance
        .get_typed_func::<(), ()>(&mut store, "infinite_loop")
        .unwrap();

    // Invoking infinite loop must trap and return error rather than hanging or crashing!
    let call_res = loop_func.call(&mut store, ());
    assert!(
        call_res.is_err(),
        "infinite loop must fail due to fuel exhaustion"
    );
    let debug_err = format!("{call_res:?}");
    assert!(
        debug_err.contains("OutOfFuel") || debug_err.contains("fuel"),
        "error must be OutOfFuel trap, got: {debug_err}"
    );
    // Fuel in store should now be 0
    let remaining = store.get_fuel().unwrap();
    assert_eq!(remaining, 0, "all fuel must have been consumed");
}

#[test]
fn test_wasm_default_zero_capabilities() {
    let tenant = TenantId::new();
    let ctx = WasmGuestContext::new(tenant);

    // By default, no capabilities are granted
    let unauthorized_err = ctx.check_capability("network.http_client").unwrap_err();
    assert!(unauthorized_err.to_string().contains("default-zero"));

    // Explicitly granted capability succeeds
    let ctx_with_cap = ctx.with_capability("storage.blob_read");
    assert!(ctx_with_cap.check_capability("storage.blob_read").is_ok());
    assert!(ctx_with_cap.check_capability("storage.blob_write").is_err());
}
