//! Smoke test for eghil-wasm (P1.2.5 — replaces test=false opt-out; full 50-test parity completes at P9a.1).

#[test]
fn wasm_crate_links_and_exposes_host() {
    assert!(std::mem::size_of::<eghil_wasm::WasmHost>() > 0);
}
