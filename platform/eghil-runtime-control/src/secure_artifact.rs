//! KF23 attestation-gated encrypted artifact release and verification.
//!
//! This module is an orchestration boundary, not a KMS implementation. A
//! deployment must provide a real authorizer wired to KF20/KF21/KF22 and a
//! real HSM/KMS-backed `ArtifactKeyProvider`. No software-key fallback exists.

use std::io::{Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use eghil_foundation::BoxFuture;
use eghil_integrity::artifact::{
    decrypt_bytes, encrypt_reader, ArtifactCryptoError, ArtifactCryptoSummary, ArtifactKey,
    ArtifactKeyContext, ArtifactPlaintext,
};

// Used by the #[cfg(test)] release/decrypt path below.
#[cfg(test)]
use eghil_integrity::artifact::{GeneratedArtifactKey, WrappedDataKey};
pub use eghil_integrity::artifact::{ArtifactEncryptionManifestV1, ArtifactKeyProvider};

const MAX_GRANT_TTL_SECONDS: u64 = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactKeyReleaseRequest {
    pub challenge_id: String,
    pub host_identity_sha256: String,
    pub evidence_receipt_id: String,
    /// SHA-256 digest of the attested recipient public key (lowercase hex).
    pub recipient_public_key_sha256: String,
    /// SHA-256 digest of the canonical HPKE envelope (lowercase hex).
    pub envelope_sha256: String,
    /// Runtime generation the caller intends to activate/use. The authorizer
    /// must compare this to the current durable activation authority.
    pub runtime_generation: u64,
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
}

impl ArtifactKeyReleaseRequest {
    fn validate_against(
        &self,
        manifest: &ArtifactEncryptionManifestV1,
    ) -> Result<(), SecureArtifactError> {
        if self.challenge_id.is_empty()
            || self.challenge_id.len() > 256
            || self.challenge_id.chars().any(char::is_control)
            || self.evidence_receipt_id.is_empty()
            || self.evidence_receipt_id.len() > 512
            || self.evidence_receipt_id.chars().any(char::is_control)
            || !is_lower_sha256(&self.recipient_public_key_sha256)
            || !is_lower_sha256(&self.envelope_sha256)
            || self.runtime_generation == 0
            || self.host_identity_sha256.len() != 64
            || !self
                .host_identity_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || self.tenant_id != manifest.tenant_id
            || self.artifact_id != manifest.artifact_id
            || self.release_id != manifest.release_id
        {
            return Err(SecureArtifactError::InvalidRequest);
        }
        Ok(())
    }
}

/// A grant is a short-lived result of the existing fleet trust/evidence chain.
/// The authorizer implementation MUST atomically consume `challenge_id` and
/// create this grant under the durable anti-rollback/fencing authority before
/// returning it. The caller still validates all bindings and its TTL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactKeyReleaseGrant {
    pub grant_id: String,
    /// Short-lived signed capability minted by the KF20/KF21/KF22 release
    /// authority. The recipient key agent MUST verify its signature, audience,
    /// expiry, one-time challenge, recipient/envelope bindings, policy epoch
    /// and fencing token before releasing a key.
    pub signed_capability: SignedArtifactReleaseCapability,
    pub challenge_id: String,
    pub host_identity_sha256: String,
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub evidence_receipt_id: String,
    pub recipient_public_key_sha256: String,
    pub envelope_sha256: String,
    pub runtime_generation: u64,
    /// Monotonic fencing authority supplied by the durable activation service.
    pub fencing_token: u64,
    pub issued_at_unix_seconds: u64,
    pub expires_at_unix_seconds: u64,
    pub policy_epoch: u64,
    pub single_use: bool,
}

/// Opaque, signed, single-use authorization capability for the remote key agent.
/// The bytes are never rendered in Debug output and must never be logged.
#[derive(Clone, PartialEq, Eq)]
pub struct SignedArtifactReleaseCapability(Vec<u8>);

impl SignedArtifactReleaseCapability {
    pub const MAX_BYTES: usize = 16 * 1024;

    pub fn new(bytes: Vec<u8>) -> Result<Self, SecureArtifactError> {
        if bytes.is_empty() || bytes.len() > Self::MAX_BYTES {
            return Err(SecureArtifactError::InvalidGrant);
        }
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SignedArtifactReleaseCapability {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl std::fmt::Debug for SignedArtifactReleaseCapability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignedArtifactReleaseCapability")
            .field("bytes", &"[REDACTED]")
            .field("len", &self.0.len())
            .finish()
    }
}

impl ArtifactKeyReleaseGrant {
    fn validate(&self, request: &ArtifactKeyReleaseRequest) -> Result<(), SecureArtifactError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| SecureArtifactError::ClockUnavailable)?
            .as_secs();
        if self.grant_id.is_empty()
            || self.grant_id.len() > 256
            || self.signed_capability.as_bytes().is_empty()
            || self.signed_capability.as_bytes().len() > SignedArtifactReleaseCapability::MAX_BYTES
            || self.grant_id.chars().any(char::is_control)
            || self.challenge_id != request.challenge_id
            || self.host_identity_sha256 != request.host_identity_sha256
            || self.tenant_id != request.tenant_id
            || self.artifact_id != request.artifact_id
            || self.release_id != request.release_id
            || self.evidence_receipt_id != request.evidence_receipt_id
            || self.recipient_public_key_sha256 != request.recipient_public_key_sha256
            || self.envelope_sha256 != request.envelope_sha256
            || self.runtime_generation != request.runtime_generation
            || self.fencing_token == 0
            || self.policy_epoch == 0
            || !self.single_use
            || self.issued_at_unix_seconds > now.saturating_add(5)
            || self.expires_at_unix_seconds <= now
            || self.expires_at_unix_seconds <= self.issued_at_unix_seconds
            || self
                .expires_at_unix_seconds
                .saturating_sub(self.issued_at_unix_seconds)
                > MAX_GRANT_TTL_SECONDS
        {
            return Err(SecureArtifactError::InvalidGrant);
        }
        Ok(())
    }
}

/// Recipient-side HPKE envelope for releasing the KELSA data-encryption key.
/// The provider implementation must use the deployment-approved RFC 9180
/// suite and protected recipient private-key storage; this crate never exports
/// or persists the recipient private key.
#[derive(Clone, PartialEq, Eq)]
pub struct ArtifactHpkeEnvelope {
    pub recipient_key_id: String,
    pub recipient_public_key_sha256: String,
    pub encapsulated_key: Vec<u8>,
    /// HPKE ciphertext containing exactly one 32-byte KELSA DEK.
    pub ciphertext: Vec<u8>,
    /// Digest of the exact KELSA AAD bytes supplied to HPKE.
    pub aad_sha256: String,
    /// Digest of the canonical envelope fields, excluding this digest.
    pub envelope_sha256: String,
}

impl std::fmt::Debug for ArtifactHpkeEnvelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtifactHpkeEnvelope")
            .field("recipient_key_id", &self.recipient_key_id)
            .field(
                "recipient_public_key_sha256",
                &self.recipient_public_key_sha256,
            )
            .field("encapsulated_key_bytes", &self.encapsulated_key.len())
            .field("encapsulated_key", &"[REDACTED]")
            .field("ciphertext_bytes", &self.ciphertext.len())
            .field("ciphertext", &"[REDACTED]")
            .field("aad_sha256", &self.aad_sha256)
            .field("envelope_sha256", &self.envelope_sha256)
            .finish()
    }
}

impl ArtifactHpkeEnvelope {
    pub fn calculate_digest(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"EGHIL-KF23-HPKE-ENVELOPE-v1\0");
        for field in [
            self.recipient_key_id.as_bytes(),
            self.recipient_public_key_sha256.as_bytes(),
            self.encapsulated_key.as_slice(),
            self.ciphertext.as_slice(),
            self.aad_sha256.as_bytes(),
        ] {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field);
        }
        lower_hex(&hash.finalize())
    }

    fn validate(&self) -> Result<(), SecureArtifactError> {
        if self.recipient_key_id.is_empty()
            || self.recipient_key_id.len() > 512
            || self.recipient_key_id.chars().any(char::is_control)
            // The configured suite is DHKEM(X25519, HKDF-SHA256), whose
            // encapsulated public key is exactly 32 bytes.
            || self.encapsulated_key.len() != 32
            || self.ciphertext.len() != 48
            || !is_lower_sha256(&self.recipient_public_key_sha256)
            || !is_lower_sha256(&self.aad_sha256)
            || !is_lower_sha256(&self.envelope_sha256)
            || self.calculate_digest() != self.envelope_sha256
        {
            return Err(SecureArtifactError::InvalidEnvelope);
        }
        Ok(())
    }
}

/// Protected recipient key-agreement boundary. Implementations must perform
/// HPKE authentication/decryption and return only a zeroizing 32-byte DEK.
/// A KMS unwrap implementation is not a valid substitute for this contract.
pub const KF23_HPKE_INFO: &[u8] = b"EGHIL-KF23-ARTIFACT-KEY-RELEASE-v1";

/// Fully bound input passed to a protected recipient key agent. Carrying the
/// release grant into this boundary is mandatory: an mTLS identity alone is
/// not authorization to open an arbitrary envelope.
#[derive(Clone, Copy)]
pub struct ArtifactHpkeOpenContext<'a> {
    pub request: &'a ArtifactKeyReleaseRequest,
    pub grant: &'a ArtifactKeyReleaseGrant,
    pub envelope: &'a ArtifactHpkeEnvelope,
    pub info: &'a [u8],
    pub aad: &'a [u8],
}

pub trait ArtifactHpkeOpener: Send + Sync {
    fn open<'a>(
        &'a self,
        context: ArtifactHpkeOpenContext<'a>,
    ) -> BoxFuture<'a, Result<ArtifactKey, SecureArtifactError>>;
}

fn is_lower_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub trait ArtifactKeyReleaseAuthorizer: Send + Sync {
    fn authorize<'a>(
        &'a self,
        request: &'a ArtifactKeyReleaseRequest,
        manifest: &'a ArtifactEncryptionManifestV1,
    ) -> BoxFuture<'a, Result<ArtifactKeyReleaseGrant, SecureArtifactError>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactReleaseAuditOutcome {
    GrantAccepted,
    DecryptionSucceeded,
    DecryptionRejected,
}

/// Audit event intentionally excludes secret bytes, wrapped key bytes,
/// credentials, full provider errors and plaintext/ciphertext contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactReleaseAuditEvent {
    pub outcome: ArtifactReleaseAuditOutcome,
    pub grant_id: String,
    pub challenge_id: String,
    pub host_identity_sha256: String,
    pub tenant_id: String,
    pub artifact_id: String,
    pub release_id: String,
    pub evidence_receipt_id: String,
    pub recipient_public_key_sha256: String,
    pub envelope_sha256: String,
    pub runtime_generation: u64,
    pub fencing_token: u64,
    pub policy_epoch: u64,
}

pub trait ArtifactReleaseAudit: Send + Sync {
    fn record<'a>(
        &'a self,
        event: ArtifactReleaseAuditEvent,
    ) -> BoxFuture<'a, Result<(), SecureArtifactError>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecureArtifactError {
    InvalidRequest,
    InvalidManifest,
    InvalidGrant,
    InvalidEnvelope,
    ClockUnavailable,
    KeyProviderUnavailable,
    KeyProviderRejected,
    EncryptionRejected,
    DecryptionRejected,
    AuditUnavailable,
    KeyAgentConfigurationInvalid,
    KeyAgentUnavailable,
    KeyAgentRejected,
}

impl std::fmt::Display for SecureArtifactError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::InvalidRequest => "artifact key release request is invalid",
            Self::InvalidManifest => "encrypted artifact manifest is invalid",
            Self::InvalidGrant => "artifact key release grant is invalid or expired",
            Self::InvalidEnvelope => "HPKE envelope or recipient binding is invalid",
            Self::ClockUnavailable => "system clock is unavailable for grant validation",
            Self::KeyProviderUnavailable => "artifact key provider is unavailable",
            Self::KeyProviderRejected => "artifact key provider rejected the request",
            Self::EncryptionRejected => "encrypted artifact creation failed",
            Self::DecryptionRejected => "encrypted artifact verification failed",
            Self::AuditUnavailable => "artifact release audit could not be committed",
            Self::KeyAgentConfigurationInvalid => {
                "HPKE key-agent transport configuration is invalid"
            }
            Self::KeyAgentUnavailable => "HPKE key agent is unavailable",
            Self::KeyAgentRejected => "HPKE key agent rejected the key-release operation",
        };
        f.write_str(message)
    }
}

impl std::error::Error for SecureArtifactError {}

/// Create a new encrypted artifact using a fresh provider-generated DEK.
///
/// The caller must discard the output sink and any partially written object
/// unless this function returns `Ok`. Production callers should write to an
/// unpublished immutable-object staging key and publish it only after the
/// signed release descriptor and storage checksum have committed.
pub fn encrypt_artifact<'a, K, R, W>(
    key_provider: &'a K,
    wrapping_key_id: &'a str,
    context: &'a ArtifactKeyContext,
    input: R,
    output: W,
    plaintext_size: u64,
    chunk_size: u32,
) -> BoxFuture<'a, Result<(ArtifactEncryptionManifestV1, ArtifactCryptoSummary), SecureArtifactError>>
where
    K: ArtifactKeyProvider + 'a,
    R: Read + Send + 'a,
    W: Write + Send + 'a,
{
    Box::pin(async move {
        let aad = context
            .aad()
            .map_err(|_| SecureArtifactError::InvalidManifest)?;
        if wrapping_key_id.is_empty()
            || wrapping_key_id.len() > 512
            || wrapping_key_id.chars().any(char::is_control)
        {
            return Err(SecureArtifactError::InvalidRequest);
        }
        let generated = key_provider
            .generate_and_wrap(wrapping_key_id, context)
            .await
            .map_err(|error| match error {
                ArtifactCryptoError::KeyProviderUnavailable => {
                    SecureArtifactError::KeyProviderUnavailable
                }
                _ => SecureArtifactError::KeyProviderRejected,
            })?;
        generated
            .wrapped
            .validate()
            .map_err(|_| SecureArtifactError::KeyProviderRejected)?;
        if generated.wrapped.key_id != wrapping_key_id {
            return Err(SecureArtifactError::KeyProviderRejected);
        }
        let summary = encrypt_reader(
            input,
            output,
            &generated.plaintext,
            &aad,
            plaintext_size,
            chunk_size,
        )
        .map_err(|_| SecureArtifactError::EncryptionRejected)?;
        let manifest = ArtifactEncryptionManifestV1 {
            format: "KELSA-v1".into(),
            profile_id: context.profile_id.clone(),
            artifact_id: context.artifact_id.clone(),
            tenant_id: context.tenant_id.clone(),
            release_id: context.release_id.clone(),
            plaintext_sha256: lower_hex(&summary.plaintext_sha256),
            ciphertext_sha256: lower_hex(&summary.ciphertext_sha256),
            plaintext_size: summary.plaintext_size,
            ciphertext_size: summary.ciphertext_size,
            chunk_size: summary.chunk_size,
            wrapping_key_id: generated.wrapped.key_id,
            wrapping_key_version: generated.wrapped.key_version,
            wrapped_dek_base64: BASE64_STANDARD.encode(generated.wrapped.ciphertext),
        };
        manifest
            .validate()
            .map_err(|_| SecureArtifactError::EncryptionRejected)?;
        Ok((manifest, summary))
    })
}

fn lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

/// Recipient-side HPKE release path. All release bindings and HPKE
/// authentication are checked before `GrantAccepted` is committed to audit.
/// Startup and hot activation must call this same function.
pub fn decrypt_verified_artifact_hpke<'a, A, H, L>(
    authorizer: &'a A,
    hpke_opener: &'a H,
    audit: &'a L,
    request: &'a ArtifactKeyReleaseRequest,
    manifest: &'a ArtifactEncryptionManifestV1,
    envelope: &'a ArtifactHpkeEnvelope,
    ciphertext: &'a [u8],
    max_plaintext_size: u64,
) -> BoxFuture<'a, Result<ArtifactPlaintext, SecureArtifactError>>
where
    A: ArtifactKeyReleaseAuthorizer + 'a,
    H: ArtifactHpkeOpener + 'a,
    L: ArtifactReleaseAudit + 'a,
{
    Box::pin(async move {
        manifest
            .validate()
            .map_err(|_| SecureArtifactError::InvalidManifest)?;
        request.validate_against(manifest)?;
        envelope.validate()?;
        if ciphertext.len() as u64 != manifest.ciphertext_size
            || envelope.recipient_public_key_sha256 != request.recipient_public_key_sha256
            || envelope.envelope_sha256 != request.envelope_sha256
        {
            return Err(SecureArtifactError::InvalidEnvelope);
        }

        let context = ArtifactKeyContext {
            tenant_id: request.tenant_id.clone(),
            artifact_id: request.artifact_id.clone(),
            release_id: request.release_id.clone(),
            profile_id: manifest.profile_id.clone(),
        };
        let aad = context
            .aad()
            .map_err(|_| SecureArtifactError::InvalidManifest)?;
        let aad_digest = lower_hex(&Sha256::digest(&aad));
        if envelope.aad_sha256 != aad_digest {
            return Err(SecureArtifactError::InvalidEnvelope);
        }

        // Authorizer atomically consumes the one-time challenge and verifies
        // KF20 host trust, KF21 evidence provenance, KF22 quote/RIM appraisal,
        // runtime generation, policy epoch and durable fencing authority.
        let grant = authorizer.authorize(request, manifest).await?;
        grant.validate(request)?;

        let event = |outcome| ArtifactReleaseAuditEvent {
            outcome,
            grant_id: grant.grant_id.clone(),
            challenge_id: grant.challenge_id.clone(),
            host_identity_sha256: grant.host_identity_sha256.clone(),
            tenant_id: grant.tenant_id.clone(),
            artifact_id: grant.artifact_id.clone(),
            release_id: grant.release_id.clone(),
            evidence_receipt_id: grant.evidence_receipt_id.clone(),
            recipient_public_key_sha256: grant.recipient_public_key_sha256.clone(),
            envelope_sha256: grant.envelope_sha256.clone(),
            runtime_generation: grant.runtime_generation,
            fencing_token: grant.fencing_token,
            policy_epoch: grant.policy_epoch,
        };

        let open_context = ArtifactHpkeOpenContext {
            request,
            grant: &grant,
            envelope,
            info: KF23_HPKE_INFO,
            aad: &aad,
        };
        let key = match hpke_opener.open(open_context).await {
            Ok(key) => key,
            Err(_) => {
                audit
                    .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                    .await?;
                return Err(SecureArtifactError::DecryptionRejected);
            }
        };

        // This is deliberately after HPKE authentication and all envelope,
        // recipient-key, AAD, grant and ciphertext bindings have passed.
        audit
            .record(event(ArtifactReleaseAuditOutcome::GrantAccepted))
            .await?;

        let (summary, plaintext) = match decrypt_bytes(
            ciphertext,
            &key,
            &aad,
            max_plaintext_size.min(manifest.plaintext_size),
        ) {
            Ok(result) => result,
            Err(_) => {
                audit
                    .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                    .await?;
                return Err(SecureArtifactError::DecryptionRejected);
            }
        };
        if manifest.verify_crypto_summary(&summary).is_err() {
            audit
                .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                .await?;
            drop(plaintext);
            return Err(SecureArtifactError::DecryptionRejected);
        }

        // Audit durability is a release gate: failure drops and zeroizes the
        // plaintext rather than exposing it to the WASM compiler.
        audit
            .record(event(ArtifactReleaseAuditOutcome::DecryptionSucceeded))
            .await?;
        Ok(plaintext)
    })
}

/// Authorize, unwrap, decrypt and verify an encrypted artifact before making
/// plaintext visible to the caller. The plaintext owner wipes its allocation
/// on drop. The host must keep it only until Wasmtime compilation/prepare
/// completes and must not log or persist it.
#[cfg(test)]
pub(crate) fn decrypt_verified_artifact<'a, A, K, L>(
    authorizer: &'a A,
    key_provider: &'a K,
    audit: &'a L,
    request: &'a ArtifactKeyReleaseRequest,
    manifest: &'a ArtifactEncryptionManifestV1,
    ciphertext: &'a [u8],
    max_plaintext_size: u64,
) -> BoxFuture<'a, Result<ArtifactPlaintext, SecureArtifactError>>
where
    A: ArtifactKeyReleaseAuthorizer + 'a,
    K: ArtifactKeyProvider + 'a,
    L: ArtifactReleaseAudit + 'a,
{
    Box::pin(async move {
        manifest
            .validate()
            .map_err(|_| SecureArtifactError::InvalidManifest)?;
        request.validate_against(manifest)?;
        if ciphertext.len() as u64 != manifest.ciphertext_size {
            return Err(SecureArtifactError::DecryptionRejected);
        }

        // The authorizer is responsible for challenge consumption, KF20 host
        // identity/trust, KF21 evidence and KF22 quote/RIM appraisal.
        let grant = authorizer.authorize(request, manifest).await?;
        grant.validate(request)?;

        let event = |outcome| ArtifactReleaseAuditEvent {
            outcome,
            grant_id: grant.grant_id.clone(),
            challenge_id: grant.challenge_id.clone(),
            host_identity_sha256: grant.host_identity_sha256.clone(),
            tenant_id: grant.tenant_id.clone(),
            artifact_id: grant.artifact_id.clone(),
            release_id: grant.release_id.clone(),
            evidence_receipt_id: grant.evidence_receipt_id.clone(),
            recipient_public_key_sha256: grant.recipient_public_key_sha256.clone(),
            envelope_sha256: grant.envelope_sha256.clone(),
            runtime_generation: grant.runtime_generation,
            fencing_token: grant.fencing_token,
            policy_epoch: grant.policy_epoch,
        };
        let context = ArtifactKeyContext {
            tenant_id: request.tenant_id.clone(),
            artifact_id: request.artifact_id.clone(),
            release_id: request.release_id.clone(),
            profile_id: manifest.profile_id.clone(),
        };
        // Validate and construct the exact key context before making any KMS
        // request. Invalid tenant/artifact/profile identifiers must never
        // reach a provider even when an authorizer implementation is buggy.
        let aad = context
            .aad()
            .map_err(|_| SecureArtifactError::InvalidManifest)?;
        let wrapped_bytes = BASE64_STANDARD
            .decode(&manifest.wrapped_dek_base64)
            .map_err(|_| SecureArtifactError::InvalidManifest)?;
        let wrapped = WrappedDataKey {
            key_id: manifest.wrapping_key_id.clone(),
            key_version: manifest.wrapping_key_version.clone(),
            ciphertext: wrapped_bytes,
        };
        wrapped
            .validate()
            .map_err(|_| SecureArtifactError::InvalidManifest)?;

        let key = match key_provider.unwrap_data_key(&wrapped, &context).await {
            Ok(key) => key,
            Err(ArtifactCryptoError::KeyProviderUnavailable) => {
                audit
                    .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                    .await?;
                return Err(SecureArtifactError::KeyProviderUnavailable);
            }
            Err(_) => {
                audit
                    .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                    .await?;
                return Err(SecureArtifactError::KeyProviderRejected);
            }
        };
        // The wrapped-key context and provider authentication have succeeded;
        // only now may the accepted-grant audit event be committed.
        audit
            .record(event(ArtifactReleaseAuditOutcome::GrantAccepted))
            .await?;

        let decrypted = decrypt_bytes(
            ciphertext,
            &key,
            &aad,
            max_plaintext_size.min(manifest.plaintext_size),
        );
        let (summary, plaintext) = match decrypted {
            Ok(result) => result,
            Err(_) => {
                audit
                    .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                    .await?;
                return Err(SecureArtifactError::DecryptionRejected);
            }
        };
        if manifest.verify_crypto_summary(&summary).is_err() {
            audit
                .record(event(ArtifactReleaseAuditOutcome::DecryptionRejected))
                .await?;
            drop(plaintext);
            return Err(SecureArtifactError::DecryptionRejected);
        }

        // The audit commit is a release gate: if evidence cannot be persisted,
        // `plaintext` drops here and wipes memory instead of escaping to Wasmtime.
        audit
            .record(event(ArtifactReleaseAuditOutcome::DecryptionSucceeded))
            .await?;
        Ok(plaintext)
    })
}

#[cfg(test)]
mod grant_validation_tests {
    use super::*;

    fn request() -> ArtifactKeyReleaseRequest {
        ArtifactKeyReleaseRequest {
            challenge_id: "challenge-1".into(),
            host_identity_sha256: "a".repeat(64),
            evidence_receipt_id: "receipt-1".into(),
            recipient_public_key_sha256: "b".repeat(64),
            envelope_sha256: "c".repeat(64),
            runtime_generation: 23,
            tenant_id: "tenant-1".into(),
            artifact_id: "artifact-1".into(),
            release_id: "release-1".into(),
        }
    }

    fn valid_grant(request: &ArtifactKeyReleaseRequest) -> ArtifactKeyReleaseGrant {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        ArtifactKeyReleaseGrant {
            grant_id: "grant-1".into(),
            signed_capability: SignedArtifactReleaseCapability::new(vec![0xA5; 64]).unwrap(),
            challenge_id: request.challenge_id.clone(),
            host_identity_sha256: request.host_identity_sha256.clone(),
            tenant_id: request.tenant_id.clone(),
            artifact_id: request.artifact_id.clone(),
            release_id: request.release_id.clone(),
            evidence_receipt_id: request.evidence_receipt_id.clone(),
            recipient_public_key_sha256: request.recipient_public_key_sha256.clone(),
            envelope_sha256: request.envelope_sha256.clone(),
            runtime_generation: request.runtime_generation,
            fencing_token: 7,
            issued_at_unix_seconds: now,
            expires_at_unix_seconds: now + 60,
            policy_epoch: 1,
            single_use: true,
        }
    }

    #[test]
    fn signed_capability_is_bounded_and_redacted() {
        assert!(SignedArtifactReleaseCapability::new(Vec::new()).is_err());
        assert!(SignedArtifactReleaseCapability::new(vec![
            0xA5;
            SignedArtifactReleaseCapability::MAX_BYTES
                + 1
        ])
        .is_err());
        let capability = SignedArtifactReleaseCapability::new(vec![0xA5; 64]).unwrap();
        let rendered = format!("{capability:?}");
        assert!(!rendered.contains("A5"));
        assert!(rendered.contains("REDACTED"));
    }

    #[test]
    fn grant_must_be_single_use_context_bound_and_short_lived() {
        let request = request();
        let valid = valid_grant(&request);
        assert!(valid.validate(&request).is_ok());

        let mut invalid = valid.clone();
        invalid.single_use = false;
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid.clone();
        invalid.expires_at_unix_seconds =
            invalid.issued_at_unix_seconds + MAX_GRANT_TTL_SECONDS + 1;
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid.clone();
        invalid.evidence_receipt_id.push_str("-other");
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid.clone();
        invalid.recipient_public_key_sha256 = "d".repeat(64);
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid.clone();
        invalid.envelope_sha256 = "e".repeat(64);
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid.clone();
        invalid.runtime_generation += 1;
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid.clone();
        invalid.fencing_token = 0;
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );

        let mut invalid = valid;
        invalid.policy_epoch = 0;
        assert_eq!(
            invalid.validate(&request),
            Err(SecureArtifactError::InvalidGrant)
        );
    }

    #[test]
    fn hpke_envelope_digest_binds_recipient_key_encapsulation_ciphertext_and_aad() {
        let mut envelope = ArtifactHpkeEnvelope {
            recipient_key_id: "host-key-7".into(),
            recipient_public_key_sha256: "b".repeat(64),
            encapsulated_key: vec![1; 32],
            ciphertext: vec![2; 48],
            aad_sha256: "c".repeat(64),
            envelope_sha256: String::new(),
        };
        envelope.envelope_sha256 = envelope.calculate_digest();
        assert!(envelope.validate().is_ok());

        envelope.ciphertext[0] ^= 1;
        assert_eq!(
            envelope.validate(),
            Err(SecureArtifactError::InvalidEnvelope)
        );

        let mut invalid_encapsulation = ArtifactHpkeEnvelope {
            recipient_key_id: "host-key-7".into(),
            recipient_public_key_sha256: "b".repeat(64),
            encapsulated_key: vec![1; 31],
            ciphertext: vec![2; 48],
            aad_sha256: "c".repeat(64),
            envelope_sha256: String::new(),
        };
        invalid_encapsulation.envelope_sha256 = invalid_encapsulation.calculate_digest();
        assert_eq!(
            invalid_encapsulation.validate(),
            Err(SecureArtifactError::InvalidEnvelope)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `GeneratedArtifactKey` and `WrappedDataKey` are exercised only by the
    // test-only key provider below, so they are imported here rather than in
    // the module's production import list.
    use eghil_integrity::artifact::{GeneratedArtifactKey, WrappedDataKey};

    use sha2::Digest;

    struct TestKeyProvider;

    impl ArtifactKeyProvider for TestKeyProvider {
        fn generate_and_wrap<'a>(
            &'a self,
            wrapping_key_id: &'a str,
            _context: &'a ArtifactKeyContext,
        ) -> BoxFuture<'a, Result<GeneratedArtifactKey, ArtifactCryptoError>> {
            Box::pin(async move {
                Ok(GeneratedArtifactKey {
                    plaintext: ArtifactKey::from_bytes(&[0x42; 32])?,
                    wrapped: WrappedDataKey {
                        key_id: wrapping_key_id.to_string(),
                        key_version: "test-version-1".into(),
                        ciphertext: vec![0x24; 32],
                    },
                })
            })
        }

        fn unwrap_data_key<'a>(
            &'a self,
            _wrapped: &'a WrappedDataKey,
            _context: &'a ArtifactKeyContext,
        ) -> BoxFuture<'a, Result<ArtifactKey, ArtifactCryptoError>> {
            Box::pin(async { ArtifactKey::from_bytes(&[0x42; 32]) })
        }
    }

    struct TestAuthorizer;

    impl ArtifactKeyReleaseAuthorizer for TestAuthorizer {
        fn authorize<'a>(
            &'a self,
            request: &'a ArtifactKeyReleaseRequest,
            _manifest: &'a ArtifactEncryptionManifestV1,
        ) -> BoxFuture<'a, Result<ArtifactKeyReleaseGrant, SecureArtifactError>> {
            Box::pin(async move {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| SecureArtifactError::ClockUnavailable)?
                    .as_secs();
                Ok(ArtifactKeyReleaseGrant {
                    grant_id: "grant-1".into(),
                    signed_capability: SignedArtifactReleaseCapability::new(vec![0xA5; 64])?,
                    challenge_id: request.challenge_id.clone(),
                    host_identity_sha256: request.host_identity_sha256.clone(),
                    tenant_id: request.tenant_id.clone(),
                    artifact_id: request.artifact_id.clone(),
                    release_id: request.release_id.clone(),
                    evidence_receipt_id: request.evidence_receipt_id.clone(),
                    recipient_public_key_sha256: request.recipient_public_key_sha256.clone(),
                    envelope_sha256: request.envelope_sha256.clone(),
                    runtime_generation: request.runtime_generation,
                    fencing_token: 7,
                    issued_at_unix_seconds: now,
                    expires_at_unix_seconds: now + 30,
                    policy_epoch: 1,
                    single_use: true,
                })
            })
        }
    }

    struct TestAudit;

    impl ArtifactReleaseAudit for TestAudit {
        fn record<'a>(
            &'a self,
            _event: ArtifactReleaseAuditEvent,
        ) -> BoxFuture<'a, Result<(), SecureArtifactError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn provider_generated_encryption_round_trips_through_attested_release_contract() {
        let context = ArtifactKeyContext {
            tenant_id: "tenant-a".into(),
            artifact_id: "orders-wasm".into(),
            release_id: "release-42".into(),
            profile_id: "eghil.aes-256-gcm.chunked.v1".into(),
        };
        let plaintext = vec![b'K'; 32 * 1024 + 19];
        let mut ciphertext = Vec::new();
        let (manifest, summary) = encrypt_artifact(
            &TestKeyProvider,
            "kms/eghil-artifacts",
            &context,
            std::io::Cursor::new(plaintext.clone()),
            &mut ciphertext,
            plaintext.len() as u64,
            16 * 1024,
        )
        .await
        .expect("artifact encrypts");
        assert_eq!(manifest.ciphertext_size, ciphertext.len() as u64);
        manifest
            .verify_crypto_summary(&summary)
            .expect("summary binds manifest");

        let request = ArtifactKeyReleaseRequest {
            challenge_id: "challenge-1".into(),
            host_identity_sha256: "a".repeat(64),
            evidence_receipt_id: "evidence-1".into(),
            recipient_public_key_sha256: "b".repeat(64),
            envelope_sha256: "c".repeat(64),
            runtime_generation: 23,
            tenant_id: context.tenant_id.clone(),
            artifact_id: context.artifact_id.clone(),
            release_id: context.release_id.clone(),
        };
        let decrypted = decrypt_verified_artifact(
            &TestAuthorizer,
            &TestKeyProvider,
            &TestAudit,
            &request,
            &manifest,
            &ciphertext,
            1024 * 1024,
        )
        .await
        .expect("artifact decrypts after authorization");
        assert_eq!(decrypted.as_slice(), plaintext.as_slice());
    }
}
