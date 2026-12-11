#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = eghil_wasm::SandboxLimits::default();
    let _ = data.len();
});

