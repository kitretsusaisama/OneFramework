//! mTLS transport adapter for a protected KF23 HPKE recipient key agent.
//!
//! This client never stores or operates on the recipient private key. The
//! remote agent is responsible for RFC 9180 HPKE, protected key storage, signed
//! grant verification, and durable one-time replay/fencing enforcement. The
//! response is exactly one KELSA DEK; no fallback transport or plaintext mode
//! exists.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use eghil_foundation::BoxFuture;
use eghil_integrity::artifact::ArtifactKey;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::hpke_key_agent_server::KeyAgentOpenRequestV1;
use crate::secure_artifact::{ArtifactHpkeOpenContext, ArtifactHpkeOpener, SecureArtifactError};

const KEY_AGENT_RESPONSE_MEDIA_TYPE: &str = "application/vnd.kelson.kf23.dek";
const KEY_AGENT_ROUTE_MEDIA_TYPE: &str = "application/json";
const KEY_AGENT_REQUEST_SCHEMA: &str = crate::hpke_key_agent_server::KF23_KEY_AGENT_REQUEST_SCHEMA;
/// One fixed RFC 9180 suite per KF23 profile; the service must reject all
/// alternate or client-selected suite identifiers.
const KF23_HPKE_SUITE_ID: &str = "DHKEM(X25519,HKDF-SHA256)/HKDF-SHA256/AES-128-GCM";
const KF23_HPKE_MODE: &str = "base";
const KEY_AGENT_MAX_REQUEST_BYTES: usize = 32 * 1024;
const KEY_AGENT_DEK_BYTES: usize = 32;
const KEY_AGENT_MAX_TIMEOUT: Duration = Duration::from_secs(60);

/// PEM material is supplied by the host's secret/certificate manager. Debug
/// deliberately redacts the client identity (which contains a private key)
/// and trust anchor bytes.
pub struct MtlsArtifactHpkeOpenerConfig {
    pub endpoint: String,
    pub client_identity_pem: Vec<u8>,
    pub trust_anchor_pem: Vec<u8>,
    pub timeout: Duration,
}

impl Drop for MtlsArtifactHpkeOpenerConfig {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.client_identity_pem.zeroize();
        self.trust_anchor_pem.zeroize();
    }
}

impl std::fmt::Debug for MtlsArtifactHpkeOpenerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MtlsArtifactHpkeOpenerConfig")
            .field("endpoint", &"[REDACTED]")
            .field("client_identity_pem", &"[REDACTED]")
            .field("trust_anchor_pem", &"[REDACTED]")
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Production mTLS client for the external protected HPKE key-agent service.
/// The URL must be an HTTPS endpoint with a dedicated CA trust anchor and a
/// client certificate/private-key identity. Redirects and ambient proxies are
/// disabled so credentials cannot be forwarded to another origin.
pub struct MtlsArtifactHpkeOpener {
    client: reqwest::Client,
    endpoint: reqwest::Url,
}

impl std::fmt::Debug for MtlsArtifactHpkeOpener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MtlsArtifactHpkeOpener")
            .field("endpoint_host", &self.endpoint.host_str())
            .field("endpoint_path", &"[REDACTED]")
            .field("client", &"[REDACTED]")
            .finish()
    }
}

impl MtlsArtifactHpkeOpener {
    pub fn new(config: MtlsArtifactHpkeOpenerConfig) -> Result<Self, SecureArtifactError> {
        let endpoint = validate_endpoint(&config.endpoint)?;
        if config.client_identity_pem.is_empty()
            || config.client_identity_pem.len() > 128 * 1024
            || config.trust_anchor_pem.is_empty()
            || config.trust_anchor_pem.len() > 128 * 1024
            || config.timeout.is_zero()
            || config.timeout > KEY_AGENT_MAX_TIMEOUT
        {
            return Err(SecureArtifactError::KeyAgentConfigurationInvalid);
        }

        let identity = reqwest::Identity::from_pem(&config.client_identity_pem)
            .map_err(|_| SecureArtifactError::KeyAgentConfigurationInvalid)?;
        let trust_anchor = reqwest::Certificate::from_pem(&config.trust_anchor_pem)
            .map_err(|_| SecureArtifactError::KeyAgentConfigurationInvalid)?;

        let client = reqwest::Client::builder()
            .https_only(true)
            .tls_built_in_root_certs(false)
            .add_root_certificate(trust_anchor)
            .identity(identity)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(config.timeout)
            .timeout(config.timeout)
            .no_proxy()
            .build()
            .map_err(|_| SecureArtifactError::KeyAgentConfigurationInvalid)?;

        Ok(Self { client, endpoint })
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut encoded = String::with_capacity(64);
    for byte in digest {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

fn validate_endpoint(value: &str) -> Result<reqwest::Url, SecureArtifactError> {
    let endpoint = reqwest::Url::parse(value)
        .map_err(|_| SecureArtifactError::KeyAgentConfigurationInvalid)?;
    if endpoint.scheme() != "https"
        || endpoint.host_str().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err(SecureArtifactError::KeyAgentConfigurationInvalid);
    }
    Ok(endpoint)
}

impl ArtifactHpkeOpener for MtlsArtifactHpkeOpener {
    fn open<'a>(
        &'a self,
        context: ArtifactHpkeOpenContext<'a>,
    ) -> BoxFuture<'a, Result<ArtifactKey, SecureArtifactError>> {
        Box::pin(async move {
            let request = context.request;
            let grant = context.grant;
            let envelope = context.envelope;

            // The authorizer/grant gate validates these bindings before this
            // call. Repeat the critical local comparisons at the transport
            // boundary to prevent future callers bypassing the orchestration.
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| SecureArtifactError::KeyAgentRejected)?
                .as_secs();
            let aad_digest = hex_sha256(context.aad);
            if context.info != crate::secure_artifact::KF23_HPKE_INFO
                || grant.grant_id.is_empty()
                || grant.grant_id.len() > 256
                || !grant.grant_id.bytes().all(|byte| {
                    matches!(
                        byte,
                        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.'
                    )
                })
                || grant.signed_capability.as_bytes().is_empty()
                || grant.signed_capability.as_bytes().len()
                    > crate::secure_artifact::SignedArtifactReleaseCapability::MAX_BYTES
                || grant.issued_at_unix_seconds > now.saturating_add(5)
                || grant.expires_at_unix_seconds <= now
                || grant.expires_at_unix_seconds <= grant.issued_at_unix_seconds
                || grant
                    .expires_at_unix_seconds
                    .saturating_sub(grant.issued_at_unix_seconds)
                    > 300
                || grant.challenge_id != request.challenge_id
                || grant.host_identity_sha256 != request.host_identity_sha256
                || grant.evidence_receipt_id != request.evidence_receipt_id
                || grant.tenant_id != request.tenant_id
                || grant.artifact_id != request.artifact_id
                || grant.release_id != request.release_id
                || grant.recipient_public_key_sha256 != request.recipient_public_key_sha256
                || grant.recipient_public_key_sha256 != envelope.recipient_public_key_sha256
                || grant.envelope_sha256 != request.envelope_sha256
                || grant.envelope_sha256 != envelope.envelope_sha256
                || envelope.calculate_digest() != envelope.envelope_sha256
                || envelope.encapsulated_key.len() != 32
                || envelope.ciphertext.len() != 48
                || envelope.aad_sha256 != aad_digest
                || grant.runtime_generation != request.runtime_generation
                || !grant.single_use
                || grant.fencing_token == 0
                || grant.policy_epoch == 0
            {
                return Err(SecureArtifactError::KeyAgentRejected);
            }

            let payload = KeyAgentOpenRequestV1 {
                schema: KEY_AGENT_REQUEST_SCHEMA.to_owned(),
                hpke_suite: KF23_HPKE_SUITE_ID.to_owned(),
                hpke_mode: KF23_HPKE_MODE.to_owned(),
                grant_id: grant.grant_id.clone(),
                signed_capability_b64: BASE64_STANDARD.encode(grant.signed_capability.as_bytes()),
                challenge_id: grant.challenge_id.clone(),
                host_identity_sha256: grant.host_identity_sha256.clone(),
                evidence_receipt_id: grant.evidence_receipt_id.clone(),
                tenant_id: grant.tenant_id.clone(),
                artifact_id: grant.artifact_id.clone(),
                release_id: grant.release_id.clone(),
                recipient_public_key_sha256: grant.recipient_public_key_sha256.clone(),
                envelope_sha256: grant.envelope_sha256.clone(),
                runtime_generation: grant.runtime_generation,
                fencing_token: grant.fencing_token,
                policy_epoch: grant.policy_epoch,
                grant_issued_at_unix_seconds: grant.issued_at_unix_seconds,
                grant_expires_at_unix_seconds: grant.expires_at_unix_seconds,
                single_use: grant.single_use,
                recipient_key_id: envelope.recipient_key_id.clone(),
                encapsulated_key_b64: BASE64_STANDARD.encode(&envelope.encapsulated_key),
                ciphertext_b64: BASE64_STANDARD.encode(&envelope.ciphertext),
                hpke_info_b64: BASE64_STANDARD.encode(context.info),
                aad_b64: BASE64_STANDARD.encode(context.aad),
            };
            let body =
                serde_json::to_vec(&payload).map_err(|_| SecureArtifactError::KeyAgentRejected)?;
            if body.is_empty() || body.len() > KEY_AGENT_MAX_REQUEST_BYTES {
                return Err(SecureArtifactError::KeyAgentRejected);
            }

            let mut response = self
                .client
                .post(self.endpoint.clone())
                .header(reqwest::header::CONTENT_TYPE, KEY_AGENT_ROUTE_MEDIA_TYPE)
                .header(reqwest::header::ACCEPT, KEY_AGENT_RESPONSE_MEDIA_TYPE)
                .header(reqwest::header::ACCEPT_ENCODING, "identity")
                .header("x-kf23-grant-id", &grant.grant_id)
                .body(body)
                .send()
                .await
                .map_err(|_| SecureArtifactError::KeyAgentUnavailable)?;

            if response.status() != reqwest::StatusCode::OK
                || response.content_length() != Some(KEY_AGENT_DEK_BYTES as u64)
                || response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    != Some(KEY_AGENT_RESPONSE_MEDIA_TYPE)
                || response
                    .headers()
                    .get("x-kf23-grant-id")
                    .and_then(|value| value.to_str().ok())
                    != Some(grant.grant_id.as_str())
                || response
                    .headers()
                    .get("x-kf23-envelope-sha256")
                    .and_then(|value| value.to_str().ok())
                    != Some(envelope.envelope_sha256.as_str())
                || response
                    .headers()
                    .get(reqwest::header::CONTENT_ENCODING)
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value != "identity")
            {
                return Err(SecureArtifactError::KeyAgentRejected);
            }

            // Read no more than one fixed-size DEK. Content-Length is checked
            // first, but the running bound also protects against a malformed
            // or non-conforming peer that streams more than it declared.
            let mut key_bytes = Zeroizing::new(Vec::with_capacity(KEY_AGENT_DEK_BYTES));
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| SecureArtifactError::KeyAgentUnavailable)?
            {
                if key_bytes.len().saturating_add(chunk.len()) > KEY_AGENT_DEK_BYTES {
                    return Err(SecureArtifactError::KeyAgentRejected);
                }
                key_bytes.extend_from_slice(&chunk);
            }
            if key_bytes.len() != KEY_AGENT_DEK_BYTES {
                return Err(SecureArtifactError::KeyAgentRejected);
            }

            ArtifactKey::from_bytes(&key_bytes).map_err(|_| SecureArtifactError::KeyAgentRejected)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_requires_https_without_credentials_query_or_fragment() {
        assert!(validate_endpoint("https://key-agent.internal/v1/hpke/open").is_ok());
        assert_eq!(
            validate_endpoint("http://key-agent.internal/v1/hpke/open"),
            Err(SecureArtifactError::KeyAgentConfigurationInvalid)
        );
        assert_eq!(
            validate_endpoint("https://user:secret@key-agent.internal/v1/hpke/open"),
            Err(SecureArtifactError::KeyAgentConfigurationInvalid)
        );
        assert_eq!(
            validate_endpoint("https://key-agent.internal/v1/hpke/open?debug=true"),
            Err(SecureArtifactError::KeyAgentConfigurationInvalid)
        );
        assert_eq!(
            validate_endpoint("https://key-agent.internal/v1/hpke/open#fragment"),
            Err(SecureArtifactError::KeyAgentConfigurationInvalid)
        );
    }

    #[test]
    fn key_agent_config_debug_redacts_client_and_trust_material() {
        let config = MtlsArtifactHpkeOpenerConfig {
            endpoint: "https://key-agent.internal/v1/hpke/open".into(),
            client_identity_pem: b"PRIVATE-IDENTITY-SENTINEL".to_vec(),
            trust_anchor_pem: b"TRUST-ANCHOR-SENTINEL".to_vec(),
            timeout: Duration::from_secs(5),
        };
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("PRIVATE-IDENTITY-SENTINEL"));
        assert!(!rendered.contains("TRUST-ANCHOR-SENTINEL"));
        assert!(rendered.contains("REDACTED"));
    }
}
