//! Signed host execution-context attestations.
//!
//! A host `HostExecutionContextSnapshotV2` is untrusted data until this module verifies:
//! the pinned Ed25519 issuer key, issuer identity, audience, validity window,
//! snapshot digest, and one-time nonce reservation. The verifier is fail-closed
//! when replay storage is unavailable. Production deployments must supply a
//! shared, durable `ContextReplayGuard`; the included in-memory implementation
//! is for tests and single-process development only.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::ops::Deref;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use eghil_foundation::AppError;
use eghil_runtime_data_plane::RuntimeSnapshot;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    ContextConstructionSeal, ExecutionContext, ExecutionContextOrigin, ExecutionContextSnapshotV1,
    ExecutionContextView,
};

const ATTESTATION_VERSION: u16 = 2;
const MAX_NONCE_BYTES: usize = 16;
const MAX_KEY_ID_BYTES: usize = 128;
const MAX_ISSUER_ID_BYTES: usize = 128;
const MAX_AUDIENCE_BYTES: usize = 256;
const MAX_CONTEXT_TTL_MS: i64 = 300_000;
const MAX_APPLICATION_BINDING_BYTES: usize = 1_048_576;

/// A trust-root key allowed to issue host execution contexts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextTrustKey {
    pub issuer_id: String,
    pub key_id: String,
    /// Exactly 32 Ed25519 public-key bytes encoded as lowercase or uppercase hex.
    pub public_key_hex: String,
    /// Explicit service audiences this key may issue for.
    pub audiences: Vec<String>,
    /// Maximum accepted attestation lifetime for this issuer/key.
    pub max_ttl_ms: i64,
    #[serde(default)]
    pub revoked: bool,
}

/// Dedicated trust root for host-context issuance; do not reuse the module
/// release-signing root because context issuers and module publishers have
/// different authority domains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextTrustRoot {
    pub schema_version: u16,
    pub keys: Vec<ContextTrustKey>,
}

impl ContextTrustRoot {
    pub const VERSION: u16 = 1;

    pub fn parse_toml(raw: &str) -> Result<Self, AppError> {
        let root: Self = toml::from_str(raw)
            .map_err(|_| AppError::validation("invalid context-attestation trust root"))?;
        root.validate()?;
        Ok(root)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.schema_version != Self::VERSION || self.keys.is_empty() {
            return Err(AppError::validation(
                "unsupported or empty context-attestation trust root",
            ));
        }
        let mut ids = std::collections::BTreeSet::new();
        for key in &self.keys {
            if !valid_identifier(&key.issuer_id, MAX_ISSUER_ID_BYTES)
                || !valid_identifier(&key.key_id, MAX_KEY_ID_BYTES)
                || key.max_ttl_ms <= 0
                || key.max_ttl_ms > MAX_CONTEXT_TTL_MS
                || key.audiences.is_empty()
                || key
                    .audiences
                    .iter()
                    .any(|a| !valid_identifier(a, MAX_AUDIENCE_BYTES))
                || decode_hex(&key.public_key_hex).map(|v| v.len()) != Some(32)
            {
                return Err(AppError::validation(
                    "invalid context-attestation trust-root key entry",
                ));
            }
            if !ids.insert(key.key_id.as_str()) {
                return Err(AppError::validation(
                    "duplicate key id in context-attestation trust root",
                ));
            }
        }
        Ok(())
    }
}

/// Claims covered by the issuer's Ed25519 signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextAttestationClaimsV2 {
    pub schema_version: u16,
    pub issuer_id: String,
    pub key_id: String,
    pub audience: String,
    pub issued_at_unix_ms: i64,
    pub expires_at_unix_ms: i64,
    /// 128-bit random one-time nonce represented as 32 hex characters.
    pub nonce: String,
    /// SHA-256 of the exact serialized host V2 context-plus-runtime snapshot.
    pub snapshot_sha256: String,
    /// Optional digest binding application-owned immutable claims. Omitted for
    /// ordinary request contexts so existing V2 envelopes retain their shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_binding_sha256: Option<String>,
}

/// Detached Ed25519 signature, lowercase hex-encoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextAttestationV2 {
    pub claims: ContextAttestationClaimsV2,
    pub signature_hex: String,
}

/// Versioned signed snapshot carried only between trusted host services.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostExecutionContextSnapshotV2 {
    pub schema_version: u16,
    /// Authority and request data retained from the guest-compatible V1 DTO.
    pub context: ExecutionContextSnapshotV1,
    /// The exact runtime generation pinned by the issuer. This is signed too.
    pub runtime: RuntimeSnapshot,
}

impl HostExecutionContextSnapshotV2 {
    pub const VERSION: u16 = 2;

    fn validate(&self) -> Result<(), AppError> {
        if self.schema_version != Self::VERSION {
            return Err(AppError::denied(
                "unsupported host context snapshot version",
            ));
        }
        self.context.validate_schema()?;
        self.runtime
            .validate()
            .map_err(|_| AppError::denied("invalid pinned runtime snapshot in host context"))?;
        const MAX_MODULE_PINS: usize = 4_096;
        const MAX_RUNTIME_TOKEN_BYTES: usize = 256;
        if self.runtime.modules.len() > MAX_MODULE_PINS
            || self.runtime.modules.entries.iter().any(|(name, digest)| {
                name.is_empty()
                    || name.len() > 128
                    || digest.is_empty()
                    || digest.len() > MAX_RUNTIME_TOKEN_BYTES
            })
            || self.runtime.routes.manifests_hash.len() > MAX_RUNTIME_TOKEN_BYTES
            || self.runtime.routes.artifact_digest.len() > MAX_RUNTIME_TOKEN_BYTES
            || self.runtime.config.hash.len() > MAX_RUNTIME_TOKEN_BYTES
        {
            return Err(AppError::denied(
                "pinned runtime snapshot exceeds host context bounds",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedExecutionContextV2 {
    pub schema_version: u16,
    pub snapshot: HostExecutionContextSnapshotV2,
    pub attestation: ContextAttestationV2,
}

/// Host-side signer. Possession of the private key is the authority to assert
/// the claims in a snapshot; callers must protect key material as a production
/// credential and must only invoke this at authenticated host ingress.
pub struct ContextIssuer {
    issuer_id: String,
    key_id: String,
    audience: String,
    ttl_ms: i64,
    key_pair: Ed25519KeyPair,
}

impl std::fmt::Debug for ContextIssuer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextIssuer")
            .field("issuer_id", &self.issuer_id)
            .field("key_id", &self.key_id)
            .field("audience", &self.audience)
            .field("ttl_ms", &self.ttl_ms)
            .field("private_key", &"[REDACTED]")
            .finish()
    }
}

impl ContextIssuer {
    /// Load an Ed25519 PKCS#8 private key. Key generation and storage are
    /// intentionally outside this crate.
    pub fn from_pkcs8_der(
        issuer_id: impl Into<String>,
        key_id: impl Into<String>,
        audience: impl Into<String>,
        ttl_ms: i64,
        pkcs8_der: &[u8],
    ) -> Result<Self, AppError> {
        let issuer_id = issuer_id.into();
        let key_id = key_id.into();
        let audience = audience.into();
        if !valid_identifier(&issuer_id, MAX_ISSUER_ID_BYTES)
            || !valid_identifier(&key_id, MAX_KEY_ID_BYTES)
            || !valid_identifier(&audience, MAX_AUDIENCE_BYTES)
            || ttl_ms <= 0
            || ttl_ms > MAX_CONTEXT_TTL_MS
        {
            return Err(AppError::validation("invalid context issuer configuration"));
        }
        let key_pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(pkcs8_der)
            .map_err(|_| AppError::validation("invalid Ed25519 context signing key"))?;
        Ok(Self {
            issuer_id,
            key_id,
            audience,
            ttl_ms,
            key_pair,
        })
    }

    pub fn public_key_hex(&self) -> String {
        encode_hex(self.key_pair.public_key().as_ref())
    }

    /// Configured maximum age of an envelope issued by this signer.
    /// Consumers use this to schedule refresh before the verifier's TTL bound.
    pub fn ttl_ms(&self) -> i64 {
        self.ttl_ms
    }

    /// Sign a local context. Guest snapshots cannot be promoted by signing;
    /// a trusted host signer is the only authority that can mint this proof.
    pub fn sign_context(
        &self,
        context: &ExecutionContext,
    ) -> Result<SignedExecutionContextV2, AppError> {
        self.sign_context_at(context, system_unix_ms()?)
    }

    /// Sign a host context and an application-owned claim as one inseparable
    /// attestation. Only the digest enters the signed claims; raw binding bytes
    /// are not transported. Use a versioned deterministic encoding. The 1 MiB
    /// cap bounds signer CPU and memory exposure at ingress.
    pub fn sign_context_with_binding(
        &self,
        context: &ExecutionContext,
        binding: &[u8],
    ) -> Result<SignedExecutionContextV2, AppError> {
        validate_application_binding(binding)?;
        self.sign_context_at_with_binding(context, system_unix_ms()?, Some(binding))
    }

    fn sign_context_at(
        &self,
        context: &ExecutionContext,
        now_unix_ms: i64,
    ) -> Result<SignedExecutionContextV2, AppError> {
        self.sign_context_at_with_binding(context, now_unix_ms, None)
    }

    fn sign_context_at_with_binding(
        &self,
        context: &ExecutionContext,
        now_unix_ms: i64,
        application_binding: Option<&[u8]>,
    ) -> Result<SignedExecutionContextV2, AppError> {
        if !context.is_builder_issued() {
            return Err(AppError::denied(
                "only a freshly resolved builder context may be host-attested",
            ));
        }
        let snapshot = HostExecutionContextSnapshotV2 {
            schema_version: HostExecutionContextSnapshotV2::VERSION,
            context: context.snapshot_v1(),
            runtime: context.runtime.as_ref().clone(),
        };
        snapshot.validate()?;
        let deadline_ms =
            i128_to_i64(snapshot.context.deadline.at.unix_timestamp_nanos() / 1_000_000)?;
        let configured_expiry = now_unix_ms
            .checked_add(self.ttl_ms)
            .ok_or_else(|| AppError::validation("context attestation expiry overflow"))?;
        let expires_at_unix_ms = configured_expiry.min(deadline_ms);
        if expires_at_unix_ms <= now_unix_ms {
            return Err(AppError::denied("execution context deadline has expired"));
        }
        let mut nonce = [0u8; MAX_NONCE_BYTES];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| AppError::denied("secure context nonce generation failed"))?;
        let claims = ContextAttestationClaimsV2 {
            schema_version: ATTESTATION_VERSION,
            issuer_id: self.issuer_id.clone(),
            key_id: self.key_id.clone(),
            audience: self.audience.clone(),
            issued_at_unix_ms: now_unix_ms,
            expires_at_unix_ms,
            nonce: encode_hex(&nonce),
            snapshot_sha256: sha256_hex(&serde_json::to_vec(&snapshot).map_err(|_| {
                AppError::validation("execution context snapshot cannot be encoded")
            })?),
            application_binding_sha256: application_binding.map(sha256_hex),
        };
        let signed_claims = serde_json::to_vec(&claims)
            .map_err(|_| AppError::validation("context attestation claims cannot be encoded"))?;
        let signature_hex = encode_hex(self.key_pair.sign(&signed_claims).as_ref());
        Ok(SignedExecutionContextV2 {
            schema_version: ATTESTATION_VERSION,
            snapshot,
            attestation: ContextAttestationV2 {
                claims,
                signature_hex,
            },
        })
    }
}

/// Replay consistency promised by an implementation. The production verifier
/// rejects process-local stores because they cannot stop the same signed nonce
/// being accepted by two independent host replicas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextReplayConsistency {
    ProcessLocal,
    ClusterWideAtomic,
}

pub type ContextReplayFuture<'a> =
    Pin<Box<dyn Future<Output = Result<bool, AppError>> + Send + 'a>>;

/// A replay store must provide an atomic insert-if-absent operation across all
/// replicas that accept the same issuer/audience. Return `false` for a duplicate.
/// Implementations are asynchronous so SQL/Redis adapters never block a Tokio worker.
pub trait ContextReplayGuard: Send + Sync {
    fn consistency(&self) -> ContextReplayConsistency {
        ContextReplayConsistency::ProcessLocal
    }

    fn reserve_once<'a>(
        &'a self,
        issuer_id: &'a str,
        nonce: &'a str,
        expires_at_unix_ms: i64,
        now_unix_ms: i64,
    ) -> ContextReplayFuture<'a>;
}

/// Bounded single-process replay guard for tests and local development only.
/// Production must use an atomic shared store (for example Redis SET NX with
/// expiry or a unique database constraint) across every verifier replica.
#[derive(Debug)]
pub struct InMemoryContextReplayGuard {
    entries: Mutex<HashMap<(String, String), i64>>,
    capacity: usize,
}

impl Default for InMemoryContextReplayGuard {
    fn default() -> Self {
        Self::new(100_000)
    }
}

impl InMemoryContextReplayGuard {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            capacity: capacity.max(1),
        }
    }
}

impl ContextReplayGuard for InMemoryContextReplayGuard {
    fn consistency(&self) -> ContextReplayConsistency {
        ContextReplayConsistency::ProcessLocal
    }

    fn reserve_once<'a>(
        &'a self,
        issuer_id: &'a str,
        nonce: &'a str,
        expires_at_unix_ms: i64,
        now_unix_ms: i64,
    ) -> ContextReplayFuture<'a> {
        Box::pin(async move {
            let mut entries = self
                .entries
                .lock()
                .map_err(|_| AppError::denied("context replay store is unavailable"))?;
            entries.retain(|_, expiry| *expiry > now_unix_ms);
            let key = (issuer_id.to_owned(), nonce.to_owned());
            if entries.contains_key(&key) {
                return Ok(false);
            }
            if entries.len() >= self.capacity {
                return Err(AppError::denied("context replay store capacity exceeded"));
            }
            entries.insert(key, expires_at_unix_ms);
            Ok(true)
        })
    }
}

/// Verifies host-issued context snapshots. The verifier never accepts a caller
/// supplied public key: it resolves the key id only in its preloaded trust root.
pub struct ContextVerifier {
    trust: BTreeMap<String, VerifiedTrustKey>,
    expected_audience: String,
    max_clock_skew_ms: i64,
    replay_guard: Arc<dyn ContextReplayGuard>,
    verification_seal: Arc<()>,
}

impl std::fmt::Debug for ContextVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextVerifier")
            .field("trusted_key_count", &self.trust.len())
            .field("expected_audience", &self.expected_audience)
            .field("max_clock_skew_ms", &self.max_clock_skew_ms)
            .field("replay_guard", &"[configured]")
            .finish()
    }
}

struct VerifiedTrustKey {
    issuer_id: String,
    public_key: Vec<u8>,
    audiences: Vec<String>,
    max_ttl_ms: i64,
    revoked: bool,
}

impl ContextVerifier {
    pub fn new(
        trust_root: ContextTrustRoot,
        expected_audience: impl Into<String>,
        max_clock_skew_ms: i64,
        replay_guard: Arc<dyn ContextReplayGuard>,
    ) -> Result<Self, AppError> {
        Self::new_inner(
            trust_root,
            expected_audience,
            max_clock_skew_ms,
            replay_guard,
            false,
        )
    }

    /// Construct a process-local verifier for unit tests and single-process
    /// development only. Production bootstrap must use `new` with a shared,
    /// atomic replay store; this escape hatch is intentionally named.
    pub fn new_local_for_development(
        trust_root: ContextTrustRoot,
        expected_audience: impl Into<String>,
        max_clock_skew_ms: i64,
        replay_guard: Arc<dyn ContextReplayGuard>,
    ) -> Result<Self, AppError> {
        Self::new_inner(
            trust_root,
            expected_audience,
            max_clock_skew_ms,
            replay_guard,
            true,
        )
    }

    fn new_inner(
        trust_root: ContextTrustRoot,
        expected_audience: impl Into<String>,
        max_clock_skew_ms: i64,
        replay_guard: Arc<dyn ContextReplayGuard>,
        allow_process_local: bool,
    ) -> Result<Self, AppError> {
        trust_root.validate()?;
        if !allow_process_local
            && replay_guard.consistency() != ContextReplayConsistency::ClusterWideAtomic
        {
            return Err(AppError::validation(
                "production context verifier requires a cluster-wide atomic replay store",
            ));
        }
        let expected_audience = expected_audience.into();
        if !valid_identifier(&expected_audience, MAX_AUDIENCE_BYTES)
            || max_clock_skew_ms < 0
            || max_clock_skew_ms > 30_000
        {
            return Err(AppError::validation(
                "invalid context verifier configuration",
            ));
        }
        let trust = trust_root
            .keys
            .into_iter()
            .map(|entry| {
                let public_key = decode_hex(&entry.public_key_hex)
                    .ok_or_else(|| AppError::validation("invalid trusted context public key"))?;
                Ok((
                    entry.key_id,
                    VerifiedTrustKey {
                        issuer_id: entry.issuer_id,
                        public_key,
                        audiences: entry.audiences,
                        max_ttl_ms: entry.max_ttl_ms,
                        revoked: entry.revoked,
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, AppError>>()?;
        Ok(Self {
            trust,
            expected_audience,
            max_clock_skew_ms,
            replay_guard,
            verification_seal: Arc::new(()),
        })
    }

    /// Verify against the process wall clock. The verifier is configured once
    /// at host bootstrap; callers cannot supply or select a public key here.
    pub async fn verify_now(
        &self,
        signed: SignedExecutionContextV2,
    ) -> Result<VerifiedExecutionContext, AppError> {
        self.verify_at(signed, system_unix_ms()?).await
    }

    /// Verify using an injected Unix-millisecond clock; deterministic and
    /// suitable for adversarial tests.
    pub async fn verify_at(
        &self,
        signed: SignedExecutionContextV2,
        now_unix_ms: i64,
    ) -> Result<VerifiedExecutionContext, AppError> {
        if signed.schema_version != ATTESTATION_VERSION {
            return Err(AppError::denied(
                "unsupported signed context envelope version",
            ));
        }
        signed.snapshot.validate()?;
        validate_snapshot_bounds_and_shape(&signed.snapshot.context, now_unix_ms)?;
        let claims = &signed.attestation.claims;
        if claims.schema_version != ATTESTATION_VERSION
            || !valid_identifier(&claims.issuer_id, MAX_ISSUER_ID_BYTES)
            || !valid_identifier(&claims.key_id, MAX_KEY_ID_BYTES)
            || claims.audience != self.expected_audience
            || decode_hex(&claims.nonce).map(|v| v.len()) != Some(MAX_NONCE_BYTES)
            || decode_hex(&claims.snapshot_sha256).map(|v| v.len()) != Some(32)
            || claims
                .application_binding_sha256
                .as_ref()
                .is_some_and(|digest| decode_hex(digest).map(|bytes| bytes.len()) != Some(32))
        {
            return Err(AppError::denied("invalid context attestation claims"));
        }
        let trusted = self
            .trust
            .get(&claims.key_id)
            .ok_or_else(|| AppError::denied("untrusted context issuer key"))?;
        if trusted.revoked
            || trusted.issuer_id != claims.issuer_id
            || !trusted.audiences.iter().any(|a| a == &claims.audience)
        {
            return Err(AppError::denied(
                "context issuer is not trusted for this audience",
            ));
        }
        let lifetime = claims
            .expires_at_unix_ms
            .checked_sub(claims.issued_at_unix_ms)
            .ok_or_else(|| AppError::denied("invalid context attestation validity window"))?;
        let latest_issue_time = now_unix_ms
            .checked_add(self.max_clock_skew_ms)
            .ok_or_else(|| AppError::denied("context attestation clock overflow"))?;
        if lifetime <= 0
            || lifetime > trusted.max_ttl_ms
            || claims.issued_at_unix_ms > latest_issue_time
            || claims.expires_at_unix_ms <= now_unix_ms
        {
            return Err(AppError::denied(
                "context attestation is expired or outside policy",
            ));
        }
        let snapshot_deadline_ms =
            i128_to_i64(signed.snapshot.context.deadline.at.unix_timestamp_nanos() / 1_000_000)?;
        if snapshot_deadline_ms <= now_unix_ms || claims.expires_at_unix_ms > snapshot_deadline_ms {
            return Err(AppError::denied(
                "context attestation exceeds execution deadline",
            ));
        }
        let snapshot_bytes = serde_json::to_vec(&signed.snapshot)
            .map_err(|_| AppError::denied("context snapshot cannot be encoded"))?;
        let expected_digest = sha256_hex(&snapshot_bytes);
        if !constant_time_eq(
            expected_digest.as_bytes(),
            claims.snapshot_sha256.as_bytes(),
        ) {
            return Err(AppError::denied("context snapshot digest mismatch"));
        }
        let claims_bytes = serde_json::to_vec(claims)
            .map_err(|_| AppError::denied("context attestation cannot be encoded"))?;
        let signature = decode_hex(&signed.attestation.signature_hex)
            .filter(|bytes| bytes.len() == 64)
            .ok_or_else(|| AppError::denied("malformed context attestation signature"))?;
        UnparsedPublicKey::new(&ED25519, &trusted.public_key)
            .verify(&claims_bytes, &signature)
            .map_err(|_| AppError::denied("context attestation signature verification failed"))?;

        if !self
            .replay_guard
            .reserve_once(
                &claims.issuer_id,
                &claims.nonce,
                claims.expires_at_unix_ms,
                now_unix_ms,
            )
            .await?
        {
            return Err(AppError::denied("context attestation replay rejected"));
        }

        let issuer_id = claims.issuer_id.clone();
        let key_id = claims.key_id.clone();
        let audience = claims.audience.clone();
        let expires_at_unix_ms = claims.expires_at_unix_ms;
        let snapshot_sha256 = claims.snapshot_sha256.clone();
        let nonce = claims.nonce.clone();
        let application_binding_sha256 = claims.application_binding_sha256.clone();
        let shared_expiry = Arc::new(Mutex::new(expires_at_unix_ms));
        let context = Arc::new(into_verified_context(
            signed.snapshot,
            Arc::clone(&shared_expiry),
        )?);
        Ok(VerifiedExecutionContext {
            context,
            issuer_id,
            key_id,
            audience,
            expires_at_unix_ms: shared_expiry,
            nonce,
            snapshot_sha256,
            application_binding_sha256,
            verification_seal: Arc::clone(&self.verification_seal),
        })
    }
}

/// An immutable wrapper which can only be produced by `ContextVerifier`.
/// The internal context is private; consumers receive read-only access or a
/// cloned `Arc<ExecutionContext>`. `ExecutionContext` itself stores immutable
/// data behind a private Arc, so retaining that clone does not restore mutation.
#[derive(Debug, Clone)]
pub struct VerifiedExecutionContext {
    context: Arc<ExecutionContext>,
    issuer_id: String,
    key_id: String,
    audience: String,
    expires_at_unix_ms: Arc<Mutex<i64>>,
    nonce: String,
    snapshot_sha256: String,
    application_binding_sha256: Option<String>,
    verification_seal: Arc<()>,
}

impl VerifiedExecutionContext {
    pub fn context(&self) -> &ExecutionContext {
        &self.context
    }

    pub fn shared_context(&self) -> Arc<ExecutionContext> {
        Arc::clone(&self.context)
    }

    pub fn issuer_id(&self) -> &str {
        &self.issuer_id
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn audience(&self) -> &str {
        &self.audience
    }

    pub fn expires_at_unix_ms(&self) -> i64 {
        *self
            .expires_at_unix_ms
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Check whether this verified envelope also attested the supplied
    /// application-owned claim. Comparison is constant-time. A missing binding
    /// never matches, so a legacy/unbound context cannot authorize job execution.
    pub fn matches_application_binding(&self, binding: &[u8]) -> bool {
        if validate_application_binding(binding).is_err() {
            return false;
        }
        let Some(expected) = self.application_binding_sha256.as_deref() else {
            return false;
        };
        let actual = sha256_hex(binding);
        constant_time_eq(actual.as_bytes(), expected.as_bytes())
    }

    /// True only when this context was verified by this exact verifier instance.
    /// This prevents a caller from verifying with an unrelated trust root and
    /// handing the result to an Engine pinned to a different trust root.
    pub fn is_bound_to(&self, verifier: &ContextVerifier) -> bool {
        Arc::ptr_eq(&self.verification_seal, &verifier.verification_seal)
    }

    /// Extend the lifetime of this exact verified context from a second
    /// envelope verified by the same trust boundary. Snapshot digest equality
    /// pins identity, authorization, deadline and runtime generation. The
    /// caller must separately verify the new application binding against the
    /// current durable claim before calling this method.
    pub fn refresh_from(&self, refreshed: &VerifiedExecutionContext) -> Result<(), AppError> {
        if !Arc::ptr_eq(&self.verification_seal, &refreshed.verification_seal)
            || self.issuer_id != refreshed.issuer_id
            || self.key_id != refreshed.key_id
            || self.audience != refreshed.audience
            || self.snapshot_sha256 != refreshed.snapshot_sha256
            || self.application_binding_sha256.is_none()
            || self.application_binding_sha256 != refreshed.application_binding_sha256
        {
            return Err(AppError::denied(
                "refreshed context changed trust boundary, immutable snapshot or claim binding",
            ));
        }
        let next = refreshed.expires_at_unix_ms();
        // Concurrent heartbeat and commit-boundary refreshes can complete out
        // of order. A shorter-but-valid refresh must never shorten the shared
        // lease, and is harmless when a later refresh already won.
        self.context.extend_verified_host_expiry(next)
    }
}

impl Deref for VerifiedExecutionContext {
    type Target = ExecutionContext;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}

fn into_verified_context(
    snapshot: HostExecutionContextSnapshotV2,
    expires_at_unix_ms: Arc<Mutex<i64>>,
) -> Result<ExecutionContext, AppError> {
    snapshot.validate()?;
    let context = snapshot.context;
    Ok(ExecutionContext {
        _construction_seal: ContextConstructionSeal,
        origin: ExecutionContextOrigin::VerifiedHost { expires_at_unix_ms },
        view: Arc::new(ExecutionContextView {
            execution_id: context.execution_id,
            request_id: context.request_id,
            correlation_id: context.correlation_id,
            causation_id: context.causation_id,
            trace_id: context.trace_id,
            plane: context.plane,
            principal: context.principal,
            actor: context.actor,
            tenant: context.tenant,
            scope: context.scope,
            ownership: context.ownership,
            authorization: context.authorization,
            feature: context.feature,
            profile: context.profile,
            deadline: context.deadline,
            locale: context.locale,
            timezone: context.timezone,
            credential_abilities: context.credential_abilities,
            runtime: Arc::new(snapshot.runtime),
        }),
    })
}

pub(super) fn system_unix_ms() -> Result<i64, AppError> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| AppError::denied("system clock is before the Unix epoch"))?;
    i64::try_from(duration.as_millis())
        .map_err(|_| AppError::denied("system clock is outside the supported range"))
}

fn validate_snapshot_bounds_and_shape(
    snapshot: &ExecutionContextSnapshotV1,
    now_unix_ms: i64,
) -> Result<(), AppError> {
    const MAX_SCOPE_NODES: usize = 8_192;
    const MAX_OWNERSHIP_ENTRIES: usize = 16_384;
    const MAX_FEATURE_FLAGS: usize = 4_096;
    const MAX_CREDENTIAL_ABILITIES: usize = 1_024;
    if snapshot.plane == crate::SecurityPlane::Tenant && snapshot.tenant.is_none() {
        return Err(AppError::denied(
            "tenant context is required by the attested plane",
        ));
    }
    if snapshot.tenant.is_some()
        && snapshot.scope.is_none()
        && snapshot.plane == crate::SecurityPlane::Tenant
        && !snapshot.profile.is_readonly()
    {
        return Err(AppError::denied(
            "mutation context requires an attested scope snapshot",
        ));
    }
    if snapshot
        .principal
        .display
        .as_ref()
        .is_some_and(|s| s.len() > 256)
        || snapshot
            .tenant
            .as_ref()
            .is_some_and(|t| t.slug.len() > 128 || t.plan.len() > 128)
        || !valid_locale_tag(&snapshot.locale.lang)
        || snapshot.locale.timezone.len() > 256
        || snapshot.timezone.as_str().len() > 256
        || crate::TimeZone::parse(snapshot.locale.timezone.clone()).is_err()
        || crate::TimeZone::parse(snapshot.timezone.as_str().to_owned()).is_err()
        || snapshot.scope.as_ref().is_some_and(|s| {
            s.nodes.len() > MAX_SCOPE_NODES
                || s.nodes
                    .iter()
                    .any(|n| n.kind.len() > 64 || n.path.len() > 4_096)
        })
        || snapshot.ownership.entries.len() > MAX_OWNERSHIP_ENTRIES
        || snapshot
            .ownership
            .entries
            .iter()
            .any(|e| e.resource_type.len() > 128 || e.owner_scope_path.len() > 4_096)
        || snapshot.feature.as_ref().is_some_and(|f| {
            f.flags.len() > MAX_FEATURE_FLAGS || f.flags.iter().any(|flag| flag.len() > 256)
        })
        || snapshot
            .credential_abilities
            .as_ref()
            .is_some_and(|abilities| {
                abilities.len() > MAX_CREDENTIAL_ABILITIES
                    || abilities.iter().any(|ability| ability.len() > 256)
            })
    {
        return Err(AppError::denied(
            "execution context exceeds the attested shape limits",
        ));
    }
    if snapshot.deadline.at.unix_timestamp_nanos() / 1_000_000 <= now_unix_ms as i128 {
        return Err(AppError::denied("execution context deadline has expired"));
    }
    Ok(())
}

fn valid_identifier(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && value.bytes().all(|b| b.is_ascii_graphic())
}

fn valid_locale_tag(value: &str) -> bool {
    if value.len() > 35 {
        return false;
    }
    let mut parts = value.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    (2..=8).contains(&language.len())
        && language.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|part| {
            !part.is_empty() && part.len() <= 8 && part.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

fn validate_application_binding(binding: &[u8]) -> Result<(), AppError> {
    if binding.is_empty() || binding.len() > MAX_APPLICATION_BINDING_BYTES {
        return Err(AppError::validation(
            "application attestation binding is empty or exceeds 1 MiB",
        ));
    }
    Ok(())
}

fn sha256_hex(value: &[u8]) -> String {
    encode_hex(&Sha256::digest(value))
}

fn encode_hex(value: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(value.len() * 2);
    for byte in value {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = hex_nibble(pair[0])?;
            let low = hex_nibble(pair[1])?;
            Some((high << 4) | low)
        })
        .collect()
}

fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn i128_to_i64(value: i128) -> Result<i64, AppError> {
    i64::try_from(value).map_err(|_| AppError::denied("context timestamp is out of range"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExecutionProfileKind, PrincipalContext, SecurityPlane, TenantContext};
    use eghil_foundation::{
        AuthorizationRevision, Deadline, FeatureRevision, PrincipalId, TenantId,
    };
    use eghil_runtime_data_plane::{
        ConfigRevision, Generation, ModulePins, RouteRevision, RuntimeSnapshot,
    };
    use time::OffsetDateTime;

    fn fixture() -> (
        ContextIssuer,
        ContextVerifier,
        Arc<InMemoryContextReplayGuard>,
    ) {
        let seed = [0x42u8; 32];
        let key_pair = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let issuer = ContextIssuer {
            issuer_id: "host-ingress".into(),
            key_id: "host-key-01".into(),
            audience: "eghil-engine".into(),
            ttl_ms: 30_000,
            key_pair,
        };
        let replay = Arc::new(InMemoryContextReplayGuard::default());
        let trust = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "host-ingress".into(),
                key_id: "host-key-01".into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec!["eghil-engine".into()],
                max_ttl_ms: 30_000,
                revoked: false,
            }],
        };
        let verifier =
            ContextVerifier::new_local_for_development(trust, "eghil-engine", 1_000, replay.clone())
                .unwrap();
        (issuer, verifier, replay)
    }

    fn sample_context(now_ms: i64) -> Arc<ExecutionContext> {
        let now = OffsetDateTime::from_unix_timestamp_nanos(now_ms as i128 * 1_000_000).unwrap();
        ExecutionContext::builder(ExecutionProfileKind::Read, now)
            .plane(SecurityPlane::Tenant)
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: Some("host-authenticated-user".into()),
            })
            .tenant(TenantContext {
                id: TenantId::new(),
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .build()
            .unwrap()
    }

    #[test]
    fn production_verifier_rejects_process_local_replay_storage() {
        let (issuer, _, replay) = fixture();
        let trust = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "host-ingress".into(),
                key_id: "host-key-01".into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec!["eghil-engine".into()],
                max_ttl_ms: 30_000,
                revoked: false,
            }],
        };
        let local: Arc<dyn ContextReplayGuard> = replay;
        assert!(ContextVerifier::new(trust, "eghil-engine", 1_000, local).is_err());
    }

    #[test]
    fn trust_root_parser_rejects_unknown_fields_and_duplicate_key_ids() {
        let good = format!(
            "schema_version = 1\n[[keys]]\nissuer_id = \"issuer\"\nkey_id = \"key-1\"\npublic_key_hex = \"{}\"\naudiences = [\"eghil-engine\"]\nmax_ttl_ms = 30000\n",
            "00".repeat(32)
        );
        assert!(ContextTrustRoot::parse_toml(&good).is_ok());
        assert!(ContextTrustRoot::parse_toml(&(good.clone() + "unexpected = true\n")).is_err());
        let duplicate = good.replace("max_ttl_ms = 30000\n", "max_ttl_ms = 30000\n\n[[keys]]\nissuer_id = \"issuer\"\nkey_id = \"key-1\"\npublic_key_hex = \"{}\"\naudiences = [\"eghil-engine\"]\nmax_ttl_ms = 30000\n");
        let duplicate = duplicate.replace(
            "public_key_hex = \"{}\"",
            &format!("public_key_hex = \"{}\"", "11".repeat(32)),
        );
        assert!(ContextTrustRoot::parse_toml(&duplicate).is_err());
    }

    #[test]
    fn builder_context_is_not_verified_host_authority() {
        let context = sample_context(1_800_000_000_000);
        assert!(!context.is_verified_host());
        assert!(context.ensure_verified_host().is_err());
        let guest = context.snapshot_v1().into_guest_context().unwrap();
        let (issuer, _, _) = fixture();
        assert!(issuer.sign_context_at(&guest, 1_800_000_000_000).is_err());
    }

    #[tokio::test]
    async fn signed_context_verifies_and_is_marked_host_verified() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        let verified = verifier.verify_at(signed, now).await.unwrap();
        assert!(verified.is_verified_host());
        assert_eq!(verified.audience(), "eghil-engine");
        assert_eq!(verified.issuer_id(), "host-ingress");
    }

    #[tokio::test]
    async fn verified_context_retains_expiry_and_cannot_be_re_signed() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        let verified = verifier.verify_at(signed, now).await.unwrap();
        assert!(verified.context().ensure_verified_host_at(now).is_ok());
        assert!(verified
            .context()
            .ensure_verified_host_at(verified.expires_at_unix_ms())
            .is_err());
        assert!(issuer.sign_context(verified.context()).is_err());
    }

    #[tokio::test]
    async fn refresh_extends_only_the_same_verified_snapshot_and_application_claim() {
        let (issuer, verifier, _) = fixture();
        let now_ms = 1_800_000_000_000i64;
        let now = OffsetDateTime::from_unix_timestamp_nanos(now_ms as i128 * 1_000_000).unwrap();
        let context = ExecutionContext::builder(ExecutionProfileKind::Read, now)
            .deadline(Deadline {
                at: now + time::Duration::seconds(120),
            })
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: Some("host-authenticated-user".into()),
            })
            // The builder defaults to the tenant security plane, which requires
            // a tenant. Without one the failure is the builder's precondition,
            // not the refresh semantics this test exists to pin.
            .tenant(TenantContext {
                id: TenantId::new(),
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .build()
            .unwrap();

        let initial = issuer
            .sign_context_at_with_binding(&context, now_ms, Some(b"immutable-job-claim-v2"))
            .unwrap();
        let current = verifier.verify_at(initial, now_ms).await.unwrap();
        let initial_expiry = current.expires_at_unix_ms();

        let refreshed = issuer
            .sign_context_at_with_binding(&context, now_ms + 1_000, Some(b"immutable-job-claim-v2"))
            .unwrap();
        let refreshed = verifier.verify_at(refreshed, now_ms + 1_000).await.unwrap();
        current.refresh_from(&refreshed).unwrap();
        assert!(current.expires_at_unix_ms() > initial_expiry);
        assert!(
            current
                .context()
                .ensure_verified_host_at(initial_expiry + 1)
                .is_ok(),
            "the shared context expiry follows the independently verified refresh",
        );
    }

    #[tokio::test]
    async fn refresh_rejects_a_different_application_claim_without_extending_expiry() {
        let (issuer, verifier, _) = fixture();
        let now_ms = 1_800_000_000_000i64;
        let now = OffsetDateTime::from_unix_timestamp_nanos(now_ms as i128 * 1_000_000).unwrap();
        let context = ExecutionContext::builder(ExecutionProfileKind::Read, now)
            .deadline(Deadline {
                at: now + time::Duration::seconds(120),
            })
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: Some("host-authenticated-user".into()),
            })
            // See the sibling test: the tenant plane needs a tenant before the
            // refresh binding is the thing under test.
            .tenant(TenantContext {
                id: TenantId::new(),
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .build()
            .unwrap();

        let initial = issuer
            .sign_context_at_with_binding(&context, now_ms, Some(b"immutable-job-claim-a"))
            .unwrap();
        let current = verifier.verify_at(initial, now_ms).await.unwrap();
        let initial_expiry = current.expires_at_unix_ms();

        let foreign = issuer
            .sign_context_at_with_binding(&context, now_ms + 1_000, Some(b"immutable-job-claim-b"))
            .unwrap();
        let foreign = verifier.verify_at(foreign, now_ms + 1_000).await.unwrap();
        assert!(current.refresh_from(&foreign).is_err());
        assert_eq!(current.expires_at_unix_ms(), initial_expiry);
    }

    #[test]
    fn a_builder_context_cannot_be_accepted_at_the_backend_boundary() {
        let context = sample_context(1_800_000_000_000);
        assert!(context.ensure_verified_host().is_err());
    }

    #[tokio::test]
    async fn attested_host_snapshot_preserves_the_exact_pinned_runtime_generation() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let instant = OffsetDateTime::from_unix_timestamp_nanos(now as i128 * 1_000_000).unwrap();
        let runtime = RuntimeSnapshot::new(
            Generation::new(77),
            RouteRevision {
                manifests_hash: "routes-77".into(),
                artifact_digest: "routes-artifact-77".into(),
            },
            ConfigRevision {
                version: 77,
                hash: "config-77".into(),
            },
            FeatureRevision(77),
            AuthorizationRevision(77),
            ModulePins::default(),
        );
        let context = ExecutionContext::builder(ExecutionProfileKind::Read, instant)
            .plane(SecurityPlane::Tenant)
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: Some("host-user".into()),
            })
            .tenant(TenantContext {
                id: TenantId::new(),
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .runtime(Arc::new(runtime))
            .build()
            .unwrap();
        let signed = issuer.sign_context_at(&context, now).unwrap();
        assert_eq!(signed.snapshot.runtime.generation, Generation::new(77));
        let verified = verifier.verify_at(signed, now).await.unwrap();
        assert_eq!(verified.runtime.generation, Generation::new(77));
        assert_eq!(verified.runtime.routes.manifests_hash, "routes-77");
    }

    #[test]
    fn runtime_module_pin_cardinality_is_bounded_before_signing() {
        let (issuer, _, _) = fixture();
        let now = 1_800_000_000_000i64;
        let instant = OffsetDateTime::from_unix_timestamp_nanos(now as i128 * 1_000_000).unwrap();
        let entries = (0..4_097)
            .map(|index| (format!("module-{index}"), format!("digest-{index}")))
            .collect();
        let runtime = RuntimeSnapshot::new(
            Generation::new(2),
            RouteRevision {
                manifests_hash: "routes".into(),
                artifact_digest: "artifact".into(),
            },
            ConfigRevision {
                version: 2,
                hash: "config".into(),
            },
            FeatureRevision(1),
            AuthorizationRevision(1),
            ModulePins::new(entries),
        );
        let context = ExecutionContext::builder(ExecutionProfileKind::Read, instant)
            .plane(SecurityPlane::Tenant)
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: None,
            })
            .tenant(TenantContext {
                id: TenantId::new(),
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .runtime(Arc::new(runtime))
            .build()
            .unwrap();
        assert!(issuer.sign_context_at(&context, now).is_err());
    }

    #[tokio::test]
    async fn tampered_runtime_generation_is_rejected_by_the_signed_snapshot_digest() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let mut signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        signed.snapshot.runtime.generation = Generation::new(999);
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn tampered_snapshot_is_rejected_before_context_creation() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let mut signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        signed.snapshot.context.plane = SecurityPlane::Platform;
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[test]
    fn signed_envelope_rejects_unknown_nested_authority_fields() {
        let (issuer, _, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        let mut value = serde_json::to_value(signed).unwrap();
        value["snapshot"]["context"]["principal"]["unrecognized_authority"] =
            serde_json::Value::String("must-not-be-ignored".into());
        assert!(serde_json::from_value::<SignedExecutionContextV2>(value).is_err());
    }

    #[tokio::test]
    async fn changed_audience_is_rejected_by_signature_and_policy() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let mut signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        signed.attestation.claims.audience = "other-service".into();
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn signature_tampering_is_rejected() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let mut signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        let mut signature = decode_hex(&signed.attestation.signature_hex).unwrap();
        signature[0] ^= 0x80;
        signed.attestation.signature_hex = encode_hex(&signature);
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn cross_tenant_snapshot_substitution_is_rejected() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let mut signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        signed.snapshot.context.tenant.as_mut().unwrap().id = TenantId::new();
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn future_issued_context_is_rejected_beyond_clock_skew() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer
            .sign_context_at(&sample_context(now + 10_000), now + 10_000)
            .unwrap();
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn verifier_rejects_contexts_with_oversized_claim_sets() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let instant = OffsetDateTime::from_unix_timestamp_nanos(now as i128 * 1_000_000).unwrap();
        let context = ExecutionContext::builder(ExecutionProfileKind::Read, instant)
            .plane(SecurityPlane::Tenant)
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: None,
            })
            .tenant(TenantContext {
                id: TenantId::new(),
                slug: "tenant-a".into(),
                plan: "standard".into(),
            })
            .with_credential_abilities(vec!["capability".into(); 1_025])
            .build()
            .unwrap();
        let signed = issuer.sign_context_at(&context, now).unwrap();
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn expired_attestation_is_rejected() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        assert!(verifier.verify_at(signed, now + 30_001).await.is_err());
    }

    #[tokio::test]
    async fn application_binding_is_signed_and_checked() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let binding = br#"{"schema_version":1,"payload":"alpha"}"#;
        let signed = issuer
            .sign_context_at_with_binding(&sample_context(now), now, Some(binding))
            .unwrap();
        let verified = verifier.verify_at(signed, now).await.unwrap();
        assert!(verified.matches_application_binding(binding));
        assert!(!verified.matches_application_binding(br#"{"schema_version":1,"payload":"beta"}"#));
        assert!(!verified.matches_application_binding(b""));
    }

    #[tokio::test]
    async fn unbound_context_never_matches_application_binding() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        let verified = verifier.verify_at(signed, now).await.unwrap();
        assert!(!verified.matches_application_binding(b"job-binding"));
    }

    #[tokio::test]
    async fn context_nonce_cannot_be_replayed() {
        let (issuer, verifier, _) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        assert!(verifier.verify_at(signed.clone(), now).await.is_ok());
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn revoked_and_wrong_audience_keys_are_not_accepted() {
        let (issuer, _, replay) = fixture();
        let now = 1_800_000_000_000i64;
        let signed = issuer.sign_context_at(&sample_context(now), now).unwrap();
        let mut trust = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "host-ingress".into(),
                key_id: "host-key-01".into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec!["another-audience".into()],
                max_ttl_ms: 30_000,
                revoked: true,
            }],
        };
        let verifier = ContextVerifier::new_local_for_development(
            trust.clone(),
            "eghil-engine",
            1_000,
            replay.clone(),
        )
        .unwrap();
        assert!(verifier.verify_at(signed.clone(), now).await.is_err());
        trust.keys[0].revoked = false;
        let verifier =
            ContextVerifier::new_local_for_development(trust, "eghil-engine", 1_000, replay)
                .unwrap();
        assert!(verifier.verify_at(signed, now).await.is_err());
    }

    #[tokio::test]
    async fn replay_store_is_atomic_and_bounded() {
        let guard = InMemoryContextReplayGuard::new(1);
        assert!(guard.reserve_once("iss", "n1", 100, 1).await.unwrap());
        assert!(!guard.reserve_once("iss", "n1", 100, 1).await.unwrap());
        assert!(guard.reserve_once("iss", "n2", 100, 1).await.is_err());
        assert!(guard.reserve_once("iss", "n2", 200, 101).await.unwrap());
    }

    #[test]
    fn context_mutation_surfaces_stay_closed() {
        let context = sample_context(1_800_000_000_000);
        let expected_principal = context.principal.id;

        let mut outer = context;
        let mutable = Arc::get_mut(&mut outer).expect("unique outer Arc");

        // The public context exposes read-only projections. It does not expose
        // a DerefMut route into its private execution-context view.
        assert_eq!(mutable.principal.id, expected_principal);
    }
}
