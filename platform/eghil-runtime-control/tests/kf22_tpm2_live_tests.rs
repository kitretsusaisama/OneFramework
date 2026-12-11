#![cfg(all(unix, feature = "fleet-attestation-tpm2"))]

//! Live TPM 2.0 quote qualification. Run through scripts/kf22_tpm2_swtpm_qualification.sh.
//! It uses a software TPM only to qualify cryptographic plumbing; hardware-backed
//! identity remains false and cannot satisfy a hardware-required production policy.

use base64::Engine as _;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use eghil_contracts::{
    RuntimeNativeHostEvidence, RuntimeNativeHostEvidenceRequest, RuntimeNativeHostEvidenceVerifier,
};
use eghil_integrity::signature::sha256_hex;
use eghil_integrity::signature::SigningKey;
use eghil_runtime_control::{
    Tpm2AkEnrollmentEntryV1, Tpm2AkEnrollmentManifestV1, Tpm2PcrReferenceManifestV1,
    Tpm2QuoteEvidenceV2, Tpm2ToolsEvidenceVerifier, Tpm2ToolsEvidenceVerifierConfig,
    KF22_TPM2_ENROLLMENT_SCHEMA, KF22_TPM2_EVIDENCE_SCHEMA, KF22_TPM2_ISSUER,
    KF22_TPM2_PCR_REFERENCE_SCHEMA,
};

fn required_env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is required by the KF22 live TPM test"))
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn identity_digest(ak_pem: &[u8]) -> String {
    let ak_digest = sha256_hex(ak_pem);
    let mut digest = sha2::Sha256::new();
    use sha2::Digest;
    let issuer = KF22_TPM2_ISSUER.as_bytes();
    let opaque = ak_digest.as_bytes();
    digest.update(b"kelson-kf20-host-identity/v1\0");
    digest.update((issuer.len() as u64).to_be_bytes());
    digest.update(issuer);
    digest.update((opaque.len() as u64).to_be_bytes());
    digest.update(opaque);
    to_hex(&digest.finalize())
}

#[tokio::test]
#[ignore = "requires tpm2-tools and a live TPM 2.0 device; swtpm proves software-TPM plumbing only"]
async fn tpm2_quote_and_eventlog_are_bound_to_nonce_ak_identity_and_reference_pcr_snapshot() {
    let checkquote = required_env("KF22_TPM2_CHECKQUOTE_PATH");
    let ak_pem = fs::read(required_env("KF22_TPM2_AK_PUBLIC_PEM_PATH")).unwrap();
    let quote_message = fs::read(required_env("KF22_TPM2_QUOTE_MESSAGE_PATH")).unwrap();
    let quote_signature = fs::read(required_env("KF22_TPM2_QUOTE_SIGNATURE_PATH")).unwrap();
    let pcr_snapshot = fs::read(required_env("KF22_TPM2_PCR_SNAPSHOT_PATH")).unwrap();
    let boot_session_id_hex = required_env("KF22_TPM2_BOOT_SESSION_ID");
    let issued_at_unix_ms: i64 = required_env("KF22_TPM2_ISSUED_AT_UNIX_MS").parse().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;

    let enrollment_key = SigningKey::from_seed(&[0x4b; 32]).unwrap();
    let pcr_reference_key = SigningKey::from_seed(&[0x5c; 32]).unwrap();
    let manifest = Tpm2AkEnrollmentManifestV1 {
        schema: KF22_TPM2_ENROLLMENT_SCHEMA.to_owned(),
        issuer: KF22_TPM2_ISSUER.to_owned(),
        epoch: 1,
        issued_at_unix_ms: now - 1_000,
        expires_at_unix_ms: now + 60_000,
        entries: vec![Tpm2AkEnrollmentEntryV1 {
            ak_public_pem_sha256: sha256_hex(&ak_pem),
            hardware_backed: false,
            enrollment_method: "operator-pinned-software-or-unverified".to_owned(),
            ek_certificate_chain_sha256: None,
            ek_activation_record_sha256: None,
            revoked_at_unix_ms: None,
        }],
    };
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    let manifest_signature = enrollment_key
        .sign("kf22-swtpm-enrollment", &manifest_bytes)
        .to_json_pretty();
    let pcr_manifest = Tpm2PcrReferenceManifestV1 {
        schema: KF22_TPM2_PCR_REFERENCE_SCHEMA.to_owned(),
        issuer: KF22_TPM2_ISSUER.to_owned(),
        epoch: 1,
        issued_at_unix_ms: now - 1_000,
        expires_at_unix_ms: now + 60_000,
        allowed_pcr_snapshot_sha256: vec![sha256_hex(&pcr_snapshot)],
    };
    let pcr_manifest_bytes = serde_json::to_vec(&pcr_manifest).unwrap();
    let pcr_manifest_signature = pcr_reference_key
        .sign("kf22-pcr-reference", &pcr_manifest_bytes)
        .to_json_pretty();
    let enrollment_root = format!(
        "[policy]\nmode = \"enforce\"\nrevoked_keys = []\n\n[roles]\ntpm-ak-enrollment = [\"kf22-swtpm-enrollment\"]\n\n[[key]]\nid = \"kf22-swtpm-enrollment\"\npublic_key = \"{}\"\n",
        enrollment_key.public_key_hex()
    );
    let pcr_reference_root = format!(
        "[policy]\nmode = \"enforce\"\nrevoked_keys = []\n\n[roles]\ntpm-pcr-reference-values = [\"kf22-pcr-reference\"]\n\n[[key]]\nid = \"kf22-pcr-reference\"\npublic_key = \"{}\"\n",
        pcr_reference_key.public_key_hex()
    );

    let binary_path = std::path::PathBuf::from(&checkquote);
    let binary_sha = sha256_hex(&fs::read(&binary_path).unwrap());
    let verifier = Tpm2ToolsEvidenceVerifier::new(
        Tpm2ToolsEvidenceVerifierConfig {
            checkquote_binary: binary_path,
            checkquote_binary_sha256: binary_sha,
            issuer: KF22_TPM2_ISSUER.to_owned(),
            verifier_version: "tpm2-tools-5.7.0".to_owned(),
            evidence_ttl_ms: 30_000,
            minimum_enrollment_manifest_epoch: 1,
            minimum_pcr_manifest_epoch: 1,
        },
        &manifest_bytes,
        &manifest_signature,
        &enrollment_root,
        &pcr_manifest_bytes,
        &pcr_manifest_signature,
        &pcr_reference_root,
    )
    .unwrap();

    let event_log = fs::read(required_env("KF22_TPM2_EVENT_LOG_PATH")).unwrap();
    let quote = Tpm2QuoteEvidenceV2 {
        schema: KF22_TPM2_EVIDENCE_SCHEMA.to_owned(),
        ak_public_pem: String::from_utf8(ak_pem.clone()).unwrap(),
        boot_session_id_hex: boot_session_id_hex.clone(),
        quote_message_hex: to_hex(&quote_message),
        quote_signature_hex: to_hex(&quote_signature),
        pcr_snapshot_hex: to_hex(&pcr_snapshot),
        event_log_base64: base64::engine::general_purpose::STANDARD.encode(&event_log),
        issued_at_unix_ms,
    };
    let request = RuntimeNativeHostEvidenceRequest {
        authority_key: "kf22-swtpm-authority".to_owned(),
        node_id: "kf22-swtpm-node".to_owned(),
        identity_epoch: 1,
        challenge_nonce: "77".repeat(16),
        serving_key_id: "kf22-swtpm-serving-key".to_owned(),
        serving_public_key_sha256: "88".repeat(32),
        expected_host_identity_issuer: KF22_TPM2_ISSUER.to_owned(),
        expected_host_identity_sha256: identity_digest(&ak_pem),
        now_unix_ms: now,
        deadline_unix_ms: now + 4_500,
    };
    let proof = quote.canonical_bytes().unwrap();
    let claims = verifier
        .verify(
            RuntimeNativeHostEvidence {
                bytes: proof.clone(),
            },
            request.clone(),
        )
        .await
        .unwrap();
    assert_eq!(claims.provider_id, "tpm2");
    assert_eq!(claims.evidence_format, "tpm2-quote-envelope/v2");
    assert_ne!(
        claims.runtime_measurement_sha256,
        sha256_hex(&pcr_snapshot),
        "the receipt digest commits to PCR snapshot and replayed event log"
    );
    assert!(
        claims.verifier_id.contains("/sha256:"),
        "durable verifier provenance must identify the pinned executable digest"
    );
    assert!(claims.verifier_version.contains("+a1-p1"));
    assert!(
        !claims.hardware_backed,
        "swtpm evidence must not be promoted to hardware-backed trust"
    );

    let mut replayed = request;
    replayed.challenge_nonce = "99".repeat(16);
    assert!(
        verifier
            .verify(RuntimeNativeHostEvidence { bytes: proof }, replayed)
            .await
            .is_err(),
        "a quote for a different challenge nonce must fail"
    );
}
