//! Tests for ABI Version Negotiation and Compatibility (P18.4).

use runtime::wasm::abi::{AbiCompatibilityRange, AbiCompatibilityRegistry};

#[test]
fn test_abi_negotiation_success_and_failure() {
    let registry = AbiCompatibilityRegistry::new(AbiCompatibilityRange {
        min_supported: 1,
        max_supported: 1,
        current: 1,
    });

    // ABI version 1 is supported
    assert_eq!(registry.negotiate_abi(1).unwrap(), 1);

    // ABI version 0 (too old) or 2 (too new) must fail closed
    assert!(registry.negotiate_abi(0).is_err());
    assert!(registry.negotiate_abi(2).is_err());

    // Breaking change detection
    assert!(registry.is_breaking_change(1, 2));
    assert!(!registry.is_breaking_change(1, 1));
}
