//! KF22 TPM 2.0 quote verifier backed by the reviewed `tpm2_checkquote` tool.
//!
//! This adapter verifies an AK-signed TPM quote, the challenge-derived qualifying
//! data, the serialized PCR snapshot and a TCG event log replayed against that snapshot.
//! The AK must already be enrolled through
//! a separately signed manifest. The manifest is the authority for whether the
//! AK's TPM provenance was established through EK certificate validation and
//! ActivateCredential; a quote alone is never treated as proof of hardware origin.

use std::collections::{BTreeMap, BTreeSet};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::fleet_attestation_tpm2_eventlog::{
    validate_pc_client_event_log_payloads, KF22_TPM2_EVENTLOG_VALIDATOR_ID,
};
use eghil_contracts::{
    RuntimeNativeHostEvidence, RuntimeNativeHostEvidenceRequest, RuntimeNativeHostEvidenceVerifier,
    RuntimeVerifiedNativeHostEvidence, KF21_PROVIDER_VERIFY_TIMEOUT_MS,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use eghil_integrity::signature::{sha256_hex, SignatureEnvelope, TrustPolicyMode, TrustRoot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const KF22_TPM2_EVIDENCE_SCHEMA: &str = "https://kelson.dev/attestation/tpm2-quote/v2";
pub const KF22_TPM2_ENROLLMENT_SCHEMA: &str =
    "https://kelson.dev/attestation/tpm2-ak-enrollment/v1";
pub const KF22_TPM2_PROVIDER_ID: &str = "tpm2";
pub const KF22_TPM2_EVIDENCE_FORMAT: &str = "tpm2-quote-envelope/v2";
pub const KF22_TPM2_VERIFIER_ID: &str = "kelson-tpm2-tools-checkquote";
pub const KF22_TPM2_ENROLLMENT_ROLE: &str = "tpm-ak-enrollment";
pub const KF22_TPM2_PCR_REFERENCE_ROLE: &str = "tpm-pcr-reference-values";
pub const KF22_TPM2_PCR_REFERENCE_SCHEMA: &str =
    "https://kelson.dev/attestation/tpm2-pcr-reference/v1";
pub const KF22_TPM2_ISSUER: &str = "urn:kelson:attestation:tpm2-ak-sha256:v1";
pub const KF22_TPM2_MAX_AK_PEM_BYTES: usize = 8 * 1024;
pub const KF22_TPM2_MAX_QUOTE_COMPONENT_BYTES: usize = 8 * 1024;
pub const KF22_TPM2_MAX_PCR_SNAPSHOT_BYTES: usize = 8 * 1024;
/// Conservative native event-log cap. The pinned tpm2-tools 5.7 loader uses a
/// 16-bit read length; staying below 64 KiB prevents truncation/wrap.
pub const KF22_TPM2_MAX_EVENT_LOG_BYTES: usize = 60 * 1024;
pub const KF22_TPM2_MAX_ENROLLMENT_ENTRIES: usize = 16_384;
pub const KF22_TPM2_MAX_MANIFEST_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1_000;
pub const KF22_TPM2_MAX_EVIDENCE_AGE_MS: i64 = 5 * 60 * 1_000;
pub const KF22_TPM2_CLOCK_SKEW_MS: i64 = 30_000;
pub const KF22_TPM2_MAX_CONCURRENT_QUOTES: usize = 8;
const DOMAIN_QUALIFICATION: &[u8] = b"kelson-kf22-tpm2-quote-qualification/v1\0";
const DOMAIN_BOOT_ID: &[u8] = b"kelson-kf22-tpm2-boot-session/v1\0";
const DOMAIN_REPLAYED_MEASUREMENT: &[u8] = b"kelson-kf22-tpm2-replayed-measurement/v1\0";
const MAX_EXECUTABLE_BYTES: u64 = 64 * 1024 * 1024;

/// Signed enrollment record for one attestation key (AK). `hardware_backed`
/// may be true only when the enrollment authority has independently verified
/// the EK certificate chain and a successful TPM ActivateCredential exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tpm2AkEnrollmentEntryV1 {
    pub ak_public_pem_sha256: String,
    pub hardware_backed: bool,
    pub enrollment_method: String,
    pub ek_certificate_chain_sha256: Option<String>,
    pub ek_activation_record_sha256: Option<String>,
    pub revoked_at_unix_ms: Option<i64>,
}

/// Canonical, operator-signed AK enrollment manifest. The signature must be
/// authorized for the dedicated `tpm-ak-enrollment` trust-root role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tpm2AkEnrollmentManifestV1 {
    pub schema: String,
    pub issuer: String,
    pub epoch: u64,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    pub entries: Vec<Tpm2AkEnrollmentEntryV1>,
}

/// Signed reference-value manifest. Exact serialized PCR snapshot digests are
/// deliberately scoped to one TPM bank and selection, not treated as generic
/// runtime measurements across different PCR profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tpm2PcrReferenceManifestV1 {
    pub schema: String,
    pub issuer: String,
    pub epoch: u64,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    pub allowed_pcr_snapshot_sha256: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Tpm2ToolsEvidenceVerifierConfig {
    /// Absolute path to a pinned `tpm2_checkquote` executable.
    pub checkquote_binary: PathBuf,
    /// SHA-256 of the executable bytes; checked at construction and before each run.
    pub checkquote_binary_sha256: String,
    /// The host identity issuer, normally `KF22_TPM2_ISSUER`.
    pub issuer: String,
    /// Immutable package/verifier version recorded into the KF21 signed statement.
    pub verifier_version: String,
    /// Maximum validity of the provider proof emitted from a fresh quote.
    pub evidence_ttl_ms: i64,
    /// Must come from a durable, anti-rollback deployment policy.
    pub minimum_enrollment_manifest_epoch: u64,
    /// Minimum signed PCR reference epoch read from durable deployment policy.
    pub minimum_pcr_manifest_epoch: u64,
}

#[derive(Clone)]
pub struct Tpm2ToolsEvidenceVerifier {
    config: Arc<Tpm2ToolsEvidenceVerifierConfig>,
    executable: Arc<PathBuf>,
    enrollment_manifest: Arc<Tpm2AkEnrollmentManifestV1>,
    enrolled_aks: Arc<BTreeMap<String, Tpm2AkEnrollmentEntryV1>>,
    enrollment_manifest_sha256: String,
    pcr_reference_manifest: Arc<Tpm2PcrReferenceManifestV1>,
    pcr_reference_manifest_sha256: String,
    allowed_pcrs: Arc<BTreeSet<String>>,
    verification_slots: Arc<tokio::sync::Semaphore>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tpm2QuoteEvidenceV2 {
    pub schema: String,
    pub ak_public_pem: String,
    pub boot_session_id_hex: String,
    pub quote_message_hex: String,
    pub quote_signature_hex: String,
    pub pcr_snapshot_hex: String,
    /// Base64-encoded TCG PC Client crypto-agile event log. The pinned native
    /// verifier must replay it and compare reconstructed PCRs with the quote.
    pub event_log_base64: String,
    pub issued_at_unix_ms: i64,
}

impl Tpm2QuoteEvidenceV2 {
    /// Serialize the exact byte representation accepted by the verifier.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, AppError> {
        serde_json::to_vec(self)
            .map_err(|_| AppError::validation("KF22 TPM quote evidence cannot be serialized"))
    }
}

/// Compute the stable KF20 identity digest from the exact canonical AK PEM.
pub fn tpm2_host_identity_digest(ak_public_pem: &[u8]) -> Result<String, AppError> {
    validate_ak_pem(ak_public_pem)?;
    let ak_digest = sha256_hex(ak_public_pem);
    Ok(host_identity_digest(KF22_TPM2_ISSUER, &ak_digest))
}

impl Tpm2ToolsEvidenceVerifier {
    /// Construct from a signed AK manifest and an enforcing enrollment trust root.
    /// There is no unsigned-manifest, development-root or software-key fallback.
    pub fn new(
        config: Tpm2ToolsEvidenceVerifierConfig,
        manifest_json: &[u8],
        manifest_signature_envelope_json: &str,
        enrollment_trust_root_raw: &str,
        pcr_reference_manifest_json: &[u8],
        pcr_reference_signature_envelope_json: &str,
        pcr_reference_trust_root_raw: &str,
    ) -> Result<Self, AppError> {
        validate_config(&config)?;
        let executable =
            validate_executable(&config.checkquote_binary, &config.checkquote_binary_sha256)?;

        if manifest_json.len() > 4 * 1024 * 1024
            || manifest_signature_envelope_json.len() > 4096
            || pcr_reference_manifest_json.len() > 2 * 1024 * 1024
            || pcr_reference_signature_envelope_json.len() > 4096
        {
            return Err(AppError::validation(
                "KF22 signed TPM manifest exceeds its strict input bound",
            ));
        }
        let root = TrustRoot::from_toml(enrollment_trust_root_raw)
            .map_err(|_| AppError::denied("KF22 TPM AK enrollment trust root is malformed"))?;
        if root.policy_mode() != TrustPolicyMode::Enforce {
            return Err(AppError::denied(
                "KF22 TPM AK enrollment trust root must enforce policy",
            ));
        }
        let envelope =
            SignatureEnvelope::parse(manifest_signature_envelope_json).map_err(|_| {
                AppError::denied("KF22 TPM AK enrollment signature envelope is malformed")
            })?;
        if !root.is_authorized_for_role(KF22_TPM2_ENROLLMENT_ROLE, &envelope.key_id) {
            return Err(AppError::denied(
                "KF22 TPM AK manifest signer is not authorized for tpm-ak-enrollment",
            ));
        }
        envelope.verify(&root, manifest_json).map_err(|_| {
            AppError::denied("KF22 TPM AK enrollment manifest signature is invalid or revoked")
        })?;

        let manifest: Tpm2AkEnrollmentManifestV1 = serde_json::from_slice(manifest_json)
            .map_err(|_| AppError::validation("KF22 TPM AK enrollment manifest is malformed"))?;
        let canonical = serde_json::to_vec(&manifest).map_err(|_| {
            AppError::validation("KF22 TPM AK enrollment manifest cannot be canonicalized")
        })?;
        if canonical != manifest_json {
            return Err(AppError::denied(
                "KF22 TPM AK enrollment manifest is not canonical JSON",
            ));
        }
        if manifest.schema != KF22_TPM2_ENROLLMENT_SCHEMA
            || manifest.issuer != config.issuer
            || manifest.epoch < config.minimum_enrollment_manifest_epoch
            || manifest.epoch == 0
            || manifest.issued_at_unix_ms <= 0
            || manifest.expires_at_unix_ms <= manifest.issued_at_unix_ms
            || manifest
                .expires_at_unix_ms
                .saturating_sub(manifest.issued_at_unix_ms)
                > KF22_TPM2_MAX_MANIFEST_TTL_MS
            || manifest.entries.is_empty()
            || manifest.entries.len() > KF22_TPM2_MAX_ENROLLMENT_ENTRIES
        {
            return Err(AppError::denied("KF22 TPM AK enrollment manifest violates schema, epoch, issuer, size or validity policy"));
        }

        let mut enrolled_aks = BTreeMap::new();
        for entry in &manifest.entries {
            validate_enrollment_entry(entry)?;
            if enrolled_aks
                .insert(entry.ak_public_pem_sha256.clone(), entry.clone())
                .is_some()
            {
                return Err(AppError::validation(
                    "KF22 TPM AK enrollment manifest contains a duplicate AK",
                ));
            }
        }
        if sha256_hex(enrollment_trust_root_raw.as_bytes())
            == sha256_hex(pcr_reference_trust_root_raw.as_bytes())
        {
            return Err(AppError::denied("KF22 AK enrollment and PCR reference trust roots must be independently provisioned"));
        }
        let pcr_root = TrustRoot::from_toml(pcr_reference_trust_root_raw)
            .map_err(|_| AppError::denied("KF22 TPM PCR reference trust root is malformed"))?;
        if pcr_root.policy_mode() != TrustPolicyMode::Enforce {
            return Err(AppError::denied(
                "KF22 TPM PCR reference trust root must enforce policy",
            ));
        }
        let pcr_envelope = SignatureEnvelope::parse(pcr_reference_signature_envelope_json)
            .map_err(|_| {
                AppError::denied("KF22 TPM PCR reference signature envelope is malformed")
            })?;
        if !pcr_root.is_authorized_for_role(KF22_TPM2_PCR_REFERENCE_ROLE, &pcr_envelope.key_id) {
            return Err(AppError::denied(
                "KF22 TPM PCR reference signer is not authorized for tpm-pcr-reference-values",
            ));
        }
        if pcr_envelope.key_id == envelope.key_id {
            return Err(AppError::denied("KF22 AK enrollment and PCR reference manifests require distinct signing identities"));
        }
        let enrollment_public_key = root
            .key(&envelope.key_id)
            .map(|key| key.public_key.to_ascii_lowercase())
            .ok_or_else(|| {
                AppError::denied("KF22 AK enrollment signer key is missing from its trust root")
            })?;
        let pcr_public_key = pcr_root
            .key(&pcr_envelope.key_id)
            .map(|key| key.public_key.to_ascii_lowercase())
            .ok_or_else(|| {
                AppError::denied("KF22 PCR reference signer key is missing from its trust root")
            })?;
        if enrollment_public_key == pcr_public_key {
            return Err(AppError::denied(
                "KF22 AK enrollment and PCR reference authorities must use different public keys",
            ));
        }
        pcr_envelope
            .verify(&pcr_root, pcr_reference_manifest_json)
            .map_err(|_| {
                AppError::denied("KF22 TPM PCR reference manifest signature is invalid or revoked")
            })?;
        let pcr_manifest: Tpm2PcrReferenceManifestV1 =
            serde_json::from_slice(pcr_reference_manifest_json).map_err(|_| {
                AppError::validation("KF22 TPM PCR reference manifest is malformed")
            })?;
        let pcr_canonical = serde_json::to_vec(&pcr_manifest).map_err(|_| {
            AppError::validation("KF22 TPM PCR reference manifest cannot be canonicalized")
        })?;
        if pcr_canonical != pcr_reference_manifest_json
            || pcr_manifest.schema != KF22_TPM2_PCR_REFERENCE_SCHEMA
            || pcr_manifest.issuer != config.issuer
            || pcr_manifest.epoch < config.minimum_pcr_manifest_epoch
            || pcr_manifest.epoch == 0
            || pcr_manifest.issued_at_unix_ms <= 0
            || pcr_manifest.expires_at_unix_ms <= pcr_manifest.issued_at_unix_ms
            || pcr_manifest
                .expires_at_unix_ms
                .saturating_sub(pcr_manifest.issued_at_unix_ms)
                > KF22_TPM2_MAX_MANIFEST_TTL_MS
            || pcr_manifest.allowed_pcr_snapshot_sha256.is_empty()
            || pcr_manifest.allowed_pcr_snapshot_sha256.len() > 4096
        {
            return Err(AppError::denied("KF22 TPM PCR reference manifest violates schema, issuer, epoch, bounds or validity policy"));
        }
        let mut allowed_pcrs = BTreeSet::new();
        for digest in &pcr_manifest.allowed_pcr_snapshot_sha256 {
            validate_sha256(digest, "allowed PCR snapshot")?;
            if !allowed_pcrs.insert(digest.clone()) {
                return Err(AppError::validation(
                    "KF22 TPM PCR reference manifest contains duplicate snapshot digests",
                ));
            }
        }
        Ok(Self {
            config: Arc::new(config),
            executable: Arc::new(executable),
            enrollment_manifest: Arc::new(manifest),
            enrolled_aks: Arc::new(enrolled_aks),
            enrollment_manifest_sha256: sha256_hex(manifest_json),
            pcr_reference_manifest: Arc::new(pcr_manifest),
            pcr_reference_manifest_sha256: sha256_hex(pcr_reference_manifest_json),
            allowed_pcrs: Arc::new(allowed_pcrs),
            verification_slots: Arc::new(tokio::sync::Semaphore::new(
                KF22_TPM2_MAX_CONCURRENT_QUOTES,
            )),
        })
    }

    pub fn enrollment_manifest_epoch(&self) -> u64 {
        self.enrollment_manifest.epoch
    }

    pub fn enrollment_manifest_sha256(&self) -> &str {
        &self.enrollment_manifest_sha256
    }

    pub fn pcr_reference_manifest_epoch(&self) -> u64 {
        self.pcr_reference_manifest.epoch
    }

    pub fn pcr_reference_manifest_sha256(&self) -> &str {
        &self.pcr_reference_manifest_sha256
    }

    /// Compute the stable identity digest operators must pin in KF20/KF19.
    /// The AK PEM must be the exact canonical public-key bytes used at enrollment.
    pub fn host_identity_sha256_for_ak(&self, ak_public_pem: &[u8]) -> Result<String, AppError> {
        tpm2_host_identity_digest(ak_public_pem)
    }

    fn verify_blocking(
        &self,
        evidence: Tpm2QuoteEvidenceV2,
        request: RuntimeNativeHostEvidenceRequest,
    ) -> Result<RuntimeVerifiedNativeHostEvidence, AppError> {
        if request.now_unix_ms <= 0
            || request.deadline_unix_ms <= request.now_unix_ms
            || request.deadline_unix_ms.saturating_sub(request.now_unix_ms)
                > KF21_PROVIDER_VERIFY_TIMEOUT_MS
        {
            return Err(AppError::denied(
                "KF22 TPM quote operation deadline is invalid or exceeds the KF21 bound",
            ));
        }
        if self.enrollment_manifest.issued_at_unix_ms
            > request.now_unix_ms.saturating_add(KF22_TPM2_CLOCK_SKEW_MS)
            || self.enrollment_manifest.expires_at_unix_ms <= request.now_unix_ms
            || self.pcr_reference_manifest.issued_at_unix_ms
                > request.now_unix_ms.saturating_add(KF22_TPM2_CLOCK_SKEW_MS)
            || self.pcr_reference_manifest.expires_at_unix_ms <= request.now_unix_ms
        {
            return Err(AppError::denied(
                "KF22 TPM AK enrollment or PCR reference manifest is not currently valid",
            ));
        }
        if evidence.issued_at_unix_ms <= 0
            || evidence.issued_at_unix_ms
                > request.now_unix_ms.saturating_add(KF22_TPM2_CLOCK_SKEW_MS)
            || request
                .now_unix_ms
                .saturating_sub(evidence.issued_at_unix_ms)
                > KF22_TPM2_MAX_EVIDENCE_AGE_MS
        {
            return Err(AppError::denied(
                "KF22 TPM quote evidence is future-dated or stale",
            ));
        }
        validate_ak_pem(evidence.ak_public_pem.as_bytes())?;
        validate_hex_len(&evidence.boot_session_id_hex, 16, "TPM boot session ID")?;
        let quote_message = decode_hex_bounded(
            &evidence.quote_message_hex,
            KF22_TPM2_MAX_QUOTE_COMPONENT_BYTES,
            "TPM quote message",
        )?;
        let quote_signature = decode_hex_bounded(
            &evidence.quote_signature_hex,
            KF22_TPM2_MAX_QUOTE_COMPONENT_BYTES,
            "TPM quote signature",
        )?;
        let pcr_snapshot = decode_hex_bounded(
            &evidence.pcr_snapshot_hex,
            KF22_TPM2_MAX_PCR_SNAPSHOT_BYTES,
            "TPM PCR snapshot",
        )?;
        let event_log = decode_base64_bounded(
            &evidence.event_log_base64,
            KF22_TPM2_MAX_EVENT_LOG_BYTES,
            "TCG event log",
        )?;
        if quote_message.len() < 32
            || quote_signature.len() < 16
            || pcr_snapshot.len() < 4
            || event_log.len() < 32
        {
            return Err(AppError::validation(
                "KF22 TPM quote, PCR snapshot or event-log component is too short",
            ));
        }

        let ak_public_pem_sha256 = sha256_hex(evidence.ak_public_pem.as_bytes());
        let enrollment = self
            .enrolled_aks
            .get(&ak_public_pem_sha256)
            .ok_or_else(|| {
                AppError::denied(
                    "KF22 TPM attestation key is not present in the signed enrollment manifest",
                )
            })?;
        if enrollment
            .revoked_at_unix_ms
            .is_some_and(|revoked| revoked <= request.now_unix_ms)
        {
            return Err(AppError::denied(
                "KF22 TPM attestation key has been revoked",
            ));
        }
        let expected_identity = host_identity_digest(&self.config.issuer, &ak_public_pem_sha256);
        if request.expected_host_identity_issuer != self.config.issuer
            || request.expected_host_identity_sha256 != expected_identity
        {
            return Err(AppError::denied(
                "KF22 TPM AK does not match the operator-pinned host identity binding",
            ));
        }

        let pcr_snapshot_sha256 = sha256_hex(&pcr_snapshot);
        if !self.allowed_pcrs.contains(&pcr_snapshot_sha256) {
            return Err(AppError::denied(
                "KF22 TPM PCR snapshot is not in the signed deployment reference allowlist",
            ));
        }
        let event_log_validation = validate_pc_client_event_log_payloads(&event_log)?;
        let event_log_sha256 = sha256_hex(&event_log);
        let qualifying_data = tpm2_qualifying_data(
            &request,
            &evidence.boot_session_id_hex,
            evidence.issued_at_unix_ms,
        )?;
        let timeout_ms = request.deadline_unix_ms.saturating_sub(request.now_unix_ms) as u64;
        run_tpm2_checkquote(
            &self.executable,
            &self.config.checkquote_binary_sha256,
            &evidence.ak_public_pem,
            &quote_message,
            &quote_signature,
            &pcr_snapshot,
            &event_log,
            &qualifying_data,
            Duration::from_millis(timeout_ms),
        )?;

        let expires_at = evidence
            .issued_at_unix_ms
            .saturating_add(self.config.evidence_ttl_ms);
        if expires_at <= request.now_unix_ms {
            return Err(AppError::denied("KF22 TPM quote validity has elapsed"));
        }
        let mut boot_digest = Sha256::new();
        boot_digest.update(DOMAIN_BOOT_ID);
        boot_digest.update(decode_hex_bounded(
            &evidence.boot_session_id_hex,
            16,
            "TPM boot session ID",
        )?);
        let boot_id_sha256 = encode_hex(&boot_digest.finalize());

        let verifier_id = format!(
            "{}/sha256:{}",
            KF22_TPM2_VERIFIER_ID, self.config.checkquote_binary_sha256
        );
        let verifier_version = format!(
            "{}+a{:x}-p{:x}-e2",
            self.config.verifier_version,
            self.enrollment_manifest.epoch,
            self.pcr_reference_manifest.epoch,
        );
        if verifier_id.len() > 128 || verifier_version.len() > 64 {
            return Err(AppError::denied(
                "KF22 TPM verifier provenance does not fit the KF21 signed receipt bounds",
            ));
        }

        // One durable digest commits to both the PCR snapshot supplied to
        // tpm2_checkquote and the event log that native tpm2-tools replayed.
        // KF21 signs this digest into the provider identity receipt.
        let mut replayed_measurement = Sha256::new();
        replayed_measurement.update(DOMAIN_REPLAYED_MEASUREMENT);
        replayed_measurement.update(decode_hex_bounded(
            &pcr_snapshot_sha256,
            32,
            "PCR snapshot digest",
        )?);
        replayed_measurement.update(decode_hex_bounded(
            &event_log_sha256,
            32,
            "TCG event-log digest",
        )?);
        replayed_measurement.update(KF22_TPM2_EVENTLOG_VALIDATOR_ID.as_bytes());
        replayed_measurement.update((event_log_validation.event_count as u64).to_be_bytes());
        replayed_measurement
            .update((event_log_validation.payload_digest_checked_events as u64).to_be_bytes());
        replayed_measurement.update((event_log_validation.unappraised_events as u64).to_be_bytes());
        let replayed_measurement_sha256 = encode_hex(&replayed_measurement.finalize());

        Ok(RuntimeVerifiedNativeHostEvidence {
            authority_key: request.authority_key,
            node_id: request.node_id,
            identity_epoch: request.identity_epoch,
            challenge_nonce: request.challenge_nonce,
            host_identity_issuer: self.config.issuer.clone(),
            host_identity_sha256: expected_identity,
            boot_id_sha256,
            runtime_measurement_sha256: replayed_measurement_sha256,
            hardware_backed: enrollment.hardware_backed,
            serving_key_id: request.serving_key_id,
            serving_public_key_sha256: request.serving_public_key_sha256,
            provider_id: KF22_TPM2_PROVIDER_ID.to_owned(),
            evidence_format: KF22_TPM2_EVIDENCE_FORMAT.to_owned(),
            evidence_issued_at_unix_ms: evidence.issued_at_unix_ms,
            evidence_expires_at_unix_ms: expires_at,
            verifier_id,
            verifier_version,
        })
    }
}

impl RuntimeNativeHostEvidenceVerifier for Tpm2ToolsEvidenceVerifier {
    fn verify<'a>(
        &'a self,
        evidence: RuntimeNativeHostEvidence,
        request: RuntimeNativeHostEvidenceRequest,
    ) -> BoxFuture<'a, Result<RuntimeVerifiedNativeHostEvidence, AppError>> {
        Box::pin(async move {
            evidence.validate()?;
            let parsed: Tpm2QuoteEvidenceV2 = serde_json::from_slice(&evidence.bytes)
                .map_err(|_| AppError::validation("KF22 TPM evidence envelope is malformed"))?;
            let canonical = serde_json::to_vec(&parsed).map_err(|_| {
                AppError::validation("KF22 TPM evidence envelope cannot be canonicalized")
            })?;
            if parsed.schema != KF22_TPM2_EVIDENCE_SCHEMA || canonical != evidence.bytes {
                return Err(AppError::denied(
                    "KF22 TPM evidence envelope schema or canonical encoding is invalid",
                ));
            }
            let permit = self
                .verification_slots
                .clone()
                .try_acquire_owned()
                .map_err(|_| {
                    AppError::conflict("KF22 TPM quote verification capacity is exhausted")
                })?;
            let verifier = self.clone();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                verifier.verify_blocking(parsed, request)
            })
            .await
            .map_err(|_| AppError::denied("KF22 TPM verification worker terminated unexpectedly"))?
        })
    }
}

/// Returns a challenge/identity/key/boot-session-bound TPM quote qualifier.
/// The caller supplies these exact bytes to `tpm2_quote -q <hex>`.
pub fn tpm2_qualifying_data(
    request: &RuntimeNativeHostEvidenceRequest,
    boot_session_id_hex: &str,
    issued_at_unix_ms: i64,
) -> Result<String, AppError> {
    validate_hex_len(&request.challenge_nonce, 16, "KF22 challenge nonce")?;
    validate_hex_len(
        &request.serving_public_key_sha256,
        32,
        "serving public-key digest",
    )?;
    validate_hex_len(boot_session_id_hex, 16, "TPM boot session ID")?;
    if request.authority_key.is_empty()
        || request.authority_key.len() > 160
        || request.node_id.is_empty()
        || request.node_id.len() > 128
        || request.identity_epoch == 0
        || request.serving_key_id.is_empty()
        || request.serving_key_id.len() > 128
        || issued_at_unix_ms <= 0
    {
        return Err(AppError::validation(
            "KF22 TPM quote qualification identity fields are invalid",
        ));
    }
    let mut digest = Sha256::new();
    digest.update(DOMAIN_QUALIFICATION);
    update_len_prefixed(&mut digest, request.authority_key.as_bytes());
    update_len_prefixed(&mut digest, request.node_id.as_bytes());
    digest.update(request.identity_epoch.to_be_bytes());
    digest.update(decode_hex_bounded(
        &request.challenge_nonce,
        16,
        "KF22 challenge nonce",
    )?);
    update_len_prefixed(&mut digest, request.serving_key_id.as_bytes());
    digest.update(decode_hex_bounded(
        &request.serving_public_key_sha256,
        32,
        "serving public-key digest",
    )?);
    digest.update(decode_hex_bounded(
        boot_session_id_hex,
        16,
        "TPM boot session ID",
    )?);
    digest.update(issued_at_unix_ms.to_be_bytes());
    Ok(encode_hex(&digest.finalize()))
}

fn update_len_prefixed(digest: &mut Sha256, value: &[u8]) {
    digest.update((value.len() as u32).to_be_bytes());
    digest.update(value);
}

fn validate_config(config: &Tpm2ToolsEvidenceVerifierConfig) -> Result<(), AppError> {
    validate_sha256(
        &config.checkquote_binary_sha256,
        "tpm2_checkquote executable",
    )?;
    if !config.checkquote_binary.is_absolute()
        || config.issuer != KF22_TPM2_ISSUER
        || config.verifier_version.is_empty()
        || config.verifier_version.len() > 28
        || !config.verifier_version.is_ascii()
        || config.evidence_ttl_ms <= 0
        || config.evidence_ttl_ms > 300_000
        || config.minimum_enrollment_manifest_epoch == 0
        || config.minimum_pcr_manifest_epoch == 0
    {
        return Err(AppError::validation(
            "KF22 TPM verifier configuration is incomplete or outside strict bounds",
        ));
    }
    Ok(())
}

fn validate_enrollment_entry(entry: &Tpm2AkEnrollmentEntryV1) -> Result<(), AppError> {
    validate_sha256(&entry.ak_public_pem_sha256, "TPM AK public PEM")?;
    if entry.hardware_backed {
        if entry.enrollment_method != "ek-certificate-and-activate-credential"
            || entry
                .ek_certificate_chain_sha256
                .as_deref()
                .is_none_or(|v| validate_sha256(v, "EK certificate chain").is_err())
            || entry
                .ek_activation_record_sha256
                .as_deref()
                .is_none_or(|v| validate_sha256(v, "EK ActivateCredential record").is_err())
        {
            return Err(AppError::validation("hardware-backed TPM AK enrollment requires EK certificate and ActivateCredential evidence digests"));
        }
    } else if entry.enrollment_method != "operator-pinned-software-or-unverified"
        || entry.ek_certificate_chain_sha256.is_some()
        || entry.ek_activation_record_sha256.is_some()
    {
        return Err(AppError::validation(
            "software/unverified TPM AK enrollment must use the explicit non-hardware method",
        ));
    }
    if entry
        .revoked_at_unix_ms
        .is_some_and(|timestamp| timestamp <= 0)
    {
        return Err(AppError::validation(
            "TPM AK revocation timestamp is invalid",
        ));
    }
    Ok(())
}

fn validate_executable(path: &Path, expected_sha256: &str) -> Result<PathBuf, AppError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| {
        AppError::denied("configured tpm2_checkquote executable cannot be inspected")
    })?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_EXECUTABLE_BYTES
    {
        return Err(AppError::denied(
            "configured tpm2_checkquote executable must be a bounded regular non-symlink file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 || metadata.permissions().mode() & 0o022 != 0
        {
            return Err(AppError::denied(
                "pinned tpm2_checkquote must be executable and not group/world writable",
            ));
        }
    }
    let canonical = fs::canonicalize(path).map_err(|_| {
        AppError::denied("configured tpm2_checkquote executable path cannot be canonicalized")
    })?;
    verify_file_digest(&canonical, expected_sha256)?;
    Ok(canonical)
}

fn verify_file_digest(path: &Path, expected_sha256: &str) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| AppError::denied("pinned tpm2_checkquote executable is unavailable"))?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_EXECUTABLE_BYTES
    {
        return Err(AppError::denied(
            "pinned tpm2_checkquote executable has an invalid file type or size",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 || metadata.permissions().mode() & 0o022 != 0
        {
            return Err(AppError::denied(
                "pinned tpm2_checkquote became non-executable or group/world writable",
            ));
        }
    }
    let mut file = File::open(path)
        .map_err(|_| AppError::denied("pinned tpm2_checkquote executable cannot be opened"))?;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|_| {
            AppError::denied("pinned tpm2_checkquote executable could not be hashed")
        })?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    if encode_hex(&digest.finalize()) != expected_sha256 {
        return Err(AppError::denied(
            "tpm2_checkquote executable digest differs from the pinned deployment digest",
        ));
    }
    Ok(())
}

fn run_tpm2_checkquote(
    executable: &Path,
    executable_sha256: &str,
    ak_public_pem: &str,
    quote_message: &[u8],
    quote_signature: &[u8],
    pcr_snapshot: &[u8],
    event_log: &[u8],
    qualifying_data_hex: &str,
    timeout: Duration,
) -> Result<(), AppError> {
    verify_file_digest(executable, executable_sha256)?;
    let workspace = PrivateTempDir::new()?;
    let public_path = workspace.write_new("ak-public.pem", ak_public_pem.as_bytes())?;
    let message_path = workspace.write_new("quote-message.bin", quote_message)?;
    let signature_path = workspace.write_new("quote-signature.bin", quote_signature)?;
    let pcr_path = workspace.write_new("pcr-snapshot.bin", pcr_snapshot)?;
    let event_log_path = workspace.write_new("tcg-event-log.bin", event_log)?;

    let mut command = Command::new(executable);
    command
        .arg("-u")
        .arg(public_path)
        .arg("-m")
        .arg(message_path)
        .arg("-s")
        .arg(signature_path)
        .arg("-f")
        .arg(pcr_path)
        .arg("-e")
        .arg(event_log_path)
        .arg("-g")
        .arg("sha256")
        .arg("-q")
        .arg(qualifying_data_hex)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_clear()
        .env("LC_ALL", "C");

    let mut child = command
        .spawn()
        .map_err(|_| AppError::denied("pinned tpm2_checkquote process could not be started"))?;
    let deadline = Instant::now() + timeout;
    let status = wait_child_bounded(&mut child, deadline)?;
    if !status.success() {
        return Err(AppError::denied("TPM quote signature, challenge qualifier, PCR snapshot or event-log replay verification failed"));
    }
    // Detect package replacement while the verifier process was running. This
    // complements (but does not replace) an immutable, root-owned deployment path.
    verify_file_digest(executable, executable_sha256)?;
    Ok(())
}

fn wait_child_bounded(
    child: &mut Child,
    deadline: Instant,
) -> Result<std::process::ExitStatus, AppError> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::denied(
                    "tpm2_checkquote exceeded its monotonic execution deadline",
                ));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::denied(
                    "tpm2_checkquote process status could not be obtained",
                ));
            }
        }
    }
}

struct PrivateTempDir(PathBuf);

impl PrivateTempDir {
    fn new() -> Result<Self, AppError> {
        for _ in 0..4 {
            let path =
                std::env::temp_dir().join(format!("kelson-kf22-tpm2-{}", Uuid::new_v4().simple()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        if fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).is_err() {
                            let _ = fs::remove_dir_all(&path);
                            return Err(AppError::denied("TPM verification temporary directory permissions could not be restricted"));
                        }
                    }
                    return Ok(Self(path));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => {
                    return Err(AppError::denied(
                        "TPM verification temporary directory could not be created",
                    ))
                }
            }
        }
        Err(AppError::denied(
            "TPM verification could not allocate a unique temporary directory",
        ))
    }

    fn write_new(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, AppError> {
        let path = self.0.join(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| {
                AppError::denied("TPM verification input file could not be created safely")
            })?;
        file.write_all(bytes)
            .map_err(|_| AppError::denied("TPM verification input file could not be written"))?;
        file.sync_all().map_err(|_| {
            AppError::denied("TPM verification input file could not be synchronized")
        })?;
        Ok(path)
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn validate_ak_pem(bytes: &[u8]) -> Result<(), AppError> {
    if bytes.is_empty()
        || bytes.len() > KF22_TPM2_MAX_AK_PEM_BYTES
        || !bytes.is_ascii()
        || bytes.contains(&b'\r')
    {
        return Err(AppError::validation(
            "TPM AK public PEM is empty, oversized or non-canonical",
        ));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AppError::validation("TPM AK public PEM is not UTF-8"))?;
    if !text.starts_with("-----BEGIN PUBLIC KEY-----\n")
        || !text.ends_with("-----END PUBLIC KEY-----\n")
        || text.matches("-----BEGIN PUBLIC KEY-----").count() != 1
        || text.matches("-----END PUBLIC KEY-----").count() != 1
    {
        return Err(AppError::validation(
            "TPM AK public PEM must use one canonical PUBLIC KEY block",
        ));
    }
    for line in text
        .lines()
        .skip(1)
        .take_while(|line| *line != "-----END PUBLIC KEY-----")
    {
        if line.is_empty()
            || !line
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte))
        {
            return Err(AppError::validation(
                "TPM AK public PEM contains invalid base64 text",
            ));
        }
    }
    Ok(())
}

fn validate_hex_len(value: &str, bytes: usize, name: &str) -> Result<(), AppError> {
    if value.len() != bytes.saturating_mul(2)
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(AppError::validation(format!(
            "{name} must be exactly {bytes} bytes of lowercase hex"
        )));
    }
    Ok(())
}

fn decode_hex_bounded(value: &str, max_bytes: usize, name: &str) -> Result<Vec<u8>, AppError> {
    if value.is_empty()
        || value.len() % 2 != 0
        || value.len() / 2 > max_bytes
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(AppError::validation(format!(
            "{name} is not bounded lowercase hexadecimal"
        )));
    }
    let mut output = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().chunks_exact(2) {
        let high = (pair[0] as char).to_digit(16).unwrap_or(255);
        let low = (pair[1] as char).to_digit(16).unwrap_or(255);
        if high > 15 || low > 15 {
            return Err(AppError::validation(format!("{name} contains invalid hex")));
        }
        output.push(((high << 4) | low) as u8);
    }
    Ok(output)
}

fn decode_base64_bounded(value: &str, max_bytes: usize, name: &str) -> Result<Vec<u8>, AppError> {
    let max_encoded = max_bytes.saturating_mul(4).saturating_add(2) / 3 + 4;
    if value.is_empty() || value.len() > max_encoded || !value.is_ascii() {
        return Err(AppError::validation(format!(
            "{name} is empty, non-ASCII or exceeds its encoded size bound"
        )));
    }
    let decoded = BASE64_STANDARD
        .decode(value)
        .map_err(|_| AppError::validation(format!("{name} is not valid standard base64")))?;
    if decoded.is_empty() || decoded.len() > max_bytes || BASE64_STANDARD.encode(&decoded) != value
    {
        return Err(AppError::validation(format!(
            "{name} is not canonical base64 or exceeds its decoded size bound"
        )));
    }
    Ok(decoded)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn validate_sha256(value: &str, name: &str) -> Result<(), AppError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(AppError::validation(format!(
            "{name} digest must be 32 bytes of lowercase SHA-256 hex"
        )));
    }
    Ok(())
}

fn host_identity_digest(issuer: &str, opaque_host_id: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"kelson-kf20-host-identity/v1\0");
    digest.update((issuer.len() as u64).to_be_bytes());
    digest.update(issuer.as_bytes());
    digest.update((opaque_host_id.len() as u64).to_be_bytes());
    digest.update(opaque_host_id.as_bytes());
    encode_hex(&digest.finalize())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use eghil_integrity::signature::SigningKey;

    const AK_PEM: &str = "-----BEGIN PUBLIC KEY-----\nAQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=\n-----END PUBLIC KEY-----\n";

    fn minimal_event_log() -> Vec<u8> {
        let spec = [
            b"Spec ID Event03\0".as_slice(),
            &0u32.to_le_bytes(),
            &[0, 2, 2, 2],
            &1u32.to_le_bytes(),
            &0x000bu16.to_le_bytes(),
            &32u16.to_le_bytes(),
            &[0],
        ]
        .concat();
        let mut log = Vec::new();
        log.extend_from_slice(&0u32.to_le_bytes());
        log.extend_from_slice(&3u32.to_le_bytes());
        log.extend_from_slice(&[0u8; 20]);
        log.extend_from_slice(&(spec.len() as u32).to_le_bytes());
        log.extend_from_slice(&spec);
        log
    }

    fn test_trust_root(key: &SigningKey, role: &str, key_id: &str) -> String {
        format!(
            "[policy]\nmode = \"enforce\"\nrevoked_keys = []\n\n[roles]\n{role} = [\"{key_id}\"]\n\n[[key]]\nid = \"{key_id}\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        )
    }

    fn manifest(key: &SigningKey, hardware_backed: bool) -> (Vec<u8>, String, String) {
        let ak_digest = sha256_hex(AK_PEM.as_bytes());
        let entry = if hardware_backed {
            Tpm2AkEnrollmentEntryV1 {
                ak_public_pem_sha256: ak_digest.clone(),
                hardware_backed: true,
                enrollment_method: "ek-certificate-and-activate-credential".to_owned(),
                ek_certificate_chain_sha256: Some("1".repeat(64)),
                ek_activation_record_sha256: Some("2".repeat(64)),
                revoked_at_unix_ms: None,
            }
        } else {
            Tpm2AkEnrollmentEntryV1 {
                ak_public_pem_sha256: ak_digest.clone(),
                hardware_backed: false,
                enrollment_method: "operator-pinned-software-or-unverified".to_owned(),
                ek_certificate_chain_sha256: None,
                ek_activation_record_sha256: None,
                revoked_at_unix_ms: None,
            }
        };
        let manifest = Tpm2AkEnrollmentManifestV1 {
            schema: KF22_TPM2_ENROLLMENT_SCHEMA.to_owned(),
            issuer: KF22_TPM2_ISSUER.to_owned(),
            epoch: 4,
            issued_at_unix_ms: 1_800_000_000_000 - 1_000,
            expires_at_unix_ms: 1_800_000_000_000 + 60_000,
            entries: vec![entry],
        };
        let bytes = serde_json::to_vec(&manifest).unwrap();
        let envelope = key.sign("enrollment-test", &bytes).to_json_pretty();
        (bytes, envelope, ak_digest)
    }

    fn pcr_manifest(key: &SigningKey, pcr_digest: String) -> (Vec<u8>, String) {
        let manifest = Tpm2PcrReferenceManifestV1 {
            schema: KF22_TPM2_PCR_REFERENCE_SCHEMA.to_owned(),
            issuer: KF22_TPM2_ISSUER.to_owned(),
            epoch: 6,
            issued_at_unix_ms: 1_800_000_000_000 - 1_000,
            expires_at_unix_ms: 1_800_000_000_000 + 60_000,
            allowed_pcr_snapshot_sha256: vec![pcr_digest],
        };
        let bytes = serde_json::to_vec(&manifest).unwrap();
        let envelope = key.sign("pcr-reference-test", &bytes).to_json_pretty();
        (bytes, envelope)
    }

    fn temp_executable(script: &str) -> (PathBuf, String) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("kf22-tpm-tests-{}", Uuid::new_v4().simple()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("tpm2_checkquote");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let digest = sha256_hex(&fs::read(&path).unwrap());
        (path, digest)
    }

    fn config(path: PathBuf, binary_sha: String) -> Tpm2ToolsEvidenceVerifierConfig {
        Tpm2ToolsEvidenceVerifierConfig {
            checkquote_binary: path,
            checkquote_binary_sha256: binary_sha,
            issuer: KF22_TPM2_ISSUER.to_owned(),
            verifier_version: "5.7.0-test".to_owned(),
            evidence_ttl_ms: 30_000,
            minimum_enrollment_manifest_epoch: 3,
            minimum_pcr_manifest_epoch: 5,
        }
    }

    #[test]
    fn enrollment_manifest_requires_enforcing_role_and_hardware_provenance() {
        let key = SigningKey::from_seed(&[21; 32]).unwrap();
        let pcr_key = SigningKey::from_seed(&[24; 32]).unwrap();
        let enrollment_root = test_trust_root(&key, KF22_TPM2_ENROLLMENT_ROLE, "enrollment-test");
        let pcr_root =
            test_trust_root(&pcr_key, KF22_TPM2_PCR_REFERENCE_ROLE, "pcr-reference-test");
        let (bytes, signature, _) = manifest(&key, true);
        let (exe, digest) = temp_executable("#!/bin/sh\nexit 0\n");
        let pcr_digest = sha256_hex(b"pcr-snapshot");
        let (pcr_bytes, pcr_signature) = pcr_manifest(&pcr_key, pcr_digest.clone());
        let accepted = Tpm2ToolsEvidenceVerifier::new(
            config(exe.clone(), digest.clone()),
            &bytes,
            &signature,
            &enrollment_root,
            &pcr_bytes,
            &pcr_signature,
            &pcr_root,
        );
        assert!(
            accepted.is_ok(),
            "a complete signed EK/ActivateCredential enrollment may establish hardware provenance"
        );
        assert!(
            Tpm2ToolsEvidenceVerifier::new(
                config(exe.clone(), digest.clone()),
                &bytes,
                &signature,
                &enrollment_root,
                &pcr_bytes,
                &pcr_signature,
                &enrollment_root
            )
            .is_err(),
            "AK and PCR policy roots must not be the same root document"
        );
        let duplicate_key_root =
            test_trust_root(&key, KF22_TPM2_PCR_REFERENCE_ROLE, "pcr-reference-test");
        let duplicate_key_signature = pcr_manifest(&key, pcr_digest.clone()).1;
        assert!(
            Tpm2ToolsEvidenceVerifier::new(
                config(exe.clone(), digest.clone()),
                &bytes,
                &signature,
                &enrollment_root,
                &pcr_bytes,
                &duplicate_key_signature,
                &duplicate_key_root
            )
            .is_err(),
            "separate key IDs must not disguise a reused public key"
        );

        let bad_root = test_trust_root(&key, "host-identity", "enrollment-test");
        assert!(Tpm2ToolsEvidenceVerifier::new(
            config(exe.clone(), digest.clone()),
            &bytes,
            &signature,
            &bad_root,
            &pcr_bytes,
            &pcr_signature,
            &pcr_root
        )
        .is_err());

        let software = manifest(&key, false);
        let (software_exe, software_digest) = temp_executable("#!/bin/sh\nexit 0\n");
        let software_verifier = Tpm2ToolsEvidenceVerifier::new(
            config(software_exe, software_digest),
            &software.0,
            &software.1,
            &enrollment_root,
            &pcr_bytes,
            &pcr_signature,
            &pcr_root,
        )
        .unwrap();
        assert_eq!(software_verifier.enrollment_manifest_epoch(), 4);

        let mut invalid_manifest: Tpm2AkEnrollmentManifestV1 =
            serde_json::from_slice(&bytes).unwrap();
        invalid_manifest.entries[0].ek_activation_record_sha256 = None;
        let invalid_bytes = serde_json::to_vec(&invalid_manifest).unwrap();
        let invalid_signature = key.sign("enrollment-test", &invalid_bytes).to_json_pretty();
        assert!(Tpm2ToolsEvidenceVerifier::new(
            config(exe, digest),
            &invalid_bytes,
            &invalid_signature,
            &enrollment_root,
            &pcr_bytes,
            &pcr_signature,
            &pcr_root
        )
        .is_err());
    }

    #[test]
    fn event_log_base64_is_canonical_and_bounded() {
        let encoded = BASE64_STANDARD.encode(b"TCG event log fixture");
        assert_eq!(
            decode_base64_bounded(&encoded, 128, "event log").unwrap(),
            b"TCG event log fixture"
        );
        assert!(decode_base64_bounded(&format!("{}\n", encoded), 128, "event log").is_err());
        assert!(decode_base64_bounded(&encoded, 4, "event log").is_err());
        assert!(decode_base64_bounded("", 128, "event log").is_err());
    }

    #[test]
    fn qualifying_data_binds_nonce_node_identity_epoch_and_serving_key() {
        let request = RuntimeNativeHostEvidenceRequest {
            authority_key: "authority-22".to_owned(),
            node_id: "node-22".to_owned(),
            identity_epoch: 9,
            challenge_nonce: "ab".repeat(16),
            serving_key_id: "serving-key".to_owned(),
            serving_public_key_sha256: "cd".repeat(32),
            expected_host_identity_issuer: KF22_TPM2_ISSUER.to_owned(),
            expected_host_identity_sha256: "ef".repeat(32),
            now_unix_ms: 1_800_000_000_000,
            deadline_unix_ms: 1_800_000_000_500,
        };
        let first = tpm2_qualifying_data(&request, &"12".repeat(16), 1_800_000_000_000).unwrap();
        assert_eq!(
            first,
            "a78d5b82058706f85ae630467c101cc6215ad5a80779733aa26ae08508b7ae43"
        );
        let mut changed = request.clone();
        changed.node_id.push('x');
        let second = tpm2_qualifying_data(&changed, &"12".repeat(16), 1_800_000_000_000).unwrap();
        assert_ne!(first, second, "node identity must be quote-bound");
        let mut changed_nonce = request.clone();
        changed_nonce.challenge_nonce = "bc".repeat(16);
        assert_ne!(
            first,
            tpm2_qualifying_data(&changed_nonce, &"12".repeat(16), 1_800_000_000_000).unwrap()
        );
        let mut changed_key = request.clone();
        changed_key.serving_key_id.push('x');
        assert_ne!(
            first,
            tpm2_qualifying_data(&changed_key, &"12".repeat(16), 1_800_000_000_000).unwrap()
        );
        assert_ne!(
            first,
            tpm2_qualifying_data(&request, &"13".repeat(16), 1_800_000_000_000).unwrap()
        );
    }

    #[tokio::test]
    async fn pinned_tpm2_tool_path_returns_only_enrolled_and_policy_matched_claims() {
        use eghil_contracts::{RuntimeNativeHostEvidence, RuntimeNativeHostEvidenceRequest};

        let key = SigningKey::from_seed(&[23; 32]).unwrap();
        let pcr_key = SigningKey::from_seed(&[25; 32]).unwrap();
        let enrollment_root = test_trust_root(&key, KF22_TPM2_ENROLLMENT_ROLE, "enrollment-test");
        let pcr_root =
            test_trust_root(&pcr_key, KF22_TPM2_PCR_REFERENCE_ROLE, "pcr-reference-test");
        let (manifest_bytes, signature, ak_digest) = manifest(&key, false);
        let pcr_bytes = b"serialized-pcr-snapshot";
        let pcr_digest = sha256_hex(pcr_bytes);
        let (pcr_manifest_bytes, pcr_manifest_signature) = pcr_manifest(&pcr_key, pcr_digest);
        let (exe, exe_digest) = temp_executable("#!/bin/sh\nexit 0\n");
        let verifier = Tpm2ToolsEvidenceVerifier::new(
            config(exe, exe_digest),
            &manifest_bytes,
            &signature,
            &enrollment_root,
            &pcr_manifest_bytes,
            &pcr_manifest_signature,
            &pcr_root,
        )
        .unwrap();
        let now = 1_800_000_000_000_i64;
        let mut request = RuntimeNativeHostEvidenceRequest {
            authority_key: "authority-22".to_owned(),
            node_id: "node-22".to_owned(),
            identity_epoch: 9,
            challenge_nonce: "ab".repeat(16),
            serving_key_id: "serving-key".to_owned(),
            serving_public_key_sha256: "cd".repeat(32),
            expected_host_identity_issuer: KF22_TPM2_ISSUER.to_owned(),
            expected_host_identity_sha256: host_identity_digest(KF22_TPM2_ISSUER, &ak_digest),
            now_unix_ms: now,
            deadline_unix_ms: now + 4_000,
        };
        let quote = Tpm2QuoteEvidenceV2 {
            schema: KF22_TPM2_EVIDENCE_SCHEMA.to_owned(),
            ak_public_pem: AK_PEM.to_owned(),
            boot_session_id_hex: "12".repeat(16),
            quote_message_hex: "01".repeat(64),
            quote_signature_hex: "02".repeat(64),
            pcr_snapshot_hex: encode_hex(pcr_bytes),
            event_log_base64: BASE64_STANDARD.encode(minimal_event_log()),
            issued_at_unix_ms: now - 10,
        };
        let proof_bytes = quote.canonical_bytes().unwrap();
        let claims = verifier
            .verify(
                RuntimeNativeHostEvidence { bytes: proof_bytes },
                request.clone(),
            )
            .await
            .unwrap();
        assert_eq!(claims.provider_id, KF22_TPM2_PROVIDER_ID);
        assert_eq!(claims.evidence_format, KF22_TPM2_EVIDENCE_FORMAT);
        assert_ne!(
            claims.runtime_measurement_sha256,
            sha256_hex(pcr_bytes),
            "KF22.11 measurement digest commits to both event log and PCR snapshot"
        );
        assert!(claims
            .verifier_id
            .ends_with(&verifier.config.checkquote_binary_sha256));
        assert!(claims.verifier_version.contains("+a4-p6-e2"));
        assert!(
            !claims.hardware_backed,
            "a software/unknown enrollment must never be represented as hardware-backed"
        );

        request.expected_host_identity_sha256 = "ff".repeat(32);
        let wrong_identity = quote.canonical_bytes().unwrap();
        assert!(verifier
            .verify(
                RuntimeNativeHostEvidence {
                    bytes: wrong_identity
                },
                request
            )
            .await
            .is_err());
    }

    #[tokio::test]
    async fn verifier_rejects_work_when_its_local_capacity_is_closed() {
        let key = SigningKey::from_seed(&[27; 32]).unwrap();
        let pcr_key = SigningKey::from_seed(&[28; 32]).unwrap();
        let enrollment_root = test_trust_root(&key, KF22_TPM2_ENROLLMENT_ROLE, "enrollment-test");
        let pcr_root =
            test_trust_root(&pcr_key, KF22_TPM2_PCR_REFERENCE_ROLE, "pcr-reference-test");
        let (manifest_bytes, signature, _) = manifest(&key, false);
        let pcr_bytes = b"serialized-pcr-snapshot";
        let (pcr_manifest_bytes, pcr_manifest_signature) =
            pcr_manifest(&pcr_key, sha256_hex(pcr_bytes));
        let (exe, exe_digest) = temp_executable("#!/bin/sh\nexit 0\n");
        let verifier = Tpm2ToolsEvidenceVerifier::new(
            config(exe.clone(), exe_digest),
            &manifest_bytes,
            &signature,
            &enrollment_root,
            &pcr_manifest_bytes,
            &pcr_manifest_signature,
            &pcr_root,
        )
        .unwrap();
        verifier.verification_slots.close();
        let quote = Tpm2QuoteEvidenceV2 {
            schema: KF22_TPM2_EVIDENCE_SCHEMA.to_owned(),
            ak_public_pem: AK_PEM.to_owned(),
            boot_session_id_hex: "12".repeat(16),
            quote_message_hex: "01".repeat(64),
            quote_signature_hex: "02".repeat(64),
            pcr_snapshot_hex: encode_hex(pcr_bytes),
            event_log_base64: BASE64_STANDARD.encode(minimal_event_log()),
            issued_at_unix_ms: 1_800_000_000_000,
        };
        let request = RuntimeNativeHostEvidenceRequest {
            authority_key: "authority-22".to_owned(),
            node_id: "node-22".to_owned(),
            identity_epoch: 9,
            challenge_nonce: "ab".repeat(16),
            serving_key_id: "serving-key".to_owned(),
            serving_public_key_sha256: "cd".repeat(32),
            expected_host_identity_issuer: KF22_TPM2_ISSUER.to_owned(),
            expected_host_identity_sha256: "ef".repeat(32),
            now_unix_ms: 1_800_000_000_000,
            deadline_unix_ms: 1_800_000_004_000,
        };
        let result = verifier
            .verify(
                RuntimeNativeHostEvidence {
                    bytes: quote.canonical_bytes().unwrap(),
                },
                request,
            )
            .await;
        assert!(
            result.is_err(),
            "a closed/exhausted local semaphore must fail fast before spawning a child"
        );
        let _ = fs::remove_dir_all(exe.parent().unwrap());
    }

    #[tokio::test]
    async fn pcr_policy_and_executable_digest_fail_closed() {
        let key = SigningKey::from_seed(&[22; 32]).unwrap();
        let pcr_key = SigningKey::from_seed(&[26; 32]).unwrap();
        let enrollment_root = test_trust_root(&key, KF22_TPM2_ENROLLMENT_ROLE, "enrollment-test");
        let pcr_root =
            test_trust_root(&pcr_key, KF22_TPM2_PCR_REFERENCE_ROLE, "pcr-reference-test");
        let (bytes, signature, ak_digest) = manifest(&key, false);
        let (exe, digest) = temp_executable("#!/bin/sh\nexit 0\n");
        let pcr_bytes = b"serialized-pcr-snapshot";
        let (pcr_manifest_bytes, pcr_manifest_signature) =
            pcr_manifest(&pcr_key, sha256_hex(pcr_bytes));
        let verifier = Tpm2ToolsEvidenceVerifier::new(
            config(exe.clone(), digest),
            &bytes,
            &signature,
            &enrollment_root,
            &pcr_manifest_bytes,
            &pcr_manifest_signature,
            &pcr_root,
        )
        .unwrap();
        fs::write(&exe, "#!/bin/sh\nexit 1\n").unwrap();

        let now = 1_800_000_000_000_i64;
        let request = RuntimeNativeHostEvidenceRequest {
            authority_key: "authority-22".to_owned(),
            node_id: "node-22".to_owned(),
            identity_epoch: 9,
            challenge_nonce: "ab".repeat(16),
            serving_key_id: "serving-key".to_owned(),
            serving_public_key_sha256: "cd".repeat(32),
            expected_host_identity_issuer: KF22_TPM2_ISSUER.to_owned(),
            expected_host_identity_sha256: host_identity_digest(KF22_TPM2_ISSUER, &ak_digest),
            now_unix_ms: now,
            deadline_unix_ms: now + 4_000,
        };
        let quote = Tpm2QuoteEvidenceV2 {
            schema: KF22_TPM2_EVIDENCE_SCHEMA.to_owned(),
            ak_public_pem: AK_PEM.to_owned(),
            boot_session_id_hex: "12".repeat(16),
            quote_message_hex: "01".repeat(64),
            quote_signature_hex: "02".repeat(64),
            pcr_snapshot_hex: encode_hex(pcr_bytes),
            event_log_base64: BASE64_STANDARD.encode(minimal_event_log()),
            issued_at_unix_ms: now - 10,
        };
        let result = verifier
            .verify(
                RuntimeNativeHostEvidence {
                    bytes: quote.canonical_bytes().unwrap(),
                },
                request,
            )
            .await;
        assert!(
            result.is_err(),
            "a verifier binary modified after pinning must be rejected before execution"
        );
        let _ = fs::remove_dir_all(exe.parent().unwrap());
    }
}
