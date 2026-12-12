use crate::manifest::ReleaseSignature;
use eghil_integrity::signature::SigningKey;

/// Signing boundary implemented by a remote KMS/HSM or isolated signer
/// process. The build worker receives only the signature bytes, never key
/// material. Implementations must authorize `key_id` and audit every request.
pub trait ExternalEd25519Signer: Send + Sync {
    fn sign_ed25519(&self, key_id: &str, payload: &[u8]) -> Result<String, String>;
}

/// Release signer adapters. Local-key methods are suitable for fixtures and
/// explicitly isolated signer processes; production CI should use
/// `sign_with_external_provider` so private keys never enter the build worker.
pub struct Signer;

impl Signer {
    /// Sign with a local Ed25519 key. Do not load production private keys into
    /// ordinary build jobs.
    pub fn sign_ed25519(
        key_id: &str,
        signing_key: &SigningKey,
        payload: &[u8],
    ) -> ReleaseSignature {
        let envelope = signing_key.sign(key_id, payload);
        ReleaseSignature {
            key_id: envelope.key_id,
            algorithm: envelope.alg,
            signature_hex: envelope.sig,
            role: None,
        }
    }

    pub fn sign_ed25519_for_role(
        key_id: &str,
        role: &str,
        signing_key: &SigningKey,
        payload: &[u8],
    ) -> Result<ReleaseSignature, String> {
        if role.trim().is_empty() {
            return Err("signature role must not be empty".into());
        }
        let mut signature = Self::sign_ed25519(key_id, signing_key, payload);
        signature.role = Some(role.to_string());
        Ok(signature)
    }

    /// Ask an external signer to sign a role-bound manifest payload. Returned
    /// bytes are validated before they can enter a release manifest.
    pub fn sign_with_external_provider(
        key_id: &str,
        role: &str,
        provider: &dyn ExternalEd25519Signer,
        payload: &[u8],
    ) -> Result<ReleaseSignature, String> {
        if key_id.trim().is_empty() || role.trim().is_empty() {
            return Err("key id and signature role must not be empty".into());
        }
        let signature_hex = provider.sign_ed25519(key_id, payload)?;
        let bytes = decode_hex(&signature_hex)
            .ok_or_else(|| "external signer returned non-hex signature bytes".to_string())?;
        if bytes.len() != 64 {
            return Err(format!(
                "external signer returned {} bytes; Ed25519 requires 64",
                bytes.len()
            ));
        }
        Ok(ReleaseSignature {
            key_id: key_id.to_string(),
            algorithm: "ed25519".to_string(),
            signature_hex,
            role: Some(role.to_string()),
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSigner(SigningKey);
    impl ExternalEd25519Signer for TestSigner {
        fn sign_ed25519(&self, key_id: &str, payload: &[u8]) -> Result<String, String> {
            Ok(self.0.sign(key_id, payload).sig)
        }
    }

    #[test]
    fn external_signer_produces_role_scoped_ed25519_signature_without_exporting_key() {
        let key = SigningKey::from_seed(&[91u8; 32]).unwrap();
        let provider = TestSigner(key);
        let result =
            Signer::sign_with_external_provider("release-key", "release", &provider, b"payload")
                .unwrap();
        assert_eq!(result.key_id, "release-key");
        assert_eq!(result.role.as_deref(), Some("release"));
        assert_eq!(result.algorithm, "ed25519");
        assert_eq!(result.signature_hex.len(), 128);
    }

    #[test]
    fn external_signer_malformed_output_is_rejected() {
        struct BadSigner;
        impl ExternalEd25519Signer for BadSigner {
            fn sign_ed25519(&self, _: &str, _: &[u8]) -> Result<String, String> {
                Ok("00".into())
            }
        }
        assert!(Signer::sign_with_external_provider(
            "release-key",
            "release",
            &BadSigner,
            b"payload"
        )
        .is_err());
    }
}
