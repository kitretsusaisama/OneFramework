//! KF21 native-evidence broker and remote signing boundary.
//!
//! This module does not implement cloud-provider or TPM wire formats. Instead,
//! it defines the trusted orchestration boundary: a provider adapter must
//! validate native evidence, then this broker binds the result to the current
//! KF17/KF20 challenge and asks a remote signer to sign the canonical identity
//! statement. The returned signature is verified locally against the exact
//! pinned host-identity root before it is returned to the caller.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use eghil_contracts::{
    RuntimeFleetAttestationChallenge, RuntimeFleetAttestationClock,
    RuntimeFleetExpectedHostIdentityBinding, RuntimeFleetRemoteSigner, RuntimeFleetTrustPolicy,
    RuntimeHostIdentityProof, RuntimeNativeHostEvidence, RuntimeNativeHostEvidenceRequest,
    RuntimeNativeHostEvidenceVerifier, RuntimeProviderIdentityStatement,
    KF21_MAX_CONCURRENT_NATIVE_EVIDENCE, KF21_PROVIDER_IDENTITY_SCHEMA,
    KF21_PROVIDER_VERIFY_TIMEOUT_MS, KF21_REMOTE_SIGN_TIMEOUT_MS,
};
use eghil_foundation::AppError;
use eghil_integrity::signature::{sha256_hex, SignatureEnvelope, TrustPolicyMode, TrustRoot};

/// Maximum provider proof lifetime is also bounded by the active KF20 policy.
const MAX_PROVIDER_PROOF_TTL_MS: i64 = 300_000;

#[derive(Clone)]
pub struct RuntimeFleetAttestationBroker {
    evidence_verifier: Arc<dyn RuntimeNativeHostEvidenceVerifier>,
    remote_signer: Arc<dyn RuntimeFleetRemoteSigner>,
    provider_trust_root: Arc<TrustRoot>,
    provider_trust_root_sha256: String,
    signing_key_id: String,
    clock: Arc<dyn RuntimeFleetAttestationClock>,
    last_observed_unix_ms: Arc<AtomicI64>,
    evidence_slots: Arc<Semaphore>,
}

impl RuntimeFleetAttestationBroker {
    /// Construct only with an enforcing provider root, an authorized host-identity
    /// key ID, a native evidence verifier and a remote signing implementation.
    /// There is no local-key or permissive fallback constructor.
    pub fn new(
        root_raw: &str,
        signing_key_id: impl Into<String>,
        evidence_verifier: Arc<dyn RuntimeNativeHostEvidenceVerifier>,
        remote_signer: Arc<dyn RuntimeFleetRemoteSigner>,
        clock: Arc<dyn RuntimeFleetAttestationClock>,
    ) -> Result<Self, AppError> {
        let signing_key_id = signing_key_id.into();
        if signing_key_id.is_empty() || signing_key_id.len() > 128 || !signing_key_id.is_ascii() {
            return Err(AppError::validation(
                "KF21 broker signing key ID is invalid",
            ));
        }
        let provider_trust_root = TrustRoot::from_toml(root_raw)
            .map_err(|_| AppError::denied("KF21 provider trust root is malformed"))?;
        if provider_trust_root.policy_mode() != TrustPolicyMode::Enforce
            || !provider_trust_root.is_authorized_for_role("host-identity", &signing_key_id)
        {
            return Err(AppError::denied(
                "KF21 broker key must be authorized for host-identity under an enforcing root",
            ));
        }
        let initial_clock = clock.now_unix_ms();
        if initial_clock <= 0 {
            return Err(AppError::denied(
                "KF21 trusted clock returned a non-positive timestamp",
            ));
        }
        Ok(Self {
            evidence_verifier,
            remote_signer,
            provider_trust_root: Arc::new(provider_trust_root),
            provider_trust_root_sha256: sha256_hex(root_raw.as_bytes()),
            signing_key_id,
            clock,
            last_observed_unix_ms: Arc::new(AtomicI64::new(initial_clock)),
            evidence_slots: Arc::new(Semaphore::new(KF21_MAX_CONCURRENT_NATIVE_EVIDENCE)),
        })
    }

    /// Reserve bounded parser/signing capacity without creating an unbounded
    /// queue of caller-owned evidence buffers.
    fn reserve_evidence_slot(&self) -> Result<OwnedSemaphorePermit, AppError> {
        Arc::clone(&self.evidence_slots).try_acquire_owned()
            .map_err(|_| AppError::denied("KF21 native evidence broker is at its in-flight capacity; retry with a fresh challenge"))
    }

    /// Read the injected trusted clock and reject any rollback observed by this
    /// broker instance. All clones share the same high-water mark.
    fn observe_clock(&self) -> Result<i64, AppError> {
        let now = self.clock.now_unix_ms();
        if now <= 0 {
            return Err(AppError::denied(
                "KF21 trusted clock returned a non-positive timestamp",
            ));
        }
        loop {
            let previous = self.last_observed_unix_ms.load(Ordering::SeqCst);
            if now < previous {
                return Err(AppError::denied(
                    "KF21 trusted clock moved backwards; attestation is fail-closed",
                ));
            }
            match self.last_observed_unix_ms.compare_exchange(
                previous,
                now,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return Ok(now),
                Err(observed) if now < observed => {
                    return Err(AppError::denied(
                        "KF21 trusted clock moved backwards under concurrent observation",
                    ));
                }
                Err(_) => continue,
            }
        }
    }

    /// Verify native evidence and issue a broker statement. The raw evidence is
    /// hashed but never returned, logged or persisted by this control-plane API.
    pub async fn create_identity_proof(
        &self,
        evidence: RuntimeNativeHostEvidence,
        challenge: &RuntimeFleetAttestationChallenge,
        binding: &RuntimeFleetExpectedHostIdentityBinding,
        policy: &RuntimeFleetTrustPolicy,
        serving_key_id: &str,
        serving_public_key_hex: &str,
    ) -> Result<RuntimeHostIdentityProof, AppError> {
        evidence.validate()?;
        let _evidence_permit = self.reserve_evidence_slot()?;
        challenge.validate()?;
        binding.validate()?;
        policy.validate()?;
        let now_unix_ms = self.observe_clock()?;
        if now_unix_ms <= 0
            || serving_key_id.is_empty()
            || serving_key_id.len() > 128
            || !serving_key_id.is_ascii()
            || serving_public_key_hex.len() > 256
            || serving_public_key_hex.is_empty()
            || !serving_public_key_hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(AppError::validation(
                "KF21 broker request has invalid time or serving-key identity",
            ));
        }
        if self.provider_trust_root_sha256 != policy.identity_provider_root_sha256
            || challenge.identity_provider_root_sha256 != self.provider_trust_root_sha256
            || policy.authority_key != challenge.authority_key
            || challenge.policy_epoch != policy.policy_epoch
            || challenge.trust_root_sha256 != policy.trust_root_sha256
            || challenge.host_identity_epoch != binding.identity_epoch
            || challenge.authority_key != binding.authority_key
            || challenge.node_id != binding.node_id
            || !policy
                .allowed_identity_issuers
                .contains(&binding.host_identity_issuer)
            || challenge.issued_at_unix_ms > now_unix_ms
            || challenge.expires_at_unix_ms <= now_unix_ms
            || challenge
                .expires_at_unix_ms
                .saturating_sub(challenge.issued_at_unix_ms)
                > i64::try_from(policy.max_attestation_ttl_ms).unwrap_or(i64::MAX)
            || now_unix_ms.saturating_sub(challenge.issued_at_unix_ms)
                > i64::try_from(policy.max_attestation_age_ms)
                    .unwrap_or(i64::MAX)
                    .saturating_add(
                        i64::try_from(policy.clock_skew_allowance_ms).unwrap_or(i64::MAX),
                    )
        {
            return Err(AppError::denied("KF21 broker challenge, identity binding or trust policy snapshot is stale or mismatched"));
        }

        let request = RuntimeNativeHostEvidenceRequest {
            authority_key: challenge.authority_key.clone(),
            node_id: challenge.node_id.clone(),
            identity_epoch: challenge.host_identity_epoch,
            challenge_nonce: challenge.nonce.clone(),
            serving_key_id: serving_key_id.to_owned(),
            serving_public_key_sha256: sha256_hex(serving_public_key_hex.as_bytes()),
            expected_host_identity_issuer: binding.host_identity_issuer.clone(),
            expected_host_identity_sha256: binding.host_identity_sha256.clone(),
            now_unix_ms,
            deadline_unix_ms: challenge
                .expires_at_unix_ms
                .min(now_unix_ms.saturating_add(KF21_PROVIDER_VERIFY_TIMEOUT_MS)),
        };
        let evidence_sha256 = sha256_hex(&evidence.bytes);
        if request.deadline_unix_ms <= now_unix_ms {
            return Err(AppError::denied(
                "KF21 provider verification deadline has already elapsed",
            ));
        }
        let provider_timeout_ms = request.deadline_unix_ms.saturating_sub(now_unix_ms);
        let verified = tokio::time::timeout(
            Duration::from_millis(u64::try_from(provider_timeout_ms).unwrap_or(0)),
            self.evidence_verifier.verify(evidence, request.clone()),
        )
        .await
        .map_err(|_| {
            AppError::denied(
                "KF21 native evidence verifier exceeded its monotonic operation timeout",
            )
        })??;
        let after_verifier = self.observe_clock()?;
        if after_verifier >= request.deadline_unix_ms
            || after_verifier >= challenge.expires_at_unix_ms
        {
            return Err(AppError::denied(
                "KF21 native evidence verifier returned after its operation deadline",
            ));
        }
        verified.validate()?;

        if verified.authority_key != challenge.authority_key
            || verified.node_id != challenge.node_id
            || verified.identity_epoch != challenge.host_identity_epoch
            || verified.challenge_nonce != challenge.nonce
            || verified.host_identity_issuer != binding.host_identity_issuer
            || verified.host_identity_sha256 != binding.host_identity_sha256
            || verified.serving_key_id != serving_key_id
            || verified.serving_public_key_sha256 != sha256_hex(serving_public_key_hex.as_bytes())
        {
            return Err(AppError::denied("KF21 native evidence verifier returned claims outside the exact challenge, pinned identity or serving-key binding"));
        }
        if !policy
            .allowed_identity_issuers
            .contains(&verified.host_identity_issuer)
            || (policy.require_hardware_backed && !verified.hardware_backed)
            || policy
                .required_runtime_measurement_sha256
                .as_ref()
                .is_some_and(|expected| expected != &verified.runtime_measurement_sha256)
        {
            return Err(AppError::denied("KF21 native evidence does not satisfy the active issuer, hardware or runtime-measurement policy"));
        }
        let evidence_ttl = verified
            .evidence_expires_at_unix_ms
            .saturating_sub(verified.evidence_issued_at_unix_ms);
        let max_ttl = i64::try_from(policy.max_attestation_ttl_ms)
            .unwrap_or(i64::MAX)
            .min(MAX_PROVIDER_PROOF_TTL_MS);
        let skew = i64::try_from(policy.clock_skew_allowance_ms).unwrap_or(i64::MAX);
        let max_age = i64::try_from(policy.max_attestation_age_ms).unwrap_or(i64::MAX);
        if evidence_ttl <= 0
            || evidence_ttl > max_ttl
            || verified.evidence_issued_at_unix_ms > now_unix_ms.saturating_add(skew)
            || now_unix_ms.saturating_sub(verified.evidence_issued_at_unix_ms)
                > max_age.saturating_add(skew)
            || verified.evidence_expires_at_unix_ms <= now_unix_ms
            || verified.evidence_expires_at_unix_ms > challenge.expires_at_unix_ms
        {
            return Err(AppError::denied(
                "KF21 native evidence is stale, exceeds the policy TTL or outlives its challenge",
            ));
        }

        let statement = RuntimeProviderIdentityStatement {
            schema: KF21_PROVIDER_IDENTITY_SCHEMA.to_owned(),
            authority_key: verified.authority_key,
            node_id: verified.node_id,
            identity_epoch: verified.identity_epoch,
            challenge_nonce: verified.challenge_nonce,
            host_identity_issuer: verified.host_identity_issuer,
            host_identity_sha256: verified.host_identity_sha256,
            boot_id_sha256: verified.boot_id_sha256,
            runtime_measurement_sha256: verified.runtime_measurement_sha256,
            hardware_backed: verified.hardware_backed,
            serving_key_id: verified.serving_key_id,
            serving_public_key_sha256: verified.serving_public_key_sha256,
            issued_at_unix_ms: verified.evidence_issued_at_unix_ms,
            expires_at_unix_ms: verified.evidence_expires_at_unix_ms,
            provider_id: Some(verified.provider_id),
            evidence_format: Some(verified.evidence_format),
            evidence_sha256: Some(evidence_sha256),
            verifier_id: Some(verified.verifier_id),
            verifier_version: Some(verified.verifier_version),
        };
        let signed_statement = serde_json::to_vec(&statement).map_err(|_| {
            AppError::validation("KF21 provider identity statement cannot be serialized")
        })?;
        let signing_started_at = self.observe_clock()?;
        let signing_deadline = challenge
            .expires_at_unix_ms
            .min(signing_started_at.saturating_add(KF21_REMOTE_SIGN_TIMEOUT_MS));
        if signing_deadline <= signing_started_at {
            return Err(AppError::denied(
                "KF21 remote-signing deadline has already elapsed",
            ));
        }
        let signer_timeout_ms = signing_deadline.saturating_sub(signing_started_at);
        let signature_envelope_json = tokio::time::timeout(
            Duration::from_millis(u64::try_from(signer_timeout_ms).unwrap_or(0)),
            self.remote_signer.sign(
                &self.signing_key_id,
                "host-identity",
                &signed_statement,
                signing_deadline,
            ),
        )
        .await
        .map_err(|_| {
            AppError::denied("KF21 remote signer exceeded its monotonic operation timeout")
        })??;
        let after_signer = self.observe_clock()?;
        if after_signer >= signing_deadline || after_signer >= challenge.expires_at_unix_ms {
            return Err(AppError::denied(
                "KF21 remote signer returned after its operation deadline",
            ));
        }
        let envelope = SignatureEnvelope::parse(&signature_envelope_json).map_err(|_| {
            AppError::denied("KF21 remote signer returned a malformed signature envelope")
        })?;
        if envelope.key_id != self.signing_key_id
            || envelope.alg != "ed25519"
            || !self
                .provider_trust_root
                .is_authorized_for_role("host-identity", &envelope.key_id)
        {
            return Err(AppError::denied(
                "KF21 remote signer returned an unauthorized key or algorithm",
            ));
        }
        envelope
            .verify(&self.provider_trust_root, &signed_statement)
            .map_err(|_| {
                AppError::denied(
                    "KF21 remote signer result does not verify against the pinned provider root",
                )
            })?;

        Ok(RuntimeHostIdentityProof {
            signed_statement,
            signature_envelope_json,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_contracts::{
        RuntimeFleetAttestationChallenge, RuntimeFleetAttestationClock,
        RuntimeFleetExpectedHostIdentityBinding, RuntimeHostIdentityEvidenceVerifier,
        RuntimeNativeHostEvidenceRequest, RuntimeVerifiedNativeHostEvidence,
    };
    use eghil_foundation::futures::BoxFuture;
    use eghil_integrity::signature::SigningKey;
    use std::sync::atomic::{AtomicI64, Ordering};
    use uuid::Uuid;

    struct TestClock(AtomicI64);
    impl RuntimeFleetAttestationClock for TestClock {
        fn now_unix_ms(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }
    impl TestClock {
        fn new(now: i64) -> Self {
            Self(AtomicI64::new(now))
        }
        fn advance(&self, delta: i64) {
            self.0.fetch_add(delta, Ordering::SeqCst);
        }
    }

    struct FixtureEvidenceVerifier(Arc<TestClock>, i64);

    impl RuntimeNativeHostEvidenceVerifier for FixtureEvidenceVerifier {
        fn verify<'a>(
            &'a self,
            evidence: RuntimeNativeHostEvidence,
            request: RuntimeNativeHostEvidenceRequest,
        ) -> BoxFuture<'a, Result<RuntimeVerifiedNativeHostEvidence, AppError>> {
            Box::pin(async move {
                if evidence.bytes != b"verified-fixture-evidence" {
                    return Err(AppError::denied("fixture evidence mismatch"));
                }
                if request.deadline_unix_ms <= request.now_unix_ms
                    || request.deadline_unix_ms
                        > request
                            .now_unix_ms
                            .saturating_add(KF21_PROVIDER_VERIFY_TIMEOUT_MS)
                {
                    return Err(AppError::denied("fixture provider deadline is invalid"));
                }
                self.0.advance(self.1);
                Ok(RuntimeVerifiedNativeHostEvidence {
                    authority_key: request.authority_key,
                    node_id: request.node_id,
                    identity_epoch: request.identity_epoch,
                    challenge_nonce: request.challenge_nonce,
                    host_identity_issuer: "fixture-cloud".to_owned(),
                    host_identity_sha256: "a".repeat(64),
                    boot_id_sha256: "b".repeat(64),
                    runtime_measurement_sha256: "c".repeat(64),
                    hardware_backed: true,
                    serving_key_id: request.serving_key_id,
                    serving_public_key_sha256: request.serving_public_key_sha256,
                    // The fixture derives these from the supported test format;
                    // production adapters must derive them from verified claims,
                    // not copy caller-supplied labels.
                    provider_id: "fixture-cloud".to_owned(),
                    evidence_format: "fixture/v1".to_owned(),
                    evidence_issued_at_unix_ms: request.now_unix_ms - 500,
                    evidence_expires_at_unix_ms: request.now_unix_ms + 30_000,
                    verifier_id: "fixture-verifier".to_owned(),
                    verifier_version: "1.0.0".to_owned(),
                })
            })
        }
    }

    struct FixtureRemoteSigner(SigningKey, Arc<TestClock>, i64);

    impl RuntimeFleetRemoteSigner for FixtureRemoteSigner {
        fn sign<'a>(
            &'a self,
            key_id: &'a str,
            role: &'a str,
            message: &'a [u8],
            deadline_unix_ms: i64,
        ) -> BoxFuture<'a, Result<String, AppError>> {
            Box::pin(async move {
                let now = self.1.now_unix_ms();
                if deadline_unix_ms <= now
                    || deadline_unix_ms > now.saturating_add(KF21_REMOTE_SIGN_TIMEOUT_MS)
                {
                    return Err(AppError::denied(
                        "signer deadline is outside the configured bounded window",
                    ));
                }
                if role != "host-identity" {
                    return Err(AppError::denied("wrong signer role"));
                }
                self.1.advance(self.2);
                Ok(self.0.sign(key_id, message).to_json_pretty())
            })
        }
    }

    fn provider_root(key: &SigningKey) -> String {
        format!("[policy]\nmode = \"enforce\"\nrevoked_keys = []\n\n[roles]\nhost-identity = [\"provider-test\"]\n\n[[key]]\nid = \"provider-test\"\npublic_key = \"{}\"\n", key.public_key_hex())
    }

    #[test]
    fn broker_constructor_requires_enforcing_role_authorized_root() {
        let key = SigningKey::from_seed(&[90; 32]).unwrap();
        let record_only =
            provider_root(&key).replace("mode = \"enforce\"", "mode = \"record-only\"");
        let clock = Arc::new(TestClock::new(1_800_000_000_000));
        assert!(
            RuntimeFleetAttestationBroker::new(
                &record_only,
                "provider-test",
                Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
                Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
                clock,
            )
            .is_err(),
            "record-only roots must never initialize the native evidence broker"
        );

        let key = SigningKey::from_seed(&[89; 32]).unwrap();
        let wrong_role = provider_root(&key).replace(
            "host-identity = [\"provider-test\"]",
            "serving-host = [\"provider-test\"]",
        );
        let clock = Arc::new(TestClock::new(1_800_000_000_000));
        assert!(
            RuntimeFleetAttestationBroker::new(
                &wrong_role,
                "provider-test",
                Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
                Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
                clock,
            )
            .is_err(),
            "serving-host keys must not sign provider identity statements"
        );
    }

    #[tokio::test]
    async fn broker_verifies_native_claim_binding_and_signs_auditable_statement() {
        let key = SigningKey::from_seed(&[91; 32]).unwrap();
        let root = provider_root(&key);
        let now = 1_800_000_000_000_i64;
        let clock = Arc::new(TestClock::new(now));
        let broker = RuntimeFleetAttestationBroker::new(
            &root,
            "provider-test",
            Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
            Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
            clock.clone(),
        )
        .unwrap();
        let binding = RuntimeFleetExpectedHostIdentityBinding {
            authority_key: "authority-21".to_owned(),
            node_id: "host-21".to_owned(),
            operation_id: Uuid::new_v4(),
            identity_epoch: 2,
            host_identity_issuer: "fixture-cloud".to_owned(),
            host_identity_sha256: "a".repeat(64),
        };
        let policy = RuntimeFleetTrustPolicy {
            authority_key: binding.authority_key.clone(),
            operation_id: Uuid::new_v4(),
            policy_epoch: 7,
            trust_root_sha256: "d".repeat(64),
            identity_provider_root_sha256: sha256_hex(root.as_bytes()),
            minimum_protocol_version: 20,
            max_attestation_ttl_ms: 60_000,
            max_attestation_age_ms: 60_000,
            clock_skew_allowance_ms: 5_000,
            require_hardware_backed: true,
            allowed_identity_issuers: vec!["fixture-cloud".to_owned()],
            required_runtime_measurement_sha256: Some("c".repeat(64)),
        };
        let challenge = RuntimeFleetAttestationChallenge {
            authority_key: binding.authority_key.clone(),
            node_id: binding.node_id.clone(),
            challenge_id: Uuid::new_v4(),
            host_identity_epoch: binding.identity_epoch,
            policy_epoch: policy.policy_epoch,
            trust_root_sha256: policy.trust_root_sha256.clone(),
            identity_provider_root_sha256: policy.identity_provider_root_sha256.clone(),
            nonce: "e".repeat(32),
            // The TTL the broker measures is `expires_at - issued_at`, not
            // `expires_at - now`. Issuing one second in the past therefore made
            // this challenge 61_000ms long against a 60_000ms
            // `max_attestation_ttl_ms` cap, so `create_identity_proof` refused
            // it as stale before any of the behaviour under test ran. The
            // issued-at is still in the past (that is what makes it a realistic
            // challenge); the expiry simply honours the declared cap.
            issued_at_unix_ms: now - 1_000,
            expires_at_unix_ms: now + 59_000,
        };
        let serving_public_key = "12".repeat(32);
        let proof = broker
            .create_identity_proof(
                RuntimeNativeHostEvidence {
                    bytes: b"verified-fixture-evidence".to_vec(),
                },
                &challenge,
                &binding,
                &policy,
                "serving-test",
                &serving_public_key,
            )
            .await
            .unwrap();
        let statement: RuntimeProviderIdentityStatement =
            serde_json::from_slice(&proof.signed_statement).unwrap();
        assert_eq!(statement.schema, KF21_PROVIDER_IDENTITY_SCHEMA);
        assert_eq!(statement.provider_id.as_deref(), Some("fixture-cloud"));
        assert_eq!(statement.evidence_format.as_deref(), Some("fixture/v1"));
        assert_eq!(
            statement.evidence_sha256.as_deref(),
            Some(sha256_hex(b"verified-fixture-evidence").as_str())
        );

        let verifier =
            crate::fleet_trust::PinnedProviderIdentityEvidenceVerifier::new(&root).unwrap();
        let verified = verifier
            .verify(
                proof,
                &binding,
                &challenge.nonce,
                "serving-test",
                &serving_public_key,
                now,
            )
            .await
            .unwrap();
        assert!(
            verified.provider_evidence.is_some(),
            "KF21 proof provenance must be retained for the durable receipt"
        );
    }

    #[tokio::test]
    async fn broker_fails_closed_on_wrong_native_evidence_and_policy_root() {
        let key = SigningKey::from_seed(&[92; 32]).unwrap();
        let root = provider_root(&key);
        let now = 1_800_000_000_000_i64;
        let clock = Arc::new(TestClock::new(now));
        let broker = RuntimeFleetAttestationBroker::new(
            &root,
            "provider-test",
            Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
            Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
            clock.clone(),
        )
        .unwrap();
        let binding = RuntimeFleetExpectedHostIdentityBinding {
            authority_key: "authority-21".to_owned(),
            node_id: "host-21".to_owned(),
            operation_id: Uuid::new_v4(),
            identity_epoch: 2,
            host_identity_issuer: "fixture-cloud".to_owned(),
            host_identity_sha256: "a".repeat(64),
        };
        let policy = RuntimeFleetTrustPolicy {
            authority_key: binding.authority_key.clone(),
            operation_id: Uuid::new_v4(),
            policy_epoch: 7,
            trust_root_sha256: "d".repeat(64),
            identity_provider_root_sha256: "f".repeat(64),
            minimum_protocol_version: 20,
            max_attestation_ttl_ms: 60_000,
            max_attestation_age_ms: 60_000,
            clock_skew_allowance_ms: 5_000,
            require_hardware_backed: true,
            allowed_identity_issuers: vec!["fixture-cloud".to_owned()],
            required_runtime_measurement_sha256: None,
        };
        let challenge = RuntimeFleetAttestationChallenge {
            authority_key: binding.authority_key.clone(),
            node_id: binding.node_id.clone(),
            challenge_id: Uuid::new_v4(),
            host_identity_epoch: binding.identity_epoch,
            policy_epoch: policy.policy_epoch,
            trust_root_sha256: policy.trust_root_sha256.clone(),
            identity_provider_root_sha256: policy.identity_provider_root_sha256.clone(),
            nonce: "e".repeat(32),
            issued_at_unix_ms: now - 1_000,
            expires_at_unix_ms: now + 60_000,
        };
        let serving_public_key = "12".repeat(32);
        let result = broker
            .create_identity_proof(
                RuntimeNativeHostEvidence {
                    bytes: b"wrong".to_vec(),
                },
                &challenge,
                &binding,
                &policy,
                "serving-test",
                &serving_public_key,
            )
            .await;
        assert!(
            result.is_err(),
            "mismatched pinned identity-provider root must fail before evidence verification"
        );
    }

    #[tokio::test]
    async fn broker_rejects_native_verifier_that_returns_after_deadline() {
        let key = SigningKey::from_seed(&[94; 32]).unwrap();
        let root = provider_root(&key);
        let now = 1_800_000_000_000_i64;
        let clock = Arc::new(TestClock::new(now));
        let broker = RuntimeFleetAttestationBroker::new(
            &root,
            "provider-test",
            Arc::new(FixtureEvidenceVerifier(clock.clone(), 6_000)),
            Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
            clock.clone(),
        )
        .unwrap();
        let binding = RuntimeFleetExpectedHostIdentityBinding {
            authority_key: "authority-21".to_owned(),
            node_id: "host-21".to_owned(),
            operation_id: Uuid::new_v4(),
            identity_epoch: 2,
            host_identity_issuer: "fixture-cloud".to_owned(),
            host_identity_sha256: "a".repeat(64),
        };
        let provider_root_hash = sha256_hex(root.as_bytes());
        let policy = RuntimeFleetTrustPolicy {
            authority_key: binding.authority_key.clone(),
            operation_id: Uuid::new_v4(),
            policy_epoch: 7,
            trust_root_sha256: "d".repeat(64),
            identity_provider_root_sha256: provider_root_hash.clone(),
            minimum_protocol_version: 20,
            max_attestation_ttl_ms: 60_000,
            max_attestation_age_ms: 60_000,
            clock_skew_allowance_ms: 5_000,
            require_hardware_backed: true,
            allowed_identity_issuers: vec!["fixture-cloud".to_owned()],
            required_runtime_measurement_sha256: None,
        };
        let challenge = RuntimeFleetAttestationChallenge {
            authority_key: binding.authority_key.clone(),
            node_id: binding.node_id.clone(),
            challenge_id: Uuid::new_v4(),
            host_identity_epoch: binding.identity_epoch,
            policy_epoch: policy.policy_epoch,
            trust_root_sha256: policy.trust_root_sha256.clone(),
            identity_provider_root_sha256: provider_root_hash,
            nonce: "e".repeat(32),
            issued_at_unix_ms: now - 1_000,
            expires_at_unix_ms: now + 60_000,
        };
        let result = broker
            .create_identity_proof(
                RuntimeNativeHostEvidence {
                    bytes: b"verified-fixture-evidence".to_vec(),
                },
                &challenge,
                &binding,
                &policy,
                "serving-test",
                &"12".repeat(32),
            )
            .await;
        assert!(
            result.is_err(),
            "provider result after the trusted deadline must be rejected"
        );
    }

    #[tokio::test]
    async fn broker_rejects_remote_signer_that_returns_after_deadline() {
        let key = SigningKey::from_seed(&[95; 32]).unwrap();
        let root = provider_root(&key);
        let now = 1_800_000_000_000_i64;
        let clock = Arc::new(TestClock::new(now));
        let broker = RuntimeFleetAttestationBroker::new(
            &root,
            "provider-test",
            Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
            Arc::new(FixtureRemoteSigner(key, clock.clone(), 6_000)),
            clock.clone(),
        )
        .unwrap();
        let binding = RuntimeFleetExpectedHostIdentityBinding {
            authority_key: "authority-21".to_owned(),
            node_id: "host-21".to_owned(),
            operation_id: Uuid::new_v4(),
            identity_epoch: 2,
            host_identity_issuer: "fixture-cloud".to_owned(),
            host_identity_sha256: "a".repeat(64),
        };
        let provider_root_hash = sha256_hex(root.as_bytes());
        let policy = RuntimeFleetTrustPolicy {
            authority_key: binding.authority_key.clone(),
            operation_id: Uuid::new_v4(),
            policy_epoch: 7,
            trust_root_sha256: "d".repeat(64),
            identity_provider_root_sha256: provider_root_hash.clone(),
            minimum_protocol_version: 20,
            max_attestation_ttl_ms: 60_000,
            max_attestation_age_ms: 60_000,
            clock_skew_allowance_ms: 5_000,
            require_hardware_backed: true,
            allowed_identity_issuers: vec!["fixture-cloud".to_owned()],
            required_runtime_measurement_sha256: None,
        };
        let challenge = RuntimeFleetAttestationChallenge {
            authority_key: binding.authority_key.clone(),
            node_id: binding.node_id.clone(),
            challenge_id: Uuid::new_v4(),
            host_identity_epoch: binding.identity_epoch,
            policy_epoch: policy.policy_epoch,
            trust_root_sha256: policy.trust_root_sha256.clone(),
            identity_provider_root_sha256: provider_root_hash,
            nonce: "e".repeat(32),
            issued_at_unix_ms: now - 1_000,
            expires_at_unix_ms: now + 60_000,
        };
        let result = broker
            .create_identity_proof(
                RuntimeNativeHostEvidence {
                    bytes: b"verified-fixture-evidence".to_vec(),
                },
                &challenge,
                &binding,
                &policy,
                "serving-test",
                &"12".repeat(32),
            )
            .await;
        assert!(
            result.is_err(),
            "remote signer result after its operation deadline must be rejected"
        );
    }

    #[test]
    fn broker_rejects_trusted_clock_rollback() {
        let key = SigningKey::from_seed(&[96; 32]).unwrap();
        let root = provider_root(&key);
        let clock = Arc::new(TestClock::new(1_800_000_000_000));
        let broker = RuntimeFleetAttestationBroker::new(
            &root,
            "provider-test",
            Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
            Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
            clock.clone(),
        )
        .unwrap();
        clock.advance(-1);
        assert!(
            broker.observe_clock().is_err(),
            "clock rollback must fail closed"
        );
    }

    #[test]
    fn broker_rejects_work_when_bounded_evidence_capacity_is_exhausted() {
        let key = SigningKey::from_seed(&[97; 32]).unwrap();
        let root = provider_root(&key);
        let clock = Arc::new(TestClock::new(1_800_000_000_000));
        let mut broker = RuntimeFleetAttestationBroker::new(
            &root,
            "provider-test",
            Arc::new(FixtureEvidenceVerifier(clock.clone(), 0)),
            Arc::new(FixtureRemoteSigner(key, clock.clone(), 0)),
            clock,
        )
        .unwrap();
        broker.evidence_slots = Arc::new(Semaphore::new(0));
        assert!(
            broker.reserve_evidence_slot().is_err(),
            "broker capacity exhaustion must fail fast instead of accumulating unbounded jobs"
        );
    }
}
