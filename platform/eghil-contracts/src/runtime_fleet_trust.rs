//! KF20 challenge-bound serving-host trust contracts.
//!
//! Cryptographic verification happens in the host control plane. Database
//! adapters persist policy, single-use challenges and verified receipts so a
//! successful proof cannot be replayed after process restart or across nodes.

use eghil_foundation::{futures::BoxFuture, AppError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const KF20_MIN_SERVING_PROTOCOL_VERSION: u32 = 20;
pub const KF20_HOST_ATTESTATION_SCHEMA: &str = "https://kelson.dev/attestation/serving-host/v1";
pub const KF20_PROVIDER_IDENTITY_SCHEMA: &str = "https://kelson.dev/attestation/host-identity/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFleetTrustPolicy {
    pub authority_key: String,
    pub operation_id: Uuid,
    pub policy_epoch: u64,
    pub trust_root_sha256: String,
    pub identity_provider_root_sha256: String,
    pub minimum_protocol_version: u32,
    pub max_attestation_ttl_ms: u64,
    pub max_attestation_age_ms: u64,
    pub clock_skew_allowance_ms: u64,
    pub require_hardware_backed: bool,
    pub allowed_identity_issuers: Vec<String>,
    pub required_runtime_measurement_sha256: Option<String>,
}

impl RuntimeFleetTrustPolicy {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.authority_key.is_empty()
            || self.authority_key.len() > 160
            || !self.authority_key.is_ascii()
        {
            return Err(AppError::validation(
                "KF20 trust policy authority key is invalid",
            ));
        }
        if self.operation_id.is_nil()
            || self.policy_epoch == 0
            || self.minimum_protocol_version < KF20_MIN_SERVING_PROTOCOL_VERSION
        {
            return Err(AppError::validation(
                "KF20 trust policy epoch/protocol floor is invalid",
            ));
        }
        validate_digest("serving trust-root digest", &self.trust_root_sha256)?;
        validate_digest(
            "identity-provider trust-root digest",
            &self.identity_provider_root_sha256,
        )?;
        if self.max_attestation_ttl_ms == 0
            || self.max_attestation_age_ms == 0
            || self.clock_skew_allowance_ms > 120_000
            || self.max_attestation_ttl_ms > 15 * 60 * 1000
            || self.max_attestation_age_ms > 15 * 60 * 1000
        {
            return Err(AppError::validation(
                "KF20 attestation lifetime/skew policy is outside safe bounds",
            ));
        }
        if self.allowed_identity_issuers.is_empty()
            || self.allowed_identity_issuers.len() > 16
            || self
                .allowed_identity_issuers
                .iter()
                .any(|v| v.is_empty() || v.len() > 96 || !v.is_ascii())
        {
            return Err(AppError::validation(
                "KF20 trust policy must name 1..16 bounded identity issuers",
            ));
        }
        if let Some(value) = &self.required_runtime_measurement_sha256 {
            validate_digest("required runtime measurement", value)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFleetAttestationChallenge {
    pub authority_key: String,
    pub node_id: String,
    pub challenge_id: Uuid,
    pub host_identity_epoch: u64,
    /// Policy snapshot at challenge issue time. Rotations invalidate old challenges.
    pub policy_epoch: u64,
    pub trust_root_sha256: String,
    pub identity_provider_root_sha256: String,
    /// Lowercase 32-character UUID nonce. It is single-use in the DB ledger.
    pub nonce: String,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
}

impl RuntimeFleetAttestationChallenge {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.authority_key.is_empty()
            || self.authority_key.len() > 160
            || !self.authority_key.is_ascii()
            || self.node_id.is_empty()
            || self.node_id.len() > 128
            || !self.node_id.is_ascii()
            || self.challenge_id.is_nil()
            || self.host_identity_epoch == 0
            || self.policy_epoch == 0
        {
            return Err(AppError::validation(
                "KF20 challenge identity is incomplete",
            ));
        }
        validate_digest("challenge serving trust root", &self.trust_root_sha256)?;
        validate_digest(
            "challenge identity-provider trust root",
            &self.identity_provider_root_sha256,
        )?;
        if self.nonce.len() != 32
            || !self
                .nonce
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(AppError::validation(
                "KF20 challenge nonce must be 32 lowercase hexadecimal characters",
            ));
        }
        if self.issued_at_unix_ms <= 0 || self.expires_at_unix_ms <= self.issued_at_unix_ms {
            return Err(AppError::validation(
                "KF20 challenge timestamps are invalid",
            ));
        }
        Ok(())
    }
}

/// Exact signed statement sent by a serving process. The verifier authenticates
/// these raw bytes before deserializing and checking the challenge/policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeHostAttestationStatement {
    pub schema: String,
    pub authority_key: String,
    pub node_id: String,
    pub node_incarnation_id: Uuid,
    pub challenge_id: Uuid,
    pub challenge_nonce: String,
    pub host_identity_epoch: u64,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    pub protocol_version: u32,
    pub capabilities_sha256: String,
    pub executable_bundle_sha256: String,
    pub runtime_measurement_sha256: String,
    pub host_identity_issuer: String,
    /// Hashed stable host identity; raw provider/TPM identifiers are not stored.
    pub host_identity_sha256: String,
    pub boot_id_sha256: String,
    pub hardware_backed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFleetHostAttestationReceipt {
    pub attestation_id: Uuid,
    pub authority_key: String,
    pub node_id: String,
    pub node_incarnation_id: Uuid,
    pub challenge_id: Uuid,
    pub challenge_nonce: String,
    pub key_id: String,
    pub statement_sha256: String,
    pub signed_statement: Vec<u8>,
    pub signature_envelope_json: String,
    pub trust_root_sha256: String,
    pub policy_epoch: u64,
    pub protocol_version: u32,
    pub capabilities_sha256: String,
    pub executable_bundle_sha256: String,
    pub runtime_measurement_sha256: String,
    pub host_identity_issuer: String,
    pub host_identity_sha256: String,
    pub host_identity_epoch: u64,
    pub boot_id_sha256: String,
    pub hardware_backed: bool,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    /// Exact signed provider statement plus native-evidence provenance (KF21).
    /// None is accepted only for historical KF20 receipts; all KF21 broker
    /// verification results populate this field before database consumption.
    pub provider_evidence: Option<RuntimeProviderEvidenceReceipt>,
}

impl RuntimeFleetHostAttestationReceipt {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.attestation_id.is_nil()
            || self.node_incarnation_id.is_nil()
            || self.challenge_id.is_nil()
            || self.authority_key.is_empty()
            || self.authority_key.len() > 160
            || !self.authority_key.is_ascii()
            || self.node_id.is_empty()
            || self.node_id.len() > 128
            || !self.node_id.is_ascii()
            || self.key_id.is_empty()
            || self.challenge_nonce.len() != 32
            || !self
                .challenge_nonce
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || self.signed_statement.is_empty()
            || self.signed_statement.len() > 16 * 1024
            || self.signature_envelope_json.is_empty()
            || self.signature_envelope_json.len() > 4096
            || self.policy_epoch == 0
            || self.host_identity_epoch == 0
            || self.protocol_version < KF20_MIN_SERVING_PROTOCOL_VERSION
            || self.expires_at_unix_ms <= self.issued_at_unix_ms
        {
            return Err(AppError::validation(
                "KF20 verified host-attestation receipt has invalid identity or bounds",
            ));
        }
        for (name, digest) in [
            ("statement", &self.statement_sha256),
            ("trust root", &self.trust_root_sha256),
            ("capabilities", &self.capabilities_sha256),
            ("executable bundle", &self.executable_bundle_sha256),
            ("runtime measurement", &self.runtime_measurement_sha256),
            ("host identity", &self.host_identity_sha256),
            ("boot id", &self.boot_id_sha256),
        ] {
            validate_digest(name, digest)?;
        }
        if let Some(provider_evidence) = &self.provider_evidence {
            provider_evidence.validate()?;
            let provider_statement: RuntimeProviderIdentityStatement =
                serde_json::from_slice(&provider_evidence.signed_statement).map_err(|_| {
                    AppError::validation("KF21 provider identity statement cannot be decoded")
                })?;
            if provider_statement.authority_key != self.authority_key
                || provider_statement.node_id != self.node_id
                || provider_statement.identity_epoch != self.host_identity_epoch
                || provider_statement.challenge_nonce != self.challenge_nonce
                || provider_statement.host_identity_issuer != self.host_identity_issuer
                || provider_statement.host_identity_sha256 != self.host_identity_sha256
                || provider_statement.boot_id_sha256 != self.boot_id_sha256
                || provider_statement.runtime_measurement_sha256 != self.runtime_measurement_sha256
                || provider_statement.hardware_backed != self.hardware_backed
                || provider_statement.serving_key_id != self.key_id
                || provider_statement.expires_at_unix_ms < self.expires_at_unix_ms
            {
                return Err(AppError::validation(
                    "KF21 provider identity statement differs from serving receipt identity",
                ));
            }
        }
        let computed = sha256_lower_hex(&self.signed_statement);
        if computed != self.statement_sha256 {
            return Err(AppError::validation(
                "KF20 receipt statement digest does not match its exact signed bytes",
            ));
        }
        let statement: RuntimeHostAttestationStatement =
            serde_json::from_slice(&self.signed_statement).map_err(|_| {
                AppError::validation(
                    "KF20 receipt does not contain a valid signed host-attestation statement",
                )
            })?;
        let canonical_statement = serde_json::to_vec(&statement).map_err(|_| {
            AppError::validation("KF20 receipt statement cannot be canonically encoded")
        })?;
        if canonical_statement != self.signed_statement {
            return Err(AppError::validation(
                "KF20 receipt statement is not in canonical JSON form",
            ));
        }
        if statement.schema != KF20_HOST_ATTESTATION_SCHEMA
            || statement.authority_key != self.authority_key
            || statement.node_id != self.node_id
            || statement.node_incarnation_id != self.node_incarnation_id
            || statement.challenge_id != self.challenge_id
            || statement.challenge_nonce != self.challenge_nonce
            || statement.host_identity_epoch != self.host_identity_epoch
            || statement.issued_at_unix_ms != self.issued_at_unix_ms
            || statement.expires_at_unix_ms != self.expires_at_unix_ms
            || statement.protocol_version != self.protocol_version
            || statement.capabilities_sha256 != self.capabilities_sha256
            || statement.executable_bundle_sha256 != self.executable_bundle_sha256
            || statement.runtime_measurement_sha256 != self.runtime_measurement_sha256
            || statement.host_identity_issuer != self.host_identity_issuer
            || statement.host_identity_sha256 != self.host_identity_sha256
            || statement.boot_id_sha256 != self.boot_id_sha256
            || statement.hardware_backed != self.hardware_backed
        {
            return Err(AppError::validation(
                "KF20 receipt fields differ from the exact signed host-attestation statement",
            ));
        }
        let envelope: serde_json::Value = serde_json::from_str(&self.signature_envelope_json)
            .map_err(|_| AppError::validation("KF20 receipt signature envelope is invalid JSON"))?;
        if envelope.get("alg").and_then(serde_json::Value::as_str) != Some("ed25519")
            || envelope.get("key_id").and_then(serde_json::Value::as_str)
                != Some(self.key_id.as_str())
            || envelope
                .get("sig")
                .and_then(serde_json::Value::as_str)
                .is_none()
        {
            return Err(AppError::validation(
                "KF20 receipt signature envelope does not match its signing key identity",
            ));
        }
        Ok(())
    }
}

/// High-risk control-plane mutation requiring an external authorization decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeFleetTrustAdminAction {
    InitializePolicy,
    RotatePolicy,
    BindHostIdentity,
    RebindHostIdentity,
}

/// Evidence presented to the organization's admin authorizer. This is not
/// itself proof of authorization; it is a bounded envelope that the injected
/// authorizer must validate against IAM/RBAC, MFA and change-approval policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeFleetTrustAdminContext {
    pub actor_id: String,
    pub approval_reference: String,
    pub signed_authorization: Vec<u8>,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
}

impl RuntimeFleetTrustAdminContext {
    pub fn validate(&self, now_unix_ms: i64) -> Result<(), AppError> {
        if self.actor_id.is_empty()
            || self.actor_id.len() > 128
            || !self.actor_id.is_ascii()
            || self.approval_reference.is_empty()
            || self.approval_reference.len() > 256
            || !self.approval_reference.is_ascii()
            || self.signed_authorization.is_empty()
            || self.signed_authorization.len() > 16 * 1024
            || self.issued_at_unix_ms <= 0
            || self.expires_at_unix_ms <= self.issued_at_unix_ms
            || self
                .expires_at_unix_ms
                .saturating_sub(self.issued_at_unix_ms)
                > 10 * 60 * 1000
            || now_unix_ms.saturating_sub(self.issued_at_unix_ms) > 5 * 60 * 1000
            || self.issued_at_unix_ms > now_unix_ms
            || self.expires_at_unix_ms <= now_unix_ms
        {
            return Err(AppError::denied(
                "KF20 administrative trust mutation lacks fresh, bounded authorization evidence",
            ));
        }
        Ok(())
    }
}

/// Mandatory authorization port for root installation/rotation and host
/// identity bind/rebind. There is intentionally no allow-all implementation.
pub trait RuntimeFleetTrustAdminAuthorizer: Send + Sync {
    fn authorize<'a>(
        &'a self,
        action: RuntimeFleetTrustAdminAction,
        authority_key: &'a str,
        operation_id: Uuid,
        expected_epoch: Option<u64>,
        context: RuntimeFleetTrustAdminContext,
        now_unix_ms: i64,
    ) -> BoxFuture<'a, Result<(), AppError>>;
}

/// Operator-pinned identity binding for one expected fleet node. Changing
/// this mapping advances identity_epoch and invalidates older attestation
/// receipts for the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFleetExpectedHostIdentityBinding {
    pub authority_key: String,
    pub node_id: String,
    pub operation_id: Uuid,
    pub identity_epoch: u64,
    pub host_identity_issuer: String,
    pub host_identity_sha256: String,
}

impl RuntimeFleetExpectedHostIdentityBinding {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.authority_key.is_empty()
            || self.authority_key.len() > 160
            || !self.authority_key.is_ascii()
            || self.node_id.is_empty()
            || self.node_id.len() > 128
            || !self.node_id.is_ascii()
            || self.operation_id.is_nil()
            || self.identity_epoch == 0
            || self.host_identity_issuer.is_empty()
            || self.host_identity_issuer.len() > 96
            || !self.host_identity_issuer.is_ascii()
        {
            return Err(AppError::validation(
                "KF20 expected host-identity binding has invalid identity or epoch",
            ));
        }
        validate_digest("expected host identity", &self.host_identity_sha256)
    }
}

/// Opaque evidence emitted by the configured host-identity provider or TPM
/// quote collector. The verifier implementation must validate provider
/// signatures/certificate chains and bind the challenge nonce plus the
/// serving-host signing public key to the measured machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeHostIdentityProof {
    /// Canonical provider-identity statement signed by a host-identity role key.
    pub signed_statement: Vec<u8>,
    pub signature_envelope_json: String,
}

/// Claims independently verified by a provider-specific identity verifier.
/// These fields, not the host-signed statement's self-assertions, determine
/// whether hardware identity and runtime measurement requirements are met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeVerifiedHostIdentity {
    pub host_identity_issuer: String,
    pub host_identity_sha256: String,
    pub boot_id_sha256: String,
    pub runtime_measurement_sha256: String,
    pub hardware_backed: bool,
    pub serving_key_id: String,
    pub serving_public_key_sha256: String,
    pub verified_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    /// Present for KF21 broker-produced evidence; absent for legacy KF20 proofs.
    pub provider_evidence: Option<RuntimeProviderEvidenceReceipt>,
}

impl RuntimeVerifiedHostIdentity {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.host_identity_issuer.is_empty()
            || self.host_identity_issuer.len() > 96
            || !self.host_identity_issuer.is_ascii()
            || self.serving_key_id.is_empty()
            || self.serving_key_id.len() > 128
            || !self.serving_key_id.is_ascii()
            || self.verified_at_unix_ms <= 0
            || self.expires_at_unix_ms <= self.verified_at_unix_ms
        {
            return Err(AppError::validation(
                "KF20 provider-verified host identity has invalid identity or timestamps",
            ));
        }
        for (name, digest) in [
            ("host identity", &self.host_identity_sha256),
            ("boot id", &self.boot_id_sha256),
            ("runtime measurement", &self.runtime_measurement_sha256),
            ("serving public key", &self.serving_public_key_sha256),
        ] {
            validate_digest(name, digest)?;
        }
        Ok(())
    }
}

/// Provider-specific bridge for AWS/GCP/Azure instance identity, TPM quotes,
/// or a managed confidential-computing attestation service. No permissive
/// default implementation exists: production construction requires a verifier.
pub trait RuntimeHostIdentityEvidenceVerifier: Send + Sync {
    /// SHA-256 of the exact reviewed identity-provider trust-root bytes.
    fn trust_root_sha256(&self) -> &str;
    fn verify<'a>(
        &'a self,
        proof: RuntimeHostIdentityProof,
        expected_binding: &'a RuntimeFleetExpectedHostIdentityBinding,
        challenge_nonce: &'a str,
        serving_key_id: &'a str,
        serving_public_key_hex: &'a str,
        now_unix_ms: i64,
    ) -> BoxFuture<'a, Result<RuntimeVerifiedHostIdentity, AppError>>;
}

pub trait RuntimeFleetTrustLedger: Send + Sync {
    fn read_expected_host_identity<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetExpectedHostIdentityBinding>, AppError>>;
    fn write_expected_host_identity<'a>(
        &'a self,
        binding: RuntimeFleetExpectedHostIdentityBinding,
        expected_identity_epoch: Option<u64>,
    ) -> BoxFuture<'a, Result<RuntimeFleetExpectedHostIdentityBinding, AppError>>;
    fn read_policy<'a>(
        &'a self,
        authority_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetTrustPolicy>, AppError>>;
    fn write_policy<'a>(
        &'a self,
        policy: RuntimeFleetTrustPolicy,
        expected_policy_epoch: Option<u64>,
    ) -> BoxFuture<'a, Result<RuntimeFleetTrustPolicy, AppError>>;
    fn issue_challenge<'a>(
        &'a self,
        challenge: RuntimeFleetAttestationChallenge,
    ) -> BoxFuture<'a, Result<(), AppError>>;
    fn read_challenge<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
        challenge_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetAttestationChallenge>, AppError>>;
    /// Atomically consumes the challenge and appends a receipt that has already
    /// passed signature and provider-evidence verification in the privileged
    /// runtime-control manager. Database adapters validate exact bytes, claims,
    /// policy and challenge freshness but do not independently re-verify
    /// Ed25519 because the database stores only reviewed root digests, not key
    /// material. This method must never be exposed as an untrusted host API.
    fn consume_verified<'a>(
        &'a self,
        receipt: RuntimeFleetHostAttestationReceipt,
    ) -> BoxFuture<'a, Result<RuntimeFleetHostAttestationReceipt, AppError>>;
    fn read_latest<'a>(
        &'a self,
        authority_key: &'a str,
        node_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetHostAttestationReceipt>, AppError>>;
}

fn sha256_lower_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut value = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut value, "{byte:02x}");
    }
    value
}

fn validate_digest(name: &str, value: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(AppError::validation(format!(
            "KF20 {name} must be 64 lowercase hexadecimal characters"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod kf20_contract_tests {
    use super::*;

    fn challenge() -> RuntimeFleetAttestationChallenge {
        RuntimeFleetAttestationChallenge {
            authority_key: "qualification-test".to_owned(),
            node_id: "host-01".to_owned(),
            challenge_id: Uuid::new_v4(),
            host_identity_epoch: 7,
            policy_epoch: 11,
            trust_root_sha256: "a".repeat(64),
            identity_provider_root_sha256: "b".repeat(64),
            nonce: "c".repeat(32),
            issued_at_unix_ms: 1_800_000_000_000,
            expires_at_unix_ms: 1_800_000_030_000,
        }
    }

    #[test]
    fn challenge_requires_both_trust_roots_and_monotonic_epochs() {
        let valid = challenge();
        assert!(valid.validate().is_ok());

        let mut stale_identity_epoch = valid.clone();
        stale_identity_epoch.host_identity_epoch = 0;
        assert!(stale_identity_epoch.validate().is_err());

        let mut stale_policy_epoch = valid.clone();
        stale_policy_epoch.policy_epoch = 0;
        assert!(stale_policy_epoch.validate().is_err());

        let mut malformed_serving_root = valid.clone();
        malformed_serving_root.trust_root_sha256 = "A".repeat(64);
        assert!(malformed_serving_root.validate().is_err());

        let mut malformed_provider_root = valid;
        malformed_provider_root.identity_provider_root_sha256 = "not-a-digest".to_owned();
        assert!(malformed_provider_root.validate().is_err());
    }
}

#[cfg(test)]
mod admin_authorization_tests {
    use super::RuntimeFleetTrustAdminContext;

    fn context() -> RuntimeFleetTrustAdminContext {
        RuntimeFleetTrustAdminContext {
            actor_id: "operator-17".to_owned(),
            approval_reference: "CHG-2026-1042".to_owned(),
            signed_authorization: vec![7; 64],
            issued_at_unix_ms: 1_000,
            expires_at_unix_ms: 2_000,
        }
    }

    #[test]
    fn administrative_authorization_must_be_fresh_and_bounded() {
        assert!(context().validate(1_500).is_ok());
        assert!(
            context().validate(2_000).is_err(),
            "expired authorization must be rejected"
        );
        assert!(
            context().validate(999).is_err(),
            "future-issued authorization must be rejected"
        );

        let mut missing_proof = context();
        missing_proof.signed_authorization.clear();
        assert!(
            missing_proof.validate(1_500).is_err(),
            "empty authorization evidence must be rejected"
        );

        let mut overlong = context();
        overlong.signed_authorization = vec![0; 16 * 1024 + 1];
        assert!(
            overlong.validate(1_500).is_err(),
            "oversized authorization evidence must be rejected"
        );

        let mut too_long = context();
        too_long.expires_at_unix_ms = 12 * 60 * 1000;
        assert!(
            too_long.validate(1_500).is_err(),
            "long-lived authorization evidence must be rejected"
        );
    }
}

/// KF21 provider identity statement schema. Unlike the KF20 broker projection,
/// this version carries immutable provenance for the provider evidence format,
/// raw-evidence digest and verifier implementation that produced the claims.
pub const KF21_PROVIDER_IDENTITY_SCHEMA: &str = "https://kelson.dev/attestation/host-identity/v2";
pub const KF21_MAX_NATIVE_EVIDENCE_BYTES: usize = 256 * 1024;
/// Fail-fast concurrency cap for evidence parsing and remote signing in one broker.
pub const KF21_MAX_CONCURRENT_NATIVE_EVIDENCE: usize = 16;
pub const KF21_PROVIDER_VERIFY_TIMEOUT_MS: i64 = 5_000;
pub const KF21_REMOTE_SIGN_TIMEOUT_MS: i64 = 5_000;

/// Native evidence is intentionally opaque to the control plane. Provider
/// implementations parse and validate cloud identity documents, TPM quotes or
/// confidential-compute evidence without persisting raw secrets in the fleet DB.
pub struct RuntimeNativeHostEvidence {
    /// Opaque bytes only. Provider identity and evidence format are derived by
    /// the configured native verifier, never accepted as caller-supplied labels.
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for RuntimeNativeHostEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimeNativeHostEvidence")
            .field("bytes", &"[REDACTED]")
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

impl RuntimeNativeHostEvidence {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.bytes.is_empty() || self.bytes.len() > KF21_MAX_NATIVE_EVIDENCE_BYTES {
            return Err(AppError::validation(
                "KF21 native host evidence is empty or exceeds its strict size bound",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeNativeHostEvidenceRequest {
    pub authority_key: String,
    pub node_id: String,
    pub identity_epoch: u64,
    pub challenge_nonce: String,
    pub serving_key_id: String,
    pub serving_public_key_sha256: String,
    pub expected_host_identity_issuer: String,
    pub expected_host_identity_sha256: String,
    pub now_unix_ms: i64,
    /// Provider adapter must cancel/reject work after this trusted deadline.
    pub deadline_unix_ms: i64,
}

/// Claims returned only after a provider-specific verifier has cryptographically
/// validated native evidence and bound it to the supplied challenge and serving key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeVerifiedNativeHostEvidence {
    pub authority_key: String,
    pub node_id: String,
    pub identity_epoch: u64,
    pub challenge_nonce: String,
    pub host_identity_issuer: String,
    pub host_identity_sha256: String,
    pub boot_id_sha256: String,
    pub runtime_measurement_sha256: String,
    pub hardware_backed: bool,
    pub serving_key_id: String,
    pub serving_public_key_sha256: String,
    pub provider_id: String,
    pub evidence_format: String,
    pub evidence_issued_at_unix_ms: i64,
    pub evidence_expires_at_unix_ms: i64,
    pub verifier_id: String,
    pub verifier_version: String,
}

impl RuntimeVerifiedNativeHostEvidence {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.authority_key.is_empty()
            || self.authority_key.len() > 160
            || !self.authority_key.is_ascii()
            || self.node_id.is_empty()
            || self.node_id.len() > 128
            || !self.node_id.is_ascii()
            || self.identity_epoch == 0
            || self.challenge_nonce.len() != 32
            || !self
                .challenge_nonce
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || self.host_identity_issuer.is_empty()
            || self.host_identity_issuer.len() > 96
            || !self.host_identity_issuer.is_ascii()
            || self.serving_key_id.is_empty()
            || self.serving_key_id.len() > 128
            || !self.serving_key_id.is_ascii()
            || self.provider_id.is_empty()
            || self.provider_id.len() > 64
            || !self.provider_id.is_ascii()
            || self.evidence_format.is_empty()
            || self.evidence_format.len() > 96
            || !self.evidence_format.is_ascii()
            || self.verifier_id.is_empty()
            || self.verifier_id.len() > 128
            || !self.verifier_id.is_ascii()
            || self.verifier_version.is_empty()
            || self.verifier_version.len() > 64
            || !self.verifier_version.is_ascii()
            || self.evidence_issued_at_unix_ms <= 0
            || self.evidence_expires_at_unix_ms <= self.evidence_issued_at_unix_ms
        {
            return Err(AppError::validation("KF21 verified native evidence claims have invalid identity, verifier or timestamps"));
        }
        for (name, digest) in [
            ("host identity", &self.host_identity_sha256),
            ("boot id", &self.boot_id_sha256),
            ("runtime measurement", &self.runtime_measurement_sha256),
            ("serving public key", &self.serving_public_key_sha256),
        ] {
            validate_digest(name, digest)?;
        }
        Ok(())
    }
}

/// Trusted clock required by the KF21 broker. It is injected so deadlines
/// can be rechecked after asynchronous provider and signer calls; there is no
/// permissive wall-clock fallback in the broker constructor. Implementations
/// must provide a trustworthy Unix-time source that is bounded to the challenge
/// issuer and never moves backwards during a broker lifetime. The broker also
/// maintains a shared high-water mark and rejects observed rollback.
pub trait RuntimeFleetAttestationClock: Send + Sync {
    fn now_unix_ms(&self) -> i64;
}

/// Provider-specific native evidence verifier. A cloud/TPM adapter must verify
/// signatures/chains, audience, nonce, identity, boot state, runtime measurement
/// and serving-key binding before returning claims. There is no default impl.
pub trait RuntimeNativeHostEvidenceVerifier: Send + Sync {
    fn verify<'a>(
        &'a self,
        evidence: RuntimeNativeHostEvidence,
        request: RuntimeNativeHostEvidenceRequest,
    ) -> BoxFuture<'a, Result<RuntimeVerifiedNativeHostEvidence, AppError>>;
}

/// Remote signer boundary for the host-identity broker. Implementations should
/// call a KMS/HSM-backed signing service and must not export private key bytes.
pub trait RuntimeFleetRemoteSigner: Send + Sync {
    fn sign<'a>(
        &'a self,
        key_id: &'a str,
        role: &'a str,
        message: &'a [u8],
        deadline_unix_ms: i64,
    ) -> BoxFuture<'a, Result<String, AppError>>;
}

/// Durable proof provenance retained alongside the serving-host receipt. Raw
/// native evidence is deliberately excluded; its exact digest and signed broker
/// statement are sufficient to audit which verifier made the decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeProviderEvidenceReceipt {
    pub statement_sha256: String,
    pub signed_statement: Vec<u8>,
    pub signature_envelope_json: String,
    pub provider_id: String,
    pub evidence_format: String,
    pub evidence_sha256: String,
    pub verifier_id: String,
    pub verifier_version: String,
}

impl RuntimeProviderEvidenceReceipt {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.signed_statement.is_empty()
            || self.signed_statement.len() > 64 * 1024
            || self.signature_envelope_json.is_empty()
            || self.signature_envelope_json.len() > 4096
            || self.provider_id.is_empty()
            || self.provider_id.len() > 64
            || !self.provider_id.is_ascii()
            || self.evidence_format.is_empty()
            || self.evidence_format.len() > 96
            || !self.evidence_format.is_ascii()
            || self.verifier_id.is_empty()
            || self.verifier_id.len() > 128
            || !self.verifier_id.is_ascii()
            || self.verifier_version.is_empty()
            || self.verifier_version.len() > 64
            || !self.verifier_version.is_ascii()
        {
            return Err(AppError::validation(
                "KF21 provider evidence receipt is outside its bounds",
            ));
        }
        validate_digest("provider statement", &self.statement_sha256)?;
        validate_digest("native evidence", &self.evidence_sha256)?;
        if sha256_lower_hex(&self.signed_statement) != self.statement_sha256 {
            return Err(AppError::validation(
                "KF21 provider statement digest differs from exact signed bytes",
            ));
        }
        let statement: RuntimeProviderIdentityStatement =
            serde_json::from_slice(&self.signed_statement).map_err(|_| {
                AppError::validation(
                    "KF21 provider identity statement is malformed JSON or has unknown fields",
                )
            })?;
        let canonical = serde_json::to_vec(&statement).map_err(|_| {
            AppError::validation("KF21 provider statement cannot be canonically encoded")
        })?;
        if canonical != self.signed_statement {
            return Err(AppError::denied(
                "KF21 provider statement is not canonical JSON",
            ));
        }
        let envelope: serde_json::Value = serde_json::from_str(&self.signature_envelope_json)
            .map_err(|_| AppError::validation("KF21 provider signature envelope is malformed"))?;
        let signature = envelope
            .get("sig")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if envelope.get("alg").and_then(serde_json::Value::as_str) != Some("ed25519")
            || envelope
                .get("key_id")
                .and_then(serde_json::Value::as_str)
                .is_none()
            || signature.len() != 128
            || !signature
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(AppError::validation(
                "KF21 provider signature envelope is incomplete or malformed",
            ));
        }
        if statement.schema != KF21_PROVIDER_IDENTITY_SCHEMA
            || statement.provider_id.as_deref() != Some(self.provider_id.as_str())
            || statement.evidence_format.as_deref() != Some(self.evidence_format.as_str())
            || statement.evidence_sha256.as_deref() != Some(self.evidence_sha256.as_str())
            || statement.verifier_id.as_deref() != Some(self.verifier_id.as_str())
            || statement.verifier_version.as_deref() != Some(self.verifier_version.as_str())
        {
            return Err(AppError::validation(
                "KF21 provider evidence provenance differs from signed statement",
            ));
        }
        Ok(())
    }
}

/// Strict v2 provider identity statement. Optional provenance fields are
/// omitted only for legacy KF20 v1 statements; KF21 broker output always sets all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeProviderIdentityStatement {
    pub schema: String,
    pub authority_key: String,
    pub node_id: String,
    pub identity_epoch: u64,
    pub challenge_nonce: String,
    pub host_identity_issuer: String,
    pub host_identity_sha256: String,
    pub boot_id_sha256: String,
    pub runtime_measurement_sha256: String,
    pub hardware_backed: bool,
    pub serving_key_id: String,
    pub serving_public_key_sha256: String,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier_version: Option<String>,
}

#[cfg(test)]
mod kf21_provider_provenance_tests {
    use super::*;

    fn provider_receipt() -> RuntimeProviderEvidenceReceipt {
        let statement = RuntimeProviderIdentityStatement {
            schema: KF21_PROVIDER_IDENTITY_SCHEMA.to_owned(),
            authority_key: "authority-kf21".to_owned(),
            node_id: "node-kf21".to_owned(),
            identity_epoch: 3,
            challenge_nonce: "a".repeat(32),
            host_identity_issuer: "test-provider".to_owned(),
            host_identity_sha256: "b".repeat(64),
            boot_id_sha256: "c".repeat(64),
            runtime_measurement_sha256: "d".repeat(64),
            hardware_backed: true,
            serving_key_id: "serving-key-1".to_owned(),
            serving_public_key_sha256: "e".repeat(64),
            issued_at_unix_ms: 1_800_000_000_000,
            expires_at_unix_ms: 1_800_000_060_000,
            provider_id: Some("test-provider".to_owned()),
            evidence_format: Some("fixture/v1".to_owned()),
            evidence_sha256: Some("f".repeat(64)),
            verifier_id: Some("test-verifier".to_owned()),
            verifier_version: Some("1.2.3".to_owned()),
        };
        let bytes = serde_json::to_vec(&statement).unwrap();
        RuntimeProviderEvidenceReceipt {
            statement_sha256: sha256_lower_hex(&bytes),
            signed_statement: bytes,
            signature_envelope_json: format!(
                r#"{{"alg":"ed25519","key_id":"provider-key-1","sig":"{}"}}"#,
                "0".repeat(128)
            ),
            provider_id: "test-provider".to_owned(),
            evidence_format: "fixture/v1".to_owned(),
            evidence_sha256: "f".repeat(64),
            verifier_id: "test-verifier".to_owned(),
            verifier_version: "1.2.3".to_owned(),
        }
    }

    #[test]
    fn provider_receipt_validates_exact_canonical_statement_and_provenance() {
        let receipt = provider_receipt();
        assert!(receipt.validate().is_ok());

        let mut changed_digest = receipt.clone();
        changed_digest.evidence_sha256 = "0".repeat(64);
        assert!(
            changed_digest.validate().is_err(),
            "provenance digest must match the signed statement"
        );

        let mut changed_statement = receipt.clone();
        changed_statement.signed_statement.push(b' ');
        assert!(
            changed_statement.validate().is_err(),
            "exact signed bytes are immutable and digest-bound"
        );

        let mut malformed_envelope = receipt;
        malformed_envelope.signature_envelope_json =
            r#"{"alg":"ed25519","key_id":"provider-key-1","sig":"AA=="}"#.to_owned();
        assert!(
            malformed_envelope.validate().is_err(),
            "signature envelope must be fixed-length Ed25519 hex"
        );
    }

    #[test]
    fn native_evidence_is_bounded_and_debug_redacted() {
        let evidence = RuntimeNativeHostEvidence {
            bytes: b"sensitive-native-proof-material".to_vec(),
        };
        assert!(evidence.validate().is_ok());
        let debug = format!("{evidence:?}");
        assert!(debug.contains("REDACTED"));
        assert!(!debug.contains("sensitive-native-proof-material"));

        let oversized = RuntimeNativeHostEvidence {
            bytes: vec![0; KF21_MAX_NATIVE_EVIDENCE_BYTES + 1],
        };
        assert!(
            oversized.validate().is_err(),
            "provider evidence input must have a strict memory bound"
        );
    }
}
