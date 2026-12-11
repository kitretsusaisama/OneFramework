//! KF20 serving-host trust enforcement.
//!
//! A successful proof is bound to a database-issued, single-use challenge,
//! stable node identity, process incarnation, protocol, capabilities, executable
//! bundle and measured runtime. The database ledger consumes the challenge and
//! records the receipt atomically. Callers must not enroll a node from unsigned
//! metadata or from a receipt returned by an untrusted host.

use std::sync::Arc;

use eghil_contracts::{
    RuntimeFleetAttestationChallenge, RuntimeFleetExpectedHostIdentityBinding,
    RuntimeFleetHostAttestationReceipt, RuntimeFleetTrustAdminAction,
    RuntimeFleetTrustAdminAuthorizer, RuntimeFleetTrustAdminContext, RuntimeFleetTrustLedger,
    RuntimeFleetTrustPolicy, RuntimeHostAttestationStatement, RuntimeHostIdentityEvidenceVerifier,
    RuntimeHostIdentityProof, RuntimeProviderEvidenceReceipt, RuntimeProviderIdentityStatement,
    RuntimeVerifiedHostIdentity, KF20_HOST_ATTESTATION_SCHEMA, KF20_MIN_SERVING_PROTOCOL_VERSION,
    KF20_PROVIDER_IDENTITY_SCHEMA, KF21_PROVIDER_IDENTITY_SCHEMA,
};
use eghil_foundation::AppError;
use eghil_integrity::signature::{sha256_hex, SignatureEnvelope, TrustPolicyMode, TrustRoot};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MAX_STATEMENT_BYTES: usize = 16 * 1024;
const MAX_PROVIDER_STATEMENT_BYTES: usize = 64 * 1024;

/// Verifies canonical host-identity statements signed by a separately reviewed
/// provider-broker key. A provider adapter must verify native provider evidence
/// (for example an instance identity document or TPM quote) before it emits
/// this signed statement. No development or permissive fallback is provided.
#[derive(Clone)]
pub struct PinnedProviderIdentityEvidenceVerifier {
    trust_root: Arc<TrustRoot>,
    trust_root_sha256: String,
}

impl PinnedProviderIdentityEvidenceVerifier {
    pub fn new(trust_root_raw: &str) -> Result<Self, AppError> {
        let root = TrustRoot::from_toml(trust_root_raw)
            .map_err(|_| AppError::denied("KF20 host-identity provider trust root is malformed"))?;
        if root.policy_mode() != TrustPolicyMode::Enforce {
            return Err(AppError::denied(
                "KF20 host-identity provider root must use policy mode=enforce",
            ));
        }
        Ok(Self {
            trust_root: Arc::new(root),
            trust_root_sha256: sha256_hex(trust_root_raw.as_bytes()),
        })
    }
}

impl RuntimeHostIdentityEvidenceVerifier for PinnedProviderIdentityEvidenceVerifier {
    fn trust_root_sha256(&self) -> &str {
        &self.trust_root_sha256
    }

    fn verify<'a>(
        &'a self,
        proof: RuntimeHostIdentityProof,
        expected_binding: &'a RuntimeFleetExpectedHostIdentityBinding,
        challenge_nonce: &'a str,
        serving_key_id: &'a str,
        serving_public_key_hex: &'a str,
        now_unix_ms: i64,
    ) -> eghil_foundation::futures::BoxFuture<'a, Result<RuntimeVerifiedHostIdentity, AppError>>
    {
        Box::pin(async move {
            if proof.signed_statement.is_empty()
                || proof.signed_statement.len() > MAX_PROVIDER_STATEMENT_BYTES
                || proof.signature_envelope_json.len() > 4096
            {
                return Err(AppError::validation(
                    "KF20 provider identity proof is empty or exceeds its bound",
                ));
            }
            expected_binding.validate()?;
            let envelope =
                SignatureEnvelope::parse(&proof.signature_envelope_json).map_err(|_| {
                    AppError::denied("KF20 provider identity signature envelope is malformed")
                })?;
            if !self
                .trust_root
                .is_authorized_for_role("host-identity", &envelope.key_id)
            {
                return Err(AppError::denied(
                    "KF20 provider key is not authorized for the host-identity role",
                ));
            }
            envelope
                .verify(&self.trust_root, &proof.signed_statement)
                .map_err(|_| {
                    AppError::denied("KF20 provider identity signature is invalid or revoked")
                })?;
            let statement: RuntimeProviderIdentityStatement =
                serde_json::from_slice(&proof.signed_statement).map_err(|_| {
                    AppError::validation(
                        "KF20 provider identity statement is malformed or has unknown fields",
                    )
                })?;
            let canonical_statement = serde_json::to_vec(&statement).map_err(|_| {
                AppError::validation(
                    "KF20 provider identity statement cannot be canonically encoded",
                )
            })?;
            if canonical_statement != proof.signed_statement {
                return Err(AppError::denied(
                    "KF20 provider identity statement is not in canonical JSON form",
                ));
            }
            if (statement.schema != KF20_PROVIDER_IDENTITY_SCHEMA
                && statement.schema != KF21_PROVIDER_IDENTITY_SCHEMA)
                || statement.authority_key != expected_binding.authority_key
                || statement.node_id != expected_binding.node_id
                || statement.identity_epoch != expected_binding.identity_epoch
                || statement.challenge_nonce != challenge_nonce
                || statement.host_identity_issuer != expected_binding.host_identity_issuer
                || statement.host_identity_sha256 != expected_binding.host_identity_sha256
                || statement.serving_key_id != serving_key_id
                || statement.serving_public_key_sha256
                    != sha256_hex(serving_public_key_hex.as_bytes())
            {
                return Err(AppError::denied("KF20 provider identity statement is not bound to the enrolled node, identity epoch, challenge and serving key"));
            }
            for (name, digest) in [
                ("host identity", &statement.host_identity_sha256),
                ("boot id", &statement.boot_id_sha256),
                ("runtime measurement", &statement.runtime_measurement_sha256),
                ("serving public key", &statement.serving_public_key_sha256),
            ] {
                if digest.len() != 64
                    || !digest
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                {
                    return Err(AppError::validation(format!(
                        "KF20 provider {name} digest is invalid"
                    )));
                }
            }
            if statement.issued_at_unix_ms <= 0
                || statement.expires_at_unix_ms <= statement.issued_at_unix_ms
                || statement.issued_at_unix_ms > now_unix_ms.saturating_add(30_000)
                || statement.expires_at_unix_ms <= now_unix_ms
                || statement
                    .expires_at_unix_ms
                    .saturating_sub(statement.issued_at_unix_ms)
                    > 300_000
            {
                return Err(AppError::denied("KF20 provider identity statement is stale, expired or exceeds its five-minute lifetime"));
            }
            let provider_evidence = if statement.schema == KF21_PROVIDER_IDENTITY_SCHEMA {
                let provider_id = statement
                    .provider_id
                    .as_ref()
                    .ok_or_else(|| AppError::validation("KF21 provider ID is missing"))?;
                let evidence_format = statement
                    .evidence_format
                    .as_ref()
                    .ok_or_else(|| AppError::validation("KF21 evidence format is missing"))?;
                let evidence_sha256 = statement
                    .evidence_sha256
                    .as_ref()
                    .ok_or_else(|| AppError::validation("KF21 evidence digest is missing"))?;
                let verifier_id = statement
                    .verifier_id
                    .as_ref()
                    .ok_or_else(|| AppError::validation("KF21 verifier ID is missing"))?;
                let verifier_version = statement
                    .verifier_version
                    .as_ref()
                    .ok_or_else(|| AppError::validation("KF21 verifier version is missing"))?;
                Some(RuntimeProviderEvidenceReceipt {
                    statement_sha256: sha256_hex(&proof.signed_statement),
                    signed_statement: proof.signed_statement.clone(),
                    signature_envelope_json: proof.signature_envelope_json.clone(),
                    provider_id: provider_id.clone(),
                    evidence_format: evidence_format.clone(),
                    evidence_sha256: evidence_sha256.clone(),
                    verifier_id: verifier_id.clone(),
                    verifier_version: verifier_version.clone(),
                })
            } else if statement.schema == KF20_PROVIDER_IDENTITY_SCHEMA {
                if statement.provider_id.is_some()
                    || statement.evidence_format.is_some()
                    || statement.evidence_sha256.is_some()
                    || statement.verifier_id.is_some()
                    || statement.verifier_version.is_some()
                {
                    return Err(AppError::validation(
                        "KF20 provider identity statement must not carry partial KF21 provenance",
                    ));
                }
                None
            } else {
                return Err(AppError::denied(
                    "provider identity statement schema is not supported",
                ));
            };
            Ok(RuntimeVerifiedHostIdentity {
                host_identity_issuer: statement.host_identity_issuer,
                host_identity_sha256: statement.host_identity_sha256,
                boot_id_sha256: statement.boot_id_sha256,
                runtime_measurement_sha256: statement.runtime_measurement_sha256,
                hardware_backed: statement.hardware_backed,
                serving_key_id: statement.serving_key_id,
                serving_public_key_sha256: statement.serving_public_key_sha256,
                verified_at_unix_ms: statement.issued_at_unix_ms,
                expires_at_unix_ms: statement.expires_at_unix_ms,
                provider_evidence,
            })
        })
    }
}

#[derive(Clone)]
pub struct RuntimeFleetTrustManager {
    ledger: Arc<dyn RuntimeFleetTrustLedger>,
    trust_root: Arc<TrustRoot>,
    identity_verifier: Arc<dyn RuntimeHostIdentityEvidenceVerifier>,
    admin_authorizer: Arc<dyn RuntimeFleetTrustAdminAuthorizer>,
    trust_root_sha256: String,
    identity_provider_root_sha256: String,
}

impl RuntimeFleetTrustManager {
    /// The root digest is computed from the exact reviewed TOML bytes loaded by
    /// the host. A database policy pins this digest and its own monotonic epoch.
    pub fn new(
        ledger: Arc<dyn RuntimeFleetTrustLedger>,
        identity_verifier: Arc<dyn RuntimeHostIdentityEvidenceVerifier>,
        admin_authorizer: Arc<dyn RuntimeFleetTrustAdminAuthorizer>,
        trust_root_raw: &str,
    ) -> Result<Self, AppError> {
        let trust_root = TrustRoot::from_toml(trust_root_raw)
            .map_err(|_| AppError::denied("KF20 serving-host trust root is malformed"))?;
        if trust_root.policy_mode() != TrustPolicyMode::Enforce {
            return Err(AppError::denied(
                "KF20 production fleet trust requires trust-root policy mode=enforce",
            ));
        }
        let identity_provider_root_sha256 = identity_verifier.trust_root_sha256().to_owned();
        if identity_provider_root_sha256.len() != 64
            || !identity_provider_root_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(AppError::denied(
                "KF20 identity-provider verifier must expose a valid pinned trust-root digest",
            ));
        }
        Ok(Self {
            ledger,
            trust_root: Arc::new(trust_root),
            identity_verifier,
            admin_authorizer,
            trust_root_sha256: sha256_hex(trust_root_raw.as_bytes()),
            identity_provider_root_sha256,
        })
    }

    pub fn trust_root_sha256(&self) -> &str {
        &self.trust_root_sha256
    }

    pub async fn write_policy(
        &self,
        mut policy: RuntimeFleetTrustPolicy,
        expected_policy_epoch: Option<u64>,
        admin_context: RuntimeFleetTrustAdminContext,
        now_unix_ms: i64,
    ) -> Result<RuntimeFleetTrustPolicy, AppError> {
        admin_context.validate(now_unix_ms)?;
        self.admin_authorizer
            .authorize(
                if expected_policy_epoch.is_some() {
                    RuntimeFleetTrustAdminAction::RotatePolicy
                } else {
                    RuntimeFleetTrustAdminAction::InitializePolicy
                },
                &policy.authority_key,
                policy.operation_id,
                expected_policy_epoch,
                admin_context,
                now_unix_ms,
            )
            .await?;
        policy.trust_root_sha256 = self.trust_root_sha256.clone();
        policy.identity_provider_root_sha256 = self.identity_provider_root_sha256.clone();
        policy.validate()?;
        self.ledger
            .write_policy(policy, expected_policy_epoch)
            .await
    }

    /// Pin or rotate the expected machine identity for a declared fleet node.
    /// The caller must authorize the operator and bind the change to an
    /// external change ticket before invoking this control-plane method.
    pub async fn bind_expected_host_identity(
        &self,
        binding: RuntimeFleetExpectedHostIdentityBinding,
        expected_identity_epoch: Option<u64>,
        admin_context: RuntimeFleetTrustAdminContext,
        now_unix_ms: i64,
    ) -> Result<RuntimeFleetExpectedHostIdentityBinding, AppError> {
        admin_context.validate(now_unix_ms)?;
        self.admin_authorizer
            .authorize(
                if expected_identity_epoch.is_some() {
                    RuntimeFleetTrustAdminAction::RebindHostIdentity
                } else {
                    RuntimeFleetTrustAdminAction::BindHostIdentity
                },
                &binding.authority_key,
                binding.operation_id,
                expected_identity_epoch,
                admin_context,
                now_unix_ms,
            )
            .await?;
        binding.validate()?;
        let policy = self
            .ledger
            .read_policy(&binding.authority_key)
            .await?
            .ok_or_else(|| {
                AppError::denied("KF20 fleet trust policy must exist before identity binding")
            })?;
        policy.validate()?;
        if policy.trust_root_sha256 != self.trust_root_sha256
            || policy.identity_provider_root_sha256 != self.identity_provider_root_sha256
            || !policy
                .allowed_identity_issuers
                .iter()
                .any(|issuer| issuer == &binding.host_identity_issuer)
        {
            return Err(AppError::denied(
                "KF20 expected host identity does not satisfy the pinned trust policy",
            ));
        }
        self.ledger
            .write_expected_host_identity(binding, expected_identity_epoch)
            .await
    }

    /// Creates and persists a bounded one-time challenge. `now_unix_ms` is
    /// supplied by the trusted host clock; DB-side expiry checks remain
    /// authoritative when the proof is consumed.
    pub async fn issue_challenge(
        &self,
        authority_key: &str,
        node_id: &str,
        now_unix_ms: i64,
        ttl_ms: u64,
    ) -> Result<RuntimeFleetAttestationChallenge, AppError> {
        let policy = self
            .ledger
            .read_policy(authority_key)
            .await?
            .ok_or_else(|| AppError::denied("KF20 fleet trust policy is not initialized"))?;
        policy.validate()?;
        if policy.trust_root_sha256 != self.trust_root_sha256
            || policy.identity_provider_root_sha256 != self.identity_provider_root_sha256
        {
            return Err(AppError::denied("KF20 loaded serving or identity-provider trust root differs from the database-pinned trust policy"));
        }
        if ttl_ms == 0 || ttl_ms > policy.max_attestation_ttl_ms.min(120_000) {
            return Err(AppError::validation(
                "KF20 challenge TTL exceeds the trust policy",
            ));
        }
        let ttl = i64::try_from(ttl_ms)
            .map_err(|_| AppError::validation("KF20 challenge TTL overflows"))?;
        let binding = self
            .ledger
            .read_expected_host_identity(authority_key, node_id)
            .await?
            .ok_or_else(|| {
                AppError::denied(
                    "KF20 challenge issuance requires an operator-pinned expected host identity",
                )
            })?;
        binding.validate()?;
        if !policy
            .allowed_identity_issuers
            .iter()
            .any(|issuer| issuer == &binding.host_identity_issuer)
        {
            return Err(AppError::denied(
                "KF20 expected host identity issuer is not allowed by the active trust policy",
            ));
        }
        let challenge = RuntimeFleetAttestationChallenge {
            authority_key: authority_key.to_owned(),
            node_id: node_id.to_owned(),
            challenge_id: Uuid::new_v4(),
            host_identity_epoch: binding.identity_epoch,
            policy_epoch: policy.policy_epoch,
            trust_root_sha256: policy.trust_root_sha256.clone(),
            identity_provider_root_sha256: policy.identity_provider_root_sha256.clone(),
            nonce: Uuid::new_v4().simple().to_string(),
            issued_at_unix_ms: now_unix_ms,
            expires_at_unix_ms: now_unix_ms
                .checked_add(ttl)
                .ok_or_else(|| AppError::validation("KF20 challenge expiry overflows"))?,
        };
        challenge.validate()?;
        self.ledger.issue_challenge(challenge.clone()).await?;
        Ok(challenge)
    }

    /// Verify exact signed bytes, then consume the stored challenge and append
    /// the durable receipt. Reusing a challenge or losing the policy epoch race
    /// fails closed.
    pub async fn verify_and_consume(
        &self,
        authority_key: &str,
        node_id: &str,
        challenge_id: Uuid,
        signed_statement: &[u8],
        signature_envelope_json: &str,
        identity_evidence: RuntimeHostIdentityProof,
        now_unix_ms: i64,
    ) -> Result<RuntimeFleetHostAttestationReceipt, AppError> {
        if signed_statement.is_empty() || signed_statement.len() > MAX_STATEMENT_BYTES {
            return Err(AppError::validation(
                "KF20 host-attestation statement is empty or exceeds 16 KiB",
            ));
        }
        if identity_evidence.signed_statement.is_empty()
            || identity_evidence.signed_statement.len() > MAX_PROVIDER_STATEMENT_BYTES
            || identity_evidence.signature_envelope_json.len() > 4096
        {
            return Err(AppError::validation(
                "KF20 external host-identity evidence is empty or exceeds its bound",
            ));
        }
        let policy = self
            .ledger
            .read_policy(authority_key)
            .await?
            .ok_or_else(|| AppError::denied("KF20 fleet trust policy is not initialized"))?;
        policy.validate()?;
        if policy.trust_root_sha256 != self.trust_root_sha256
            || policy.identity_provider_root_sha256 != self.identity_provider_root_sha256
        {
            return Err(AppError::denied("KF20 serving or identity-provider trust-root digest does not match active database policy"));
        }
        let challenge = self
            .ledger
            .read_challenge(authority_key, node_id, challenge_id)
            .await?
            .ok_or_else(|| {
                AppError::denied(
                    "KF20 host-attestation challenge is unknown, expired or already consumed",
                )
            })?;
        challenge.validate()?;
        let expected_binding = self
            .ledger
            .read_expected_host_identity(authority_key, node_id)
            .await?
            .ok_or_else(|| {
                AppError::denied("KF20 operator-pinned host identity binding is missing")
            })?;
        expected_binding.validate()?;
        if challenge.host_identity_epoch != expected_binding.identity_epoch {
            return Err(AppError::denied("KF20 host identity mapping changed after challenge issue; a fresh challenge is required"));
        }
        if challenge.policy_epoch != policy.policy_epoch
            || challenge.trust_root_sha256 != policy.trust_root_sha256
            || challenge.identity_provider_root_sha256 != policy.identity_provider_root_sha256
        {
            return Err(AppError::denied("KF20 challenge was issued under a different policy epoch or trust-root snapshot; a fresh challenge is required"));
        }

        let envelope = SignatureEnvelope::parse(signature_envelope_json).map_err(|_| {
            AppError::denied("KF20 host-attestation signature envelope is malformed")
        })?;
        if !self
            .trust_root
            .is_authorized_for_role("serving-host", &envelope.key_id)
        {
            return Err(AppError::denied(
                "KF20 signing key is not authorized for the serving-host role",
            ));
        }
        envelope
            .verify(&self.trust_root, signed_statement)
            .map_err(|_| {
                AppError::denied("KF20 host-attestation signature is invalid or its key is revoked")
            })?;

        let statement: RuntimeHostAttestationStatement = serde_json::from_slice(signed_statement)
            .map_err(|_| {
            AppError::validation(
                "KF20 host-attestation statement is malformed or has unknown fields",
            )
        })?;
        let canonical_statement = serde_json::to_vec(&statement).map_err(|_| {
            AppError::validation("KF20 host-attestation statement cannot be canonically encoded")
        })?;
        if canonical_statement != signed_statement {
            return Err(AppError::denied(
                "KF20 host-attestation statement is not in canonical JSON form",
            ));
        }
        let trusted_key = self.trust_root.key(&envelope.key_id).ok_or_else(|| {
            AppError::denied(
                "KF20 serving-host signing key is not present in the reviewed trust root",
            )
        })?;
        // The verifier receives the reviewed public key and single-use nonce;
        // provider-specific code must cryptographically bind that key to this
        // machine rather than trusting the host's self-reported hardware flag.
        let verified_identity = self
            .identity_verifier
            .verify(
                identity_evidence,
                &expected_binding,
                &challenge.nonce,
                &envelope.key_id,
                &trusted_key.public_key,
                now_unix_ms,
            )
            .await?;
        verified_identity.validate()?;
        #[cfg(feature = "fleet-attestation-broker")]
        if verified_identity.provider_evidence.is_none() {
            return Err(AppError::denied("KF21 attestation consume requires a v2 provider proof with durable provenance; legacy v1 is read-only compatibility"));
        }
        if verified_identity.serving_key_id != envelope.key_id
            || verified_identity.serving_public_key_sha256
                != sha256_hex(trusted_key.public_key.as_bytes())
            || verified_identity.host_identity_issuer != expected_binding.host_identity_issuer
            || verified_identity.host_identity_sha256 != expected_binding.host_identity_sha256
        {
            return Err(AppError::denied("KF20 provider evidence is not bound to the reviewed signing key and pinned fleet-host identity"));
        }
        Self::validate_statement(
            &statement,
            &verified_identity,
            &expected_binding,
            &policy,
            &challenge,
            authority_key,
            node_id,
            now_unix_ms,
        )?;

        let receipt = RuntimeFleetHostAttestationReceipt {
            attestation_id: Uuid::new_v4(),
            authority_key: statement.authority_key,
            node_id: statement.node_id,
            node_incarnation_id: statement.node_incarnation_id,
            challenge_id: statement.challenge_id,
            challenge_nonce: challenge.nonce.clone(),
            key_id: envelope.key_id,
            statement_sha256: sha256_hex(signed_statement),
            signed_statement: signed_statement.to_vec(),
            signature_envelope_json: signature_envelope_json.to_owned(),
            trust_root_sha256: self.trust_root_sha256.clone(),
            policy_epoch: policy.policy_epoch,
            protocol_version: statement.protocol_version,
            capabilities_sha256: statement.capabilities_sha256,
            executable_bundle_sha256: statement.executable_bundle_sha256,
            runtime_measurement_sha256: statement.runtime_measurement_sha256,
            host_identity_issuer: statement.host_identity_issuer,
            host_identity_sha256: statement.host_identity_sha256,
            host_identity_epoch: statement.host_identity_epoch,
            boot_id_sha256: statement.boot_id_sha256,
            hardware_backed: statement.hardware_backed,
            issued_at_unix_ms: statement.issued_at_unix_ms,
            expires_at_unix_ms: statement.expires_at_unix_ms,
            provider_evidence: verified_identity.provider_evidence.clone(),
        };
        receipt.validate()?;
        self.ledger.consume_verified(receipt).await
    }

    fn validate_statement(
        s: &RuntimeHostAttestationStatement,
        verified_identity: &RuntimeVerifiedHostIdentity,
        expected_binding: &RuntimeFleetExpectedHostIdentityBinding,
        policy: &RuntimeFleetTrustPolicy,
        challenge: &RuntimeFleetAttestationChallenge,
        authority_key: &str,
        node_id: &str,
        now_ms: i64,
    ) -> Result<(), AppError> {
        if s.schema != KF20_HOST_ATTESTATION_SCHEMA
            || s.authority_key != authority_key
            || s.node_id != node_id
            || s.challenge_id != challenge.challenge_id
            || s.challenge_nonce != challenge.nonce
            || s.host_identity_epoch != expected_binding.identity_epoch
            || s.host_identity_epoch != challenge.host_identity_epoch
            || expected_binding.authority_key != authority_key
            || expected_binding.node_id != node_id
            || s.node_incarnation_id.is_nil()
        {
            return Err(AppError::denied(
                "KF20 host-attestation identity is not bound to the stored challenge",
            ));
        }
        for (name, value) in [
            ("capabilities", &s.capabilities_sha256),
            ("executable bundle", &s.executable_bundle_sha256),
            ("runtime measurement", &s.runtime_measurement_sha256),
            ("host identity", &s.host_identity_sha256),
            ("boot id", &s.boot_id_sha256),
        ] {
            if value.len() != 64
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(AppError::validation(format!(
                    "KF20 {name} digest is invalid"
                )));
            }
        }
        if s.protocol_version
            < policy
                .minimum_protocol_version
                .max(KF20_MIN_SERVING_PROTOCOL_VERSION)
        {
            return Err(AppError::denied(
                "KF20 serving protocol is below the trusted protocol floor",
            ));
        }
        if verified_identity.host_identity_issuer != s.host_identity_issuer
            || verified_identity.host_identity_sha256 != s.host_identity_sha256
            || expected_binding.host_identity_issuer != s.host_identity_issuer
            || expected_binding.host_identity_sha256 != s.host_identity_sha256
            || verified_identity.boot_id_sha256 != s.boot_id_sha256
            || verified_identity.runtime_measurement_sha256 != s.runtime_measurement_sha256
            || verified_identity.hardware_backed != s.hardware_backed
            || !policy
                .allowed_identity_issuers
                .iter()
                .any(|issuer| issuer == &verified_identity.host_identity_issuer)
        {
            return Err(AppError::denied("KF20 host-signed identity claims differ from independently verified provider evidence"));
        }
        if verified_identity.serving_key_id.is_empty()
            || policy.require_hardware_backed && !verified_identity.hardware_backed
        {
            return Err(AppError::denied("KF20 fleet policy requires a hardware-bound serving key and independently verified host evidence"));
        }
        if let Some(required) = &policy.required_runtime_measurement_sha256 {
            if &verified_identity.runtime_measurement_sha256 != required {
                return Err(AppError::denied("KF20 provider-verified runtime measurement differs from the required fleet baseline"));
            }
        }
        if verified_identity.expires_at_unix_ms < s.expires_at_unix_ms
            || verified_identity.expires_at_unix_ms <= now_ms
            || verified_identity.verified_at_unix_ms
                > now_ms.saturating_add(
                    i64::try_from(policy.clock_skew_allowance_ms).unwrap_or(i64::MAX),
                )
            || verified_identity.verified_at_unix_ms
                < now_ms.saturating_sub(
                    i64::try_from(policy.max_attestation_age_ms).unwrap_or(i64::MAX),
                )
        {
            return Err(AppError::denied(
                "KF20 external host-identity evidence is stale or expired",
            ));
        }
        let ttl = s
            .expires_at_unix_ms
            .checked_sub(s.issued_at_unix_ms)
            .ok_or_else(|| AppError::validation("KF20 attestation timestamp range overflow"))?;
        let age = now_ms
            .checked_sub(s.issued_at_unix_ms)
            .ok_or_else(|| AppError::validation("KF20 attestation age overflow"))?;
        let skew = i64::try_from(policy.clock_skew_allowance_ms).unwrap_or(i64::MAX);
        let max_ttl = i64::try_from(policy.max_attestation_ttl_ms).unwrap_or(i64::MAX);
        let max_age = i64::try_from(policy.max_attestation_age_ms).unwrap_or(i64::MAX);
        if ttl <= 0
            || ttl > max_ttl
            || s.issued_at_unix_ms > now_ms.saturating_add(skew)
            || s.issued_at_unix_ms < challenge.issued_at_unix_ms.saturating_sub(skew)
            || s.expires_at_unix_ms > challenge.expires_at_unix_ms.saturating_add(skew)
            || s.expires_at_unix_ms < now_ms.saturating_sub(skew)
            || age > max_age.saturating_add(skew)
        {
            return Err(AppError::denied(
                "KF20 host attestation is stale, premature or outside the challenge lifetime",
            ));
        }
        if now_ms > challenge.expires_at_unix_ms.saturating_add(skew) {
            return Err(AppError::denied(
                "KF20 host-attestation challenge has expired",
            ));
        }
        Ok(())
    }
}

/// Deterministic hash helper for tests and identity providers. The raw stable
/// provider identifier must not leave the attestor process.
pub fn host_identity_digest(issuer: &str, opaque_host_id: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"kelson-kf20-host-identity/v1\0");
    digest.update((issuer.len() as u64).to_be_bytes());
    digest.update(issuer.as_bytes());
    digest.update((opaque_host_id.len() as u64).to_be_bytes());
    digest.update(opaque_host_id.as_bytes());
    let bytes = digest.finalize();
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod kf20_provider_verifier_tests {
    use super::*;
    use eghil_contracts::{
        RuntimeFleetExpectedHostIdentityBinding, RuntimeHostIdentityEvidenceVerifier,
        RuntimeHostIdentityProof,
    };
    use eghil_integrity::signature::SigningKey;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_seed(&[seed; 32]).expect("fixed Ed25519 seed must be valid")
    }

    fn provider_root(key: &SigningKey) -> String {
        format!(
            "[policy]\nmode = \"enforce\"\nrevoked_keys = []\n\n[roles]\nhost-identity = [\"provider-test\"]\n\n[[key]]\nid = \"provider-test\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        )
    }

    #[tokio::test]
    async fn provider_identity_requires_real_signature_and_exact_challenge_binding() {
        let signer = signing_key(41);
        let raw_root = provider_root(&signer);
        let verifier = PinnedProviderIdentityEvidenceVerifier::new(&raw_root).unwrap();
        let binding = RuntimeFleetExpectedHostIdentityBinding {
            authority_key: "kf20-test-authority".to_owned(),
            node_id: "host-01".to_owned(),
            operation_id: Uuid::new_v4(),
            identity_epoch: 3,
            host_identity_issuer: "test-provider".to_owned(),
            host_identity_sha256: "a".repeat(64),
        };
        let now = 1_800_000_000_000_i64;
        let serving_public_key = "0123456789abcdef".repeat(4);
        let statement = RuntimeProviderIdentityStatement {
            schema: KF20_PROVIDER_IDENTITY_SCHEMA.to_owned(),
            authority_key: binding.authority_key.clone(),
            node_id: binding.node_id.clone(),
            identity_epoch: binding.identity_epoch,
            challenge_nonce: "b".repeat(32),
            host_identity_issuer: binding.host_identity_issuer.clone(),
            host_identity_sha256: binding.host_identity_sha256.clone(),
            boot_id_sha256: "c".repeat(64),
            runtime_measurement_sha256: "d".repeat(64),
            hardware_backed: true,
            serving_key_id: "serving-test".to_owned(),
            serving_public_key_sha256: sha256_hex(serving_public_key.as_bytes()),
            issued_at_unix_ms: now - 1_000,
            expires_at_unix_ms: now + 60_000,
            provider_id: None,
            evidence_format: None,
            evidence_sha256: None,
            verifier_id: None,
            verifier_version: None,
        };
        let bytes = serde_json::to_vec(&statement).unwrap();
        let envelope = signer.sign("provider-test", &bytes).to_json_pretty();
        let proof = RuntimeHostIdentityProof {
            signed_statement: bytes.clone(),
            signature_envelope_json: envelope.clone(),
        };

        let nonce = "b".repeat(32);
        let wrong_nonce = "f".repeat(32);
        let verified = verifier
            .verify(
                proof.clone(),
                &binding,
                &nonce,
                "serving-test",
                &serving_public_key,
                now,
            )
            .await
            .unwrap();
        assert_eq!(verified.host_identity_sha256, binding.host_identity_sha256);
        assert!(verified.hardware_backed);
        assert!(verified.validate().is_ok());

        let mut tampered = proof.clone();
        tampered.signed_statement[0] ^= 1;
        assert!(
            verifier
                .verify(
                    tampered,
                    &binding,
                    &nonce,
                    "serving-test",
                    &serving_public_key,
                    now,
                )
                .await
                .is_err(),
            "changed provider statement bytes must fail Ed25519 verification"
        );

        assert!(
            verifier
                .verify(
                    proof.clone(),
                    &binding,
                    &wrong_nonce,
                    "serving-test",
                    &serving_public_key,
                    now,
                )
                .await
                .is_err(),
            "a provider proof for another challenge nonce must be rejected"
        );

        let noncanonical = serde_json::to_string_pretty(&statement)
            .unwrap()
            .into_bytes();
        let noncanonical_proof = RuntimeHostIdentityProof {
            signed_statement: noncanonical.clone(),
            signature_envelope_json: signer.sign("provider-test", &noncanonical).to_json_pretty(),
        };
        assert!(
            verifier
                .verify(
                    noncanonical_proof,
                    &binding,
                    &nonce,
                    "serving-test",
                    &serving_public_key,
                    now,
                )
                .await
                .is_err(),
            "pretty-printed/noncanonical JSON must be rejected even when signed"
        );

        let record_only_root = raw_root.replace("mode = \"enforce\"", "mode = \"record-only\"");
        assert!(
            PinnedProviderIdentityEvidenceVerifier::new(&record_only_root).is_err(),
            "record-only provider roots must never enable production host identity verification"
        );

        let wrong_role_root = raw_root.replace(
            "host-identity = [\"provider-test\"]",
            "serving-host = [\"provider-test\"]",
        );
        let wrong_role_verifier =
            PinnedProviderIdentityEvidenceVerifier::new(&wrong_role_root).unwrap();
        assert!(
            wrong_role_verifier
                .verify(
                    proof,
                    &binding,
                    &nonce,
                    "serving-test",
                    &serving_public_key,
                    now,
                )
                .await
                .is_err(),
            "a valid signature without the host-identity role must be rejected"
        );
    }
}
