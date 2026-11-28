//! Host-only execution-context signing and verification bootstrap.
//!
//! The private key and replay database credential are read only during boot.
//! Production never falls back to an in-memory replay guard or a development
//! signing key. The replay pool is deliberately separate from the application
//! pool and must authenticate as `kelson_platform`.

use std::sync::Arc;

use adapters::database::postgres::{PgContextReplayGuard, PgPool};
use keel_config::Environment;
use keel_context::{
    ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot,
    ContextVerifier, InMemoryContextReplayGuard,
};
use keel_contracts::{SecretProvider, SecretRef};

const ISSUER_ID: &str = "kelson-host";
const KEY_ID: &str = "kelson-host-ed25519-v1";
const AUDIENCE: &str = "kelson-demo";
const CONTEXT_TTL_MS: i64 = 60_000;
const MAX_CLOCK_SKEW_MS: i64 = 2_500;
const SIGNING_KEY_FILE: &str = "context-attestation-ed25519.pkcs8.hex";
const REPLAY_DATABASE_FILE: &str = "context-replay-database-url";

pub struct HostContextSecurity {
    pub issuer: Arc<ContextIssuer>,
    pub verifier: Arc<ContextVerifier>,
    replay_store: Option<Arc<PgContextReplayGuard>>,
}

impl std::fmt::Debug for HostContextSecurity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostContextSecurity")
            .field("issuer", &self.issuer)
            .field("verifier", &self.verifier)
            .finish()
    }
}

impl HostContextSecurity {
    /// Bootstrap from protected secret references and a dedicated production
    /// replay database. Staging/Production reject every process-local fallback.
    pub async fn bootstrap(
        env: &Environment,
        secrets: &dyn SecretProvider,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let production = matches!(env, &Environment::Staging | &Environment::Prod);
        if production {
            // Validate the path, type and permissions before the SecretProvider
            // opens it. A later read still uses the provider abstraction, but a
            // symlink or broadly-readable file is rejected before secret bytes
            // enter process memory.
            require_private_secret_file(SIGNING_KEY_FILE)?;
            require_private_secret_file(REPLAY_DATABASE_FILE)?;
        }
        let mut private_key_der = match secrets.fetch(&SecretRef::new("file", SIGNING_KEY_FILE)) {
            Ok(secret) => decode_hex(secret.expose().trim())?,
            Err(_error) if !production => match secrets
                .fetch(&SecretRef::new("env", "KEEL_CONTEXT_ATTESTATION_KEY_HEX"))
            {
                Ok(secret) => decode_hex(secret.expose().trim())?,
                Err(_) => {
                    tracing::warn!(
                        "using fixed development-only context attestation key; never valid outside Dev/Test"
                    );
                    development_pkcs8_der()
                }
            },
            Err(error) => {
                return Err(format!(
                    "Staging/Production require {SIGNING_KEY_FILE} in KEEL_SECRETS_DIR: {error}"
                ).into());
            }
        };
        let issuer_result = ContextIssuer::from_pkcs8_der(
            ISSUER_ID,
            KEY_ID,
            AUDIENCE,
            CONTEXT_TTL_MS,
            &private_key_der,
        );
        private_key_der.fill(0);
        let issuer = issuer_result?;
        let issuer = Arc::new(issuer);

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
                .map_err(|error| {
                    format!(
                        "Staging/Production require {REPLAY_DATABASE_FILE} in KEEL_SECRETS_DIR: {error}"
                    )
                })?;
            let url = replay_url.expose().trim();
            if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
                return Err(
                    "context replay database credential must be a PostgreSQL URL".into(),
                );
            }
            if !postgres_url_requires_verified_tls(url) {
                return Err(
                    "context replay database URL must set sslmode=verify-full".into(),
                );
            }
            let replay_pool: PgPool = adapters::database::postgres::create_pool(url, 2).await?;
            let replay = Arc::new(PgContextReplayGuard::new(replay_pool));
            replay.startup_check().await?;
            let replay_guard: Arc<dyn ContextReplayGuard> = replay.clone();
            let verifier = Arc::new(ContextVerifier::new(
                trust_root,
                AUDIENCE,
                MAX_CLOCK_SKEW_MS,
                replay_guard,
            )?);
            (Some(replay), verifier)
        } else {
            tracing::warn!(
                environment = %env.as_str(),
                "context attestation replay protection is process-local; this host is not qualified for multi-replica execution"
            );
            let replay_guard: Arc<dyn ContextReplayGuard> =
                Arc::new(InMemoryContextReplayGuard::default());
            let verifier = Arc::new(ContextVerifier::new_local_for_development(
                trust_root,
                AUDIENCE,
                MAX_CLOCK_SKEW_MS,
                replay_guard,
            )?);
            (None, verifier)
        };

        Ok(Self {
            issuer,
            verifier,
            replay_store,
        })
    }

    /// Isolated application harness only. This signer is deliberately never
    /// used by `run()` or by a Staging/Production provider graph.
    pub fn development_only() -> Self {
        let pkcs8 = development_pkcs8_der();
        let issuer = Arc::new(
            ContextIssuer::from_pkcs8_der(
                ISSUER_ID,
                KEY_ID,
                AUDIENCE,
                CONTEXT_TTL_MS,
                &pkcs8,
            )
            .expect("static development context signing key"),
        );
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
        let replay_guard: Arc<dyn ContextReplayGuard> =
            Arc::new(InMemoryContextReplayGuard::default());
        let verifier = Arc::new(
            ContextVerifier::new_local_for_development(
                trust_root,
                AUDIENCE,
                MAX_CLOCK_SKEW_MS,
                replay_guard,
            )
            .expect("static development context verifier"),
        );
        Self {
            issuer,
            verifier,
            replay_store: None,
        }
    }

    /// Start a bounded expired-nonce reaper only when the production
    /// cluster-wide PostgreSQL replay store is configured. A supervisor owns
    /// the worker through JoinSet so aborting the supervisor also aborts its
    /// child. Unexpected worker exit/panic is logged and restarted with
    /// bounded exponential backoff. The caller owns the supervisor handle.
    pub fn start_replay_pruner(&self) -> Option<tokio::task::JoinHandle<()>> {
        let replay_store = self.replay_store.clone()?;
        Some(tokio::spawn(async move {
            let mut restart_delay = std::time::Duration::from_secs(1);
            loop {
                let mut workers = tokio::task::JoinSet::new();
                workers.spawn(run_replay_prune_loop(replay_store.clone()));
                match workers.join_next().await {
                    Some(Ok(())) => tracing::error!(
                        "context replay nonce cleanup worker exited unexpectedly"
                    ),
                    Some(Err(error)) => tracing::error!(
                        %error,
                        "context replay nonce cleanup worker failed; supervisor will restart it"
                    ),
                    None => tracing::error!(
                        "context replay nonce cleanup worker disappeared; supervisor will restart it"
                    ),
                }
                tokio::time::sleep(restart_delay).await;
                restart_delay = (restart_delay * 2).min(std::time::Duration::from_secs(30));
            }
        }))
    }
}

async fn run_replay_prune_loop(replay_store: Arc<PgContextReplayGuard>) {
    let period = std::time::Duration::from_secs(30);
    let start = tokio::time::Instant::now() + period;
    let mut tick = tokio::time::interval_at(start, period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        // Cap one pass at 100,000 rows. Backlogs are drained over subsequent
        // ticks rather than creating an unbounded delete or lock burst.
        for _ in 0..10 {
            match replay_store.prune_expired(10_000).await {
                Ok(10_000) => continue,
                Ok(_) => break,
                Err(error) => {
                    tracing::warn!(%error, "context replay nonce cleanup failed");
                    break;
                }
            }
        }
    }
}

fn postgres_url_requires_verified_tls(url: &str) -> bool {
    if url.contains('#') {
        return false;
    }
    let Some((_, query)) = url.split_once('?') else {
        return false;
    };
    let modes: Vec<&str> = query
        .split('&')
        .filter_map(|part| part.split_once('='))
        .filter_map(|(key, value)| (key == "sslmode").then_some(value))
        .collect();
    modes.len() == 1 && modes[0] == "verify-full"
}

fn development_pkcs8_der() -> Vec<u8> {
    // RFC 8410 Ed25519 PKCS#8 structure with a fixed test-only seed.
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06,
        0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
    ];
    der.extend_from_slice(&[0x42; 32]);
    der
}

fn decode_hex(value: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if value.is_empty() || value.len() % 2 != 0 || value.len() > 4096 {
        return Err("context signing key must be bounded even-length hexadecimal".into());
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().chunks_exact(2) {
        let high = (pair[0] as char)
            .to_digit(16)
            .ok_or("context signing key contains non-hexadecimal data")?;
        let low = (pair[1] as char)
            .to_digit(16)
            .ok_or("context signing key contains non-hexadecimal data")?;
        bytes.push(((high << 4) | low) as u8);
    }
    Ok(bytes)
}


#[cfg(unix)]
fn require_private_secret_file(name: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let requested_root = std::env::var_os("KEEL_SECRETS_DIR")
        .ok_or("Staging/Production require KEEL_SECRETS_DIR")?;
    let root = std::fs::canonicalize(requested_root)?;
    let root_metadata = std::fs::metadata(&root)?;
    if root_metadata.permissions().mode() & 0o022 != 0 {
        return Err("KEEL_SECRETS_DIR must not be group/world writable".into());
    }
    let requested_file = root.join(name);
    let link_metadata = std::fs::symlink_metadata(&requested_file)?;
    if link_metadata.file_type().is_symlink() || !link_metadata.is_file() {
        return Err(format!("secret {name} must be a regular non-symlink file").into());
    }
    let canonical_file = std::fs::canonicalize(&requested_file)?;
    if !canonical_file.starts_with(&root) {
        return Err(format!("secret {name} resolves outside KEEL_SECRETS_DIR").into());
    }
    let metadata = std::fs::metadata(canonical_file)?;
    if metadata.len() == 0 || metadata.len() > 4096 {
        return Err(format!("secret file {name} must be 1..=4096 bytes").into());
    }
    if metadata.permissions().mode() & 0o177 != 0 {
        return Err(format!(
            "secret file {name} must not grant group/other permissions or owner execute (expected 0600 or stricter)"
        ).into());
    }
    Ok(())
}

#[cfg(not(unix))]
fn require_private_secret_file(_name: &str) -> Result<(), Box<dyn std::error::Error>> {
    Err("Staging/Production context attestation requires Unix secret-file permission checks".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_runtime_uses_a_single_pinned_issuer_and_local_verifier() {
        let runtime = HostContextSecurity::development_only();
        assert_eq!(runtime.issuer.public_key_hex().len(), 64);
    }

    #[tokio::test]
    async fn host_signing_is_verified_and_nonce_replay_is_rejected() {
        let runtime = HostContextSecurity::development_only();
        let context = crate::host::dev_context().expect("builder context");
        let signed = runtime.issuer.sign_context(context.as_ref()).expect("signs");
        let verified = runtime
            .verifier
            .verify_now(signed.clone())
            .await
            .expect("valid host envelope verifies");
        assert!(verified.context().is_verified_host());
        let replay = runtime.verifier.verify_now(signed).await;
        assert!(replay.is_err(), "one-time context nonce must not replay");
    }

    #[test]
    fn replay_database_url_requires_unambiguous_full_tls_verification() {
        assert!(postgres_url_requires_verified_tls(
            "postgresql://kelson_platform:secret@db.example.test/kelson?sslmode=verify-full"
        ));
        assert!(!postgres_url_requires_verified_tls(
            "postgresql://kelson_platform:secret@db.example.test/kelson"
        ));
        assert!(!postgres_url_requires_verified_tls(
            "postgresql://kelson_platform:secret@db.example.test/kelson?sslmode=require"
        ));
        assert!(!postgres_url_requires_verified_tls(
            "postgresql://kelson_platform:secret@db.example.test/kelson?sslmode=require&sslmode=verify-full"
        ));
        assert!(!postgres_url_requires_verified_tls(
            "postgresql://kelson_platform:secret@db.example.test/kelson?SSLMode=verify-full"
        ));
    }

    #[test]
    fn private_key_hex_decoder_rejects_ambiguous_and_unbounded_values() {
        assert!(decode_hex("abc").is_err());
        assert!(decode_hex("gg").is_err());
        assert!(decode_hex(&"00".repeat(2049)).is_err());
        assert_eq!(decode_hex("302e").unwrap(), vec![0x30, 0x2e]);
    }
}
