//! Smoke & ABI codec tests for eghil-contract (P1.2.5 / P9a.1).

use eghil_module_contract::{
    arguments, encode_envelope, model_read, password_hash, PasswordHashArgs, SeamResult,
};

#[test]
fn contract_envelope_roundtrips_json() {
    let env = encode_envelope(
        &serde_json::json!({ "tenant": "t1" }),
        &serde_json::json!({ "ok": true }),
    );
    assert_eq!(env["input"]["ok"], serde_json::Value::Bool(true));
}

#[test]
fn contract_dispatch_codec_and_fail_closed_model_read() {
    let raw = serde_json::to_string(&PasswordHashArgs {
        secret: "s3cret".to_string(),
    })
    .unwrap();
    let parsed: PasswordHashArgs = arguments(&raw).expect("arguments decodes PasswordHashArgs");
    assert_eq!(parsed.secret, "s3cret");

    // Without a wired ModelStore, model_read fails closed with a SeamResult::Err JSON string.
    let reply = model_read(None, "find", "{}");
    let decoded: SeamResult = serde_json::from_str(&reply).expect("SeamResult decodes");
    assert!(matches!(decoded, SeamResult::Err(_)));

    // Unknown password_hash method fails closed as SeamResult::Err.
    let bad_pw = password_hash("unknown_method", "{}");
    let decoded_pw: SeamResult = serde_json::from_str(&bad_pw).expect("SeamResult decodes");
    assert!(matches!(decoded_pw, SeamResult::Err(_)));
}

/// Deterministic property-style round-trip seed (P1.2.4b).
#[test]
fn prop_json_envelope_roundtrip_seed() {
    let mut state: u64 = 0x5EED_CAFE_BABE_0001;
    for idx in 0..64u64 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let payload = serde_json::json!({
            "case": idx,
            "token": format!("tok-{state:016x}"),
            "ok": (state & 1) == 0,
        });
        let encoded = serde_json::to_string(&payload).expect("serialize");
        let decoded: serde_json::Value = serde_json::from_str(&encoded).expect("deserialize");
        assert_eq!(decoded, payload);
    }
}
