use super::key_provider::KeyProvider;
use crate::manifest::ReleaseSignature;
use ring::signature::{UnparsedPublicKey, ED25519};

/// Ed25519-only release signature verifier. Digest-only and HMAC-style
/// signatures are intentionally unsupported for release authorization.
pub struct SignatureVerifier;

impl SignatureVerifier {
    pub fn verify_signature(
        provider: &dyn KeyProvider,
        signature: &ReleaseSignature,
        payload: &[u8],
    ) -> bool {
        if !signature.algorithm.eq_ignore_ascii_case("ed25519") {
            return false;
        }
        let Some(public_key) = provider.get_public_key(&signature.key_id) else {
            return false;
        };
        if !public_key.algorithm.eq_ignore_ascii_case("ed25519") || public_key.key_bytes.len() != 32
        {
            return false;
        }
        let Some(signature_bytes) = decode_hex(&signature.signature_hex) else {
            return false;
        };
        if signature_bytes.len() != 64 {
            return false;
        }
        UnparsedPublicKey::new(&ED25519, &public_key.key_bytes)
            .verify(payload, &signature_bytes)
            .is_ok()
    }
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect()
}
