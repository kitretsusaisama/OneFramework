//! Stable KF23 key-agent DTOs and persistence ports.
//!
//! These contracts deliberately contain no TLS, signing, HPKE, or authorization
//! implementation. `KeyAgentPeerScope` is a data projection used by persistence
//! to compare the authenticated request's scope with current durable state; it
//! is NOT evidence of authentication and must never be trusted as such. The
//! runtime-control service remains responsible for successful mTLS validation,
//! signed-capability verification, and deciding when to call these ports.

use eghil_foundation::BoxFuture;
use serde::{Deserialize, Serialize};

/// Stable signed-capability and HPKE wire-contract identifiers.
pub const KF23_KEY_AGENT_CAPABILITY_SCHEMA: &str = "kelson.kf23.hpke-release-capability.v1";
pub const KF23_KEY_AGENT_AUDIENCE: &str = "kelson://key-agent/hpke-open";
pub const KF23_KEY_AGENT_HPKE_SUITE: &str = "DHKEM(X25519,HKDF-SHA256)/HKDF-SHA256/AES-128-GCM";

/// Resolves a rustls-verified client certificate fingerprint to the current
/// enrolled host identity. Implementations must consult authoritative,
/// revocation-aware credential state and return the authority/node scope plus
/// the current lowercase host-identity digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedKeyAgentPeerIdentity {
    pub authority_key: String,
    pub node_id: String,
    pub host_identity_sha256: String,
}

pub trait KeyAgentPeerIdentityResolver: Send + Sync {
    fn resolve_active_host<'a>(
        &'a self,
        client_certificate_sha256: &'a str,
    ) -> BoxFuture<'a, Result<ResolvedKeyAgentPeerIdentity, KeyAgentServiceError>>;
}

/// Signed claims independently verified by the protected agent. `jti` is a
/// unique, random capability identifier; it is not a substitute for the
/// challenge/grant uniqueness constraints enforced by the durable ledger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactReleaseCapabilityClaimsV1 {
    pub schema: String,
    pub issuer: String,
    pub audience: String,
    pub jti: String,
    pub grant_id: String,
    pub challenge_id: String,
    pub host_identity_sha256: String,
    pub client_certificate_sha256: String,
    pub evidence_receipt_id: String,
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub recipient_key_id: String,
    pub recipient_public_key_sha256: String,
    pub envelope_sha256: String,
    pub aad_sha256: String,
    pub runtime_generation: u64,
    pub fencing_token: u64,
    pub policy_epoch: u64,
    pub issued_at_unix_seconds: u64,
    pub expires_at_unix_seconds: u64,
    pub single_use: bool,
    pub hpke_suite: String,
    pub hpke_mode: String,
}

impl ArtifactReleaseCapabilityClaimsV1 {
    /// Compare the immutable release intent while deliberately ignoring the
    /// per-attempt token identifiers and issue/expiry timestamps. A KF20
    /// challenge is the durable idempotency key: a retry may regenerate jti,
    /// grant_id and timestamps, but it must never change the authority,
    /// recipient, artifact, envelope, fence or policy binding.
    pub fn same_issuance_intent(&self, other: &Self) -> bool {
        self.schema == other.schema
            && self.issuer == other.issuer
            && self.audience == other.audience
            && self.challenge_id == other.challenge_id
            && self.host_identity_sha256 == other.host_identity_sha256
            && self.client_certificate_sha256 == other.client_certificate_sha256
            && self.evidence_receipt_id == other.evidence_receipt_id
            && self.tenant_id == other.tenant_id
            && self.artifact_id == other.artifact_id
            && self.release_id == other.release_id
            && self.recipient_key_id == other.recipient_key_id
            && self.recipient_public_key_sha256 == other.recipient_public_key_sha256
            && self.envelope_sha256 == other.envelope_sha256
            && self.aad_sha256 == other.aad_sha256
            && self.runtime_generation == other.runtime_generation
            && self.fencing_token == other.fencing_token
            && self.policy_epoch == other.policy_epoch
            && self.single_use == other.single_use
            && self.hpke_suite == other.hpke_suite
            && self.hpke_mode == other.hpke_mode
    }
}

/// Non-authoritative peer scope projected after the runtime-control service
/// has completed mTLS authentication and active-host resolution. This value
/// contains identifiers only: it is forgeable by design and is NOT an
/// authentication token, certificate proof, or authorization decision.
/// Adapters must independently revalidate certificate, host, policy, grant,
/// generation, and fencing state from the database before committing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyAgentPeerScope {
    client_certificate_sha256: String,
    host_identity_sha256: String,
    authority_key: String,
    node_id: String,
}

impl KeyAgentPeerScope {
    /// Construct a scope projection. This performs syntax checks only and does
    /// not prove that a TLS peer was authenticated.
    pub fn new(
        client_certificate_sha256: String,
        host_identity_sha256: String,
        authority_key: String,
        node_id: String,
    ) -> Result<Self, KeyAgentServiceError> {
        if !is_sha256(&client_certificate_sha256)
            || !is_sha256(&host_identity_sha256)
            || !valid_identifier(&authority_key, 160)
            || !valid_identifier(&node_id, 128)
        {
            return Err(KeyAgentServiceError::UnauthenticatedPeer);
        }
        Ok(Self {
            client_certificate_sha256,
            host_identity_sha256,
            authority_key,
            node_id,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAgentAuditOutcome {
    AuthorizationConsumed,
    DecryptionSucceeded,
    DecryptionRejected,
}

/// Secret-free, correlation-complete audit projection. Implementations must
/// append durably and must not log capability bytes, DEKs, HPKE ciphertext,
/// private-key material, or raw attestation evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyAgentAuditEvent {
    pub outcome: KeyAgentAuditOutcome,
    pub jti: String,
    pub grant_id: String,
    pub challenge_id: String,
    pub host_identity_sha256: String,
    pub client_certificate_sha256: String,
    pub evidence_receipt_id: String,
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub recipient_key_id: String,
    pub recipient_public_key_sha256: String,
    pub envelope_sha256: String,
    pub aad_sha256: String,
    pub runtime_generation: u64,
    pub fencing_token: u64,
    pub policy_epoch: u64,
}

/// Administrative mutation applied by the release/trust-verifier identity.
/// Key material is never accepted here: only public digests and opaque key IDs
/// cross this control-plane boundary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum HpkeKeyLifecycleMutation {
    EnrollPeerCertificate {
        certificate_sha256: String,
        host_identity_sha256: String,
        not_before_unix_seconds: u64,
        not_after_unix_seconds: u64,
    },
    RotatePeerCertificate {
        current_certificate_sha256: String,
        expected_epoch: u64,
        new_certificate_sha256: String,
        host_identity_sha256: String,
        not_before_unix_seconds: u64,
        not_after_unix_seconds: u64,
    },
    RevokePeerCertificate {
        certificate_sha256: String,
        expected_epoch: u64,
    },
    EnrollRecipientKey {
        recipient_key_id: String,
        public_key_sha256: String,
        not_before_unix_seconds: u64,
        not_after_unix_seconds: u64,
    },
    RotateRecipientKey {
        current_recipient_key_id: String,
        expected_epoch: u64,
        new_recipient_key_id: String,
        new_public_key_sha256: String,
        not_before_unix_seconds: u64,
        not_after_unix_seconds: u64,
    },
    RevokeRecipientKey {
        recipient_key_id: String,
        expected_epoch: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HpkeKeyLifecycleCommand {
    pub authority_key: String,
    pub node_id: String,
    pub actor_id: String,
    /// Stable machine-readable reason, not free-form operator notes.
    pub reason_code: String,
    pub correlation_id: uuid::Uuid,
    pub mutation: HpkeKeyLifecycleMutation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HpkeKeyLifecycleReceipt {
    pub event_id: uuid::Uuid,
    pub correlation_id: uuid::Uuid,
    pub credential_kind: &'static str,
    pub action: &'static str,
    pub credential_id: String,
    pub epoch: u64,
}

/// Validate a lifecycle command before it reaches the SQL adapter. Database
/// constraints and parent-row locks remain authoritative; this is not a
/// replacement for the adapter's atomic compare-and-swap transaction.
pub fn validate_hpke_key_lifecycle_command(
    command: &HpkeKeyLifecycleCommand,
    now_unix_seconds: u64,
) -> Result<(), KeyAgentServiceError> {
    fn valid_reason(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 64
            && value.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'_' | b'-')
            })
    }
    fn valid_window(not_before: u64, not_after: u64, now: u64) -> bool {
        not_before > 0
            && not_after > not_before
            && not_after > now
            && not_before <= now.saturating_add(90 * 24 * 60 * 60)
    }
    if !valid_identifier(&command.authority_key, 160)
        || !valid_identifier(&command.node_id, 128)
        || !valid_identifier(&command.actor_id, 256)
        || !valid_reason(&command.reason_code)
        || command.correlation_id.is_nil()
    {
        return Err(KeyAgentServiceError::InvalidLifecycleCommand);
    }
    let valid = match &command.mutation {
        HpkeKeyLifecycleMutation::EnrollPeerCertificate {
            certificate_sha256,
            host_identity_sha256,
            not_before_unix_seconds,
            not_after_unix_seconds,
        } => {
            is_sha256(certificate_sha256)
                && is_sha256(host_identity_sha256)
                && valid_window(
                    *not_before_unix_seconds,
                    *not_after_unix_seconds,
                    now_unix_seconds,
                )
        }
        HpkeKeyLifecycleMutation::RotatePeerCertificate {
            current_certificate_sha256,
            expected_epoch,
            new_certificate_sha256,
            host_identity_sha256,
            not_before_unix_seconds,
            not_after_unix_seconds,
        } => {
            is_sha256(current_certificate_sha256)
                && is_sha256(new_certificate_sha256)
                && current_certificate_sha256 != new_certificate_sha256
                && *expected_epoch > 0
                && is_sha256(host_identity_sha256)
                && valid_window(
                    *not_before_unix_seconds,
                    *not_after_unix_seconds,
                    now_unix_seconds,
                )
        }
        HpkeKeyLifecycleMutation::RevokePeerCertificate {
            certificate_sha256,
            expected_epoch,
        } => is_sha256(certificate_sha256) && *expected_epoch > 0,
        HpkeKeyLifecycleMutation::EnrollRecipientKey {
            recipient_key_id,
            public_key_sha256,
            not_before_unix_seconds,
            not_after_unix_seconds,
        } => {
            valid_identifier(recipient_key_id, 512)
                && is_sha256(public_key_sha256)
                && valid_window(
                    *not_before_unix_seconds,
                    *not_after_unix_seconds,
                    now_unix_seconds,
                )
        }
        HpkeKeyLifecycleMutation::RotateRecipientKey {
            current_recipient_key_id,
            expected_epoch,
            new_recipient_key_id,
            new_public_key_sha256,
            not_before_unix_seconds,
            not_after_unix_seconds,
        } => {
            valid_identifier(current_recipient_key_id, 512)
                && valid_identifier(new_recipient_key_id, 512)
                && current_recipient_key_id != new_recipient_key_id
                && *expected_epoch > 0
                && is_sha256(new_public_key_sha256)
                && valid_window(
                    *not_before_unix_seconds,
                    *not_after_unix_seconds,
                    now_unix_seconds,
                )
        }
        HpkeKeyLifecycleMutation::RevokeRecipientKey {
            recipient_key_id,
            expected_epoch,
        } => valid_identifier(recipient_key_id, 512) && *expected_epoch > 0,
    };
    if valid {
        Ok(())
    } else {
        Err(KeyAgentServiceError::InvalidLifecycleCommand)
    }
}

/// Durable administrator port for peer-certificate and recipient-key lifecycle.
/// Every operation must lock the owning KF20 host identity, enforce the
/// expected current epoch, change the active row and append its immutable event
/// in one transaction. `correlation_id` is an idempotency key: identical retry
/// returns the original receipt; a different command with the same ID fails.
pub trait ArtifactHpkeKeyLifecycleAdmin: Send + Sync {
    fn apply<'a>(
        &'a self,
        command: &'a HpkeKeyLifecycleCommand,
    ) -> BoxFuture<'a, Result<HpkeKeyLifecycleReceipt, KeyAgentServiceError>>;
}

/// Must compare the signed capability with current durable trust policy,
/// active generation and fencing authority, then atomically consume `jti`,
/// `grant_id` and `challenge_id` AND append the `AuthorizationConsumed` audit
/// event in the same database transaction. If either write fails, neither may
/// commit. Implementations must use database time; a process-local cache is
/// explicitly not conformant.
pub trait ArtifactKeyAgentReplayLedger: Send + Sync {
    fn consume_once<'a>(
        &'a self,
        peer: &'a KeyAgentPeerScope,
        claims: &'a ArtifactReleaseCapabilityClaimsV1,
    ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>>;
}

/// Durable registration port for the release authority. A grant must be
/// persisted before its signed capability is delivered to a recipient.
pub trait ArtifactKeyAgentGrantRegistrar: Send + Sync {
    /// Reserve a capability durably and return the canonical claims that own
    /// the challenge. On a retry, implementations may return previously
    /// persisted claims when `same_issuance_intent` holds. A different intent,
    /// consumed row, expired reservation or unavailable reconciliation fails
    /// closed.
    fn register_issued_grant<'a>(
        &'a self,
        claims: &'a ArtifactReleaseCapabilityClaimsV1,
    ) -> BoxFuture<'a, Result<ArtifactReleaseCapabilityClaimsV1, KeyAgentServiceError>>;
}

/// Append a post-open terminal outcome (`DecryptionSucceeded` or
/// `DecryptionRejected`). `AuthorizationConsumed` is committed atomically by
/// `ArtifactKeyAgentReplayLedger::consume_once` and must not be recorded here.
pub trait ArtifactKeyAgentAudit: Send + Sync {
    fn record<'a>(
        &'a self,
        event: KeyAgentAuditEvent,
    ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>>;

    /// Commit `DecryptionSucceeded` only after revalidating the same live
    /// identity/certificate/recipient key, trust-policy epoch, generation and
    /// fence used at consumption. Database implementations must hold the host
    /// identity lock through the terminal audit commit so credential revocation
    /// and successful release have one serializable order.
    fn record_success_if_current<'a>(
        &'a self,
        claims: &'a ArtifactReleaseCapabilityClaimsV1,
        event: KeyAgentAuditEvent,
    ) -> BoxFuture<'a, Result<(), KeyAgentServiceError>> {
        Box::pin(async move {
            // Fail closed by default. A production adapter must explicitly
            // revalidate current trust/fence/credential state and commit the
            // success audit while holding the same host-identity lock used by
            // lifecycle mutations. Delegating to `record` would silently let
            // a future adapter bypass that release/revocation serialization.
            let _ = (claims, event);
            Err(KeyAgentServiceError::AuditUnavailable)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAgentServiceError {
    ConfigurationInvalid,
    ClockUnavailable,
    UnauthenticatedPeer,
    MalformedRequest,
    CapabilityRejected,
    BindingRejected,
    ReplayOrFenceRejected,
    HpkeRejected,
    AuditUnavailable,
    InvalidLifecycleCommand,
    LifecycleConflict,
}

impl std::fmt::Display for KeyAgentServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::ConfigurationInvalid => "KF23 key-agent service configuration is invalid",
            Self::ClockUnavailable => "KF23 key-agent clock is unavailable",
            Self::UnauthenticatedPeer => "KF23 key-agent mTLS peer is not authenticated",
            Self::MalformedRequest => "KF23 key-agent request is malformed",
            Self::CapabilityRejected => "KF23 signed release capability is rejected",
            Self::BindingRejected => "KF23 key-release capability or envelope binding is rejected",
            Self::ReplayOrFenceRejected => "KF23 key-release replay or fencing check is rejected",
            Self::HpkeRejected => "KF23 protected HPKE operation is rejected",
            Self::AuditUnavailable => "KF23 key-agent audit could not be committed",
            Self::InvalidLifecycleCommand => "KF23 key lifecycle command is invalid",
            Self::LifecycleConflict => "KF23 key lifecycle compare-and-swap conflict",
        };
        f.write_str(message)
    }
}

impl std::error::Error for KeyAgentServiceError {}

fn valid_identifier(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_scope_accepts_only_well_formed_identifiers() {
        let scope = KeyAgentPeerScope::new(
            "a".repeat(64),
            "b".repeat(64),
            "authority-1".into(),
            "node-1".into(),
        )
        .expect("well-formed scope");
        assert_eq!(scope.client_certificate_sha256(), "a".repeat(64));
        assert_eq!(scope.host_identity_sha256(), "b".repeat(64));
        assert_eq!(scope.authority_key(), "authority-1");
        assert_eq!(scope.node_id(), "node-1");
    }

    #[test]
    fn peer_scope_rejects_invalid_digest_and_control_characters() {
        assert!(KeyAgentPeerScope::new(
            "not-a-digest".into(),
            "b".repeat(64),
            "authority-1".into(),
            "node-1".into(),
        )
        .is_err());
        assert!(KeyAgentPeerScope::new(
            "a".repeat(64),
            "b".repeat(64),
            "authority\n1".into(),
            "node-1".into(),
        )
        .is_err());
    }
}
