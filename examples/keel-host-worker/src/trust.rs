//! Worker-side trust bootstrap: the credential authenticator and the host's
//! context signer/verifier.
//!
//! Three secrets decide whether a worker may run anything:
//!
//! | Secret | Used for |
//! |---|---|
//! | `worker-token.json` | the Ed25519 envelope the operator mints for this worker |
//! | `worker-tokens.toml` | the trust root the worker verifies that envelope against |
//! | `context-attestation-ed25519.pkcs8.hex` | the host key that signs each claim's execution context |
//!
//! In production all three are required and every process-local fallback is
//! refused. In development a fixed key and an empty trust root are used so the
//! worker can be exercised without provisioning — loudly logged, never silent.
//!
//! `ponytail:` the key/replay bootstrap is a smaller copy of
//! `examples/keel-host-demo/src/context_security.rs`; extract it into a shared
//! host-support crate when a third host needs it.

use std::sync::Arc;

use keel_context::{
    ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
    InMemoryContextReplayGuard,
};
use keel_config::Environment;
use keel_contracts::{SecretProvider, SecretRef};
use keel_foundation::AppError;
use keel_integrity::signature::{SignatureEnvelope, TrustRoot};
use keel_jobs::claim_broker::{WorkerAuthenticator, WorkerPrincipal};
use time::OffsetDateTime;

const ISSUER_ID: &str = "kelson-host";
const KEY_ID: &str = "kelson-host-ed25519-v1";
const AUDIENCE: &str = "kelson-worker";
const CONTEXT_TTL_MS: i64 = 60_000;
const MAX_CLOCK_SKEW_MS: i64 = 2_500;
const SIGNING_KEY_FILE: &str = "context-attestation-ed25519.pkcs8.hex";
const REPLAY_DATABASE_FILE: &str = "context-replay-database-url";
const TOKEN_FILE: &str = "worker-token.json";
const TRUST_ROOT_FILE: &str = "worker-tokens.toml";

/// A worker credential: a signed claim of identity plus a signed envelope.
///
/// The envelope is a `keel_integrity` `SignatureEnvelope` over the exact
/// `claims` bytes. Because the envelope is detached, verification covers the
/// bytes the operator signed — not a re-serialized copy that could reorder
/// fields.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerToken {
    /// Canonical JSON of [`WorkerTokenClaims`], exactly as signed.
    pub claims: String,
    /// The detached Ed25519 envelope over `claims`.
    pub envelope: String,
}

/// The signed claims inside a [`WorkerToken`].
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerTokenClaims {
    pub worker_id: String,
    pub platform_queue_access: bool,
    /// Unix epoch milliseconds.
    pub issued_at: i64,
    /// Unix epoch milliseconds; a token at or past this instant is refused.
    pub expires_at: i64,
    pub nonce: String,
}

impl WorkerTokenClaims {
    /// Reject an expired or not-yet-valid claim. `max_skew` bounds clock drift
    /// in both directions so a clock behind the signer cannot extend a token.
    fn check_window(&self, now_ms: i64, max_skew_ms: i64) -> Result<(), AppError> {
        if self.expires_at <= now_ms {
            return Err(AppError::denied("worker token has expired"));
        }
        if self.issued_at > now_ms + max_skew_ms {
            return Err(AppError::denied("worker token is not yet valid"));
        }
        if self.worker_id.trim().is_empty()
            || self.worker_id.len() > 256
            || self.worker_id.chars().any(char::is_control)
        {
            return Err(AppError::denied("worker token has an invalid worker_id"));
        }
        if self.nonce.trim().is_empty() || self.nonce.len() > 128 {
            return Err(AppError::denied("worker token has an invalid nonce"));
        }
        Ok(())
    }
}

/// Verifies an operator-minted [`WorkerToken`] against a pinned Ed25519 trust
/// root. Fails closed on every parse, signature, expiry or identity error.
pub struct Ed25519TokenAuthenticator {
    trust: TrustRoot,
    max_skew_ms: i64,
}

impl std::fmt::Debug for Ed25519TokenAuthenticator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ed25519TokenAuthenticator")
            .field("trusted_keys", &self.trust.len())
            .field("max_skew_ms", &self.max_skew_ms)
            .finish()
    }
}

impl Ed25519TokenAuthenticator {
    pub fn new(trust: TrustRoot, max_skew_ms: i64) -> Result<Self, AppError> {
        if trust.is_empty() {
            return Err(AppError::validation(
                "worker trust root pins no keys; no token could verify",
            ));
        }
        if max_skew_ms < 0 {
            return Err(AppError::validation("max clock skew cannot be negative"));
        }
        Ok(Self { trust, max_skew_ms })
    }
}

impl WorkerAuthenticator for Ed25519TokenAuthenticator {
    fn authenticate(&self, credential: &[u8]) -> Result<WorkerPrincipal, AppError> {
        let raw = std::str::from_utf8(credential)
            .map_err(|_| AppError::denied("worker token is not UTF-8"))?;
        let token: WorkerToken = serde_json::from_str(raw)
            .map_err(|_| AppError::denied("worker token is malformed"))?;
        let envelope = SignatureEnvelope::parse(&token.envelope)
            .map_err(|_| AppError::denied("worker token envelope is malformed"))?;
        envelope
            .verify(&self.trust, token.claims.as_bytes())
            .map_err(|_| AppError::denied("worker token signature does not verify"))?;
        let claims: WorkerTokenClaims = serde_json::from_str(&token.claims)
            .map_err(|_| AppError::denied("worker token claims are malformed"))?;
        let now_ms = OffsetDateTime::now_utc().unix_timestamp() * 1_000;
        claims.check_window(now_ms, self.max_skew_ms)?;
        if !claims.platform_queue_access {
            return Err(AppError::denied(
                "worker token is not authorized for the platform job queue",
            ));
        }
        Ok(WorkerPrincipal {
            worker_id: claims.worker_id,
            platform_queue_access: true,
        })
    }
}

/// Everything a worker needs to prove who it is and to sign the context of
/// every claim it executes.
pub struct WorkerTrust {
    pub authenticator: Arc<Ed25519TokenAuthenticator>,
    pub issuer: Arc<ContextIssuer>,
    pub verifier: Arc<ContextVerifier>,
    /// The raw token this worker presents. Held in memory only for the life of
    /// the process; it is never logged.
    pub token: Vec<u8>,
}

impl std::fmt::Debug for WorkerTrust {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerTrust")
            .field("authenticator", &self.authenticator)
            .finish_non_exhaustive()
    }
}

impl WorkerTrust {
    /// Build the host's root secret registry: Dev/Test may read env vars and an
    /// optional mounted directory; Staging/Production accept only the mounted
    /// file root.
    /// `secrets_dir` is the already-resolved `KEEL_SECRETS_DIR` (read once in
    /// the sanctioned boot entrypoint, `main.rs`); this module never touches
    /// the process environment. `None` means the variable was unset.
    pub fn secret_provider(
        env: &Environment,
        secrets_dir: Option<std::path::PathBuf>,
    ) -> Result<Arc<dyn SecretProvider>, Box<dyn std::error::Error>> {
        use keel_config::secrets::{CompositeProvider, EnvProvider, FileProvider};

        let resolve = |requested: std::path::PathBuf| -> Result<std::path::PathBuf, String> {
            let canonical = std::fs::canonicalize(&requested)
                .map_err(|error| format!("KEEL_SECRETS_DIR cannot be resolved: {error}"))?;
            if !canonical.is_dir() {
                return Err("KEEL_SECRETS_DIR must resolve to a directory".to_string());
            }
            Ok(canonical)
        };

        let composite = match env {
            Environment::Dev | Environment::Test => {
                let mut providers =
                    CompositeProvider::new().register("env", Arc::new(EnvProvider::new(true)));
                if let Some(root) = secrets_dir {
                    let canonical = resolve(root)?;
                    providers = providers.register("file", Arc::new(FileProvider::new(canonical)));
                }
                providers
            }
            Environment::Staging | Environment::Prod => {
                let requested = secrets_dir.ok_or(
                    "Staging/Production worker security requires KEEL_SECRETS_DIR; environment-variable secret fallback is forbidden",
                )?;
                let canonical = resolve(requested)?;
                CompositeProvider::new().register("file", Arc::new(FileProvider::new(canonical)))
            }
        };
        Ok(Arc::new(composite))
    }

    /// Load the three secrets and build the signer, verifier and authenticator.
    pub async fn bootstrap(
        env: &Environment,
        secrets: &dyn SecretProvider,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let production = matches!(env, &Environment::Staging | &Environment::Prod);

        let mut key_der = match secrets.fetch(&SecretRef::new("file", SIGNING_KEY_FILE)) {
            Ok(secret) => decode_hex(secret.expose().trim())?,
            Err(error) if !production => {
                tracing::warn!(
                    "worker has no {SIGNING_KEY_FILE}; using the fixed development signing key"
                );
                let _ = error;
                keel_host_dev_key()
            }
            Err(error) => {
                return Err(format!(
                    "Staging/Production require {SIGNING_KEY_FILE} in the secrets directory: {error}"
                )
                .into());
            }
        };
        let issuer_result = ContextIssuer::from_pkcs8_der(
            ISSUER_ID,
            KEY_ID,
            AUDIENCE,
            CONTEXT_TTL_MS,
            &key_der,
        );
        key_der.fill(0);
        let issuer = Arc::new(issuer_result?);

        let trust_root = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: ISSUER_ID.into(),
                key_id: KEY_ID.into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec![AUDIENCE.into()],
                max_ttl_ms: CONTEXT_TTL_MS,
                revoked: false,
            }],
        };
        trust_root.validate()?;

        let (replay_store, verifier) = if production {
            let replay_url = secrets
                .fetch(&SecretRef::new("file", REPLAY_DATABASE_FILE))
                .map_err(|error| format!("Staging/Production require {REPLAY_DATABASE_FILE}: {error}"))?;
            let url = replay_url.expose().trim();
            if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
                return Err(
                    "context replay database credential must be a PostgreSQL URL".into()
                );
            }
            let replay_pool = adapters::database::postgres::create_pool(url, 2).await?;
            let replay = Arc::new(adapters::database::postgres::PgContextReplayGuard::new(
                replay_pool,
            ));
            replay.startup_check().await?;
            let guard: Arc<dyn ContextReplayGuard> = replay.clone();
            let verifier = Arc::new(ContextVerifier::new(
                trust_root,
                AUDIENCE,
                MAX_CLOCK_SKEW_MS,
                guard,
            )?);
            (Some(replay), verifier)
        } else {
            tracing::warn!(
                "worker context replay protection is process-local; not qualified for multi-replica execution"
            );
            let guard: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
            let verifier = Arc::new(ContextVerifier::new_local_for_development(
                trust_root,
                AUDIENCE,
                MAX_CLOCK_SKEW_MS,
                guard,
            )?);
            (None, verifier)
        };

        // The credential half. A production worker without a token or a trust
        // root fails here rather than starting and refusing every claim.
        let token = match secrets.fetch(&SecretRef::new("file", TOKEN_FILE)) {
            Ok(secret) => secret.expose().as_bytes().to_vec(),
            Err(error) if production => {
                return Err(format!(
                    "Staging/Production require {TOKEN_FILE} in the secrets directory: {error}"
                )
                .into());
            }
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "worker has no {TOKEN_FILE}; every claim will be refused until one is provisioned"
                );
                Vec::new()
            }
        };
        let trust = match secrets.fetch(&SecretRef::new("file", TRUST_ROOT_FILE)) {
            Ok(secret) => TrustRoot::from_toml(secret.expose())
                .map_err(|error| format!("{TRUST_ROOT_FILE} is not a valid trust root: {error}"))?,
            Err(error) if production => {
                return Err(format!(
                    "Staging/Production require {TRUST_ROOT_FILE} in the secrets directory: {error}"
                )
                .into());
            }
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "worker has no {TRUST_ROOT_FILE}; every token will be refused until one is provisioned"
                );
                // One throwaway key that verifies nothing: construction still
                // succeeds (the authenticator is only reachable with a token),
                // and every credential fails closed.
                TrustRoot::from_toml(
                    "[[key]]\nid = \"unprovisioned\"\npublic_key = \"0000000000000000000000000000000000000000000000000000000000000000\"\n",
                )
                .expect("the placeholder trust root is well-formed")
            }
        };
        let authenticator = Arc::new(Ed25519TokenAuthenticator::new(trust, MAX_CLOCK_SKEW_MS)?);

        drop(replay_store);
        Ok(Self {
            authenticator,
            issuer,
            verifier,
            token,
        })
    }
}

/// Decode a hex signing key. Public so the `--mint-token` operator path can
/// reuse the one decoder instead of carrying a second copy.
pub fn decode_hex_public(raw: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    decode_hex(raw)
}

fn decode_hex(raw: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("context attestation key is not hex-encoded".into());
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_bytes().chunks(2) {
        let hi = (pair[0] as char).to_digit(16).unwrap_or(0);
        let lo = (pair[1] as char).to_digit(16).unwrap_or(0);
        out.push((hi * 16 + lo) as u8);
    }
    Ok(out)
}

/// A fixed, development-only Ed25519 PKCS#8 document. Never valid outside
/// Dev/Test; `keel-host-demo` ships the same structure for the same reason.
fn keel_host_dev_key() -> Vec<u8> {
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    der.extend_from_slice(&[0x42; 32]);
    der
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_integrity::signature::SigningKey;

    /// Mint a worker token the way the operator CLI does: sign the claims
    /// bytes, then carry them verbatim beside the detached envelope.
    fn mint(signing: &SigningKey, key_id: &str, claims: &WorkerTokenClaims) -> Vec<u8> {
        let claims_json = serde_json::to_string(claims).expect("claims serialize");
        let envelope = signing.sign(key_id, claims_json.as_bytes());
        serde_json::to_vec(&WorkerToken {
            claims: claims_json,
            envelope: envelope.to_json_pretty(),
        })
        .expect("token serializes")
    }

    fn trust_for(signing: &SigningKey, key_id: &str) -> TrustRoot {
        TrustRoot::from_toml(&format!(
            "[[key]]\nid = \"{key_id}\"\npublic_key = \"{}\"\n",
            signing.public_key_hex()
        ))
        .expect("trust root parses")
    }

    fn claims(worker: &str, now_ms: i64) -> WorkerTokenClaims {
        WorkerTokenClaims {
            worker_id: worker.into(),
            platform_queue_access: true,
            issued_at: now_ms - 1_000,
            expires_at: now_ms + 60_000,
            nonce: "nonce-1".into(),
        }
    }

    fn now_ms() -> i64 {
        OffsetDateTime::now_utc().unix_timestamp() * 1_000
    }

    #[test]
    fn a_correctly_signed_live_token_authenticates() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let auth = Ed25519TokenAuthenticator::new(trust_for(&signing, "ops"), 2_500)
            .expect("authenticator");
        let token = mint(&signing, "ops", &claims("worker-a", now_ms()));
        let principal = auth.authenticate(&token).expect("verifies");
        assert_eq!(principal.worker_id, "worker-a");
        assert!(principal.platform_queue_access);
    }

    #[test]
    fn an_expired_token_is_refused() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let auth = Ed25519TokenAuthenticator::new(trust_for(&signing, "ops"), 2_500)
            .expect("authenticator");
        let mut expired = claims("worker-a", now_ms());
        expired.expires_at = now_ms() - 1;
        let token = mint(&signing, "ops", &expired);
        assert!(auth.authenticate(&token).is_err(), "expired must fail closed");
    }

    #[test]
    fn a_tampered_claim_is_refused() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let auth = Ed25519TokenAuthenticator::new(trust_for(&signing, "ops"), 2_500)
            .expect("authenticator");
        // Sign worker-a, then swap the claims for worker-b's — the envelope
        // no longer covers the bytes.
        let signed = mint(&signing, "ops", &claims("worker-a", now_ms()));
        let mut token: WorkerToken = serde_json::from_slice(&signed).unwrap();
        token.claims = serde_json::to_string(&claims("worker-b", now_ms())).unwrap();
        let tampered = serde_json::to_vec(&token).unwrap();
        assert!(
            auth.authenticate(&tampered).is_err(),
            "a claim the key did not sign must not authenticate"
        );
    }

    #[test]
    fn an_untrusted_key_id_is_refused() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let auth = Ed25519TokenAuthenticator::new(trust_for(&signing, "ops"), 2_500)
            .expect("authenticator");
        let token = mint(&signing, "somebody-else", &claims("worker-a", now_ms()));
        assert!(
            auth.authenticate(&token).is_err(),
            "a key id outside the trust root must not verify"
        );
    }

    #[test]
    fn a_revoked_key_is_refused() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let trust = TrustRoot::from_toml(&format!(
            "[[key]]\nid = \"ops\"\npublic_key = \"{}\"\n\n[policy]\nrevoked_keys = [\"ops\"]\n",
            signing.public_key_hex()
        ))
        .expect("trust root parses");
        let auth = Ed25519TokenAuthenticator::new(trust, 2_500).expect("authenticator");
        let token = mint(&signing, "ops", &claims("worker-a", now_ms()));
        assert!(auth.authenticate(&token).is_err(), "revoked must fail closed");
    }

    #[test]
    fn a_token_without_platform_queue_access_is_refused() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let auth = Ed25519TokenAuthenticator::new(trust_for(&signing, "ops"), 2_500)
            .expect("authenticator");
        let mut tenant_only = claims("worker-a", now_ms());
        tenant_only.platform_queue_access = false;
        let token = mint(&signing, "ops", &tenant_only);
        assert!(
            auth.authenticate(&token).is_err(),
            "the queue permission is a decision the token cannot grant itself"
        );
    }

    #[test]
    fn garbage_and_extra_fields_are_refused() {
        let signing = SigningKey::from_seed(&[7u8; 32]).expect("seed key");
        let auth = Ed25519TokenAuthenticator::new(trust_for(&signing, "ops"), 2_500)
            .expect("authenticator");
        assert!(auth.authenticate(b"").is_err());
        assert!(auth.authenticate(b"not json").is_err());
        assert!(auth
            .authenticate(br#"{"claims":"{}","envelope":"{}","extra":1}"#)
            .is_err());
    }

    #[test]
    fn an_empty_trust_root_is_refused_at_construction() {
        let empty = TrustRoot::default();
        assert!(Ed25519TokenAuthenticator::new(empty, 2_500).is_err());
    }
}
