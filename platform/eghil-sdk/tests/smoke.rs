//! Smoke & ABI roundtrip tests for eghil-sdk (P1.2.5 / P9a.1).

use eghil_module_contract::{encode_envelope, PasswordHashArgs, SeamResult};

#[test]
fn sdk_crate_compiles_and_links() {
    assert_eq!(
        std::mem::size_of::<eghil_module_sdk::model::HostModelStore>(),
        0
    );
}

#[test]
fn sdk_dispatch_envelope_and_args_roundtrip() {
    let args = PasswordHashArgs {
        secret: "correct-horse-battery-staple".to_string(),
    };
    let encoded_args = serde_json::to_value(&args).expect("serialize PasswordHashArgs");
    let env = encode_envelope(&serde_json::json!({ "tenant": "t1" }), &encoded_args);
    assert_eq!(env["input"]["secret"], "correct-horse-battery-staple");

    let ok = SeamResult::Ok(serde_json::json!({ "found": true }));
    let raw = serde_json::to_string(&ok).expect("serialize SeamResult");
    let decoded: SeamResult = serde_json::from_str(&raw).expect("deserialize SeamResult");
    assert!(matches!(decoded, SeamResult::Ok(_)));
}
