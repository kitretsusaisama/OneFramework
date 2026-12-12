//! KF23 protected key-agent authorization and HPKE service core.
//!
//! This module is deliberately a transport-independent server boundary. The
//! HTTP listener must pass a peer identity produced by successful mTLS
//! certificate validation; it must never populate that identity from request
//! headers or JSON. Production construction requires a pinned enforcing trust
//! root, a durable replay/fencing ledger and a protected RFC 9180 provider.

use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use eghil_foundation::BoxFuture;
use eghil_integrity::signature::{SignatureEnvelope, TrustPolicyMode, TrustRoot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::secure_artifact::KF23_HPKE_INFO;

pub use eghil_contracts::key_agent::{
    validate_hpke_key_lifecycle_command, ArtifactHpkeKeyLifecycleAdmin, ArtifactKeyAgentAudit,
    ArtifactKeyAgentGrantRegistrar, ArtifactKeyAgentReplayLedger,
    ArtifactReleaseCapabilityClaimsV1, HpkeKeyLifecycleCommand, HpkeKeyLifecycleMutation,
    HpkeKeyLifecycleReceipt, KeyAgentAuditEvent, KeyAgentAuditOutcome,
    KeyAgentPeerIdentityResolver, KeyAgentPeerScope, KeyAgentServiceError,
    ResolvedKeyAgentPeerIdentity, KF23_KEY_AGENT_AUDIENCE, KF23_KEY_AGENT_CAPABILITY_SCHEMA,
    KF23_KEY_AGENT_HPKE_SUITE,
};

pub const KF23_KEY_AGENT_SIGNATURE_ROLE: &str = "artifact-key-release";
pub const KF23_KEY_AGENT_REQUEST_SCHEMA: &str = "eghil.kf23.hpke-open.request.v1";
const MAX_REQUEST_BYTES: usize = 32 * 1024;
const MAX_CAPABILITY_BYTES: usize = 16 * 1024;
const MAX_AAD_BYTES: usize = 2_100;
const MAX_GRANT_TTL_SECONDS: u64 = 300;
pub const KF23_KEY_AGENT_DEK_BYTES: usize = 32;
const ENC_BYTES: usize = 32;
const CIPHERTEXT_BYTES: usize = 48;

/// Request DTO shared by the mTLS client/server wire contract. Unknown fields
/// are rejected; the request is also required to be in canonical JSON form.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyAgentOpenRequestV1 {
    pub schema: String,
    pub hpke_suite: String,
    pub hpke_mode: String,
    pub grant_id: String,
    pub signed_capability_b64: String,
    pub challenge_id: String,
    pub host_identity_sha256: String,
    pub evidence_receipt_id: String,
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub recipient_public_key_sha256: String,
    pub envelope_sha256: String,
    pub runtime_generation: u64,
    pub fencing_token: u64,
    pub policy_epoch: u64,
    pub grant_issued_at_unix_seconds: u64,
    pub grant_expires_at_unix_seconds: u64,
    pub single_use: bool,
    pub recipient_key_id: String,
    pub encapsulated_key_b64: String,
    pub ciphertext_b64: String,
    pub hpke_info_b64: String,
    pub aad_b64: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedArtifactReleaseCapabilityV1 {
    schema: String,
    claims: ArtifactReleaseCapabilityClaimsV1,
    signature: SignatureEnvelope,
}

/// Serialize and sign the canonical capability envelope used by the agent.
/// This function only creates bytes in the caller's process; it does not
/// persist a grant or perform KF20/KF21/KF22 verification. Direct callers must
/// not expose the returned bytes until those checks and durable grant commit
/// have succeeded. Prefer `register_and_sign_artifact_release_capability_v1`,
/// which persists the exact claims before returning the signed bytes.
pub fn sign_artifact_release_capability_v1(
    claims: ArtifactReleaseCapabilityClaimsV1,
    key_id: &str,
    signing_key: &eghil_integrity::signature::SigningKey,
    now_unix_seconds: u64,
) -> Result<Vec<u8>, KeyAgentServiceError> {
    if key_id.is_empty()
        || key_id.len() > 128
        || key_id.chars().any(char::is_control)
        || claims.schema != KF23_KEY_AGENT_CAPABILITY_SCHEMA
        || claims.audience != KF23_KEY_AGENT_AUDIENCE
        || !valid_identifier(&claims.issuer, 256)
        || !valid_identifier(&claims.jti, 256)
        || !valid_identifier(&claims.grant_id, 256)
        || !valid_identifier(&claims.challenge_id, 256)
        || !valid_identifier(&claims.evidence_receipt_id, 512)
        || !valid_identifier(&claims.tenant_id, 512)
        || !valid_identifier(&claims.artifact_id, 512)
        || !valid_identifier(&claims.release_id, 512)
        || !valid_identifier(&claims.recipient_key_id, 512)
        || claims.runtime_generation == 0
        || claims.fencing_token == 0
        || claims.policy_epoch == 0
        || !claims.single_use
        || claims.hpke_suite != KF23_KEY_AGENT_HPKE_SUITE
        || claims.hpke_mode != "base"
        || !is_sha256(&claims.host_identity_sha256)
        || !is_sha256(&claims.client_certificate_sha256)
        || !is_sha256(&claims.recipient_public_key_sha256)
        || !is_sha256(&claims.envelope_sha256)
        || !is_sha256(&claims.aad_sha256)
        || claims.issued_at_unix_seconds > now_unix_seconds.saturating_add(5)
        || claims.expires_at_unix_seconds <= now_unix_seconds
        || claims.expires_at_unix_seconds <= claims.issued_at_unix_seconds
        || claims
            .expires_at_unix_seconds
            .saturating_sub(claims.issued_at_unix_seconds)
            > MAX_GRANT_TTL_SECONDS
    {
        return Err(KeyAgentServiceError::BindingRejected);
    }
    let claims_bytes =
        serde_json::to_vec(&claims).map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
    let signed = SignedArtifactReleaseCapabilityV1 {
        schema: KF23_KEY_AGENT_CAPABILITY_SCHEMA.into(),
        claims,
        signature: signing_key.sign(key_id, &claims_bytes),
    };
    serde_json::to_vec(&signed).map_err(|_| KeyAgentServiceError::CapabilityRejected)
}

/// Constructed only by the server's successful mTLS authentication layer.
/// Its constructor is crate-private to prevent application callers from
/// turning untrusted HTTP fields into authenticated peer identity.
#[derive(Clone, Debug)]
pub struct AuthenticatedKeyAgentPeer {
    client_certificate_sha256: String,
    host_identity_sha256: String,
    authority_key: String,
    node_id: String,
}

impl AuthenticatedKeyAgentPeer {
    /// Constructs a peer only from a certificate the TLS layer already verified.
    ///
    /// Reachable from `hpke_key_agent_listener`, which is gated on
    /// `key-agent-server`. This module is gated on `encrypted-artifacts`, so a
    /// build with artifacts-but-no-listener compiles this function with no
    /// caller. That is a feature-graph artifact, not dead code, so it is
    /// annotated here rather than deleted — deleting it would break the
    /// listener that does need it.
    #[cfg_attr(not(feature = "key-agent-server"), allow(dead_code))]
    pub(crate) fn from_verified_mtls(
        client_certificate_sha256: String,
        identity: ResolvedKeyAgentPeerIdentity,
    ) -> Result<Self, KeyAgentServiceError> {
        if !is_sha256(&client_certificate_sha256)
            || !is_sha256(&identity.host_identity_sha256)
            || !valid_identifier(&identity.authority_key, 160)
            || !valid_identifier(&identity.node_id, 128)
        {
            return Err(KeyAgentServiceError::UnauthenticatedPeer);
        }
        Ok(Self {
            client_certificate_sha256,
            host_identity_sha256: identity.host_identity_sha256,
            authority_key: identity.authority_key,
            node_id: identity.node_id,
        })
    }

    pub fn client_certificate_sha256(&self) -> &str {
        &self.client_certificate_sha256
    }

    pub fn host_identity_sha256(&self) -> &str {
        &self.host_identity_sha256
    }

    pub fn authority_key(&self) -> &str {
        &self.authority_key
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Project the verified peer's identifiers for the persistence port. The
    /// projection is not itself proof of authentication; callers must retain
    /// this method's precondition that `self` came from successful mTLS.
    pub fn scope(&self) -> Result<KeyAgentPeerScope, KeyAgentServiceError> {
        // Revalidate at the contract boundary and propagate failure rather
        // than turning an invariant regression into a process panic.
        KeyAgentPeerScope::new(
            self.client_certificate_sha256.clone(),
            self.host_identity_sha256.clone(),
            self.authority_key.clone(),
            self.node_id.clone(),
        )
    }
}

/// Persist the exact canonical claims before making the signed capability
/// visible. The KF20 challenge is the stable idempotency key. On process
/// restart, an exact-intent retry re-signs the stored claims (not newly
/// generated per-attempt jti/grant/timestamps) and can recover an uncertain
/// commit without minting a second grant.
pub async fn register_and_sign_artifact_release_capability_v1(
    registrar: &dyn ArtifactKeyAgentGrantRegistrar,
    claims: ArtifactReleaseCapabilityClaimsV1,
    key_id: &str,
    signing_key: &eghil_integrity::signature::SigningKey,
    now_unix_seconds: u64,
) -> Result<Vec<u8>, KeyAgentServiceError> {
    // Validate caller input before it can create a durable reservation. This
    // signature is intentionally discarded and is never exposed pre-commit.
    let _ =
        sign_artifact_release_capability_v1(claims.clone(), key_id, signing_key, now_unix_seconds)?;
    let registered_claims = registrar.register_issued_grant(&claims).await?;
    sign_artifact_release_capability_v1(registered_claims, key_id, signing_key, now_unix_seconds)
}

/// Protected RFC 9180 implementation. The recipient private key must remain
/// inside the HSM/TEE or another approved protected key boundary. Implementors
/// must resolve `recipient_key_id`, compare its enrolled public-key digest to
/// `recipient_public_key_sha256`, use the pinned suite and return exactly one
/// zeroizing 32-byte DEK.
pub trait ArtifactHpkeRecipientKeyProvider: Send + Sync {
    fn open<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
        recipient_key_id: &'a str,
        recipient_public_key_sha256: &'a str,
        encapsulated_key: &'a [u8],
        ciphertext: &'a [u8],
        info: &'a [u8],
        aad: &'a [u8],
    ) -> BoxFuture<'a, Result<Zeroizing<[u8; KF23_KEY_AGENT_DEK_BYTES]>, KeyAgentServiceError>>;
}

/// The returned key has no Debug or serialization implementation. A concrete
/// HTTP writer must expose only these bytes as the fixed-size response body and
/// drop this value immediately after the transport has accepted the body.
pub struct KeyAgentOpenResult(Zeroizing<[u8; KF23_KEY_AGENT_DEK_BYTES]>);

impl KeyAgentOpenResult {
    pub fn as_bytes(&self) -> &[u8; KF23_KEY_AGENT_DEK_BYTES] {
        &self.0
    }
}

pub struct ArtifactKeyAgentService {
    issuer: String,
    trust_root: RwLock<TrustRoot>,
    recipient_keys: Arc<dyn ArtifactHpkeRecipientKeyProvider>,
    replay_ledger: Arc<dyn ArtifactKeyAgentReplayLedger>,
    audit: Arc<dyn ArtifactKeyAgentAudit>,
}

impl ArtifactKeyAgentService {
    pub fn new(
        issuer: String,
        trust_root_raw: &str,
        recipient_keys: Arc<dyn ArtifactHpkeRecipientKeyProvider>,
        replay_ledger: Arc<dyn ArtifactKeyAgentReplayLedger>,
        audit: Arc<dyn ArtifactKeyAgentAudit>,
    ) -> Result<Self, KeyAgentServiceError> {
        if issuer.trim().is_empty() || issuer.len() > 256 || issuer.chars().any(char::is_control) {
            return Err(KeyAgentServiceError::ConfigurationInvalid);
        }
        let trust_root = TrustRoot::from_toml(trust_root_raw)
            .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
        if trust_root.policy_mode() != TrustPolicyMode::Enforce
            || !trust_root.has_usable_key_for_role(KF23_KEY_AGENT_SIGNATURE_ROLE)
        {
            return Err(KeyAgentServiceError::ConfigurationInvalid);
        }
        Ok(Self {
            issuer,
            trust_root: RwLock::new(trust_root),
            recipient_keys,
            replay_ledger,
            audit,
        })
    }

    /// Atomically install a strictly newer signing trust root. This supports
    /// the staged rotation protocol: first distribute an overlap root containing
    /// both old and new keys; switch the issuer to the new key; then install a
    /// later root that explicitly revokes the old key. Trust-root rollback,
    /// silent key removal and key-ID rebinding are rejected.
    pub fn reload_trust_root(&self, trust_root_raw: &str) -> Result<u64, KeyAgentServiceError> {
        let candidate = TrustRoot::from_toml(trust_root_raw)
            .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
        if candidate.policy_mode() != TrustPolicyMode::Enforce
            || !candidate.has_usable_key_for_role(KF23_KEY_AGENT_SIGNATURE_ROLE)
        {
            return Err(KeyAgentServiceError::ConfigurationInvalid);
        }
        let mut current = self
            .trust_root
            .write()
            .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
        if !current.permits_successor(&candidate, KF23_KEY_AGENT_SIGNATURE_ROLE) {
            return Err(KeyAgentServiceError::ConfigurationInvalid);
        }
        let epoch = candidate.epoch();
        *current = candidate;
        Ok(epoch)
    }

    /// Report the currently installed trust-root generation for readiness and
    /// control-plane reconciliation. A poisoned lock is a service failure.
    pub fn trust_root_epoch(&self) -> Result<u64, KeyAgentServiceError> {
        self.trust_root
            .read()
            .map(|root| root.epoch())
            .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)
    }

    /// Parse and execute one key-open request. `correlation_grant_id` is the
    /// separately parsed `x-kf23-grant-id` header; the HTTP listener must also
    /// enforce the route, media types and body limit before calling this API.
    pub fn open_json<'a>(
        &'a self,
        peer: &'a AuthenticatedKeyAgentPeer,
        correlation_grant_id: &'a str,
        body: &'a [u8],
    ) -> BoxFuture<'a, Result<KeyAgentOpenResult, KeyAgentServiceError>> {
        Box::pin(async move {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| KeyAgentServiceError::ClockUnavailable)?
                .as_secs();
            self.open_json_at(peer, correlation_grant_id, body, now)
                .await
        })
    }

    async fn open_json_at(
        &self,
        peer: &AuthenticatedKeyAgentPeer,
        correlation_grant_id: &str,
        body: &[u8],
        now: u64,
    ) -> Result<KeyAgentOpenResult, KeyAgentServiceError> {
        if body.is_empty() || body.len() > MAX_REQUEST_BYTES {
            return Err(KeyAgentServiceError::MalformedRequest);
        }
        let request: KeyAgentOpenRequestV1 =
            serde_json::from_slice(body).map_err(|_| KeyAgentServiceError::MalformedRequest)?;
        if serde_json::to_vec(&request).map_err(|_| KeyAgentServiceError::MalformedRequest)? != body
        {
            return Err(KeyAgentServiceError::MalformedRequest);
        }
        if !valid_identifier(correlation_grant_id, 256)
            || request.schema != KF23_KEY_AGENT_REQUEST_SCHEMA
            || request.hpke_suite != KF23_KEY_AGENT_HPKE_SUITE
            || request.hpke_mode != "base"
            || request.grant_id != correlation_grant_id
            || request.grant_id.is_empty()
            || request.grant_id.len() > 256
            || request.grant_id.chars().any(char::is_control)
            || !request.single_use
            || !is_sha256(&request.host_identity_sha256)
            || !is_sha256(&request.recipient_public_key_sha256)
            || !is_sha256(&request.envelope_sha256)
            || request.runtime_generation == 0
            || request.fencing_token == 0
            || request.policy_epoch == 0
            || !valid_identifier(&request.challenge_id, 256)
            || !valid_identifier(&request.evidence_receipt_id, 512)
            || !valid_identifier(&request.tenant_id, 512)
            || !valid_identifier(&request.artifact_id, 512)
            || !valid_identifier(&request.release_id, 512)
            || !valid_identifier(&request.recipient_key_id, 512)
        {
            return Err(KeyAgentServiceError::MalformedRequest);
        }

        let capability_bytes =
            decode_b64_bounded(&request.signed_capability_b64, MAX_CAPABILITY_BYTES)?;
        let signed = self.verify_capability(&capability_bytes)?;
        let claims = signed.claims;
        self.validate_claims(&claims, &request, peer, now)?;

        let encapsulated_key = decode_b64_exact(&request.encapsulated_key_b64, ENC_BYTES)?;
        let ciphertext = decode_b64_exact(&request.ciphertext_b64, CIPHERTEXT_BYTES)?;
        let info = decode_b64_bounded(&request.hpke_info_b64, 256)?;
        let aad = decode_b64_bounded(&request.aad_b64, MAX_AAD_BYTES)?;
        if info.as_slice() != KF23_HPKE_INFO {
            return Err(KeyAgentServiceError::BindingRejected);
        }
        let aad_sha256 = sha256_hex(&aad);
        if aad_sha256 != claims.aad_sha256
            || calculate_envelope_digest(
                &request.recipient_key_id,
                &request.recipient_public_key_sha256,
                &encapsulated_key,
                &ciphertext,
                &aad_sha256,
            ) != request.envelope_sha256
        {
            return Err(KeyAgentServiceError::BindingRejected);
        }

        // This is the irreversible point. The durable ledger must atomically
        // enforce unique jti/grant/challenge, current policy epoch, active
        // generation and monotonic fencing before HPKE key material is opened.
        // The ledger transaction also commits AuthorizationConsumed. Do not
        // split the audit into another transaction: a crash after consumption
        // but before a second audit commit would leave an unaudited spent grant.
        let peer_scope = peer.scope()?;
        self.replay_ledger
            .consume_once(&peer_scope, &claims)
            .await?;

        let dek = match self
            .recipient_keys
            .open(
                peer.authority_key(),
                peer.node_id(),
                &request.recipient_key_id,
                &request.recipient_public_key_sha256,
                &encapsulated_key,
                &ciphertext,
                &info,
                &aad,
            )
            .await
        {
            Ok(dek) => dek,
            Err(_) => {
                self.audit
                    .record(audit_event(
                        KeyAgentAuditOutcome::DecryptionRejected,
                        &claims,
                    ))
                    .await
                    .map_err(|_| KeyAgentServiceError::AuditUnavailable)?;
                return Err(KeyAgentServiceError::HpkeRejected);
            }
        };

        // Do not release a key if the outcome cannot be committed. Dropping
        // `dek` zeroizes it on this path.
        if let Err(error) = self
            .audit
            .record_success_if_current(
                &claims,
                audit_event(KeyAgentAuditOutcome::DecryptionSucceeded, &claims),
            )
            .await
        {
            // A credential, trust policy, activation generation or fence may
            // have changed after one-time consumption but before release. The
            // adapter's terminal check rejects success; record a rejected
            // terminal outcome independently and always withhold the DEK.
            let _ = self
                .audit
                .record(audit_event(
                    KeyAgentAuditOutcome::DecryptionRejected,
                    &claims,
                ))
                .await;
            return Err(error);
        }
        Ok(KeyAgentOpenResult(dek))
    }

    fn verify_capability(
        &self,
        capability_bytes: &[u8],
    ) -> Result<SignedArtifactReleaseCapabilityV1, KeyAgentServiceError> {
        if capability_bytes.is_empty() || capability_bytes.len() > MAX_CAPABILITY_BYTES {
            return Err(KeyAgentServiceError::CapabilityRejected);
        }
        let signed: SignedArtifactReleaseCapabilityV1 = serde_json::from_slice(capability_bytes)
            .map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
        if serde_json::to_vec(&signed).map_err(|_| KeyAgentServiceError::CapabilityRejected)?
            != capability_bytes
            || signed.schema != KF23_KEY_AGENT_CAPABILITY_SCHEMA
            || signed.claims.schema != KF23_KEY_AGENT_CAPABILITY_SCHEMA
        {
            return Err(KeyAgentServiceError::CapabilityRejected);
        }
        let trust_root = self
            .trust_root
            .read()
            .map_err(|_| KeyAgentServiceError::ConfigurationInvalid)?;
        if !trust_root
            .is_authorized_for_role(KF23_KEY_AGENT_SIGNATURE_ROLE, &signed.signature.key_id)
        {
            return Err(KeyAgentServiceError::CapabilityRejected);
        }
        let canonical_claims = serde_json::to_vec(&signed.claims)
            .map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
        signed
            .signature
            .verify(&trust_root, &canonical_claims)
            .map_err(|_| KeyAgentServiceError::CapabilityRejected)?;
        Ok(signed)
    }

    fn validate_claims(
        &self,
        claims: &ArtifactReleaseCapabilityClaimsV1,
        request: &KeyAgentOpenRequestV1,
        peer: &AuthenticatedKeyAgentPeer,
        now: u64,
    ) -> Result<(), KeyAgentServiceError> {
        if claims.schema != KF23_KEY_AGENT_CAPABILITY_SCHEMA
            || claims.issuer != self.issuer
            || claims.audience != KF23_KEY_AGENT_AUDIENCE
            || !valid_identifier(&claims.jti, 256)
            || claims.grant_id != request.grant_id
            || claims.challenge_id != request.challenge_id
            || claims.host_identity_sha256 != request.host_identity_sha256
            || claims.host_identity_sha256 != peer.host_identity_sha256
            || claims.client_certificate_sha256 != peer.client_certificate_sha256
            || claims.evidence_receipt_id != request.evidence_receipt_id
            || claims.tenant_id != request.tenant_id
            || claims.artifact_id != request.artifact_id
            || claims.release_id != request.release_id
            || claims.recipient_key_id != request.recipient_key_id
            || claims.recipient_public_key_sha256 != request.recipient_public_key_sha256
            || claims.envelope_sha256 != request.envelope_sha256
            || claims.runtime_generation != request.runtime_generation
            || claims.fencing_token != request.fencing_token
            || claims.policy_epoch != request.policy_epoch
            || claims.issued_at_unix_seconds != request.grant_issued_at_unix_seconds
            || claims.expires_at_unix_seconds != request.grant_expires_at_unix_seconds
            || claims.single_use != request.single_use
            || claims.hpke_suite != request.hpke_suite
            || claims.hpke_mode != request.hpke_mode
            || !is_sha256(&claims.host_identity_sha256)
            || !is_sha256(&claims.client_certificate_sha256)
            || !is_sha256(&claims.recipient_public_key_sha256)
            || !is_sha256(&claims.envelope_sha256)
            || !is_sha256(&claims.aad_sha256)
            || claims.issued_at_unix_seconds > now.saturating_add(5)
            || claims.expires_at_unix_seconds <= now
            || claims.expires_at_unix_seconds <= claims.issued_at_unix_seconds
            || claims
                .expires_at_unix_seconds
                .saturating_sub(claims.issued_at_unix_seconds)
                > MAX_GRANT_TTL_SECONDS
            || !claims.single_use
        {
            return Err(KeyAgentServiceError::BindingRejected);
        }
        Ok(())
    }
}

fn audit_event(
    outcome: KeyAgentAuditOutcome,
    claims: &ArtifactReleaseCapabilityClaimsV1,
) -> KeyAgentAuditEvent {
    KeyAgentAuditEvent {
        outcome,
        jti: claims.jti.clone(),
        grant_id: claims.grant_id.clone(),
        challenge_id: claims.challenge_id.clone(),
        host_identity_sha256: claims.host_identity_sha256.clone(),
        client_certificate_sha256: claims.client_certificate_sha256.clone(),
        evidence_receipt_id: claims.evidence_receipt_id.clone(),
        tenant_id: claims.tenant_id.clone(),
        artifact_id: claims.artifact_id.clone(),
        release_id: claims.release_id.clone(),
        recipient_key_id: claims.recipient_key_id.clone(),
        recipient_public_key_sha256: claims.recipient_public_key_sha256.clone(),
        envelope_sha256: claims.envelope_sha256.clone(),
        aad_sha256: claims.aad_sha256.clone(),
        runtime_generation: claims.runtime_generation,
        fencing_token: claims.fencing_token,
        policy_epoch: claims.policy_epoch,
    }
}

fn decode_b64_bounded(value: &str, max: usize) -> Result<Vec<u8>, KeyAgentServiceError> {
    if value.is_empty() || value.len() > max.saturating_mul(2) {
        return Err(KeyAgentServiceError::MalformedRequest);
    }
    let decoded = BASE64_STANDARD
        .decode(value)
        .map_err(|_| KeyAgentServiceError::MalformedRequest)?;
    if decoded.is_empty() || decoded.len() > max || BASE64_STANDARD.encode(&decoded) != value {
        return Err(KeyAgentServiceError::MalformedRequest);
    }
    Ok(decoded)
}

fn decode_b64_exact(value: &str, expected: usize) -> Result<Vec<u8>, KeyAgentServiceError> {
    let decoded = decode_b64_bounded(value, expected)?;
    if decoded.len() != expected {
        return Err(KeyAgentServiceError::MalformedRequest);
    }
    Ok(decoded)
}

fn valid_identifier(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut encoded = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

fn calculate_envelope_digest(
    recipient_key_id: &str,
    recipient_public_key_sha256: &str,
    encapsulated_key: &[u8],
    ciphertext: &[u8],
    aad_sha256: &str,
) -> String {
    let mut hash = Sha256::new();
    hash.update(b"EGHIL-KF23-HPKE-ENVELOPE-v1\0");
    for field in [
        recipient_key_id.as_bytes(),
        recipient_public_key_sha256.as_bytes(),
        encapsulated_key,
        ciphertext,
        aad_sha256.as_bytes(),
    ] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field);
    }
    let digest = hash.finalize();
    let mut encoded = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_integrity::signature::SigningKey;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    fn fixture_root(key: &SigningKey) -> String {
        format!(
            "[[key]]\nid = \"release-key\"\npublic_key = \"{}\"\n\n[policy]\nmode = \"enforce\"\n\n[roles]\nartifact-key-release = [\"release-key\"]\n",
            key.public_key_hex()
        )
    }

    fn claims() -> ArtifactReleaseCapabilityClaimsV1 {
        ArtifactReleaseCapabilityClaimsV1 {
            schema: KF23_KEY_AGENT_CAPABILITY_SCHEMA.into(),
            issuer: "eghil-release-authority".into(),
            audience: KF23_KEY_AGENT_AUDIENCE.into(),
            jti: "jti-0001".into(),
            grant_id: "grant-0001".into(),
            challenge_id: "challenge-0001".into(),
            host_identity_sha256: "a".repeat(64),
            client_certificate_sha256: "b".repeat(64),
            evidence_receipt_id: "evidence-0001".into(),
            tenant_id: "tenant-0001".into(),
            artifact_id: "artifact-0001".into(),
            release_id: "release-0001".into(),
            recipient_key_id: "recipient-0001".into(),
            recipient_public_key_sha256: "c".repeat(64),
            envelope_sha256: String::new(),
            aad_sha256: String::new(),
            runtime_generation: 7,
            fencing_token: 9,
            policy_epoch: 3,
            issued_at_unix_seconds: 1_800_000_000,
            expires_at_unix_seconds: 1_800_000_120,
            single_use: true,
            hpke_suite: KF23_KEY_AGENT_HPKE_SUITE.into(),
            hpke_mode: "base".into(),
        }
    }

    #[test]
    fn issuance_intent_survives_regenerated_identifiers_but_not_binding_changes() {
        let original = claims();
        let mut retry = original.clone();
        retry.jti = "jti-regenerated".into();
        retry.grant_id = "grant-regenerated".into();
        retry.issued_at_unix_seconds += 1;
        retry.expires_at_unix_seconds += 1;
        assert!(original.same_issuance_intent(&retry));

        retry.envelope_sha256 = "d".repeat(64);
        assert!(!original.same_issuance_intent(&retry));
        retry.envelope_sha256 = original.envelope_sha256.clone();
        retry.policy_epoch += 1;
        assert!(!original.same_issuance_intent(&retry));
    }

    struct MockProvider {
        calls: AtomicUsize,
    }

    impl ArtifactHpkeRecipientKeyProvider for MockProvider {
        fn open<'a>(
            &'a self,
            authority_key: &'a str,
            node_id: &'a str,
            _recipient_key_id: &'a str,
            recipient_public_key_sha256: &'a str,
            encapsulated_key: &'a [u8],
            ciphertext: &'a [u8],
            info: &'a [u8],
            _aad: &'a [u8],
        ) -> BoxFuture<'a, Result<Zeroizing<[u8; KF23_KEY_AGENT_DEK_BYTES]>, KeyAgentServiceError>>
        {
            Box::pin(async move {
                if authority_key != "authority-1"
                    || node_id != "node-1"
                    || encapsulated_key.len() != ENC_BYTES
                    || ciphertext.len() != CIPHERTEXT_BYTES
                    || info != KF23_HPKE_INFO
                    || recipient_public_key_sha256.len() != 64
                    || !recipient_public_key_sha256.bytes().all(|byte| byte == b'c')
                {
                    return Err(KeyAgentServiceError::HpkeRejected);
                }
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(Zeroizing::new([42; KF23_KEY_AGENT_DEK_BYTES]))
            })
        }
    }

    struct MockLedger {
        used: Mutex<HashSet<String>>,
        calls: AtomicUsize,
        audit_events: Arc<Mutex<Vec<KeyAgentAuditEvent>>>,
    }

    impl ArtifactKeyAgentReplayLedger for MockLedger {
        fn consume_once<'a>(
            &'a self,
            _peer: &'a KeyAgentPeerScope,
            claims: &'a ArtifactReleaseCapabilityClaimsV1,
        ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                let mut used = self.used.lock().expect("test replay lock");
                if !used.insert(claims.jti.clone()) {
                    return Err(KeyAgentServiceError::ReplayOrFenceRejected);
                }
                // Model the database transaction: replay state and the
                // AuthorizationConsumed event are committed together.
                self.audit_events
                    .lock()
                    .expect("test audit lock")
                    .push(audit_event(
                        KeyAgentAuditOutcome::AuthorizationConsumed,
                        claims,
                    ));
                Ok(())
            })
        }
    }

    struct MockAudit {
        events: Arc<Mutex<Vec<KeyAgentAuditEvent>>>,
    }

    struct FailOnFirstAuditRecord {
        records: AtomicUsize,
    }

    impl ArtifactKeyAgentAudit for FailOnFirstAuditRecord {
        fn record<'a>(
            &'a self,
            _event: KeyAgentAuditEvent,
        ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
            Box::pin(async move {
                let record = self.records.fetch_add(1, Ordering::SeqCst);
                if record == 0 {
                    return Err(KeyAgentServiceError::AuditUnavailable);
                }
                Ok(())
            })
        }
    }

    impl ArtifactKeyAgentAudit for MockAudit {
        fn record<'a>(
            &'a self,
            event: KeyAgentAuditEvent,
        ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
            Box::pin(async move {
                self.events.lock().expect("test audit lock").push(event);
                Ok(())
            })
        }

        fn record_success_if_current<'a>(
            &'a self,
            claims: &'a ArtifactReleaseCapabilityClaimsV1,
            event: KeyAgentAuditEvent,
        ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
            Box::pin(async move {
                let _ = claims;
                if event.outcome != KeyAgentAuditOutcome::DecryptionSucceeded {
                    return Err(KeyAgentServiceError::AuditUnavailable);
                }
                self.events.lock().expect("test audit lock").push(event);
                Ok(())
            })
        }
    }

    fn service_and_body(
        now: u64,
    ) -> (
        ArtifactKeyAgentService,
        AuthenticatedKeyAgentPeer,
        Vec<u8>,
        Arc<MockProvider>,
        Arc<MockLedger>,
        Arc<MockAudit>,
    ) {
        let key = SigningKey::from_seed(&[7u8; 32]).expect("fixture signing key");
        let root = fixture_root(&key);
        let provider = Arc::new(MockProvider {
            calls: AtomicUsize::new(0),
        });
        let audit_events = Arc::new(Mutex::new(Vec::new()));
        let ledger = Arc::new(MockLedger {
            used: Mutex::new(HashSet::new()),
            calls: AtomicUsize::new(0),
            audit_events: audit_events.clone(),
        });
        let audit = Arc::new(MockAudit {
            events: audit_events.clone(),
        });
        let service = ArtifactKeyAgentService::new(
            "eghil-release-authority".into(),
            &root,
            provider.clone(),
            ledger.clone(),
            audit.clone(),
        )
        .expect("service configuration");
        let peer = AuthenticatedKeyAgentPeer::from_verified_mtls(
            "b".repeat(64),
            ResolvedKeyAgentPeerIdentity {
                authority_key: "authority-1".into(),
                node_id: "node-1".into(),
                host_identity_sha256: "a".repeat(64),
            },
        )
        .expect("verified peer");

        let aad = b"EGHIL-KELSA-TEST-AAD";
        let aad_sha256 = sha256_hex(aad);
        let encapsulated_key = vec![1; ENC_BYTES];
        let ciphertext = vec![2; CIPHERTEXT_BYTES];
        let envelope_sha256 = calculate_envelope_digest(
            "recipient-0001",
            &"c".repeat(64),
            &encapsulated_key,
            &ciphertext,
            &aad_sha256,
        );
        let mut claims = claims();
        claims.issued_at_unix_seconds = now;
        claims.expires_at_unix_seconds = now + 120;
        claims.envelope_sha256 = envelope_sha256.clone();
        claims.aad_sha256 = aad_sha256;
        let capability_bytes =
            sign_artifact_release_capability_v1(claims, "release-key", &key, now)
                .expect("signed capability encode");
        let request = KeyAgentOpenRequestV1 {
            schema: KF23_KEY_AGENT_REQUEST_SCHEMA.into(),
            hpke_suite: KF23_KEY_AGENT_HPKE_SUITE.into(),
            hpke_mode: "base".into(),
            grant_id: "grant-0001".into(),
            signed_capability_b64: BASE64_STANDARD.encode(capability_bytes),
            challenge_id: "challenge-0001".into(),
            host_identity_sha256: "a".repeat(64),
            evidence_receipt_id: "evidence-0001".into(),
            tenant_id: "tenant-0001".into(),
            artifact_id: "artifact-0001".into(),
            release_id: "release-0001".into(),
            recipient_public_key_sha256: "c".repeat(64),
            envelope_sha256,
            runtime_generation: 7,
            fencing_token: 9,
            policy_epoch: 3,
            grant_issued_at_unix_seconds: now,
            grant_expires_at_unix_seconds: now + 120,
            single_use: true,
            recipient_key_id: "recipient-0001".into(),
            encapsulated_key_b64: BASE64_STANDARD.encode(encapsulated_key),
            ciphertext_b64: BASE64_STANDARD.encode(ciphertext),
            hpke_info_b64: BASE64_STANDARD.encode(KF23_HPKE_INFO),
            aad_b64: BASE64_STANDARD.encode(aad),
        };
        let body = serde_json::to_vec(&request).expect("request encode");
        (service, peer, body, provider, ledger, audit)
    }

    #[tokio::test]
    async fn valid_capability_consumes_once_opens_hpke_and_audits_before_return() {
        let now = 1_800_000_000;
        let (service, peer, body, provider, ledger, audit) = service_and_body(now);
        let result = service
            .open_json_at(&peer, "grant-0001", &body, now)
            .await
            .expect("first key release");
        assert_eq!(result.as_bytes(), &[42; KF23_KEY_AGENT_DEK_BYTES]);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        assert_eq!(ledger.calls.load(Ordering::SeqCst), 1);
        let events = audit.events.lock().expect("audit events");
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].outcome,
            KeyAgentAuditOutcome::AuthorizationConsumed
        );
        assert_eq!(events[1].outcome, KeyAgentAuditOutcome::DecryptionSucceeded);
        assert_eq!(events[0].grant_id, "grant-0001");

        let replay = match service.open_json_at(&peer, "grant-0001", &body, now).await {
            Err(error) => error,
            Ok(_) => panic!("replayed capability must fail"),
        };
        assert_eq!(replay, KeyAgentServiceError::ReplayOrFenceRejected);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn mTLS_identity_mismatch_is_rejected_before_durable_consumption() {
        let now = 1_800_000_000;
        let (service, _peer, body, provider, ledger, _audit) = service_and_body(now);
        let wrong_peer = AuthenticatedKeyAgentPeer::from_verified_mtls(
            "f".repeat(64),
            ResolvedKeyAgentPeerIdentity {
                authority_key: "authority-1".into(),
                node_id: "node-1".into(),
                host_identity_sha256: "a".repeat(64),
            },
        )
        .expect("valid but mismatched peer");
        let error = match service
            .open_json_at(&wrong_peer, "grant-0001", &body, now)
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("certificate mismatch must fail"),
        };
        assert_eq!(error, KeyAgentServiceError::BindingRejected);
        assert_eq!(ledger.calls.load(Ordering::SeqCst), 0);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn aad_or_envelope_mismatch_is_rejected_before_consumption() {
        let now = 1_800_000_000;
        let (service, peer, body, provider, ledger, _audit) = service_and_body(now);
        let mut request: KeyAgentOpenRequestV1 = serde_json::from_slice(&body).unwrap();
        request.aad_b64 = BASE64_STANDARD.encode(b"different AAD");
        let tampered_body = serde_json::to_vec(&request).unwrap();
        let error = match service
            .open_json_at(&peer, "grant-0001", &tampered_body, now)
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("AAD tampering must fail"),
        };
        assert_eq!(error, KeyAgentServiceError::BindingRejected);
        assert_eq!(ledger.calls.load(Ordering::SeqCst), 0);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn success_audit_failure_withholds_the_dek() {
        let now = 1_800_000_000;
        let key = SigningKey::from_seed(&[7u8; 32]).expect("fixture signing key");
        let root = fixture_root(&key);
        let provider = Arc::new(MockProvider {
            calls: AtomicUsize::new(0),
        });
        let audit_events = Arc::new(Mutex::new(Vec::new()));
        let ledger = Arc::new(MockLedger {
            used: Mutex::new(HashSet::new()),
            calls: AtomicUsize::new(0),
            audit_events: audit_events.clone(),
        });
        let audit = Arc::new(FailOnFirstAuditRecord {
            records: AtomicUsize::new(0),
        });
        let service = ArtifactKeyAgentService::new(
            "eghil-release-authority".into(),
            &root,
            provider.clone(),
            ledger,
            audit,
        )
        .expect("service configuration");
        let (_fixture_service, peer, body, _provider, _ledger, _audit) = service_and_body(now);
        let result = service.open_json_at(&peer, "grant-0001", &body, now).await;
        assert!(matches!(
            result,
            Err(KeyAgentServiceError::AuditUnavailable)
        ));
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        let events = audit_events.lock().expect("atomic authorization audit");
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].outcome,
            KeyAgentAuditOutcome::AuthorizationConsumed
        );
    }

    #[test]
    fn trust_root_reload_requires_monotonic_overlap_then_explicit_revocation() {
        let old_key = SigningKey::from_seed(&[7u8; 32]).expect("old key");
        let new_key = SigningKey::from_seed(&[8u8; 32]).expect("new key");
        let old_root =
            fixture_root(&old_key).replace("mode = \"enforce\"", "mode = \"enforce\"\nepoch = 4");
        let provider = Arc::new(MockProvider {
            calls: AtomicUsize::new(0),
        });
        let events = Arc::new(Mutex::new(Vec::new()));
        let service = ArtifactKeyAgentService::new(
            "eghil-release-authority".into(),
            &old_root,
            provider,
            Arc::new(MockLedger {
                used: Mutex::new(HashSet::new()),
                calls: AtomicUsize::new(0),
                audit_events: events.clone(),
            }),
            Arc::new(MockAudit { events }),
        )
        .expect("initial service");
        assert_eq!(service.trust_root_epoch().unwrap(), 4);

        let old_public = old_key.public_key_hex();
        let new_public = new_key.public_key_hex();
        let overlap = format!(
            "[policy]\nmode=\"enforce\"\nepoch=5\n\n[roles]\nartifact-key-release=[\"release-key\",\"release-key-next\"]\n\n[[key]]\nid=\"release-key\"\npublic_key=\"{old_public}\"\n\n[[key]]\nid=\"release-key-next\"\npublic_key=\"{new_public}\"\n"
        );
        assert_eq!(service.reload_trust_root(&overlap).unwrap(), 5);
        assert_eq!(service.trust_root_epoch().unwrap(), 5);
        assert!(
            service.reload_trust_root(&old_root).is_err(),
            "rollback is rejected"
        );

        let revoked = format!(
            "[policy]\nmode=\"enforce\"\nepoch=6\nrevoked_keys=[\"release-key\"]\n\n[roles]\nartifact-key-release=[\"release-key-next\"]\n\n[[key]]\nid=\"release-key\"\npublic_key=\"{old_public}\"\n\n[[key]]\nid=\"release-key-next\"\npublic_key=\"{new_public}\"\n"
        );
        assert_eq!(service.reload_trust_root(&revoked).unwrap(), 6);
        let reintroduced = format!(
            "[policy]\nmode=\"enforce\"\nepoch=7\n\n[roles]\nartifact-key-release=[\"release-key-next\"]\n\n[[key]]\nid=\"release-key-next\"\npublic_key=\"{new_public}\"\n"
        );
        assert!(
            service.reload_trust_root(&reintroduced).is_err(),
            "revocation is irreversible"
        );
    }

    #[test]
    fn enforcing_role_must_reference_an_active_trusted_key() {
        let key = SigningKey::from_seed(&[7u8; 32]).expect("fixture signing key");
        let root = fixture_root(&key).replace(
            "mode = \"enforce\"",
            "mode = \"enforce\"\nrevoked_keys = [\"release-key\"]",
        );
        let trust = TrustRoot::from_toml(&root).expect("trust root parses");
        assert!(trust.has_role(KF23_KEY_AGENT_SIGNATURE_ROLE));
        assert!(!trust.has_usable_key_for_role(KF23_KEY_AGENT_SIGNATURE_ROLE));
    }

    #[test]
    fn capability_signature_is_over_canonical_claims_and_role_is_required() {
        let key = SigningKey::from_seed(&[7u8; 32]).expect("fixture signing key");
        let root = fixture_root(&key);
        let trust = TrustRoot::from_toml(&root).expect("fixture root");
        let claims = claims();
        let claims_json = serde_json::to_vec(&claims).expect("claims JSON");
        let signature = key.sign("release-key", &claims_json);
        assert!(signature.verify(&trust, &claims_json).is_ok());
        assert!(trust.is_authorized_for_role(KF23_KEY_AGENT_SIGNATURE_ROLE, "release-key"));

        let mut modified = claims;
        modified.fencing_token += 1;
        let modified_json = serde_json::to_vec(&modified).expect("modified claims JSON");
        assert!(signature.verify(&trust, &modified_json).is_err());
    }

    #[test]
    fn envelope_digest_binds_recipient_enc_ciphertext_and_aad() {
        let digest = calculate_envelope_digest(
            "recipient",
            &"a".repeat(64),
            &[1; 32],
            &[2; 48],
            &"b".repeat(64),
        );
        assert_eq!(digest.len(), 64);
        assert_ne!(
            digest,
            calculate_envelope_digest(
                "recipient",
                &"a".repeat(64),
                &[1; 32],
                &[3; 48],
                &"b".repeat(64)
            )
        );
        assert_ne!(
            digest,
            calculate_envelope_digest(
                "recipient",
                &"a".repeat(64),
                &[1; 32],
                &[2; 48],
                &"c".repeat(64)
            )
        );
    }

    #[test]
    fn hashes_require_lowercase_sha256() {
        assert!(is_sha256(&"0a".repeat(32)));
        assert!(!is_sha256(&"0A".repeat(32)));
        assert!(!is_sha256("short"));
    }
}
