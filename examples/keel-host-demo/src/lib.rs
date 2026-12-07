//! kelson-demo: HTTP edge host (11-SPEC SS20, S7 edge wiring). Binary entry is
//! `main.rs`; this lib exposes the routing modules and boot function so the
//! integration suite can drive the exact production wiring.

pub mod app_vm;
pub mod auth_routes;
pub mod batch_routes;
pub mod broadcast_routes;
pub mod cache_driver;
pub mod call;
mod context_security;
pub mod dashboard;
pub mod edge;
pub mod graph_routes;
pub mod host;
pub mod hot_reload;
pub mod i18n;
pub mod local_disk;
pub mod memory_cache;
pub mod mvvc_live;
pub mod mvvc_pages;
pub mod notification_routes;
pub mod routes;
pub mod runtime_status;
pub mod secure_wasm;
pub mod shell;
pub mod static_assets;
pub mod telemetry_routes;
pub mod upload_routes;
pub mod wasm_runtime;
use std::sync::Arc;

use host::{
    ConfigProvider, CredentialStoreRef, DemoModuleProvider, DiskRegistryRef, FeatureFlagsProvider,
    IdentityProvider, KernelProvider, MembershipStoreRef, PersistenceProvider, PlatformProvider,
    PrincipalStoreRef, RealtimeProvider, SessionsProvider, StorageProvider, StorageRef,
    SystemHealth,
};
use keel_application_host::ApplicationHost;
use keel_config::{Environment, PlatformConfig};
use keel_foundation::{PrincipalId, TenantId};

/// Wave 9 B-30: load every WASM plugin indexed by the root `packages.toml`
/// `[[wasm]]` entries. Runs BEFORE `host.boot()` so compile, link, ABI,
/// capability and manifest-drift failures refuse the boot outright
/// (fail-closed) instead of surfacing at first dispatch. `Ok(None)` = no
/// plugins indexed — the default path loads nothing and changes nothing.
pub fn load_wasm_plugins(
    root: &std::path::Path,
) -> Result<Option<keel_wasm::WasmHandlerBundle>, String> {
    let index = keel_registry::PackageIndex::load(root)?;
    if index.wasm.is_empty() {
        return Ok(None);
    }
    // Wave M1: the module pins are enforced BEFORE a single guest is
    // instantiated. Without this the pin file was write-only — `kelson
    // promote` wrote it and `kelson rollback` restored it, but nothing that
    // actually executed read it, so a pin naming 0.3.1 while 0.4.0 sat
    // installed was silently ignored and the unpinned bytes ran. Refusing
    // here (fail-closed, same shape as the other discovery gates) is what
    // makes a pin mean something.
    let pinned = index.verify_pinned_boot(root).map_err(|e| {
        format!("module pins: {e} — refusing to boot rather than running unpinned WASM modules")
    })?;
    if pinned > 0 {
        tracing::info!(
            pins = pinned,
            "module pins verified against the package index"
        );
    }
    let host = keel_wasm::WasmHost::new().map_err(|e| e.to_string())?;
    let mut handlers: Vec<Arc<dyn keel_execution::OperationHandler>> = Vec::new();
    let mut plugins: Vec<Arc<keel_wasm::WasmPlugin>> = Vec::new();
    for entry in &index.wasm {
        // Shared discovery rules (sidecar parses, name/version agree,
        // binary exists, capabilities present with mappable op profiles) —
        // the exact call `kelson graph`/`kelson check` and the console make, so
        // what boots here was what `kelson check` reviewed.
        let sidecar = index.wasm_manifest(root, entry)?;
        let binary = keel_registry::PackageIndex::resolve_path(root, &entry.path)
            .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?;
        let bytes = std::fs::read(&binary)
            .map_err(|e| format!("wasm plugin {}: {}: {e}", entry.name, binary.display()))?;
        // ADR 0019 §6 — prepare and commit are deliberately separate acts.
        // `prepare` compiles, links, checks the ABI and drift-checks with NO
        // dispatch registration, so a plugin failing any of those refuses here
        // while whatever generation is already serving stays untouched. The
        // host then commits, and only the host: the guest never registers
        // itself, the same asymmetry as the sidecar-verified capability set.
        // A failure between the two leaves the plugin `prepared`, which
        // `WasmPlugin::call` refuses to dispatch.
        let plugin = Arc::new(
            host.prepare(&bytes, &sidecar)
                .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?,
        );
        handlers.extend(
            keel_wasm::handlers(Arc::clone(&plugin))
                .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?,
        );
        plugin
            .commit()
            .map_err(|e| format!("wasm plugin {}: {e}", entry.name))?;
        plugins.push(Arc::clone(&plugin));
        tracing::info!(plugin = %entry.name, handlers = handlers.len(), "wasm plugin loaded");
    }
    Ok(Some(keel_wasm::WasmHandlerBundle(handlers, plugins)))
}

/// Environment-aware boot gate for WASM plugins. Dev/test preserve the legacy
/// local development path. Staging/prod refuse plaintext filesystem modules
/// until the complete durable KF20/KF21/KF22 authorizer, HSM/KMS provider,
/// encrypted registry and audit writer are installed in the host composition.
/// This intentionally fails closed rather than silently downgrading to the
/// legacy plaintext loader.
pub fn load_wasm_plugins_for_environment(
    root: &std::path::Path,
    env: &Environment,
) -> Result<Option<keel_wasm::WasmHandlerBundle>, String> {
    if env.requires_durable_database() {
        let index = keel_registry::PackageIndex::load(root)?;
        if !index.wasm.is_empty() {
            return Err(format!(
                "{} boot refuses {} plaintext WASM artifact(s): encrypted artifact key release is not yet wired to a durable KF20/KF21/KF22 authorizer and HSM/KMS provider",
                env.as_str(),
                index.wasm.len(),
            ));
        }
    }
    load_wasm_plugins(root)
}

/// Read one ops-plane hatch. Called only from `run` (a sanctioned boot path):
/// the resulting posture is stored on `AppState` so request handlers never
/// consult the process environment.
fn ops_public_flag(env_name: &str, default_open: bool) -> bool {
    std::env::var(env_name)
        .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
        .unwrap_or(default_open)
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cfg_path = std::env::var("KEEL_CONFIG").unwrap_or_else(|_| "config/dev.toml".into());
    // B-29: interactive console mode (`kelson shell` spawns `kelson-demo --shell`).
    let shell_mode = std::env::args().any(|arg| arg == "--shell");
    // Wave 3 Phase 6: maintenance sweep (`kelson model:prune` spawns
    // `kelson-demo --prune [--chunk N] [--tenant T]`) — boots the graph, runs
    // the registry sweep, prints per-model counts and exits.
    let args: Vec<String> = std::env::args().collect();
    let prune_mode = args.iter().any(|arg| arg == "--prune");
    let flag_value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let prune_chunk: u32 = flag_value("--chunk")
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    let prune_tenant: Option<TenantId> = flag_value("--tenant")
        .and_then(|v| uuid::Uuid::parse_str(&v).ok())
        .map(TenantId::from_uuid);
    // Wave 5 Phase 7: one-shot console-route dispatch (`kelson call <name> [json]`
    // spawns `kelson-demo --call <name> [--input <json>] [--principal <uuid>]
    // [--tenant <uuid>]`) — boots the graph, dispatches through the CommandBus
    // under the operator principal, prints the JSON result and exits.
    let call_mode = args.iter().any(|arg| arg == "--call");
    let call_name = flag_value("--call").unwrap_or_default();
    let call_input = flag_value("--input");
    let call_principal = flag_value("--principal");
    let call_tenant = flag_value("--tenant");
    // Phase 3 (target-arch §4.1): keep the pre-freeze config — the
    // ConfigRuntime subscribed below boots from this exact layered load as
    // version 1 (the frozen view stays the compatibility handle).
    let platform_cfg = PlatformConfig::load(Some(std::path::Path::new(&cfg_path)))?;
    let cfg = platform_cfg.clone().freeze();
    let env = cfg.app().env.clone();
    // MNC-039: the bind address is overridable by the environment so a
    // container/ingress can reach the app (`KEEL_LISTEN=0.0.0.0:8180`) without
    // editing the committed dev config. Defaults to the configured `listen`.
    let listen = std::env::var("KEEL_LISTEN").unwrap_or_else(|_| cfg.app().listen.clone());
    // MNC-006: a non-loopback bind must declare that TLS terminates upstream —
    // `http.terminating_proxy = true` in config, or `KEEL_TERMINATING_PROXY=1`
    // for a container that terminates TLS at the ingress. It also forces the
    // session cookie `Secure` flag on (see the `SessionMiddleware` below).
    let terminating_proxy = platform_cfg.http.terminating_proxy
        || matches!(std::env::var("KEEL_TERMINATING_PROXY"), Ok(v) if v == "1" || v.eq_ignore_ascii_case("true"));
    // MNC-028: the per-request execution ceiling from `[http].request_timeout_secs`
    // (serde default 30s); an explicit `0` disables it.
    let request_timeout = (platform_cfg.http.request_timeout_secs > 0)
        .then(|| std::time::Duration::from_secs(platform_cfg.http.request_timeout_secs));

    // Sentinel (S5): the telemetry runtime replaces S1 `init_logging` as
    // the single logging init point. Layering: compiled defaults <-
    // `[telemetry]` section <- env overlay; the S1 env conventions stay
    // honored (RUST_LOG, KEEL_LOG_FILE, environment-driven console format).
    let mut telemetry_config = keel_observability::TelemetryConfig::from_section(cfg.telemetry());
    if cfg.telemetry().and_then(|s| s.get("format")).is_none() {
        telemetry_config.format =
            if cfg.app().env.is_prod() || matches!(cfg.app().env, Environment::Staging) {
                "json".into()
            } else {
                "pretty".into()
            };
    }
    if let Ok(level) = std::env::var("RUST_LOG") {
        telemetry_config.level = level;
    }
    if let Ok(path) = std::env::var("KEEL_LOG_FILE") {
        telemetry_config.exporters.insert(
            "file".into(),
            keel_observability::ExporterConfig {
                kind: "file".into(),
                target: Some(path),
                format: None,
                critical: true,
                partition_by_tenant: false,
                retry: None,
                breaker: None,
            },
        );
    }
    telemetry_config.apply_env(); // KEEL_TELEMETRY_* wins over the S1 knobs
    if shell_mode || prune_mode || call_mode {
        // The REPL/sweep/one-shot call owns stdout: keep the console
        // exporter from interleaving log lines with the printed output
        // (file/OTLP still run).
        telemetry_config.exporters.remove("console");
    }

    // Wave 4 Phase 5: the config is frozen here (post-boot mutation is
    // impossible by type — see keel_config::FrozenConfig).

    // Feature flags at boot (S3 item 32): decide which opt-in platform
    // services start. The boot input uses a synthetic internal actor.
    let root = std::env::current_dir()?;
    // Config cache (Wave 4 Phase 5): a present artifact must pin the exact
    // effective config boot just derived (file + environment overlay),
    // else boot is refused — drift-refuse semantics identical to the route
    // cache below.
    keel_registry::config_cache_check(&root, &keel_registry::config_hash(&cfg.cache_json()))
        .map_err(Box::<dyn std::error::Error>::from)?;
    // Resolve telemetry storage paths against the workspace root, then
    // construct + start the runtime BEFORE the lifecycle host boots so
    // boot-time events flow through it (S1 parity); the provider boot()
    // below is idempotent.
    telemetry_config.rebase(&root);
    let telemetry_runtime = keel_observability::ObservabilityRuntime::new(
        telemetry_config,
        keel_observability::ServiceIdentity::new("kelson-demo", env.as_str()),
        &[],
    )
    .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    telemetry_runtime
        .start()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    // MNC-036: telemetry flushes on EVERY exit path, not only the happy one.
    // The runtime's own Drop runs when the LAST Arc goes away, but boot hands
    // clones to the observability provider and the host state, so a refused
    // boot after those installs can leave the runtime alive and its buffers
    // unflushed. The guard ties the flush to `run` returning (Ok *or* Err);
    // `shutdown` is idempotent, so the explicit calls below stay harmless.
    let _telemetry_drain = telemetry_runtime.drain_guard();
    let flags_registry = Arc::new(keel_feature_flags::platform_registry());
    let flags_store: Arc<dyn keel_feature_flags::FlagStore> = Arc::new(
        keel_feature_flags::FileFlagStore::new(keel_feature_flags::default_flags_path(&root)),
    );
    let boot_caps = std::collections::BTreeSet::new();
    let boot_input = keel_feature_flags::FlagInput {
        environment: env.as_str(),
        tenant: None,
        region: None,
        capabilities: &boot_caps,
        actor: PrincipalId::from_uuid(
            uuid::Uuid::parse_str(host::BOOT_ACTOR_UUID).expect("static uuid"),
        ),
        internal_actor: true,
    };
    let flag_service = Arc::new(keel_feature_flags::FlagService::new(
        flags_registry.clone(),
        flags_store.clone(),
    ));
    let boot_snapshot = flag_service
        .snapshot(&boot_input)
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    let sessions_enabled = boot_snapshot.flags.contains("app.sessions");
    let realtime_enabled = boot_snapshot.flags.contains("app.realtime");
    // S10 B-17/B-20: metrics recording is always on; EXPOSITION is flag-gated
    // (the handler checks the boot snapshot in state.flags). The dashboard
    // is served by default outside prod; prod needs the flag.
    let dashboard_enabled = boot_snapshot.flags.contains("app.dashboard")
        || matches!(env, Environment::Dev | Environment::Test);
    let enabled_flags: Vec<String> = boot_snapshot.flags.iter().cloned().collect();
    tracing::info!(flags = ?enabled_flags, "boot feature snapshot");

    // KF09: capture a strictly validated JWT keyring now. The verifier itself
    // is built only after the database pool is known, so production can never
    // accidentally use a process-local revocation store.
    let jwt_config = if boot_snapshot.flags.contains("app.jwt") {
        let auth = cfg.auth();
        let secret = auth.jwt_secret.as_bytes().to_vec();
        if secret.len() < 32
            || auth.jwt_issuer.trim().is_empty()
            || auth.jwt_audience.trim().is_empty()
        {
            return Err(Box::new(keel_foundation::AppError::validation(
                "app.jwt requires auth.jwt_secret (>=32 bytes), auth.jwt_issuer and auth.jwt_audience",
            )));
        }
        let validation = keel_http::JwtValidationPolicy::strict(
            auth.jwt_issuer.clone(),
            auth.jwt_audience.clone(),
        );
        let mut keys: std::collections::BTreeMap<String, Vec<u8>> = auth
            .jwt_previous_keys
            .iter()
            .map(|(kid, key)| (kid.clone(), key.as_bytes().to_vec()))
            .collect();
        if keys.insert(auth.jwt_active_kid.clone(), secret).is_some() {
            return Err(Box::new(keel_foundation::AppError::validation(
                "auth.jwt_active_kid must not also appear in auth.jwt_previous_keys",
            )));
        }
        Some((
            auth.jwt_active_kid.clone(),
            keys,
            validation,
            auth.jwt_issuer.clone(),
            auth.jwt_audience.clone(),
        ))
    } else {
        None
    };

    // Wave 9 B-31: `[database].driver` selects the probe + fabric at boot.
    // `postgres` (the default) keeps today's path byte-identical; `mysql`
    // swaps in the kelson-mysql pool, runner and seed. Degraded boot (D-52)
    // is unchanged: unreachable + not required = in-memory stores.
    let pool: Option<adapters::database::mysql::DbPool> = match cfg.database() {
        Some(db) => {
            let probe = match cfg.database_driver() {
                keel_config::DatabaseDriver::Postgres => tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    adapters::database::postgres::create_pool(&db.url, db.max_connections),
                )
                .await
                .map(|r| r.map(adapters::database::mysql::DbPool::Postgres)),
                keel_config::DatabaseDriver::MySql => tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    adapters::database::mysql::create_pool(&db.url, db.max_connections),
                )
                .await
                .map(|r| r.map(adapters::database::mysql::DbPool::MySql)),
            };
            match probe {
                Ok(Ok(pool)) => {
                    if db.run_migrations {
                        match &pool {
                            adapters::database::mysql::DbPool::Postgres(p) => {
                                adapters::database::postgres::run_migrations(p, &root).await?;
                            }
                            adapters::database::mysql::DbPool::MySql(p) => {
                                adapters::database::mysql::run_migrations(p, &root).await?;
                            }
                        }
                    } else {
                        // The schema-version contract: a deployment that does
                        // not migrate at boot (the production posture) must
                        // REFUSE to serve against a schema the framework
                        // does not recognise. A stale schema is a refusal,
                        // not a warning: the traffic stops instead of
                        // corrupting the data.
                        match &pool {
                            adapters::database::mysql::DbPool::MySql(p) => {
                                adapters::database::mysql::assert_current(p, &root).await?;
                            }
                            adapters::database::mysql::DbPool::Postgres(p) => {
                                // MNC-031: the Postgres bridge carries the
                                // same contract as the MySQL blade — a stale
                                // schema refuses the boot on both drivers.
                                adapters::database::postgres::assert_current(p, &root).await?;
                            }
                        }
                    }
                    // Dev bootstrap: register/login assign the fixed dev tenant, so a fresh
                    // database needs its tenants row to exist (FK target for domain writes).
                    // Idempotent guarded insert keeps this re-runnable; failure only warns.
                    if matches!(env, Environment::Dev | Environment::Test) {
                        if let Ok(dev_tenant) = uuid::Uuid::parse_str(host::DEV_TENANT_UUID) {
                            let seeded = match &pool {
                                adapters::database::mysql::DbPool::Postgres(p) => {
                                    adapters::database::postgres::seed_tenant(
                                        p,
                                        dev_tenant,
                                        "dev",
                                        "Development Tenant",
                                    )
                                    .await
                                }
                                adapters::database::mysql::DbPool::MySql(p) => {
                                    adapters::database::mysql::seed_tenant(
                                        p,
                                        dev_tenant,
                                        "dev",
                                        "Development Tenant",
                                    )
                                    .await
                                }
                            };
                            if let Err(e) = seeded {
                                tracing::warn!(error = %e, "dev tenant seed failed");
                            }
                        }
                    }
                    Some(pool)
                }
                other => {
                    // KFA-006: the durable-store posture is derived from the
                    // ENVIRONMENT as well as the flag — staging/prod refuse a
                    // volatile fallback even when `[database].required` is
                    // absent (a silently non-durable deployment accepts
                    // writes it will lose while looking healthy).
                    if degraded_boot_refused(db.required, &env) {
                        eprintln!(
                            "boot refused: database required (env = {}) but unreachable ({other:?})",
                            env.as_str()
                        );
                        // MNC-036: `process::exit` runs no destructors, so the
                        // drain guard above would never fire. Flush the reason
                        // for the refusal before leaving, so the incident is
                        // visible in the operator's telemetry, not only on
                        // stderr.
                        telemetry_runtime.shutdown(std::time::Duration::from_secs(2));
                        std::process::exit(1);
                    }
                    tracing::warn!("database unreachable; booting degraded on in-memory backend");
                    None
                }
            }
        }
        None => None,
    };

    // KF09: JWT revocation lookups are part of authentication, not a best-
    // effort side channel. A production verifier MUST use the same durable
    // database selected for this host; process-local revocations are allowed
    // only for isolated development/test boot.
    let jwt = if let Some((active_kid, keys, validation, issuer, audience)) = jwt_config {
        let revocations: Arc<dyn keel_tokens::JwtRevocationStore> = match pool.as_ref() {
            Some(adapters::database::mysql::DbPool::Postgres(pg)) => Arc::new(
                adapters::database::postgres::PgJwtRevocationStore::new(pg.clone()),
            ),
            Some(adapters::database::mysql::DbPool::MySql(mysql)) => Arc::new(
                adapters::database::mysql::MySqlJwtRevocationStore::new(mysql.clone()),
            ),
            None if matches!(env, Environment::Dev | Environment::Test) => {
                tracing::warn!("JWT revocation is process-local in dev/test degraded boot");
                Arc::new(keel_tokens::InMemoryJwtRevocationStore::new())
            }
            None => return Err(Box::new(keel_foundation::AppError::validation(
                "app.jwt requires a durable database-backed JWT revocation store outside dev/test",
            ))),
        };
        let verifier = keel_http::JwtHs256::new_with_keyring(&active_kid, keys, validation)
            .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)?
            .with_revocation_store(revocations);
        tracing::info!(issuer = %issuer, audience = %audience, "strict JWT bearer interop enabled (HS256, durable revocation)");
        Some(Arc::new(verifier))
    } else {
        None
    };

    // Optional read replica: a SECOND pool from `[database].read_replica_url`.
    // The model store serves the reads that opt in (`ListOpts::replica_ok`)
    // from it; every other read and every write stays on the primary. A
    // missing or unreachable replica is NOT fatal — the store simply has no
    // read pool and every read stays on the primary.
    let read_pool: Option<adapters::database::mysql::DbPool> = read_replica_pool(&cfg).await;

    // Wave 1 route cache: a present artifact must match the current
    // manifests + middleware.toml (and module ABI) or boot is refused with a
    // pointer to `kelson route:cache`; absent artifact = live compile.
    let route_plans =
        graph_routes::route_cache_check(&root).map_err(|e| format!("route cache rejected: {e}"))?;
    // Wave 1 middleware model: middleware.toml at the discovery root (absent
    // file = builtin catalog); malformed files refuse boot (fail closed).
    let middleware_catalog = keel_http::MiddlewareCatalog::load(&root)
        .map_err(|e| format!("middleware catalog rejected: {e}"))?;
    // Wave 6 P3: the message catalog (`lang/<locale>.toml` at the discovery
    // root, `[i18n] paths`) — absent roots are empty catalogs, malformed
    // files or invalid locales refuse boot (the middleware.toml posture).
    let messages = Arc::new(
        keel_config::load_messages(&root, cfg.i18n())
            .map_err(|e| format!("message catalog rejected: {}", e.public_message))?,
    );

    let health = SystemHealth::new(
        pool.is_none(),
        if pool.is_none() {
            // B-31: driver-aware message; the postgres spelling (and the
            // default path) stays byte-identical to today.
            match cfg.database_driver() {
                keel_config::DatabaseDriver::MySql => "mysql unreachable or not configured",
                keel_config::DatabaseDriver::Postgres => "postgres unreachable or not configured",
            }
        } else {
            "ok"
        },
    );
    let secret = session_secret(&env, sessions_enabled)
        .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)?;
    let session_store: Arc<dyn keel_session::SessionStore> = match &pool {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => Arc::new(
            adapters::database::postgres::PgSessionStore::new(pool.clone()),
        ),
        Some(adapters::database::mysql::DbPool::MySql(pool)) => Arc::new(
            adapters::database::mysql::MySqlSessionStore::new(pool.clone()),
        ),
        None => keel_session::InMemorySessionStore::shared(),
    };
    // Wave 6 P5: the database-channel inbox store — durable driver when
    // reachable, in-memory otherwise (D-52, the session-store posture).
    // Built before the providers so the notify hub and the HTTP feed share
    // ONE instance.
    let notification_store: Arc<dyn keel_notifications::NotificationStore> = match &pool {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => Arc::new(
            adapters::database::postgres::PgNotificationStore::new(pool.clone()),
        ),
        Some(adapters::database::mysql::DbPool::MySql(pool)) => Arc::new(
            adapters::database::mysql::MySqlNotificationStore::new(pool.clone()),
        ),
        None => Arc::new(keel_notifications::InMemoryNotificationStore::new()),
    };
    // KF13: notification business events publish to the canonical local
    // job-intent outbox; the worker materializes them into its job store.
    // Wave 6 P8: the SAME store instance doubles as the `/metrics` queue
    // census view (admin trait) — depth/age/finished, snapshot per scrape.
    // Wave 6 P9: and as the batch-operations store next to the durable
    // batch ledger (B-32) the batch endpoints read.
    let (notification_queue, queue_stats, batch_ledger) = match &pool {
        Some(driver) => {
            // The def registration is driver-independent; each arm builds the
            // ONE concrete store so it can be coerced to both `JobStore` and
            // `JobStoreAdmin` from the same instance.
            let registry = || {
                let mut registry = keel_jobs::JobRegistry::new();
                registry
                    .register(keel_jobs::JobDef::new(
                        keel_notifications::NOTIFICATION_SEND_JOB,
                    ))
                    .expect("notification.send def registers");
                Arc::new(registry)
            };
            match driver {
                adapters::database::mysql::DbPool::Postgres(pool) => {
                    let store =
                        Arc::new(adapters::database::postgres::PgJobStore::new(pool.clone()));
                    let outbox = adapters::database::postgres::PgOutboxStorage::new(
                        pool.clone(),
                        adapters::database::OutboxAccessScope::Platform,
                    )
                    .map_err(|_| {
                        Box::new(keel_foundation::AppError::internal(
                            "PostgreSQL notification job outbox could not be initialized",
                        )) as Box<dyn std::error::Error>
                    })?;
                    (
                        Some((
                            adapters::job_intent::JobIntentPublisher::new(Arc::new(outbox)),
                            registry(),
                        )),
                        Some(store as Arc<dyn keel_jobs::JobStoreAdmin>),
                        Some(Arc::new(adapters::database::postgres::PgBatchLedger::new(
                            pool.clone(),
                        ))
                            as Arc<dyn keel_jobs::BatchLedger>),
                    )
                }
                adapters::database::mysql::DbPool::MySql(pool) => {
                    let store =
                        Arc::new(adapters::database::mysql::MySqlJobStore::new(pool.clone()));
                    let outbox = adapters::database::mysql::MySqlOutboxStorage::new(
                        pool.clone(),
                        adapters::database::OutboxAccessScope::Platform,
                    )
                    .map_err(|_| {
                        Box::new(keel_foundation::AppError::internal(
                            "MySQL notification job outbox could not be initialized",
                        )) as Box<dyn std::error::Error>
                    })?;
                    (
                        Some((
                            adapters::job_intent::JobIntentPublisher::new(Arc::new(outbox)),
                            registry(),
                        )),
                        Some(store as Arc<dyn keel_jobs::JobStoreAdmin>),
                        Some(Arc::new(adapters::database::mysql::MySqlBatchLedger::new(
                            pool.clone(),
                        ))
                            as Arc<dyn keel_jobs::BatchLedger>),
                    )
                }
            }
        }
        None => (None, None, None),
    };

    let mut host = ApplicationHost::builder();
    // Wave 2 error rendering: one registry per boot, published to every
    // module provider (Foundation phase) and read by the dispatch edge.
    let error_renders = Arc::new(keel_http::ErrorRenderRegistry::new());
    // Wave 8 ADR 0007: content-negotiation refusals are protocol-fixed at
    // HTTP 406 (the Validation category default would be 422).
    error_renders.set_status(
        keel_foundation::codes::NOT_ACCEPTABLE,
        axum::http::StatusCode::NOT_ACCEPTABLE,
    );
    // Wave 9 B-30: fuel exhaustion is a resource failure that behaves like
    // a timeout — pinned to 503 SERVICE UNAVAILABLE (the ResourceExhausted
    // category default would be 429 rate-limit, which misattributes a
    // plugin bug to the caller).
    error_renders.set_status(
        keel_foundation::codes::WASM_FUEL,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    // Wave M2: saturation and wall-clock expiry are the same kind of
    // failure — a sandbox budget of our own plugin ran out — so they take
    // the same status. Without these pins both would serve 429, telling the
    // client it was rate limited when the plugin's slot or clock was the
    // thing that ran out.
    error_renders.set_status(
        keel_foundation::codes::WASM_SATURATED,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    error_renders.set_status(
        keel_foundation::codes::WASM_DEADLINE,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    // Wave M2: lifecycle refusal (draining/drained plugin) is a service
    // availability signal — the plugin exists but is retiring. Same 503 posture
    // as fuel/deadline/saturation: a sandbox budget of our own plugin ran out.
    error_renders.set_status(
        keel_foundation::codes::WASM_LIFECYCLE,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    // Wave 20 (ADR 0033): the fourth sandbox meter — linear memory — is the
    // same kind of failure as fuel and the deadline (our plugin ran out of a
    // reviewed budget), so it serves the same 503 rather than the
    // ResourceExhausted default of 429.
    error_renders.set_status(
        keel_foundation::codes::WASM_MEMORY,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    host.add_adapter(Box::new(host::ErrorRenderProvider {
        registry: error_renders.clone(),
    }));
    // Wave 2 terminating hooks: same pattern — one registry per boot that
    // module providers extend from Provider::init; the edge layer runs it.
    let terminating = Arc::new(crate::edge::TerminatingHooks::new());
    host.add_adapter(Box::new(host::TerminatingProvider {
        hooks: terminating.clone(),
    }));
    // Sentinel runtime is adopted, not rebuilt, by the provider.
    host.add_adapter(Box::new(
        keel_observability::ObservabilityProvider::from_runtime(telemetry_runtime.clone()),
    ));
    // The cache driver is CHOSEN BY CONFIGURATION through the driver
    // registry: `[cache] driver` selects it (memory | redis), and the
    // registry carries the capability manifest the deployment can ask about
    // (is the cache shared across the instances?). The selection used to be
    // an implicit environment variable read here, with no way to see which
    // driver was active.
    //
    // A driver is a RECIPE: it is BUILT when the configuration selects it,
    // so a deployment that runs on the local cache never opens a
    // connection to the shared one. The registry also carries the RUNTIME
    // holder, so a later configuration reload swaps the active driver
    // under the running service - the infrastructure changes without a
    // rebuild and without a restart.
    let redis_url = cfg
        .cache()
        .redis_url
        .clone()
        .or_else(|| std::env::var("REDIS_URL").ok());
    let mut cache_registry = keel_caching::CacheDriverRegistry::new();
    cache_registry.register(keel_caching::CacheDriver::with_builder(
        "memory",
        keel_caching::CacheCapabilities::process_local(4_096),
        || {
            let store: Arc<dyn keel_caching::CachePort> =
                crate::memory_cache::MemoryCache::shared(4_096);
            Ok(store)
        },
    ));
    if let Some(_url) = redis_url.clone() {
        cache_registry.register(keel_caching::CacheDriver::with_builder(
            "redis",
            keel_caching::CacheCapabilities::shared(),
            move || {
                Err(keel_foundation::AppError::validation(
                    "the cache driver `redis` is unwired in standalone demo host",
                ))
            },
        ));
    }
    // The configured driver is activated: the activation builds it and
    // installs it in the runtime holder.
    let configured_driver = match cfg.cache().driver {
        keel_config::CacheDriver::Memory => "memory",
        keel_config::CacheDriver::Redis => {
            // The shared driver NEEDS its endpoint: a deployment that
            // selected it and gave no URL is refused rather than silently
            // served a process-local cache.
            if redis_url.is_none() {
                return Err(
                    "the cache driver is `redis` but no endpoint was configured \
                     ([cache].redis_url or KEEL_CACHE_REDIS_URL)"
                        .to_string()
                        .into(),
                );
            }
            "redis"
        }
    };
    cache_registry.activate(configured_driver).map_err(|e| {
        format!(
            "the cache driver `{configured_driver}` could not be activated: {}",
            e.public_message
        )
    })?;
    let cache_registry = Arc::new(cache_registry);
    tracing::info!(
        driver = %cache_registry
            .active()
            .map_err(|e| e.public_message)?
            .map(|d| d.name().to_string())
            .unwrap_or_default(),
        shared = cache_registry.active_is_shared().unwrap_or(false),
        "cache backend: the configured driver"
    );

    // KF09: one cross-process limiter protects admission, named route groups
    // and credential endpoints. Redis is explicitly provisioned through
    // KEEL_RATE_LIMIT_REDIS_URL (or the shared REDIS_URL fallback). Staging
    // and production refuse to boot without it; they never silently downgrade
    // to process-local throttling.
    let rate_limit_url = std::env::var("KEEL_RATE_LIMIT_REDIS_URL")
        .ok()
        .or_else(|| redis_url.clone());
    let rate_limit_store: Arc<dyn keel_http::RateLimitStore> = match rate_limit_url {
        Some(url) => Arc::new(
            adapters::RedisRateLimitStore::new(&url)
                .await
                .map_err(|error| {
                    format!(
                        "shared rate-limit backend could not be initialized: {}",
                        error.public_message
                    )
                })?,
        ),
        None if cfg.app().env.is_prod() || matches!(cfg.app().env, Environment::Staging) => {
            return Err("Staging/Prod requires KEEL_RATE_LIMIT_REDIS_URL or REDIS_URL; refusing process-local authentication throttling".into());
        }
        None => Arc::new(keel_http::InMemoryRateLimitStore::new(
            keel_http::RateLimitConfig::default(),
        )),
    };
    // One exact Arc is injected into admission, named route middleware and
    // credential handlers in every environment. Only the backend differs:
    // Redis in Staging/Prod, bounded process-local memory in Dev/Test.
    let throttle_store = rate_limit_store.clone();

    // S10 B-17: process metrics registry (recording is unconditional; the
    // /metrics route checks the `app.metrics` flag before answering).
    let metrics = Arc::new(keel_metrics::MetricsRegistry::new(4096));
    let booted_at = std::time::Instant::now();

    // Wave 2 views: engine built from the `[views]` section. Roots and the
    // compiled cache resolve against the workspace root, so the same templates
    // are served regardless of the cwd the host was started from. The
    // `@asset("...")` URL helper is registered here (once per engine) so
    // templates see production behaviour in every harness too. Built BEFORE
    // the providers (Wave 6 P5): the platform phase wires the engine into
    // the notify hub for notification HTML mail bodies.
    let assets = load_asset_manifest(&root.join("public"));
    let mut views_cfg = views_config(cfg.views(), &root, env.as_str());
    // Wave 8 ADR 0009: the platform-shipped view root (dashboard/ops.html
    // + partials) rides LAST, so an app's own `dashboard/ops.html` in any
    // `[views] paths` entry wins. The dev configs now also name it in
    // `[views].paths` (MVA-001: one roots truth shared with the CLI), so
    // this push only fills the gap for configs that do not — deduped to
    // keep the boot's path list exactly equal to the CLI's.
    let builtin = crate::dashboard::builtin_views_root();
    if !views_cfg.paths.contains(&builtin) {
        views_cfg.paths.push(builtin);
    }
    let views_engine = keel_views::ViewsEngine::new(views_cfg);
    for missing in views_engine.missing_roots() {
        tracing::warn!(
            root = %missing.display(),
            "configured view root does not exist — views cannot resolve from it (MVA-001)"
        );
    }
    install_view_registry(&views_engine);
    register_asset_directive(&views_engine, assets.clone());
    // Wave 8 B-25: indexed packages register their view roots (no copy —
    // the namespace resolves into the package directory).
    register_package_view_namespaces(&root, &views_engine);
    let views = Some(Arc::new(views_engine));

    host.add_adapter(Box::new(ConfigProvider {
        config: cfg.clone(),
        health: health.clone(),
    }));
    // KF10.10: host context attestation is a boot dependency, not a route
    // option. Staging/Production load the signer and a dedicated PostgreSQL
    // replay database credential from protected file secrets; the replay
    // connection is intentionally separate from the application pool.
    let host_secrets = host_secret_provider(&cfg.app().env)?;
    let context_security = crate::context_security::HostContextSecurity::bootstrap(
        &cfg.app().env,
        host_secrets.as_ref(),
    )
    .await?;
    let context_replay_pruner = context_security.start_replay_pruner();
    let mysql_tenant_secret_provider =
        if matches!(cfg.database_driver(), keel_config::DatabaseDriver::MySql) {
            Some(host_secrets.clone())
        } else {
            None
        };
    let mysql_tenant_pool_max_connections =
        if matches!(cfg.database_driver(), keel_config::DatabaseDriver::MySql) {
            mysql_tenant_pool_max_connections()?
        } else {
            4
        };
    host.add_adapter(Box::new(KernelProvider {
        pool: pool.clone(),
        mysql_tenant_pools: adapters::database::mysql::MySqlTenantPoolRegistry::new(),
        mysql_control_database_url: cfg
            .database()
            .map(|database| database.url.clone())
            .unwrap_or_default(),
        mysql_migration_root: adapters::database::mysql::tenant_migrations::workspace_shipment_root(
            &root,
        ),
        mysql_secret_provider: mysql_tenant_secret_provider,
        mysql_tenant_pool_max_connections,
        context_verifier: context_security.verifier.clone(),
        env: cfg.app().env.clone(),
        feature_revision: boot_snapshot.revision,
        module_revision: keel_foundation::ModuleRevision(1),
    }));
    host.add_adapter(Box::new(PlatformProvider {
        cache_registry: Arc::clone(&cache_registry),

        messages: messages.clone(),
        notifications: notification_store.clone(),
        views: views.clone(),
        notification_queue,
    }));
    host.add_adapter(Box::new(FeatureFlagsProvider {
        registry: flags_registry,
        store: flags_store,
    }));
    host.add_adapter(Box::new(IdentityProvider {
        pool: pool.clone(),
        env: cfg.app().env.clone(),
    }));
    host.add_adapter(Box::new(host::DelegationAuthorityProvider {
        pool: pool.clone(),
        env: cfg.app().env.clone(),
    }));
    host.add_adapter(Box::new(StorageProvider {
        root: root.clone(),
        disks: cfg.storage().clone(),
    }));
    host.add_adapter(Box::new(PersistenceProvider {
        pool: pool.clone(),
        read_pool: read_pool.clone(),
        // MNC-019: the PHI master key derives from this (purpose label
        // `phi.v1`); prod already refused an empty or placeholder key.
        app_key: cfg.app().key.clone(),
    }));
    if sessions_enabled {
        host.add_adapter(Box::new(SessionsProvider {
            secret: secret.clone(),
            store: session_store,
        }));
    }
    if realtime_enabled {
        host.add_adapter(Box::new(RealtimeProvider));
    }
    // Modules phase: domain module first (registers its handler bundle), then
    // the demo provider assembles the CommandBus from every registered bundle.
    host.add_adapter(Box::new(keel_appointments_contract::ModuleProvider::new()));
    // Wave 8 P5 (B-21): the OAuth2 module registers its own handler bundle
    // (distinct newtype slot) BEFORE the bus assembly below.
    host.add_adapter(Box::new(keel_oauth2_contract::ModuleProvider::new()));
    // Orders & Invoicing module:
    host.add_adapter(Box::new(keel_orders_contract::ModuleProvider::new()));
    // Wave 9 B-30: WASM plugins load BEFORE boot (fail-closed: compile,
    // link, ABI, capability and manifest-drift failures refuse the boot
    // outright). The provider then only publishes the bundle for the bus
    // assembly below — dependency edges keep the assembly strictly after it.
    let wasm_bundle = load_wasm_plugins_for_environment(&root, &env)?;
    // C3 / MNC-037: the boot generation set the promote reloader and the
    // activation edge share. The provider records what boot prepared and
    // installs the stores a promoted generation will be wired to.
    let wasm_runtime = std::sync::Arc::new(crate::wasm_runtime::WasmRuntime::new(root.clone()));
    host.add_adapter(Box::new(host::WasmModulesProvider {
        bundle: wasm_bundle,
        runtime: std::sync::Arc::clone(&wasm_runtime),
    }));
    host.add_adapter(Box::new(DemoModuleProvider {
        dev_snapshot: matches!(env, Environment::Dev | Environment::Test),
    }));
    let host = host
        .boot()
        .await
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    *health.services.lock().unwrap() = host.registry().service_names();
    tracing::info!(services = ?host.registry().service_names(), "kelson-demo booted");

    // Platform graph compile is a BOOT GATE (parity with `kelson check`): a
    // broken manifest never produces a serving edge (S7 C1). It runs AFTER
    // provider boot on purpose (Wave 4 Phase 4): module providers register
    // their custom validation rules from `Provider::init`, and the
    // GRAPH-RULE-UNKNOWN gate consults that registry — compiling before
    // boot would refuse every manifest that names a legitimately
    // registered rule.
    let graph =
        graph_routes::compile_graph(&root).map_err(|e| format!("platform graph rejected: {e}"))?;
    tracing::info!(
        modules = graph.modules.len(),
        routes = graph.modules.iter().map(|m| m.routes.len()).sum::<usize>(),
        "platform graph compiled"
    );
    // W13 (ADR 0027 / T7): a present Application Plan must equal the plan this
    // graph derives now; any module, route or service drift refuses boot with
    // a pointer to `kelson plan:cache`. Absent artifact = live derivation.
    graph_routes::plan_pin_check(&root, &graph, &middleware_catalog)
        .map_err(|e| format!("application plan rejected: {e}"))?;
    // W18 (ADR 0031): the booted host serves the plan this boot acts on. It
    // is attached here, after provider boot, because the graph gate consults
    // the rule registry providers populate during `init` (Wave 4 Phase 4) -
    // a host that demanded a compiled plan before boot would weaken that gate.
    let boot_plan = keel_registry::ApplicationPlan::from_graph(&graph, &middleware_catalog)
        .map_err(|violations| {
            format!(
                "application plan rejected: {}",
                violations
                    .iter()
                    .map(|v| format!("{}: {}", v.code, v.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })?;
    // The graph can only be compiled after module providers have populated
    // their validation registries. Close the final plan against the executable
    // CommandBus now, before publishing the plan or opening ingress. This catches
    // both missing handlers and stale/undeclared handlers at the real boot edge.
    let boot_bus = host
        .registry()
        .get::<keel_command::CommandBus>()
        .map_err(|error| format!("command bus unavailable at graph closure: {error}"))?;
    let declared_operations: Vec<keel_command::DeclaredService> = boot_plan
        .services_with_versions()
        .into_iter()
        .map(|(service, version)| keel_command::DeclaredService {
            qualified: service.qualified.clone(),
            profile: service.profile,
            version: version.map(str::to_string),
        })
        .collect();
    boot_bus
        .validate_declared_operations(&declared_operations)
        .map_err(|error| format!("application plan/handler closure rejected: {error}"))?;
    // Publish the host plan only after executable operation closure succeeds.
    host.attach_plan(boot_plan);
    // S-10: the routes are the commands. Everything the graph declared on a
    // mutating verb is bindable via `@command`; read-only verbs are not.
    if let Some(engine) = views.as_ref() {
        crate::install_command_registry(engine, &graph);
        // MVA-005: every manifest `view_model` must resolve to a registered
        // binding here, before a single request is served.
        crate::verify_declared_view_models(engine, &graph).map_err(Box::new)?;
    }

    let bus = host
        .registry()
        .get::<keel_command::CommandBus>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    let tokens = host
        .registry()
        .get::<keel_tokens::TokenService>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    let policy = host
        .registry()
        .get::<keel_policy::PolicyEngine>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    let principals = host
        .registry()
        .get::<PrincipalStoreRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let credentials = host
        .registry()
        .get::<CredentialStoreRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let memberships = host
        .registry()
        .get::<MembershipStoreRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let authorization_hydrator = host
        .registry()
        .get::<host::AuthorizationSnapshotHydratorRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let storage = host
        .registry()
        .get::<StorageRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let disks = host
        .registry()
        .get::<DiskRegistryRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let sessions_mw = if sessions_enabled {
        let manager = host
            .registry()
            .get::<keel_session::SessionManager>()
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
        Some(Arc::new(
            keel_http::SessionMiddleware::new(manager, secret.clone())
                .with_secure(env.is_prod() || terminating_proxy)
                .with_cookie_ttl_secs(28_800),
        ))
    } else {
        None
    };

    // A module's declared capability catalog is NOT a principal's grant set.
    // Production and staging receive an empty boot-time compatibility vector;
    // the request authorization snapshot is loaded from the durable
    // per-principal direct/role grant store and is rehydrated on identity use.
    // Dev/Test retain the broad fixture catalog for integration tests only.
    let granted_capabilities: Vec<String> = if matches!(env, Environment::Dev | Environment::Test) {
        graph
            .modules
            .iter()
            .flat_map(|m| {
                // `module.<name>` is the per-tenant activation grant the
                // fixture activates: a Dev/Test tenant has every shipped module
                // enabled, which is exactly what the fixture stands in for.
                std::iter::once(format!("module.{}", m.name()))
                    .chain(m.capabilities.keys().map(|c| format!("{}.{}", m.name(), c)))
            })
            .chain(
                notification_routes::FRAMEWORK_CAPABILITIES
                    .iter()
                    .map(|c| (*c).to_string()),
            )
            .collect()
    } else {
        tracing::warn!(
            "production/staging capability snapshots are empty until durable per-principal grants are provisioned"
        );
        Vec::new()
    };
    let route_inventory = graph_routes::route_inventory(&graph);
    // Dev/test convenience tenant (host's stable dev uuid); prod requires an
    // explicit tenant on register/login until tenant resolution lands.
    let default_tenant_id = if matches!(env, Environment::Dev | Environment::Test) {
        Some(TenantId::from_uuid(
            uuid::Uuid::parse_str(host::DEV_TENANT_UUID).expect("static uuid"),
        ))
    } else {
        None
    };
    let registration_open = matches!(env, Environment::Dev | Environment::Test)
        || std::env::var("KEEL_ALLOW_REGISTER")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
    // MNC-043/D24: resolve the ops-plane hatches once, here. Reading the
    // environment per request made the posture unobservable at boot and let
    // any later env mutation change authorization mid-flight.
    let ops_metrics_public = ops_public_flag("OPS_METRICS_PUBLIC", false);
    let ops_meta_public = ops_public_flag("OPS_META_PUBLIC", false);
    let ops_status_public = ops_public_flag("OPS_STATUS_PUBLIC", true);

    // Wave 1 boot gates (fail closed, collect-all): every route's middleware
    // entries must resolve against the catalog, and every bound model must
    // have a resolver registered in route.bindings (modules register them
    // during boot). Violations refuse boot with all codes listed.
    let route_bindings = host
        .registry()
        .get::<keel_models::RouteBindingsRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    // Wave 4 Phase 4: model.probes — row probes for the `unique`/`exists`
    // validation rules (modules register one per model during boot).
    let probes = host
        .registry()
        .get::<keel_models::ProbeRegistryRef>()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        .0
        .clone();
    let mut gate_violations = keel_registry::middleware_violations(&graph, &middleware_catalog);
    gate_violations.extend(keel_registry::binding_resolver_violations(
        &graph,
        &route_bindings.models(),
    ));
    if !gate_violations.is_empty() {
        let report = gate_violations
            .iter()
            .map(|v| format!("{}: {}", v.code, v.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!("platform graph rejected by boot gates: {report}").into());
    }

    // Wave 2 static assets (19-PARITY "Static assets"): `public/` answers
    // real files through the router fallback installed below. The directory
    // is allowed to be missing (dev before the first build) — the resolver
    // then misses every request and unmatched paths render the not-found.
    let static_files = Some(Arc::new(keel_http::StaticFiles::new(root.join("public"))));

    // Wave 7 P6 signed-URL TTL bounds (19-PARITY "over-bound →
    // boot-refusing config error"): a `max_ttl_secs` above the hard ceiling
    // refuses boot here, before anything can mint — the validated bound then
    // binds the gate below (`sign_once` refuses any TTL above it).
    let signed_ttl_bound =
        signed_url_max_ttl_secs(cfg.security()).map_err(|error| error.public_message)?;

    // Wave 2 signed URLs (19-PARITY "URL generation"): the `signed`
    // middleware builtin verifies links through this gate. An empty
    // application key leaves no trustworthy secret, so the gate stays off
    // and every route declaring `signed` refuses (fail-closed 500) instead
    // of accepting an unsigned link.
    let signed_urls = if cfg.app().key.is_empty() {
        tracing::warn!(
            "app.key is empty; routes declaring `signed` will refuse requests (fail-closed)"
        );
        None
    } else {
        Some(Arc::new(
            keel_http::SignedGate::new(
                keel_http::derive_signed_key(&cfg.app().key),
                tokens.clone(),
            )
            .with_max_ttl(signed_ttl_bound),
        ))
    };

    // Wave 2 subdomain tenancy (19-PARITY route host matching): the host
    // gate resolves a subdomain's tenant here and feeds it into tenant
    // resolution. The registry is the in-memory control-plane port until
    // the kelson-postgres `tenants` adapter lands; Dev/Test get the seeded
    // dev tenant the database bootstrap writes, so `subdomain = "dev"`
    // resolves out of the box. Unknown slugs fall back to the default
    // tenant (the host match itself still applies).
    let tenant_store = Arc::new(keel_tenancy::InMemoryTenantStore::new());
    if matches!(env, Environment::Dev | Environment::Test) {
        if let Ok(dev_id) = uuid::Uuid::parse_str(host::DEV_TENANT_UUID) {
            use keel_tenancy::TenantStore as _;
            let seeded = tenant_store.upsert(keel_tenancy::TenantRecord {
                id: TenantId::from_uuid(dev_id),
                slug: "dev".into(),
                name: "Development Tenant".into(),
                plan: "standard".into(),
                status: keel_tenancy::TenantStatus::Active,
                region: "in".into(),
                capabilities: std::collections::BTreeSet::new(),
                locale: None,
                created_at: time::OffsetDateTime::now_utc(),
                revision: keel_foundation::TenantRevision(1),
            });
            if let Err(error) = seeded {
                tracing::warn!(%error, "dev tenant not registered for subdomain resolution");
            }
        }
    }
    let tenants = Some(Arc::new(keel_tenancy::TenantService::new(tenant_store)));

    // Wave 7 P5: refuse boot on out-of-range `[identity]` factors — a typo
    // must not surface halfway through the first register or login.
    password_params_from(cfg.identity())
        .to_argon2()
        .map_err(|error| error.public_message)?;

    // MVA-007 + MVA-008: the runtime's own MVVC consumers. The read-model
    // registry registers the `appointments_daily` def always and installs
    // its projection store only when this boot has a model backend (a
    // backend-less boot keeps the declaration and the report page refuses
    // honestly). The live edge hosts the waiting-room session over the SAME
    // views engine the request path renders through — `None` without views
    // (no engine to re-render a live state through), and its transports
    // only mount when `app.realtime` is on (dev/test rule; prod opt-in).
    let read_models = Arc::new(crate::mvvc_pages::demo_read_models(
        host.registry()
            .get::<keel_models::ModelStoreRef>()
            .ok()
            .map(|store| store.0.clone()),
        // MNC-012's third fix: a pool-backed boot installs the dialect's SQL
        // read-model store (the vetted projection over `appointments_daily`);
        // a pool-less boot passes None and the registry names the degrade.
        match &pool {
            Some(adapters::database::mysql::DbPool::Postgres(p)) => Some(Arc::new(
                adapters::database::postgres::PostgresReadModelStore::new(p.clone()),
            )),
            Some(adapters::database::mysql::DbPool::MySql(p)) => {
                // The shared control-plane pool has no approved global
                // projection. Tenant read models require a request-bound
                // MySqlTenantPoolHandle; this adapter intentionally refuses.
                Some(Arc::new(
                    adapters::database::mysql::MySqlControlPlaneReadModelStore::new(p.clone()),
                ))
            }
            None => None,
        },
    ));
    let live = views
        .as_ref()
        .map(|engine| Arc::new(crate::mvvc_live::LiveEdge::new(engine.clone())));

    let state = routes::AppState {
        bus: Arc::new(routes::DispatchBus::new(
            bus,
            context_security.issuer.clone(),
            principals.clone(),
            memberships.clone(),
        )),
        health: health.clone(),
        modules: host.modules_shared(),
        env,
        // MNC-004: parsed once here; the same set drives the admission
        // pipeline AND the credential throttle (login/register/confirm), so
        // both bucket clients identically and X-Forwarded-For is only ever
        // honoured through the declared proxy ranges.
        trusted_proxies: keel_http::TrustedProxies::parse(&platform_cfg.http.trusted_proxies)
            .map_err(|e| format!("[http.trusted_proxies]: {e}"))?,
        // Phase 3 (§4.3): shared cell — the FlagsReloader subscriber swaps
        // the ambient set in place; readers take a cheap read lock.
        flags: Arc::new(std::sync::RwLock::new(enabled_flags)),
        tokens,
        sessions: sessions_mw,
        principals,
        credentials,
        memberships,
        policy,
        authorization_hydrator: Some(authorization_hydrator),
        granted_capabilities,
        default_tenant_id,
        registration_open,
        ops_metrics_public,
        ops_meta_public,
        ops_status_public,
        require_verified_email: cfg.app().require_verified_email,
        confirm_timeout_secs: cfg.auth().confirm_timeout_secs,
        jwt,
        body_limit: 1024 * 1024,
        storage,
        disks,
        notifications: notification_store,
        mail: crate::mail::port_from(cfg.mail()).map_err(|error| error.public_message)?,
        uploads: crate::upload_routes::UploadPolicy::from_config(cfg.files()),
        // Row 20: identity + generation + digest for `/__runtime/status`.
        runtime: crate::runtime_status::boot_status(&root, &platform_cfg),
        // C3 / MNC-037: modules promoted at runtime land here.
        wasm: std::sync::Arc::clone(&wasm_runtime),
        channels: broadcast_routes::resolve_channels(&graph),
        presence: Arc::new(keel_realtime::PresenceHub::new()),
        queue: queue_stats,
        batches: batch_ledger,
        // Wave 8 ADR 0009: schedules register programmatically (the worker
        // process owns the registry — docs/13), so the API holds none; the
        // traces handle points at the SAME file plane the engine saves to
        // and `kelson inspect` reads (`storage/framework/traces`).
        schedule: None,
        traces: Some(Arc::new(keel_execution::FileTraceStore::standard(&root))),
        route_inventory,
        middleware_catalog,
        route_bindings,
        probes,
        throttle_store: throttle_store.clone(),
        // Phase 3 (§4.2): hot-swappable plans cell — written by the
        // RouteReloader subscriber, read once per bundle build.
        route_plans: Arc::new(std::sync::RwLock::new(route_plans.map(Arc::new))),
        metrics: metrics.clone(),
        booted_at,
        dashboard_enabled,
        telemetry: Some(telemetry_runtime.clone()),
        views,
        read_models,
        live,
        messages,
        error_renders,
        debug: cfg.app().debug,
        problem_json: cfg.http().problem_json,
        cookie_cipher: cookie_cipher(cfg.http().encrypt_cookies, &cfg.app().key)
            .map_err(|error| error.public_message)?,
        terminating,
        signed_urls,
        tenants,
        static_files,
        assets,
        security_headers: security_headers_from(cfg.security()),
        password_params: password_params_from(cfg.identity()),
        dummy_hash: Arc::new(std::sync::OnceLock::new()),
        password_policy: password_policy_from(&cfg.auth().password_policy),
        csrf: csrf_guard_from(cfg.security()),
    };

    // B-29: `kelson shell` — interactive console over the booted graph. Same
    // production boot (pool, host, flag snapshot, graph gate); the REPL runs
    // under the principal you log in as, and no listener is opened.
    if shell_mode {
        let result = shell::run(state, &graph).await;
        telemetry_runtime.shutdown(std::time::Duration::from_secs(5));
        return result;
    }

    // Wave 3 Phase 6: `kelson model:prune` — sweep every registered prunable
    // model through the store in `--chunk`-sized pages, print per-model
    // counts, exit (same production boot as `--shell`; no listener opens).
    // An empty registry reports "none" — the `schedule:list` posture.
    // `--tenant <uuid>` scopes the sweep; without it tenant-scoped models
    // match no rows (documented: sweep the tenants individually).
    if prune_mode {
        let registry = host
            .registry()
            .get::<keel_models::PruneRegistryRef>()
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
            .0
            .clone();
        let store = host
            .registry()
            .get::<keel_models::ModelStoreRef>()
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
        let results = registry.sweep(&*store.0, prune_tenant, prune_chunk)?;
        if results.is_empty() {
            println!("kelson model:prune: none (no prunable models registered)");
        } else {
            for (model, count) in &results {
                println!("kelson model:prune: {model} purged {count} row(s)");
            }
        }
        telemetry_runtime.shutdown(std::time::Duration::from_secs(5));
        return Ok(());
    }

    // Wave 5 Phase 7: `kelson call` — one-shot dispatch of a routes/console.toml
    // command through the CommandBus under the operator principal (same boot
    // as `--shell`; the JSON result owns stdout, failures go to stderr with a
    // non-zero exit so scripts can branch on capability denial).
    if call_mode {
        let result = call::run(call::CallRequest {
            state: &state,
            graph: &graph,
            name: &call_name,
            input: call_input.as_deref(),
            principal: call_principal.as_deref(),
            tenant: call_tenant.as_deref(),
        })
        .await;
        telemetry_runtime.shutdown(std::time::Duration::from_secs(5));
        if let Err(message) = result {
            eprintln!("kelson call: {message}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Edge surface: platform routes + auth + uploads. The GRAPH segment
    // (module routes + the `public/` static fallback) moves into a
    // swappable bundle behind the router's fallback: Phase 3 hot reload
    // (target-arch §4.2) rebuilds the bundle from a fresh route-cache
    // artifact and swaps the `Arc`, so a route/config change lands without
    // a restart while in-flight requests keep the bundle they loaded. The
    // merged platform/auth/realtime sets stay path-disjoint from graph
    // routes (axum's merge panic guaranteed that in the previous flat
    // layout), and the fallback still runs only after every static route
    // misses — precedence and the not-found path are unchanged.
    let graph = Arc::new(graph);
    let bundle_cell = hot_reload::new_bundle(hot_reload::build_graph_bundle(&state, &graph));
    // The realtime transports are mounted INSIDE `routes::router` (MVA-008:
    // flag AND live edge present). Merging them here as well registers
    // `GET /realtime/sse` twice and panics the boot with axum's overlapping
    // route error — keep the single mount in routes.rs.
    let router = routes::router(state.clone())
        .merge(auth_routes::router(state.clone()))
        .merge(upload_routes::router(state.clone()))
        .merge(telemetry_routes::router(state.clone()))
        .merge(routes::module_routes::router(state.clone()))
        .merge(notification_routes::router(state.clone()))
        .merge(broadcast_routes::router(state.clone()))
        .merge(batch_routes::router(state.clone()));
    // Graph routes + static assets serve THROUGH the cell: the static
    // fallback moved INSIDE the bundle (graph first, static as ITS
    // fallback — the same relative position as before), and this outer
    // fallback dispatches into the bundle's current revision.
    let router = router.fallback_service(hot_reload::SwappableGraphRoutes {
        cell: bundle_cell.clone(),
    });
    // Sentinel context propagation (S5): build the per-request TelemetryContext
    // from the inbound traceparent (or a fresh root) joined to the admission
    // request id; handlers read it from extensions (never hand-crafted).
    let router = router.layer(axum::middleware::from_fn(
        telemetry_routes::telemetry_context,
    ));
    // This layer must sit INSIDE SessionMiddleware so the middleware has
    // already attached ResolvedSession before active principal/membership
    // checks run. It protects handlers that read session extensions directly.
    let router = router.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        routes::live_session_authority,
    ));

    // Session middleware runs INSIDE admission (after rate-limit), as planned.
    let router = if let Some(mw) = &state.sessions {
        (**mw).clone().apply(router)
    } else {
        router
    };

    // Admission pipeline (S2 item 25): request-id -> trace -> body-limit ->
    // CORS -> maintenance -> rate-limit -> router.
    let cors_cfg = platform_cfg
        .security
        .cors
        .as_ref()
        .map(|c| keel_http::CorsConfig {
            allow_origins: c.allow_origins.clone(),
            allow_methods: c.allow_methods.clone(),
            allow_headers: c.allow_headers.clone(),
            expose_headers: c.expose_headers.clone(),
            max_age_secs: c.max_age_secs,
            allow_credentials: c.allow_credentials,
        })
        .unwrap_or_default();
    let admission = keel_http::Admission {
        maintenance: keel_http::MaintenanceGuard::file(&root),
        cors: cors_cfg,
        trusted_proxies: state.trusted_proxies.clone(),
        rate_limit_store: Some(rate_limit_store.clone()),
        request_timeout,
        ..Default::default()
    };
    let app = admission.apply(router);
    // Wave 7 P7: CSRF is no longer an opt-in global layer (the `KEEL_CSRF`
    // env gate is gone — no flag, no env). `graph_router` attaches the
    // double-submit guard per web-plane route, default-on with the
    // deployment's `[security.csrf]` skip paths; the api plane attaches
    // nothing and stays token-authenticated. Rejections still render with
    // the request-id/trace envelope because admission ran outside the
    // router, and metrics below still counts them.
    // S10 metrics middleware sits OUTERMOST so admission/CSRF rejections are
    // counted alongside happy paths.
    let app = app.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        routes::record_metrics,
    ));

    // Wave 2 edge: queued-cookie flush + terminating hooks. Applied OUTERMOST
    // so both also run for admission/CSRF rejections, and the hooks fire once
    // the response is final (post-response, metrics/close-span safe).
    let app = app.layer(axum::middleware::from_fn_with_state(
        state.edge_config(),
        edge::edge_mw,
    ));

    // Phase 3 (target-arch §4.1/§4.2/§4.3): boot the ConfigRuntime over
    // the SAME layered load (this is config version 1), subscribe the
    // route bundle and the ambient flag set, and start the trigger
    // poller: config file mtime every 500ms PLUS the route artifact's own
    // mtime, so a `kelson route:cache` rewrite lands with no config edit.
    // Every swap is Arc-level behind a read lock — no restart, in-flight requests unaffected.
    let config_rt = keel_config::ConfigRuntime::boot(
        keel_config::FileConfigSource::new(&cfg_path),
        platform_cfg,
    )?;
    // C3 / V-10: production recompiles the graph from the workspace root on
    // every accepted revision, and the reloader owns the generation advance —
    // a refused artifact or view-model candidate must not move the number.
    // (The separate `StatusReloader` observer remains for harnesses that
    // exercise the status surface in isolation; subscribing it here as well
    // would advance two generations for one activation.)
    let route_reloader = hot_reload::RouteReloader::new(
        bundle_cell,
        state.clone(),
        graph,
        root.clone(),
        hot_reload::GraphSource::Root,
    )
    .with_status(state.runtime.clone());
    config_rt.subscribe(route_reloader.clone());
    // C3 / MNC-037: `kelson promote` writes the pin map (and `pkg:add` the
    // index). Either file moving on disk is a reload trigger; the subscriber
    // enforces the boot pin gate and publishes the installed version.
    let promote_reloader = crate::wasm_runtime::PromoteReloader::new(state.clone(), root.clone());
    config_rt.subscribe(promote_reloader.clone());
    config_rt.subscribe(hot_reload::FlagsReloader::new(
        flag_service,
        state.env.as_str().to_string(),
        PrincipalId::from_uuid(uuid::Uuid::parse_str(host::BOOT_ACTOR_UUID).expect("static uuid")),
        state.clone(),
    ));
    // The infrastructure follows the configuration too: a reload that
    // names a different `[cache].driver` swaps the active driver under
    // the running service - the cache service reads through the registry's
    // runtime holder, so the next read goes to the new driver.
    config_rt.subscribe(crate::cache_driver::CacheDriverReloader::new(Arc::clone(
        &cache_registry,
    )));
    // Row 16 wiring: the poller is the config module's runtime health check.
    // It shares the same module registry as the host (via `state`), so a
    // refused reload degrades `config` and a reload that lands recovers it.
    let module_states = state.modules.clone();
    let poller = tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            tick.tick().await;
            match config_rt.poll() {
                Err(error) => {
                    tracing::warn!(%error, "config reload refused: keeping the current revision");
                    note_config_poll(&module_states, ConfigPoll::Refused);
                }
                Ok(reloaded) => {
                    note_config_poll(
                        &module_states,
                        if reloaded.is_some() {
                            ConfigPoll::Reloaded
                        } else {
                            ConfigPoll::Unchanged
                        },
                    );
                    if route_reloader.artifact_changed() {
                        if let Err(error) = route_reloader.refresh() {
                            tracing::warn!(
                                %error,
                                "route artifact reload refused: keeping the current bundle"
                            );
                        }
                    }
                    // C3 / MNC-037: a promote rewrites the pins (and an
                    // install the index) without touching the config file, so
                    // the poller probes those two paths directly.
                    if promote_reloader.artifact_changed() {
                        if let Err(error) = promote_reloader.refresh() {
                            tracing::warn!(
                                %error,
                                "wasm promote reload refused: keeping the current generations"
                            );
                        }
                    }
                }
            }
        }
    });

    // MNC-006: refuse a public bind that would send PHI in cleartext unless a
    // TLS-terminating proxy is declared in front of the process.
    ensure_transport_posture(&listen, terminating_proxy)?;
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    tracing::info!(%listen, "listening");

    let serve = serve_with_shutdown(app, listener, shutdown_signal()).await;
    // Stop host maintenance before draining telemetry. The replay pruner is
    // present only with the production PostgreSQL replay store.
    poller.abort();
    if let Some(pruner) = context_replay_pruner {
        pruner.abort();
        let _ = pruner.await;
    }
    // Drain telemetry before exit (S5 graceful shutdown: flush buffers + WAL
    // within the deadline); runs on serve errors too.
    telemetry_runtime.shutdown(std::time::Duration::from_secs(5));
    serve?;
    Ok(())
}

/// MNC-036: the ceiling on the graceful drain.
///
/// `axum`'s `with_graceful_shutdown` closes the listener and then awaits every
/// in-flight connection **with no bound at all**. One handler stuck on a dead
/// database (the exact fault a shutdown usually arrives with) therefore wedges
/// the process until the orchestrator escalates to SIGKILL - and the telemetry
/// flush below the serve call never runs, so the very run that failed is the
/// run with no evidence. The drain gets this long, then force-closes loudly.
///
/// Sized above the platform request ceiling so a request that is merely *slow*
/// still drains whole; only a genuinely stuck one is cut.
pub const DRAIN_CEILING: std::time::Duration = std::time::Duration::from_secs(30);

/// Serve `app` on `listener` until `shutdown` resolves, then **drain**: the
/// listener closes and every in-flight request is awaited to completion, so
/// a stop never drops a connection mid-response - up to [`DRAIN_CEILING`]
/// (MNC-036), after which the connections still in flight are force-closed so
/// the process still reaches its telemetry flush.
///
/// Extracted from [`run`] so the drain is testable **without a real signal**
/// - the test fires a oneshot instead of SIGTERM - and so the drain contract
///   has exactly one implementation.
pub async fn serve_with_shutdown(
    app: axum::Router,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    serve_with_drain_ceiling(app, listener, shutdown, DRAIN_CEILING).await
}

/// [`serve_with_shutdown`] with the ceiling as an argument, so both halves of
/// the MNC-036 contract are provable without waiting out the production
/// ceiling: a drain that fits is never truncated, a stalled handler cannot
/// wedge the stop.
///
/// The accept loop and the connection tasks are owned here rather than left
/// to `axum::serve`: axum spawns connections without handles, and its
/// graceful signal only *asks* an in-flight response to finish. That is the
/// right first half, but it cannot deliver the second - when the ceiling
/// expires, a handler stuck on a dead database must be cut for real, or the
/// stop wedges anyway. Owning the tasks in a `JoinSet` makes the cut an
/// `abort_all`, and the ceiling counts from the instant the stop lands.
///
/// The ceiling also shuts down the OS socket of every connection still in
/// flight before it aborts the tasks. Abort drops the hyper future and with
/// it the socket, but the peer's guarantee must not rest on task teardown
/// order: the syscall is what makes the stalled client see the connection
/// end at the deadline, no matter what the runtime was in the middle of.
pub async fn serve_with_drain_ceiling(
    app: axum::Router,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ceiling: std::time::Duration,
) -> std::io::Result<()> {
    let (drain_tx, drain_rx) = tokio::sync::watch::channel(());
    let mut connections = tokio::task::JoinSet::new();
    // One cut handle per live connection: a duplicate of the same OS socket,
    // held by the connection task and referenced weakly here. The ceiling
    // shuts these down directly. Finished tasks drop their handle, so a
    // `strong_count` of zero marks an entry safe to prune.
    let mut cut_handles: Vec<std::sync::Weak<std::net::TcpStream>> = Vec::new();
    tokio::pin!(shutdown);

    let accepted = loop {
        tokio::select! {
            _ = &mut shutdown => break Ok(()),
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _peer)) => {
                        cut_handles.retain(|handle| handle.strong_count() > 0);
                        match ceiling_cut_handle(stream) {
                            Ok((stream, cut)) => {
                                cut_handles.push(Arc::downgrade(&cut));
                                connections.spawn(serve_connection(
                                    app.clone(),
                                    stream,
                                    drain_rx.clone(),
                                    Some(cut),
                                ));
                            }
                            Err(err) => {
                                // Without a cut handle the ceiling could not
                                // release this connection; refuse it now.
                                tracing::warn!(
                                    %err,
                                    "dropped a connection whose ceiling cut handle could not be created"
                                );
                            }
                        }
                    }
                    Err(err) => break Err(err),
                }
            }
            // Reap finished connections so a long-lived process does not keep
            // one JoinSet slot per connection ever served.
            Some(_finished) = connections.join_next(), if !connections.is_empty() => {}
        }
    };
    // The listener closes at the stop, not at the ceiling: a late connection
    // is refused instead of accepted into a backlog nobody drains. Dropping
    // the signal tells every live connection to finish its in-flight request
    // and stop keep-alive.
    drop(listener);
    drop(drain_tx);

    let drained_at = std::time::Instant::now();
    let drained = tokio::time::timeout(ceiling, async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    match drained {
        Ok(()) => tracing::info!(
            drain_ms = drained_at.elapsed().as_millis(),
            "drain complete: every in-flight request finished"
        ),
        Err(_elapsed) => {
            // Cut the transport before the tasks: shutdown(2) on a duplicate
            // handle ends the socket for the peer even if the connection task
            // is wedged past what abort can reclaim.
            let mut cut = 0usize;
            for socket in cut_handles.drain(..).filter_map(|handle| handle.upgrade()) {
                if socket.shutdown(std::net::Shutdown::Both).is_ok() {
                    cut += 1;
                }
            }
            connections.abort_all();
            while connections.join_next().await.is_some() {}
            tracing::warn!(
                ceiling_ms = ceiling.as_millis(),
                connections_cut = cut,
                "drain ceiling reached: force-closed the connections still in flight"
            );
        }
    }
    accepted
}

/// Split an accepted stream into the serving half and a duplicate handle to
/// the same OS socket. The duplicate is what the drain ceiling shuts down;
/// `tokio::net::TcpStream` has no `try_clone`, so the socket makes the short
/// trip through its `std` representation before returning to the reactor.
fn ceiling_cut_handle(
    stream: tokio::net::TcpStream,
) -> std::io::Result<(tokio::net::TcpStream, Arc<std::net::TcpStream>)> {
    let std_stream = stream.into_std()?;
    let cut = std_stream.try_clone()?;
    let stream = tokio::net::TcpStream::from_std(std_stream)?;
    Ok((stream, Arc::new(cut)))
}

/// One owned connection: hyper's auto (here http1) builder over the router,
/// with the drain signal translated into hyper's graceful shutdown.
///
/// `_cut` carries the connection's OS-level cut handle for exactly as long
/// as this task lives; the accept loop keeps only a weak reference and shuts
/// the socket down if the ceiling expires before the task ends.
async fn serve_connection(
    app: axum::Router,
    stream: tokio::net::TcpStream,
    mut drain: tokio::sync::watch::Receiver<()>,
    _cut: Option<Arc<std::net::TcpStream>>,
) {
    use tower::ServiceExt as _;

    let peer = stream.peer_addr().ok();
    let service = app.map_request(move |req: axum::http::Request<hyper::body::Incoming>| {
        let mut request = req.map(axum::body::Body::new);
        if let Some(peer) = peer {
            request
                .extensions_mut()
                .insert(axum::extract::ConnectInfo(peer));
        }
        request
    });
    let builder =
        hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new());
    let mut conn = std::pin::pin!(builder.serve_connection_with_upgrades(
        hyper_util::rt::TokioIo::new(stream),
        hyper_util::service::TowerToHyperService::new(service),
    ));
    let mut draining = false;
    loop {
        tokio::select! {
            result = conn.as_mut() => {
                if let Err(err) = result {
                    tracing::trace!(%err, "connection ended with an error");
                }
                break;
            }
            _ = drain.changed(), if !draining => {
                draining = true;
                conn.as_mut().graceful_shutdown();
            }
        }
    }
}

#[cfg(test)]
mod ceiling_cut_tests {
    use super::ceiling_cut_handle;
    use std::time::Duration;
    use tokio::io::AsyncReadExt;

    /// The ceiling's release is a socket syscall, not a side effect of task
    /// teardown: shutting the duplicate handle ends the peer connection while
    /// the serving half is still alive and holding the socket open.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutting_the_cut_handle_ends_the_peer_while_the_serving_half_lives() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the listener binds");
        let addr = listener.local_addr().expect("the address");
        let peer = tokio::spawn(async move {
            let mut stream = tokio::net::TcpStream::connect(addr)
                .await
                .expect("the connect");
            let mut buf = [0u8; 1];
            let _ = stream.read(&mut buf).await;
        });

        let (serving, cut) = ceiling_cut_handle(listener.accept().await.expect("the accept").0)
            .expect("the cut handle");
        cut.shutdown(std::net::Shutdown::Both).expect("the cut");

        tokio::time::timeout(Duration::from_secs(2), peer)
            .await
            .expect("the peer sees the socket end, not a connection held open by the serving half")
            .expect("the peer task joins");
        // The serving half outlives the cut: the peer's EOF came from the
        // duplicate's shutdown, not from dropping the original stream.
        drop(serving);
    }
}

/// The production stop trigger: SIGINT (Ctrl+C) or SIGTERM (the production
/// orchestrator). Unix gets both; elsewhere only Ctrl+C exists.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("SIGINT received");
            }
            _ = sigterm.recv() => {
                tracing::info!("SIGTERM received");
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("shutdown signal received");
    }
    tracing::info!("shutdown signal received, draining");
}

/// MNC-006: the transport-posture guard. A **loopback** bind is always safe
/// (nothing off-host can reach it). A **non-loopback** bind sends session
/// cookies and PHI over the wire, so it is only allowed when a TLS-terminating
/// proxy is declared in front of the process (`http.terminating_proxy = true`
/// / `KEEL_TERMINATING_PROXY=1`) — otherwise the boot refuses and points at the
/// security doc. An unparseable address is left for the bind to reject.
pub fn ensure_transport_posture(listen: &str, terminating_proxy: bool) -> Result<(), String> {
    let Ok(addr) = listen.parse::<std::net::SocketAddr>() else {
        return Ok(()); // not an ip:port — let the bind surface the error
    };
    if addr.ip().is_loopback() || terminating_proxy {
        return Ok(());
    }
    Err(format!(
        "refusing to bind {listen}: a non-loopback address sends session cookies \
         and PHI in cleartext unless TLS terminates at an upstream proxy. Set \
         http.terminating_proxy = true (or KEEL_TERMINATING_PROXY=1) if a proxy \
         terminates TLS in front of this process, or bind a loopback address — \
         see docs/rust/05-SECURITY-ISOLATION.md"
    ))
}

/// KFA-006: may this boot fall back to volatile in-memory stores when the
/// database is unreachable? Refused when the config says `required`, and also
/// by default outside dev/test (`Environment::requires_durable_database`) —
/// an omitted key must not silently make a staging/prod deployment
/// non-durable. Extracted from the pool probe so the posture is testable.
pub fn degraded_boot_refused(required: bool, env: &keel_config::Environment) -> bool {
    required || env.requires_durable_database()
}

/// Outcome of one config poll, for the module-lifecycle reaction (Row 16).
/// `Refused` = the file changed but failed to load (the runtime keeps the
/// last-good revision); `Reloaded` = a new revision landed; `Unchanged` =
/// nothing to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigPoll {
    Unchanged,
    Reloaded,
    Refused,
}

/// Open the optional **read-replica** pool from `[database].read_replica_url`.
///
/// The replica serves only the reads that opt in (`ListOpts::replica_ok`); every
/// other read and every write stays on the primary. A missing replica, or one
/// that cannot be reached, is **not fatal**: the store simply has no read pool
/// and every read stays on the primary.
async fn read_replica_pool(
    cfg: &keel_config::FrozenConfig,
) -> Option<adapters::database::mysql::DbPool> {
    let url = cfg
        .read_replica_url()
        .map(str::trim)
        .filter(|url| !url.is_empty())?;
    let max_connections = cfg.database().map(|db| db.max_connections).unwrap_or(4);
    let probe = match cfg.database_driver() {
        keel_config::DatabaseDriver::Postgres => tokio::time::timeout(
            std::time::Duration::from_secs(5),
            adapters::database::postgres::create_pool(url, max_connections),
        )
        .await
        .map(|r| r.map(adapters::database::mysql::DbPool::Postgres)),
        keel_config::DatabaseDriver::MySql => tokio::time::timeout(
            std::time::Duration::from_secs(5),
            adapters::database::mysql::create_pool(url, max_connections),
        )
        .await
        .map(|r| r.map(adapters::database::mysql::DbPool::MySql)),
    };
    match probe {
        Ok(Ok(pool)) => Some(pool),
        other => {
            tracing::warn!(
                error = ?other,
                "read replica unreachable; reads stay on the primary"
            );
            None
        }
    }
}

/// The config module's runtime health check (Row 16 wiring): a refused
/// reload degrades `config` (it serves the last-good revision but cannot
/// pick up new configuration — reduced function, docs/15-EXTENSION DEGRADED);
/// a reload that lands recovers it. `Unchanged` is a no-op, a module that is
/// not tracked (a harness boot without a host) is left alone, and repeated
/// polls settle on the current state rather than erroring on an invalid
/// transition.
fn note_config_poll(
    modules: &Arc<std::sync::RwLock<keel_lifecycle::ModuleRegistry>>,
    outcome: ConfigPoll,
) {
    const CONFIG_MODULE: &str = "config";
    let mut modules = modules.write().unwrap();
    match outcome {
        ConfigPoll::Refused => {
            if modules.state(CONFIG_MODULE) == Some(keel_lifecycle::ModuleState::Ready) {
                match modules.degrade(CONFIG_MODULE) {
                    Ok(()) => {
                        tracing::warn!(
                            module = CONFIG_MODULE,
                            "config module degraded: reload refused"
                        )
                    }
                    Err(error) => {
                        tracing::debug!(%error, module = CONFIG_MODULE, "config module degrade skipped")
                    }
                }
            }
        }
        ConfigPoll::Reloaded => {
            if modules.state(CONFIG_MODULE) == Some(keel_lifecycle::ModuleState::Degraded) {
                match modules.recover(CONFIG_MODULE) {
                    Ok(()) => {
                        tracing::info!(
                            module = CONFIG_MODULE,
                            "config module recovered: reload landed"
                        )
                    }
                    Err(error) => {
                        tracing::debug!(%error, module = CONFIG_MODULE, "config module recover skipped")
                    }
                }
            }
        }
        ConfigPoll::Unchanged => {}
    }
}

/// Wave 2 views engine config from the `[views]` section: relative template
/// roots and the cache dir resolve against the workspace root, an empty path
/// list falls back to the Laravel default (`resources/views`), and the engine
/// environment follows `app.env` unless `[views] env` pins it.
fn views_config(
    section: &keel_config::ViewsSection,
    root: &std::path::Path,
    env: &str,
) -> keel_views::ViewsConfig {
    let resolve = |raw: &str| {
        let path = std::path::PathBuf::from(raw);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    };
    let mut paths: Vec<std::path::PathBuf> = section.paths.iter().map(|p| resolve(p)).collect();
    if paths.is_empty() {
        paths.push(root.join("resources/views"));
    }
    keel_views::ViewsConfig {
        paths,
        cache_dir: section.cache_dir.as_deref().map(resolve),
        env: section.env.clone().unwrap_or_else(|| env.to_string()),
    }
}

/// Wave 2 static assets: locate the Vite build manifest under `public/`.
/// Vite 4 writes `build/manifest.json`, Vite 5+ nests it at
/// `build/.vite/manifest.json`. No manifest yet is the normal state before
/// the first build (`@asset` then emits literal URLs); an *unreadable* one
/// is logged loudly and degrades the same way rather than failing boot.
fn load_asset_manifest(public: &std::path::Path) -> Option<Arc<keel_http::AssetManifest>> {
    for relative in ["build/manifest.json", "build/.vite/manifest.json"] {
        let path = public.join(relative);
        if !path.is_file() {
            continue;
        }
        return match keel_http::AssetManifest::from_path(&path) {
            Ok(manifest) => {
                tracing::info!(
                    path = %path.display(),
                    entries = manifest.len(),
                    "asset manifest loaded"
                );
                Some(Arc::new(manifest))
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    path = %path.display(),
                    "asset manifest unreadable; @asset falls back to literal URLs"
                );
                None
            }
        };
    }
    tracing::debug!(dir = %public.display(), "no Vite build manifest yet");
    None
}

/// Wave 2 asset URL helper in templates: `@asset("...")` resolves the key
/// through the Vite build manifest when it is known (a source key maps to
/// its hashed artifact) and otherwise emits the literal root-absolute URL —
/// Laravel's `asset()` helper as a view directive. The handler owns
/// escaping, so the URL always leaves the template HTML-safe.
/// Install the view registry: the framework's built-in views and models,
/// plus the reference application's own bindings on top.
///
/// An application registers its own view after the framework registered
/// the built-in, and the application's binding is the one that applies.
pub fn install_view_registry(engine: &keel_views::ViewsEngine) {
    use keel_views::ViewModel;
    let mut registry = keel_views::builtins::builtin_registry();
    // MVA-004: the reference app's live pages. A manifest route declares
    // each of these by name (`view_model`); `verify_declared_view_models`
    // closes the loop at boot.
    registry.register(keel_views::ViewBinding::new::<app_vm::BookAppointmentVm>(
        app_vm::BookAppointmentVm::VIEW,
    ));
    // MVA-008: the first LIVE binding — `WaitingRoomVm` declares itself
    // live, so only this page can ever attach a live session (opt-in per
    // view; every other binding keeps rendering request-scoped).
    registry.register(
        keel_views::ViewBinding::new::<app_vm::WaitingRoomVm>(app_vm::WaitingRoomVm::VIEW).live(),
    );
    engine.set_registry(std::sync::Arc::new(registry));
}

/// S-10: install the command registry from the compiled graph. Every
/// declared mutating route (POST/PUT/PATCH/DELETE) becomes a command a
/// template may bind to via `@command`, on the verb and path IT declared;
/// GET routes (and the catch-alls) are not command-bindable. The route is
/// the declaration: an operation no route declared is refused at render
/// time, so a template can never invent an endpoint.
pub fn install_command_registry(
    engine: &keel_views::ViewsEngine,
    graph: &keel_registry::PlatformGraph,
) {
    let mut registry = keel_views::CommandRegistry::new();
    for module in &graph.modules {
        for route in &module.routes {
            match route.method.to_ascii_uppercase().as_str() {
                "POST" | "PUT" | "PATCH" | "DELETE" => {
                    registry.register(keel_views::CommandRoute::new(
                        route.operation.clone(),
                        route.method.to_ascii_uppercase(),
                        route.path.clone(),
                    ));
                }
                _ => {}
            }
        }
    }
    let commands = registry.len();
    tracing::info!(
        commands,
        "view command registry installed from the route graph"
    );
    engine.set_commands(std::sync::Arc::new(registry));
}

/// MVA-005 (S-14): the manifest half of the MVVC contract, closed at boot.
/// A route may declare `view_model` next to `view`; the graph gate
/// (`GRAPH-VIEW-MODEL`) refuses the split pair, and this verifies the other
/// half: every declared model must be a **registered binding** on the
/// route's view, and the binding's model must name the declared type.
/// A manifest pointing at an unbound or misnamed page refuses the boot —
/// fail-closed — so a declared page can never silently serve unbound.
pub fn verify_declared_view_models(
    engine: &keel_views::ViewsEngine,
    graph: &keel_registry::PlatformGraph,
) -> Result<(), keel_foundation::AppError> {
    let mut problems: Vec<String> = Vec::new();
    for m in &graph.modules {
        for r in &m.routes {
            let Some(declared) = r
                .view_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let registry = match engine.registry() {
                Some(registry) => registry,
                None => {
                    problems.push(format!(
                        "module {}: route {} {} declares view_model {declared} with no view registry installed",
                        m.name(),
                        r.method,
                        r.path
                    ));
                    continue;
                }
            };
            let Some(view) = r.view.as_deref().filter(|v| !v.trim().is_empty()) else {
                problems.push(format!(
                    "module {}: route {} {} declares view_model {declared} with no view",
                    m.name(),
                    r.method,
                    r.path
                ));
                continue;
            };
            match registry.binding(view) {
                Some(binding) => {
                    // The manifest names the model by its short type name;
                    // the binding carries `std::any::type_name` (module path
                    // plus generics) — a declared name must be one of its
                    // segments.
                    let named = binding
                        .model
                        .split([':', '<', '>', ' '])
                        .any(|seg| seg == declared);
                    if !named {
                        problems.push(format!(
                            "module {}: route {} {} declares view_model {declared} but the view {view:?} is bound to {}",
                            m.name(),
                            r.method,
                            r.path,
                            binding.model
                        ));
                    }
                }
                None => problems.push(format!(
                    "module {}: route {} {} declares view_model {declared} but the view {view:?} has no registered view model",
                    m.name(),
                    r.method,
                    r.path
                )),
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        // A boot refusal is operator-facing contract information, not a
        // runtime secret: the reason stays in the PUBLIC message so the
        // host's exit path names the offending declaration.
        Err(keel_foundation::AppError::new(
            keel_foundation::codes::BOOT,
            keel_foundation::ErrorCategory::Validation,
            keel_foundation::Severity::Critical,
            keel_foundation::Retryability::NotRetryable,
            format!("view_model declarations rejected: {}", problems.join("; ")),
        ))
    }
}

fn register_asset_directive(
    engine: &keel_views::ViewsEngine,
    assets: Option<Arc<keel_http::AssetManifest>>,
) {
    engine.register_directive("asset", move |_name, arg, _ctx| {
        let raw = arg.unwrap_or_default().trim();
        let key = raw.trim_matches(&['"', '\''][..]).trim();
        let url = match assets.as_ref() {
            Some(manifest) => manifest.url(key),
            None => keel_http::asset_url(key),
        };
        Ok(keel_views::html_escape(&url))
    });
}

/// Wave 8 B-25 (B-24 index): every indexed package serves its `views/`
/// templates under its own namespace — `billing::welcome` resolves to
/// `<pkg>/views/welcome.html` (dots map to directories, the same rule the
/// app-side names use). No index (or an unusable one) installs no
/// resolver, so `pkg::` names keep failing closed exactly like an engine
/// without one; the boot config layer already refuses a malformed index,
/// fail-closed, before this runs.
fn register_package_view_namespaces(root: &std::path::Path, engine: &keel_views::ViewsEngine) {
    let Ok(index) = keel_registry::PackageIndex::load(root) else {
        return;
    };
    let roots: std::collections::HashMap<String, std::path::PathBuf> = index
        .package
        .iter()
        .filter_map(|entry| {
            // An entry naming a path outside the root has no views to install:
            // the config layer and the graph compile already refused that index
            // before this ran (SEC-003), so its namespace is simply absent and
            // `pkg::` names keep failing closed.
            let dir = keel_registry::PackageIndex::entry_dir(root, entry).ok()?;
            Some((entry.name.clone(), dir.join("views")))
        })
        .collect();
    // The resolution rule itself lives in the engine (MVA-002: the boot and
    // the CLI install from the same code, so the two engines cannot drift).
    engine.install_package_view_namespaces(roots);
}

/// Wave 2 queued-cookie encryption (opt-in via `[http] encrypt_cookies`).
/// The master key is derived from the application key and scoped to the
/// cookie context, so one derived key cannot open another context's
/// material. The web layer receives only the foundation `Sealer` port —
/// which cipher is in use is a security-class decision, not a web one.
fn cookie_cipher(
    enabled: bool,
    app_key: &str,
) -> Result<Option<Arc<keel_http::CookieCipher>>, keel_foundation::AppError> {
    if !enabled {
        return Ok(None);
    }
    let material = keel_http::derive_cookie_key(app_key);
    let sealer = keel_tokens::AesGcmSealer::from_secret(&keel_foundation::Secret::new(material))?;
    Ok(Some(Arc::new(keel_http::CookieCipher::new(
        Arc::new(sealer),
        "cookies.v1",
    ))))
}

/// Wave 7 P4 (`[security.headers]` → wire posture): the application layer
/// holds plain config data (it may not depend on the web class), so boot
/// resolves the section into the web layer's `SecurityHeaders` here — the
/// same conversion pattern as `ViewsSection` → `ViewsConfig`. The api plane
/// never consults the result; `graph_router` attaches it to web-plane
/// routes only.
pub fn security_headers_from(section: &keel_config::SecuritySection) -> keel_http::SecurityHeaders {
    keel_http::SecurityHeaders {
        enabled: section.headers.enabled,
        hsts_max_age_secs: section.headers.hsts_max_age_secs,
        hsts_include_subdomains: section.headers.hsts_include_subdomains,
        csp: section.headers.csp.clone(),
        referrer_policy: section.headers.referrer_policy.clone(),
    }
}

/// Wave 7 P5 (`[identity]` → verifier factors): the application layer holds
/// plain config data (it may not depend on the security class), so boot
/// resolves the section here — the same conversion pattern as
/// `security_headers_from`. Login compares a stored verifier's
/// PHC-embedded factors against the result and rehashes on drift; register
/// and reset-redeem hash directly with it.
pub fn password_params_from(
    section: &keel_config::IdentitySection,
) -> keel_identity::PasswordParams {
    keel_identity::PasswordParams {
        memory: section.memory,
        time: section.time,
        parallelism: section.parallelism,
    }
}

/// Wave 7 P6 (`[auth.password_policy]` → the composable + the flows): plain
/// config data in, the validation layer's policy out — the same conversion
/// pattern as `password_params_from`. `graph_routes` attaches the result to
/// every dispatch context (the Wave 4 `password` rule reads it) and
/// register/password-reset enforce the same policy directly.
pub fn password_policy_from(
    section: &keel_config::PasswordPolicySection,
) -> keel_validation::PasswordPolicy {
    keel_validation::PasswordPolicy {
        min_length: section.min_length,
        letters: section.letters,
        numbers: section.numbers,
        symbols: section.symbols,
        mixed_case: section.mixed_case,
    }
}

/// Wave 7 P7 (`[security.csrf]` → the web-plane guard): plain config data
/// in, the web layer's `CsrfGuard` out — the same conversion pattern as
/// `security_headers_from`. The guard itself is ALWAYS attached to
/// web-plane routes (default-on, no flag or env); this resolves only its
/// skip paths and the Secure cookie flag, so a deployment names receivers in config alone.
pub fn csrf_guard_from(section: &keel_config::SecuritySection) -> keel_http::CsrfGuard {
    keel_http::CsrfGuard {
        bypass_paths: section.csrf.skip_paths.clone(),
        secure_cookie: section.csrf.secure_cookie,
    }
}

/// Wave 7 P6: hard ceiling on `security.signed_urls.max_ttl_secs` — 30 days.
/// A configured bound above it refuses boot (19-PARITY "over-bound →
/// boot-refusing config error"): the TTL cap itself must stay sane, so a
/// misconfiguration can never mint links that outlive a key-rotation window.
pub const SIGNED_URL_TTL_CEILING_SECS: u64 = 2_592_000;

/// Wave 7 P6 (`[security.signed_urls]` → the mint bound): validate the
/// configured bound and hand it back for `SignedGate::with_max_ttl`. A
/// bound above [`SIGNED_URL_TTL_CEILING_SECS`] is a config error that
/// refuses boot — the helper exists so the refusal is unit-testable
/// without opening a listener.
pub fn signed_url_max_ttl_secs(
    section: &keel_config::SecuritySection,
) -> Result<u64, keel_foundation::AppError> {
    let secs = section.signed_urls.max_ttl_secs;
    if secs > SIGNED_URL_TTL_CEILING_SECS {
        return Err(keel_foundation::AppError::validation(format!(
            "security.signed_urls.max_ttl_secs={secs} exceeds the hard ceiling of {SIGNED_URL_TTL_CEILING_SECS} seconds"
        )));
    }
    Ok(secs)
}

/// Resolve the session/CSRF HMAC secret. Durable Staging/Prod sessions must
/// use a stable configured secret across restarts and replicas; silently
/// generating a process-local secret would make persisted sessions appear
/// randomly logged out after failover. Dev/Test may use ephemeral material.
fn session_secret_for(
    env: &Environment,
    sessions_enabled: bool,
    configured: Option<&str>,
) -> Result<Vec<u8>, keel_foundation::AppError> {
    if let Some(raw) = configured {
        if raw.as_bytes().len() < 32 {
            return Err(keel_foundation::AppError::validation(
                "KEEL_SESSION_SECRET must contain at least 32 bytes",
            ));
        }
        return Ok(raw.as_bytes().to_vec());
    }
    if sessions_enabled && env.requires_durable_database() {
        return Err(keel_foundation::AppError::validation(
            "KEEL_SESSION_SECRET is required when sessions are enabled in staging/production",
        ));
    }
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(uuid::Uuid::now_v7().as_bytes());
    bytes.extend_from_slice(uuid::Uuid::now_v7().as_bytes());
    Ok(bytes)
}

fn session_secret(
    env: &Environment,
    sessions_enabled: bool,
) -> Result<Vec<u8>, keel_foundation::AppError> {
    let configured = std::env::var("KEEL_SESSION_SECRET").ok();
    session_secret_for(env, sessions_enabled, configured.as_deref())
}

/// Wave 6 P2: build the named-disk registry from the `[storage]` section.
///
/// Declared `[storage.disks.<name>]` entries materialize through their
/// adapters (`local` -> `LocalDisk` at `root`, `s3` -> the in-memory
/// sandbox); with nothing declared the registry holds one synthetic
/// `local` disk at `fallback_root`, preserving the pre-disk dev/test
/// behavior. Failures refuse boot: a `local` disk without `root`, an `s3`
/// disk without `bucket`, or a `storage.default` naming no registered
/// disk. (Driver typos are already refused by the typed config parse.)
/// The runtime owns this mapping because the layer matrix keeps adapter
/// constructors out of the application config and service crates.
pub fn disk_registry(
    section: &keel_config::StorageConfig,
    fallback_root: &std::path::Path,
) -> Result<keel_storage::DiskRegistry, keel_foundation::AppError> {
    use keel_foundation::AppError;

    let mut registry = keel_storage::DiskRegistry::new(section.default.clone());
    if section.disks.is_empty() {
        let port: Arc<dyn keel_storage::StoragePort> =
            Arc::new(crate::local_disk::LocalDisk::new(fallback_root)?);
        registry.register(
            "local",
            keel_storage::DiskEntry {
                port,
                visibility: keel_storage::Visibility::Private,
                base_url: None,
            },
        )?;
    }
    for (name, disk) in &section.disks {
        let port: Arc<dyn keel_storage::StoragePort> = match disk.driver {
            keel_config::DiskDriver::Local => {
                let root = disk.root.as_deref().ok_or_else(|| {
                    AppError::validation(format!("storage disk {name:?} (local) needs a `root`"))
                })?;
                Arc::new(crate::local_disk::LocalDisk::new(root)?)
            }
            keel_config::DiskDriver::S3 => {
                let _bucket = disk.bucket.as_deref().ok_or_else(|| {
                    AppError::validation(format!("storage disk {name:?} (s3) needs a `bucket`"))
                })?;
                return Err(AppError::not_implemented(
                    "s3 storage driver requires signed HTTP client (unwired until P5.3.1b)",
                ));
            }
        };
        let visibility = match disk.visibility {
            keel_config::DiskVisibility::Public => keel_storage::Visibility::Public,
            keel_config::DiskVisibility::Private => keel_storage::Visibility::Private,
        };
        registry.register(
            name,
            keel_storage::DiskEntry {
                port,
                visibility,
                base_url: disk.url.clone(),
            },
        )?;
    }
    registry.validate_default()?;
    Ok(registry)
}

// ------------------------------------------------------------ test harness

// The appointment store is the module's own. The harness hands back the
// same type the guest's handlers are written against, so a test seeds and
// reads through the real contract rather than an imitation of it -- and the
// behaviour behind it arrives over the seam, not through a `use`.
type HarnessAppStore = Arc<keel_appointments_contract::AppointmentStore>;

/// Harness application state for the integration suite (S7 test plan) and
/// dev harnesses. Mirrors production wiring minus the lifecycle host: same
/// bus, stores and auth model; appointments default to the in-memory store.
fn build_app_state_inner(
    storage_root: &std::path::Path,
    sessions_enabled: bool,
    registration_open: bool,
    _appt_backend: std::sync::Arc<dyn keel_models::ModelStore>,
) -> (
    routes::AppState,
    keel_registry::PlatformGraph,
    HarnessAppStore,
) {
    use keel_execution::{AuthorizationPort, Engine, InMemoryBackend, InMemoryIdempotency};
    use keel_policy::{PolicyAuthz, PolicyEngine};

    let policy = Arc::new(PolicyEngine::new());
    let authz: Arc<dyn AuthorizationPort> = Arc::new(PolicyAuthz {
        engine: policy.clone(),
    });
    let harness_context_security = crate::context_security::HostContextSecurity::development_only();
    let engine = Arc::new(
        Engine::new(
            authz,
            Arc::new(InMemoryBackend::new()),
            Arc::new(InMemoryIdempotency::new()),
        )
        .with_context_verifier(harness_context_security.verifier.clone()),
    );

    let appt_backend = _appt_backend;
    // MNC-019: ONE sealer for the whole harness. The guest seals through
    // `host.phi` against it and the host's own store opens with it, so a row
    // the module wrote is readable by the route binding that names it — and by
    // the next generation, which is what a key minted inside the guest cannot
    // promise. Ephemeral here because a harness has no deployment app key; the
    // boot path derives the same object from `app.key`.
    let phi = keel_appointments_contract::PhiSealer::ephemeral();
    let appt_store: HarnessAppStore =
        Arc::new(keel_appointments_contract::AppointmentStore::with_sealer(
            appt_backend.clone(),
            phi.0.clone(),
        ));
    // MVA-007: the harness shares production's posture -- the def always
    // registers, and the projection store installs because this harness has
    // the model backend (the same backend `appt_store` writes through, so
    // the report reads what a book dispatched). No SQL store here: this
    // harness has no database pool by construction (MNC-012's third fix
    // installs the SQL store on the pool-backed boot path only).
    let read_models = Arc::new(crate::mvvc_pages::demo_read_models(
        Some(appt_backend.clone()),
        None,
    ));

    // Wave 6 P3/P5/P6: the harness catalog (`<storage_root>/lang`, absent
    // = the empty default catalog) and a fresh in-memory inbox store, plus
    // the P6 producer hub sharing BOTH — the very store the HTTP feed
    // reads — so a book dispatch is observable end to end over HTTP. Views
    // for notification HTML ride the production `PlatformProvider` (this
    // harness's producer dispatches the Database channel only).
    let messages = Arc::new(
        keel_config::load_messages(storage_root, &keel_config::I18nSection::default())
            .expect("harness message catalog loads"),
    );
    let notification_store: Arc<dyn keel_notifications::NotificationStore> =
        Arc::new(keel_notifications::InMemoryNotificationStore::new());
    let notify_hub = Arc::new(
        keel_notifications::NotifyHub::with_catalog(messages.clone())
            .with_store(notification_store.clone()),
    );

    let mut bus = keel_command::CommandBus::new(engine);
    bus.register(Arc::new(host::EchoHandler::new()))
        .expect("demo handler registers");
    // The appointments handlers are not linked into this process any more
    // (Stage C.2); they are registered from their artifact further down,
    // once the token service the oauth2 module needs exists.

    // Graph from the real appointments manifest (compile-path parity with
    // `kelson graph`, independent of process cwd).
    let manifest = keel_registry::ModuleManifest::from_toml(include_str!(
        "../../../examples/app-appointments/module.toml"
    ))
    .expect("appointments manifest parses");
    // Wave 8 P5 (B-21): the harness graph carries BOTH modules — routes,
    // capabilities (`oauth2.*`) and the granted-capability snapshots that
    // register installs then match production discovery, which compiles
    // every `applications/*/module.toml`.
    let oauth_manifest = keel_registry::ModuleManifest::from_toml(include_str!(
        "../../../examples/app-oauth2/module.toml"
    ))
    .expect("oauth2 manifest parses");
    let orders_manifest = keel_registry::ModuleManifest::from_toml(include_str!(
        "../../../examples/app-orders/module.toml"
    ))
    .expect("orders manifest parses");
    let graph =
        keel_registry::PlatformGraph::compile(vec![manifest, oauth_manifest, orders_manifest])
            .expect("graph compiles");
    let granted_capabilities: Vec<String> = graph
        .modules
        .iter()
        .flat_map(|m| {
            // The fixture tenant has every shipped module activated.
            std::iter::once(format!("module.{}", m.name()))
                .chain(m.capabilities.keys().map(|c| format!("{}.{}", m.name(), c)))
        })
        .chain(
            notification_routes::FRAMEWORK_CAPABILITIES
                .iter()
                .map(|c| (*c).to_string()),
        )
        .collect();

    let token_store = Arc::new(keel_tokens::InMemoryTokenStore::new());
    let tokens = Arc::new(keel_tokens::TokenService::new(token_store.clone()));
    // The oauth2 module's client registry is global, never tenant keyed, so it
    // gets a backend of its own instead of sharing the appointments one. The
    // module itself arrives as an artifact like the appointments module does.
    let oauth_backend: Arc<dyn keel_models::ModelStore> =
        Arc::new(keel_models::InMemoryModelStore::new());
    // Both application modules dispatch through their WASM artifacts, not
    // through handlers linked into the kernel. Each harness takes a fresh
    // instance of every prepared generation so the services it installs are
    // its own, while the compiled code is shared across the whole process.
    install_wasm_modules(
        &mut bus,
        appt_backend.clone(),
        oauth_backend,
        token_store,
        notify_hub.clone(),
        &phi,
    );
    let principals: Arc<dyn keel_identity::PrincipalStore> =
        Arc::new(keel_identity::InMemoryPrincipalStore::new());
    let credentials: Arc<dyn keel_identity::CredentialStore> =
        Arc::new(keel_identity::InMemoryCredentialStore::new());
    // MNC-001: the harness rides the in-memory membership edge — the same
    // gate the HTTP login/register paths enforce against the fabric store.
    let memberships: Arc<dyn keel_identity::MembershipStore> =
        Arc::new(keel_identity::InMemoryMembershipStore::new());
    // Dev golden-path snapshot: demo.echo stays authorized without identity.
    // The edge is granted into the harness store first and the snapshot's
    // membership bit is read back from it - the same path a login takes,
    // never a fabricated flag.
    let dev_principal = PrincipalId::from_uuid(
        uuid::Uuid::parse_str(host::DEV_PRINCIPAL_UUID).expect("static uuid"),
    );
    let dev_tenant =
        TenantId::from_uuid(uuid::Uuid::parse_str(host::DEV_TENANT_UUID).expect("static uuid"));
    // The login path creates the principal before it grants anything; the
    // harness skipped that half, so every dispatch as the dev principal was
    // rejected by the live-identity gate for want of a row.
    principals
        .create(keel_identity::Principal {
            id: dev_principal,
            status: keel_identity::PrincipalStatus::Active,
            email: None,
            phone: None,
            email_verified_at: None,
            created_at: time::OffsetDateTime::now_utc(),
        })
        .expect("harness dev principal seeds");
    memberships
        .grant(keel_identity::Membership {
            id: keel_foundation::MembershipId::new(),
            principal_id: dev_principal,
            tenant_id: dev_tenant,
            status: keel_identity::MembershipStatus::Active,
            joined_at: time::OffsetDateTime::now_utc(),
        })
        .expect("harness dev edge grants");
    crate::auth_routes::install_snapshot_fields(
        &policy,
        &["demo.echo".to_string()],
        memberships.as_ref(),
        dev_principal,
        dev_tenant,
    )
    .expect("harness dev snapshot installs");
    let sessions = if sessions_enabled {
        let secret = b"integration-cookie-secret-0123456789".to_vec();
        let manager = Arc::new(keel_session::SessionManager::new(
            keel_session::InMemorySessionStore::shared(),
            keel_session::SessionPolicy::default(),
            secret.clone(),
        ));
        Some(Arc::new(
            keel_http::SessionMiddleware::new(manager, secret).with_cookie_ttl_secs(28_800),
        ))
    } else {
        None
    };
    // Wave 6 P2: the harness fills the same disk registry the storage
    // provider builds — the default config's synthetic `local` disk rooted
    // at the harness storage root — so the upload edge and registry resolve
    // identically to production.
    let disks = disk_registry(&keel_config::StorageConfig::default(), storage_root)
        .expect("synthetic harness disk");
    let storage: Arc<dyn keel_storage::StoragePort> = disks
        .get(disks.default_name())
        .expect("synthetic local disk registered")
        .port
        .clone();

    // Wave 1 route binding registry: fresh per harness, with the
    // appointments reference resolver registered (production boot wires it
    // through the module provider + the route.bindings service instead).
    let route_bindings = Arc::new(keel_models::RouteBindingRegistry::new());
    route_bindings.register(Arc::new(
        keel_appointments_contract::AppointmentBindingResolver::new(appt_store.clone()),
    ));
    route_bindings.register(Arc::new(keel_orders_contract::OrderBindingResolver::new(
        Arc::new(keel_orders_contract::OrderStore::new(appt_backend.clone())),
    )));

    // Wave 4 Phase 4: model.probes — the harness registers the appointments
    // row probe directly (production wires it through the module provider +
    // the well-known service instead), so `unique`/`exists` rules run
    // against the same store the handlers write to.
    let probes = Arc::new(keel_models::ProbeRegistry::new());
    probes.register(Arc::new(keel_models::StoreProbe::new(
        keel_appointments_contract::appointment_model(),
        appt_backend.clone(),
    )));
    probes.register(Arc::new(keel_models::StoreProbe::new(
        keel_orders_contract::order_model(),
        appt_backend.clone(),
    )));

    // Wave 2 views: the harness points the engine at <storage_root>/views so
    // tests can drop fixture templates, and keeps the compiled cache off disk
    // (each harness gets a fresh temp dir). `@asset` is registered against
    // the fixture build manifest when one exists under <storage_root>/public,
    // so the helper behaves in tests exactly as it does in production.
    let assets = load_asset_manifest(&storage_root.join("public"));
    let views_engine = keel_views::ViewsEngine::new(keel_views::ViewsConfig {
        // ADR 0009: the platform-shipped root rides LAST, so a fixture
        // under <storage_root>/views overrides it exactly like a production
        // app's `[views] paths` entry overrides the shipped page.
        paths: vec![
            storage_root.join("views"),
            crate::dashboard::builtin_views_root(),
        ],
        cache_dir: None,
        env: "test".into(),
    });
    install_view_registry(&views_engine);
    register_asset_directive(&views_engine, assets.clone());
    // Wave 8 B-25: the harness mirrors the production posture — an index
    // under the storage root registers package view namespaces too.
    register_package_view_namespaces(storage_root, &views_engine);
    let views_arc = Arc::new(views_engine);
    let views = Some(views_arc.clone());
    // MVA-008: the harness hosts the live edge over the SAME engine the
    // request path renders through.
    let live = Some(Arc::new(crate::mvvc_live::LiveEdge::new(views_arc)));
    // Wave 2 static assets: the harness resolves <storage_root>/public —
    // tests opt into the fallback through `static_assets::with_static_files`
    // exactly as `run()` does for production.
    let static_files = Some(Arc::new(keel_http::StaticFiles::new(
        storage_root.join("public"),
    )));
    // Wave 2 error rendering: the harness shares the registry the same way
    // production does (services may register into it), with both transport
    // gates closed so tests opt in explicitly.
    let error_renders = Arc::new(keel_http::ErrorRenderRegistry::new());
    // Wave 8 ADR 0007: the harness pins the same protocol-fixed 406 for
    // content-negotiation refusals production serves.
    error_renders.set_status(
        keel_foundation::codes::NOT_ACCEPTABLE,
        axum::http::StatusCode::NOT_ACCEPTABLE,
    );
    // Wave 9 B-30: the harness pins the same 503 for wasm fuel exhaustion,
    // so `error_envelope` serves the production status for KSN_WASM_FUEL.
    error_renders.set_status(
        keel_foundation::codes::WASM_FUEL,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    // Wave M2: the harness pins the production 503 for the two new sandbox
    // budgets too, so `error_envelope` serves the same status production
    // does for KSN_WASM_SATURATED and KSN_WASM_DEADLINE.
    error_renders.set_status(
        keel_foundation::codes::WASM_SATURATED,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    error_renders.set_status(
        keel_foundation::codes::WASM_DEADLINE,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    // Wave M2: lifecycle refusal (draining/drained plugin) is a service
    // availability signal — the plugin exists but is retiring. Same 503 posture
    // as fuel/deadline/saturation: a sandbox budget of our own plugin ran out.
    error_renders.set_status(
        keel_foundation::codes::WASM_LIFECYCLE,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );
    // Wave 20 (ADR 0033): the harness pins the production 503 for the memory
    // meter too, so `error_envelope` serves the same status for KSN_WASM_MEMORY.
    error_renders.set_status(
        keel_foundation::codes::WASM_MEMORY,
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
    );

    // Wave 2 routing edge: a fixed harness application key backs the signed
    // URL gate, and a fresh (empty) tenant registry tests can seed through
    // the public store API feeds the host gate's subdomain resolution.
    let signed_urls = Some(Arc::new(keel_http::SignedGate::new(
        b"harness-app-key-for-signed-urls".to_vec(),
        tokens.clone(),
    )));
    let tenants = Some(Arc::new(keel_tenancy::TenantService::new(Arc::new(
        keel_tenancy::InMemoryTenantStore::new(),
    ))));

    // Wave 6 P3/P5: the catalog and the in-memory inbox store are built
    // next to the producer hub at the top of this harness (one instance
    // shared by the dispatch and the feed).

    let state = routes::AppState {
        bus: Arc::new(routes::DispatchBus::new(
            Arc::new(bus),
            harness_context_security.issuer.clone(),
            principals.clone(),
            memberships.clone(),
        )),
        health: host::SystemHealth::new(false, "ok"),
        // Row 16 wiring: the harness boots without a host, so the module
        // registry starts empty — `/readyz` stays ready and `/meta/boot`
        // reports an empty map; tests seed states directly when they need
        // one (e.g. the module-admin integration tests).
        modules: Arc::new(std::sync::RwLock::new(keel_lifecycle::ModuleRegistry::new())),
        env: Environment::Test,
        flags: Arc::new(std::sync::RwLock::new(Vec::new())),
        tokens,
        sessions,
        principals,
        credentials,
        memberships,
        // Harness posture: no proxies declared, so the credential throttle
        // ignores X-Forwarded-For entirely (MNC-004) — tests that need the
        // trusted walk inject a set.
        trusted_proxies: Default::default(),
        policy,
        authorization_hydrator: None,
        granted_capabilities,
        default_tenant_id: Some(TenantId::from_uuid(
            uuid::Uuid::parse_str(host::DEV_TENANT_UUID).expect("static uuid"),
        )),
        registration_open,
        // Harness boot resolves the same inputs as production, so a suite can
        // pin the env -> posture seam instead of hand-setting the fields.
        ops_metrics_public: ops_public_flag("OPS_METRICS_PUBLIC", false),
        ops_meta_public: ops_public_flag("OPS_META_PUBLIC", false),
        ops_status_public: ops_public_flag("OPS_STATUS_PUBLIC", true),
        require_verified_email: false,
        confirm_timeout_secs: 900,
        jwt: None,
        body_limit: 1024 * 1024,
        storage,
        disks: Arc::new(disks),
        notifications: notification_store,
        mail: None,
        uploads: Default::default(),
        // Row 20: no config file or disk manifests in the harness: empty digest components.
        runtime: Arc::new(crate::runtime_status::RuntimeStatus::at_boot("", "", "")),
        // C3 / MNC-037: the harness installs its modules directly on the bus,
        // so the live set starts empty (the success path is production-only).
        wasm: Arc::new(crate::wasm_runtime::WasmRuntime::new(
            storage_root.to_path_buf(),
        )),
        channels: broadcast_routes::resolve_channels(&graph),
        presence: Arc::new(keel_realtime::PresenceHub::new()),
        // No pool in the builder: no durable store — the /metrics queue
        // series stays absent (tests inject one to prove the census).
        // Wave 6 P9: same posture for the batch ledger — tests inject a
        // ledger + admin store to prove the batch operations.
        queue: None,
        batches: None,
        // Wave 8 ADR 0009 (D-52 posture, like `queue`): no registry is
        // registered and no trace plane is attached in the harness — the
        // ops dashboard's sections degrade inline; tests inject handles.
        schedule: None,
        traces: None,
        route_inventory: graph_routes::route_inventory(&graph),
        middleware_catalog: keel_http::MiddlewareCatalog::builtin(),
        route_bindings,
        probes,
        throttle_store: Arc::new(keel_http::InMemoryRateLimitStore::new(
            keel_http::RateLimitConfig::default(),
        )),
        route_plans: Arc::new(std::sync::RwLock::new(None)),
        metrics: Arc::new(keel_metrics::MetricsRegistry::new(4096)),
        booted_at: std::time::Instant::now(),
        dashboard_enabled: true,
        // Sentinel (S5): an INERT runtime per harness — the incident plane,
        // status snapshot and capability gate all work without the worker
        // threads, so integration tests get production-shaped wiring without
        // spawning (and leaking) runtime threads per test case.
        telemetry: Some(
            keel_observability::ObservabilityRuntime::new(
                {
                    let mut tcfg = keel_observability::TelemetryConfig::default();
                    tcfg.wal.dir = storage_root.join("telemetry/wal");
                    tcfg.paths.incident_dir = storage_root.join("telemetry/control");
                    tcfg.paths.cost_file = storage_root.join("telemetry/cost.json");
                    tcfg.paths.health_dir = storage_root.join("telemetry/exporters");
                    tcfg
                },
                keel_observability::ServiceIdentity::new("kelson-demo-test", "test"),
                &[],
            )
            .expect("telemetry runtime constructs"),
        ),
        views,
        read_models,
        live,
        messages,
        error_renders,
        debug: false,
        problem_json: false,
        // Harness default: no cookie encryption, no terminating hooks. Both
        // are wired by `run()` (and layered by integration tests directly).
        cookie_cipher: None,
        terminating: Arc::new(crate::edge::TerminatingHooks::new()),
        signed_urls,
        tenants,
        static_files,
        assets,
        // Harness default: the P4 posture stays off (the switch is per
        // config); tests inject one to prove emission end to end.
        security_headers: keel_http::SecurityHeaders::default(),
        // Harness default: the argon2 baseline factors (the P5 drifted
        // fixture seeds its verifier through the stores directly).
        password_params: keel_identity::PasswordParams::default(),
        dummy_hash: Arc::new(std::sync::OnceLock::new()),
        // Harness default: the Laravel-posture policy — the P6 register/
        // reset enforcement tests exercise exactly the stock default.
        password_policy: keel_validation::PasswordPolicy::default(),
        // Harness default: the P7 posture — always-on for web-plane routes
        // with no skip paths; tests inject a bypass to prove it.
        csrf: keel_http::CsrfGuard::default(),
    };
    (state, graph, appt_store)
}

/// Wave 9 B-30 facet suite: discovery + guest ABI gates, bus dispatch
/// roundtrip, authz + capability denials, fuel -> 503, loader refusals.
/// Rides the crate's existing lib test binary (suite count stays 150).
#[cfg(test)]
mod wasm_tests;

#[cfg(test)]
mod views_tests {
    use super::views_config;

    #[test]
    fn relative_paths_resolve_against_the_workspace_root() {
        let section = keel_config::ViewsSection {
            paths: vec!["resources/views".into(), "modules/blog/views".into()],
            cache_dir: Some("storage/framework/views".into()),
            env: None,
        };
        let cfg = views_config(&section, std::path::Path::new("/srv/app"), "dev");
        assert_eq!(
            cfg.paths,
            vec![
                std::path::PathBuf::from("/srv/app/resources/views"),
                std::path::PathBuf::from("/srv/app/modules/blog/views"),
            ]
        );
        assert_eq!(
            cfg.cache_dir,
            Some(std::path::PathBuf::from("/srv/app/storage/framework/views"))
        );
        assert_eq!(cfg.env, "dev", "env follows app.env when not pinned");
    }

    #[test]
    fn absolute_paths_and_pinned_env_win() {
        let abs = std::env::temp_dir().join("kelson-abs-views");
        let section = keel_config::ViewsSection {
            paths: vec![abs.display().to_string()],
            cache_dir: None,
            env: Some("staging".into()),
        };
        let cfg = views_config(&section, std::path::Path::new("/srv/app"), "prod");
        assert_eq!(cfg.paths, vec![abs], "absolute roots are not re-rooted");
        assert!(cfg.cache_dir.is_none(), "None disables the compiled cache");
        assert_eq!(cfg.env, "staging");
    }

    #[test]
    fn empty_path_list_falls_back_to_the_laravel_default() {
        let section = keel_config::ViewsSection {
            paths: Vec::new(),
            cache_dir: None,
            env: None,
        };
        let cfg = views_config(&section, std::path::Path::new("/srv/app"), "dev");
        assert_eq!(
            cfg.paths,
            vec![std::path::PathBuf::from("/srv/app/resources/views")]
        );
    }
}

#[cfg(test)]
mod wave6_mail_tests {
    /// Wave 6 P1: the mail attachment cap mirrors the upload limit — both
    /// default to 8 MiB, so any attachment the upload edge accepts is
    /// always sendable (and a send never demands more than the edge
    /// stores). The two constants must not drift apart.
    #[test]
    fn mail_attachment_cap_matches_upload_limits() {
        assert_eq!(
            keel_notifications::DEFAULT_MAX_ATTACHMENT_BYTES as usize,
            keel_http::UploadLimits::default().max_file_bytes
        );
    }

    /// Wave 6 P5: notification HTML bodies render through the REAL Wave 2
    /// views engine — a fixture `views/notifications/<type>.html` receives
    /// the `to_database()` payload as context, and a template that cannot
    /// render fails the dispatch (fail-closed once a view port is wired).
    /// Wave 8 B-25: an indexed package registers its `views/` root under
    /// its own namespace (`billing::welcome`), unknown namespaces fail
    /// closed, and a package-less project installs no resolver at all
    /// (namespace lookups behave exactly like an unwired engine).
    #[test]
    fn package_view_namespaces_register_from_the_index() {
        let root = std::env::temp_dir().join(format!("kelson-pkgviews-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(root.join("packages").join("billing").join("views"))
            .expect("view dirs");
        std::fs::write(
            root.join("packages")
                .join("billing")
                .join("views")
                .join("welcome.html"),
            "pkg says hi",
        )
        .expect("fixture template");
        std::fs::write(
            root.join("packages.toml"),
            "[[package]]\nname = \"billing\"\nversion = \"0.1.0\"\npath = \"packages/billing\"\n",
        )
        .expect("index");

        let engine = keel_views::ViewsEngine::new(keel_views::ViewsConfig {
            paths: vec![],
            cache_dir: None,
            env: "test".into(),
        });
        crate::install_view_registry(&engine);
        crate::register_package_view_namespaces(&root, &engine);
        assert_eq!(
            engine
                .render("billing::welcome", serde_json::json!({}))
                .expect("package view resolves"),
            "pkg says hi"
        );
        // Dots map to directories under the package's view root.
        std::fs::create_dir_all(
            root.join("packages")
                .join("billing")
                .join("views")
                .join("admin"),
        )
        .expect("nested view dir");
        std::fs::write(
            root.join("packages")
                .join("billing")
                .join("views")
                .join("admin")
                .join("invoice.html"),
            "admin view",
        )
        .expect("nested template");
        assert_eq!(
            engine
                .render("billing::admin.invoice", serde_json::json!({}))
                .expect("dotted package view resolves"),
            "admin view"
        );
        // Unknown namespace -> VIEW-NOT-FOUND, never a panic.
        let err = engine
            .render("ghost::welcome", serde_json::json!({}))
            .expect_err("unknown namespace fails closed");
        assert_eq!(err.code, keel_views::engine::VIEW_NOT_FOUND);

        // No index -> no resolver installed -> namespaces stay closed.
        let bare =
            std::env::temp_dir().join(format!("kelson-pkgviews-bare-{}", uuid::Uuid::now_v7()));
        let engine = keel_views::ViewsEngine::new(keel_views::ViewsConfig {
            paths: vec![],
            cache_dir: None,
            env: "test".into(),
        });
        crate::install_view_registry(&engine);
        crate::register_package_view_namespaces(&bare, &engine);
        let err = engine
            .render("billing::welcome", serde_json::json!({}))
            .expect_err("no index means no namespaces");
        assert_eq!(err.code, keel_views::engine::VIEW_NOT_FOUND);

        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn notification_html_mail_renders_through_the_views_engine() {
        use keel_notifications::{
            AllowAllConsent, Channel, MailPort, Mailable, NotificationContext, NotificationDef,
            NotifyHub, ResolvedMailAttachment,
        };

        let root =
            std::env::temp_dir().join(format!("kelson-notif-views-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(root.join("notifications/appointment")).expect("view dirs");
        std::fs::write(
            root.join("notifications/appointment/booked.html"),
            "<p>Booked for {{ patient }} ({{ slots }} slot(s))</p>",
        )
        .expect("fixture template");
        let engine = std::sync::Arc::new(keel_views::ViewsEngine::new(keel_views::ViewsConfig {
            paths: vec![root.clone()],
            cache_dir: None,
            env: "test".into(),
        }));
        crate::install_view_registry(&engine);
        let mut hub = NotifyHub::empty()
            .with_view_renderer(std::sync::Arc::new(crate::host::ViewsNotificationRenderer(
                engine,
            )))
            .with_consent(std::sync::Arc::new(AllowAllConsent));
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        hub.mail = Some(Box::new(LogMail { sent: log.clone() }));
        let ctx = NotificationContext {
            principal_id: keel_foundation::PrincipalId::new(),
            tenant_id: None,
            locale: None,
            origin: keel_notifications::DeliveryOrigin::default(),
        };

        struct Booked {
            patient: &'static str,
            slots: u32,
        }
        impl NotificationDef for Booked {
            fn type_key(&self) -> &str {
                "appointment.booked"
            }
            fn to_mail(&self) -> Mailable {
                Mailable {
                    to: vec![],
                    cc: vec![],
                    bcc: vec![],
                    from: None,
                    reply_to: None,
                    subject: format!("Booked for {}", self.patient),
                    text: Some("text body".into()),
                    html: None,
                    headers: vec![],
                    attachments: vec![],
                }
            }
            fn to_sms(&self) -> String {
                unreachable!("mail path only")
            }
            fn to_push(&self) -> serde_json::Value {
                unreachable!("mail path only")
            }
            fn to_database(&self) -> serde_json::Value {
                serde_json::json!({ "patient": self.patient, "slots": self.slots })
            }
        }

        hub.dispatch_notification(
            &Booked {
                patient: "Ada",
                slots: 2,
            },
            Channel::Email,
            Some("ada@example.com"),
            &ctx,
        )
        .await
        .expect("dispatches through the real engine");
        {
            let sent = log.lock().unwrap();
            assert_eq!(sent.len(), 1);
            assert_eq!(
                sent[0].html.as_deref(),
                Some("<p>Booked for Ada (2 slot(s))</p>"),
                "fixture template renders the database payload as context"
            );
            assert_eq!(sent[0].to, vec!["ada@example.com".to_string()]);
        }

        // A declared template with no file on disk refuses the dispatch —
        // no silent text-only fallback once the view port is wired.
        struct Ghost;
        impl NotificationDef for Ghost {
            fn type_key(&self) -> &str {
                "ghost.notice"
            }
            fn to_mail(&self) -> Mailable {
                Mailable {
                    to: vec![],
                    cc: vec![],
                    bcc: vec![],
                    from: None,
                    reply_to: None,
                    subject: "ghost".into(),
                    text: Some("text body".into()),
                    html: None,
                    headers: vec![],
                    attachments: vec![],
                }
            }
            fn to_sms(&self) -> String {
                unreachable!("mail path only")
            }
            fn to_push(&self) -> serde_json::Value {
                unreachable!("mail path only")
            }
            fn to_database(&self) -> serde_json::Value {
                serde_json::json!({})
            }
        }
        let err = hub
            .dispatch_notification(&Ghost, Channel::Email, Some("ops@example.com"), &ctx)
            .await
            .expect_err("missing template refuses");
        assert_eq!(err.code, keel_foundation::codes::INTERNAL);
        assert_eq!(log.lock().unwrap().len(), 1, "nothing was sent");

        struct LogMail {
            sent: std::sync::Arc<std::sync::Mutex<Vec<Mailable>>>,
        }
        impl MailPort for LogMail {
            fn send(
                &self,
                _msg: &keel_notifications::NotifyMessage,
                _subject: &str,
            ) -> Result<(), keel_foundation::AppError> {
                Ok(())
            }
            fn send_mailable(
                &self,
                mail: &Mailable,
                _attachments: &[ResolvedMailAttachment],
            ) -> Result<(), keel_foundation::AppError> {
                mail.validate()?;
                self.sent.lock().unwrap().push(mail.clone());
                Ok(())
            }
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// Wave 6 P6: the REAL localization chain end to end — the shipped
    /// `platform/lang` catalogs load through the boot loader, the real
    /// `i18n::resolve` picks `fr` from `Accept-Language` (the edge's
    /// resolution, unchanged), and the REAL producer def
    /// (`kelson-mod-appointments::AppointmentBooked`) renders subject and
    /// text through the hub catalog with `{patient}` interpolated from
    /// the payload: FR bytes out of an FR request locale.
    #[tokio::test]
    async fn producer_mail_localizes_through_the_shipped_catalog_and_resolver() {
        use keel_notifications::{
            AllowAllConsent, Channel, MailPort, Mailable, NotificationContext, NotifyHub,
            ResolvedMailAttachment,
        };

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = std::sync::Arc::new(
            keel_config::load_messages(&root, &keel_config::I18nSection::default())
                .expect("shipped lang files load"),
        );
        let locale = crate::i18n::resolve(&catalog, None, None, Some("fr"));
        assert_eq!(locale, "fr");

        struct RecordingMail {
            sent: std::sync::Arc<std::sync::Mutex<Vec<Mailable>>>,
        }
        impl MailPort for RecordingMail {
            fn send(
                &self,
                _msg: &keel_notifications::NotifyMessage,
                _subject: &str,
            ) -> Result<(), keel_foundation::AppError> {
                Ok(())
            }
            fn send_mailable(
                &self,
                mail: &Mailable,
                _attachments: &[ResolvedMailAttachment],
            ) -> Result<(), keel_foundation::AppError> {
                mail.validate()?;
                self.sent.lock().unwrap().push(mail.clone());
                Ok(())
            }
        }

        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut hub =
            NotifyHub::with_catalog(catalog).with_consent(std::sync::Arc::new(AllowAllConsent));
        hub.mail = Some(Box::new(RecordingMail { sent: log.clone() }));

        let def = keel_appointments_contract::AppointmentBooked {
            patient: "Ada".into(),
            slot: "2026-09-01T10:00Z".into(),
            locale: Some(locale.clone()),
        };
        hub.dispatch_notification(
            &def,
            Channel::Email,
            Some("ada@example.com"),
            &NotificationContext {
                principal_id: keel_foundation::PrincipalId::new(),
                tenant_id: None,
                locale: Some(locale),
                origin: keel_notifications::DeliveryOrigin::default(),
            },
        )
        .await
        .expect("dispatches");

        let sent = log.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].subject, "Rendez-vous réservé pour Ada");
        assert_eq!(
            sent[0].text.as_deref(),
            Some("Rendez-vous réservé pour Ada"),
            "the catalog key resolves to FR text with the patient interpolated"
        );
        assert_eq!(sent[0].to, vec!["ada@example.com".to_string()]);
    }

    /// Wave 6 P6: the queued-delivery seam end to end — a `queue_via` def
    /// renders at dispatch (the producer's catalog resolves the FR key;
    /// the hub carries NO mail port, so an accidental inline path would
    /// fail loudly) and enqueues through the runtime's port over the
    /// in-memory job store; the claim surface reads the pre-rendered
    /// envelope back, and the drain hub (no catalog — I/O only) delivers
    /// the FR mail.
    #[tokio::test]
    async fn queue_via_enqueues_a_drainable_envelope_round_trip() {
        use keel_jobs::{DurableJob, JobStore as _};
        use keel_notifications::{
            AllowAllConsent, Channel, MailPort, Mailable, NotificationContext, NotificationDef,
            NotifyHub, ResolvedMailAttachment,
        };
        use platform_services::events::OutboxStorage as _;

        // Enqueue side: the port publishes a durable local outbox intent.
        // The worker handoff materializes that intent into the job store.
        let jobs = std::sync::Arc::new(keel_jobs::InMemoryJobStore::new());
        let outbox = std::sync::Arc::new(platform_services::events::InMemoryOutboxStore::new());
        let publisher = adapters::job_intent::JobIntentPublisher::new(outbox.clone());
        let mut registry = keel_jobs::JobRegistry::new();
        registry
            .register(keel_jobs::JobDef::new(
                keel_notifications::NOTIFICATION_SEND_JOB,
            ))
            .expect("def registers");
        let port = crate::host::JobQueuePort::new(publisher, std::sync::Arc::new(registry));

        struct QueuedNotice;
        impl NotificationDef for QueuedNotice {
            fn type_key(&self) -> &str {
                "notice.queued"
            }
            fn to_mail(&self) -> Mailable {
                Mailable {
                    to: vec![],
                    cc: vec![],
                    bcc: vec![],
                    from: None,
                    reply_to: None,
                    subject: "notifications.appointment_booked".into(),
                    text: Some("notifications.appointment_booked".into()),
                    html: None,
                    headers: vec![],
                    attachments: vec![],
                }
            }
            fn to_sms(&self) -> String {
                unreachable!("mail channel only")
            }
            fn to_push(&self) -> serde_json::Value {
                unreachable!("mail channel only")
            }
            fn to_database(&self) -> serde_json::Value {
                serde_json::json!({ "patient": "Ada" })
            }
            fn queue_via(&self) -> Option<&str> {
                Some(keel_notifications::NOTIFICATION_SEND_JOB)
            }
        }

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = std::sync::Arc::new(
            keel_config::load_messages(&root, &keel_config::I18nSection::default())
                .expect("shipped lang files load"),
        );
        let producer_hub = NotifyHub::with_catalog(catalog)
            .with_consent(std::sync::Arc::new(AllowAllConsent))
            .with_queue(Box::new(port));
        // The dispatch's origin: the correlation of the request behind it.
        let correlation = keel_foundation::CorrelationId::new();
        producer_hub
            .dispatch_notification(
                &QueuedNotice,
                Channel::Email,
                Some("ada@example.com"),
                &NotificationContext {
                    principal_id: keel_foundation::PrincipalId::new(),
                    tenant_id: None,
                    locale: Some("fr".into()),
                    origin: keel_notifications::DeliveryOrigin::from_request(correlation),
                },
            )
            .await
            .expect("queued, never delivered inline");

        // Exercise the durable outbox -> job-store handoff boundary. The
        // production worker uses JobOutboxHandoffPump; this focused host test
        // validates the same versioned intent envelope and only acknowledges
        // the outbox after the stable job has been materialized.
        let handoff_now = adapters::job_intent::system_epoch_ms();
        let mut intents = outbox
            .claim_topic_batch(
                "notification-test-handoff",
                30_000,
                1,
                None,
                platform_services::events::LOCAL_JOB_ENQUEUE_TOPIC,
                handoff_now,
            )
            .await
            .expect("local job intent is claimable");
        let intent = intents.pop().expect("one job intent was published");
        let lease_token = intent.lease_token.expect("handoff claim is fenced");
        let job: DurableJob = serde_json::from_value(
            intent
                .payload
                .get("job")
                .cloned()
                .expect("job envelope exists"),
        )
        .expect("job intent contains a durable job");
        jobs.enqueue(job).expect("job materializes once");
        outbox
            .mark_published_fenced(
                intent.id,
                "notification-test-handoff",
                lease_token,
                handoff_now,
            )
            .await
            .expect("outbox acknowledges only after materialization");

        // The claim surface reads the durable job back …
        let job = jobs
            .claim("drain-worker")
            .expect("store claims")
            .expect("one job enqueued");
        assert_eq!(job.name, keel_notifications::NOTIFICATION_SEND_JOB);
        // …and the row carries the correlation of the request that caused it,
        // so a worker is traceable back to the request (row 7).
        assert_eq!(
            job.correlation_id,
            Some(correlation),
            "the durable job row carries the request's correlation"
        );
        assert_eq!(
            job.causation_id,
            Some(correlation),
            "and the request is the direct cause"
        );
        let envelope: keel_notifications::QueuedNotificationDelivery =
            serde_json::from_value(job.payload).expect("envelope payload");
        assert_eq!(
            envelope.v,
            keel_notifications::QueuedNotificationDelivery::VERSION
        );
        assert_eq!(envelope.type_key, "notice.queued");
        // … with the FR subject already baked in at enqueue.
        let pre_rendered = match &envelope.payload {
            keel_notifications::DeliveryPayload::Mail(mail) => mail.clone(),
            other => panic!("mail payload expected, got {other:?}"),
        };

        // Drain side: a fresh hub with NO catalog — only I/O.
        struct RecordingMail {
            sent: std::sync::Arc<std::sync::Mutex<Vec<Mailable>>>,
        }
        impl MailPort for RecordingMail {
            fn send(
                &self,
                _msg: &keel_notifications::NotifyMessage,
                _subject: &str,
            ) -> Result<(), keel_foundation::AppError> {
                Ok(())
            }
            fn send_mailable(
                &self,
                mail: &Mailable,
                _attachments: &[ResolvedMailAttachment],
            ) -> Result<(), keel_foundation::AppError> {
                mail.validate()?;
                self.sent.lock().unwrap().push(mail.clone());
                Ok(())
            }
        }
        assert_eq!(pre_rendered.subject, "Rendez-vous réservé pour Ada");
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut drain_hub = NotifyHub::empty();
        drain_hub.mail = Some(Box::new(RecordingMail { sent: log.clone() }));
        drain_hub
            .deliver_queued(envelope)
            .await
            .expect("drain delivers");

        let sent = log.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].subject, "Rendez-vous réservé pour Ada");
        assert_eq!(sent[0].to, vec!["ada@example.com".to_string()]);
    }
}

#[cfg(test)]
mod read_replica_tests {
    use super::read_replica_pool;

    fn config(replica: Option<&str>) -> keel_config::FrozenConfig {
        let cfg = keel_config::PlatformConfig {
            database: Some(keel_config::DatabaseSection {
                driver: keel_config::DatabaseDriver::Postgres,
                conn: keel_config::DatabaseConfig {
                    url: "postgres://127.0.0.1:1/keel".to_string(),
                    max_connections: 2,
                    run_migrations: false,
                    required: false,
                },
                read_replica_url: replica.map(str::to_string),
            }),
            ..Default::default()
        };
        cfg.freeze()
    }

    /// F-9 (read/write split): the replica is OPTIONAL. No
    /// `[database].read_replica_url` means no replica pool at all — the
    /// store behaves exactly as before, on the primary.
    #[tokio::test]
    async fn no_configured_replica_means_no_read_pool() {
        let frozen = config(None);
        assert!(frozen.read_replica_url().is_none());
        assert!(
            read_replica_pool(&frozen).await.is_none(),
            "no replica configured -> no read pool"
        );
    }

    /// An UNREACHABLE replica is not fatal: boot warns and every read stays
    /// on the primary. A replica outage must not take the app down.
    #[tokio::test]
    async fn an_unreachable_replica_is_not_fatal() {
        let frozen = config(Some("postgres://127.0.0.1:1/replica"));
        assert_eq!(
            frozen.read_replica_url(),
            Some("postgres://127.0.0.1:1/replica")
        );
        assert!(
            read_replica_pool(&frozen).await.is_none(),
            "an unreachable replica degrades to the primary, it does not fail boot"
        );
    }
}

#[cfg(test)]
mod wave6_disk_tests {
    use super::disk_registry;

    /// Wave 6 P2: an empty `[storage]` section yields exactly one synthetic
    /// `local` disk at the fallback root (dev/test parity with the
    /// pre-disk wiring), and objects round-trip through the port.
    #[test]
    fn synthetic_local_disk_fills_an_empty_storage_section() {
        let root =
            std::env::temp_dir().join(format!("kelson-disks-synth-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).expect("temp root");
        let registry = disk_registry(&keel_config::StorageConfig::default(), &root).unwrap();
        assert_eq!(registry.default_name(), "local");
        assert_eq!(registry.names(), vec!["local"]);
        registry.validate_default().unwrap();
        let (name, entry) = registry.resolve(None).unwrap();
        assert_eq!(name, "local");
        assert!(matches!(
            entry.visibility,
            keel_storage::Visibility::Private
        ));
        let obj = entry.port.put("uploads", "a.txt", b"x".to_vec()).unwrap();
        assert_eq!(entry.port.get(&obj).unwrap(), b"x");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Declared disks map drivers to adapters and carry visibility/url into
    /// the registry entry; malformed sections refuse boot (missing
    /// root/bucket, an unknown `storage.default`).
    #[test]
    fn declared_disks_map_to_adapters_and_bad_sections_refuse_boot() {
        let root = std::env::temp_dir().join(format!("kelson-disks-decl-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).expect("temp root");
        let mut section = keel_config::StorageConfig {
            default: "cdn".into(),
            ..Default::default()
        };
        section.disks.insert(
            "assets".into(),
            keel_config::DiskConfig {
                driver: keel_config::DiskDriver::Local,
                root: Some("storage/app".into()),
                bucket: None,
                url: None,
                visibility: keel_config::DiskVisibility::Private,
            },
        );
        section.disks.insert(
            "cdn".into(),
            keel_config::DiskConfig {
                driver: keel_config::DiskDriver::Local,
                root: Some(root.join("cdn").to_string_lossy().into_owned()),
                bucket: None,
                url: Some("https://cdn.example.com".into()),
                visibility: keel_config::DiskVisibility::Public,
            },
        );
        let registry = disk_registry(&section, &root).unwrap();
        assert_eq!(registry.names(), vec!["assets", "cdn"]);
        registry.validate_default().unwrap();
        // Public issuance resolves through the `url` base (`{base}/{bucket}/{key}`).
        let obj = keel_storage::ObjectRef {
            bucket: "b".into(),
            key: "k/f.png".into(),
        };
        assert_eq!(
            registry.url_for("cdn", &obj, 30).unwrap(),
            "https://cdn.example.com/b/k/f.png"
        );

        // local without `root` refuses boot.
        let mut bad = keel_config::StorageConfig::default();
        bad.disks.insert(
            "d".into(),
            keel_config::DiskConfig {
                driver: keel_config::DiskDriver::Local,
                root: None,
                bucket: None,
                url: None,
                visibility: keel_config::DiskVisibility::Private,
            },
        );
        let err = disk_registry(&bad, &root).unwrap_err();
        assert!(
            err.public_message.contains("root"),
            "{}",
            err.public_message
        );

        // s3 without `bucket` refuses boot.
        let mut bad = keel_config::StorageConfig::default();
        bad.disks.insert(
            "d".into(),
            keel_config::DiskConfig {
                driver: keel_config::DiskDriver::S3,
                root: None,
                bucket: None,
                url: None,
                visibility: keel_config::DiskVisibility::Private,
            },
        );
        let err = disk_registry(&bad, &root).unwrap_err();
        assert!(
            err.public_message.contains("bucket"),
            "{}",
            err.public_message
        );

        // A `storage.default` naming no registered disk refuses boot.
        let mut bad = keel_config::StorageConfig {
            default: "nope".into(),
            ..Default::default()
        };
        bad.disks.insert(
            "d".into(),
            keel_config::DiskConfig {
                driver: keel_config::DiskDriver::Local,
                root: Some(root.join("d").to_string_lossy().into_owned()),
                bucket: None,
                url: None,
                visibility: keel_config::DiskVisibility::Private,
            },
        );
        let err = disk_registry(&bad, &root).unwrap_err();
        assert!(
            err.public_message.contains("nope"),
            "{}",
            err.public_message
        );
        std::fs::remove_dir_all(&root).ok();
    }
}

#[cfg(test)]
mod wave7_signed_url_ttl_tests {
    use super::{signed_url_max_ttl_secs, SIGNED_URL_TTL_CEILING_SECS};

    /// Wave 7 P6 (19-PARITY "over-bound → boot-refusing config error"): a
    /// `security.signed_urls.max_ttl_secs` above the hard ceiling refuses
    /// boot; the default and the ceiling itself pass through to the gate.
    #[test]
    fn over_bound_signed_url_ttl_refuses_boot() {
        let mut security = keel_config::SecuritySection::default();
        assert_eq!(
            signed_url_max_ttl_secs(&security).expect("the default bound is in range"),
            604_800,
            "the default is the documented 7 days"
        );
        security.signed_urls.max_ttl_secs = SIGNED_URL_TTL_CEILING_SECS;
        signed_url_max_ttl_secs(&security).expect("the ceiling itself passes");
        security.signed_urls.max_ttl_secs = SIGNED_URL_TTL_CEILING_SECS + 1;
        let err = signed_url_max_ttl_secs(&security).expect_err("over-bound refuses boot");
        assert!(
            err.public_message.contains("max_ttl_secs"),
            "{}",
            err.public_message
        );
    }
}

// ------------------------------------------- Row 16: config-poller lifecycle

#[cfg(test)]
mod config_poll_tests {
    use super::{note_config_poll, ConfigPoll};
    use keel_lifecycle::{ModuleRegistry, ModuleState};
    use std::sync::Arc;

    /// A registry with one module tracked at Ready (what the host leaves
    /// after a successful boot).
    fn tracked_ready(name: &str) -> Arc<std::sync::RwLock<ModuleRegistry>> {
        let mut registry = ModuleRegistry::new();
        registry.discover(name);
        registry.advance(name, ModuleState::Validated).unwrap();
        registry.advance(name, ModuleState::Registered).unwrap();
        registry.advance(name, ModuleState::Initialized).unwrap();
        registry.advance(name, ModuleState::Ready).unwrap();
        Arc::new(std::sync::RwLock::new(registry))
    }

    #[test]
    fn refused_reload_degrades_config_and_a_landed_reload_recovers_it() {
        let modules = tracked_ready("config");
        note_config_poll(&modules, ConfigPoll::Refused);
        assert_eq!(
            modules.read().unwrap().state("config"),
            Some(ModuleState::Degraded)
        );
        // A second refusal stays degraded (no invalid-transition error).
        note_config_poll(&modules, ConfigPoll::Refused);
        assert_eq!(
            modules.read().unwrap().state("config"),
            Some(ModuleState::Degraded)
        );
        // Unchanged is a no-op: the revision is still refused.
        note_config_poll(&modules, ConfigPoll::Unchanged);
        assert_eq!(
            modules.read().unwrap().state("config"),
            Some(ModuleState::Degraded)
        );
        // A reload that lands recovers the module.
        note_config_poll(&modules, ConfigPoll::Reloaded);
        assert_eq!(
            modules.read().unwrap().state("config"),
            Some(ModuleState::Ready)
        );
        // Reload while ready is a no-op (no invalid recover).
        note_config_poll(&modules, ConfigPoll::Reloaded);
        assert_eq!(
            modules.read().unwrap().state("config"),
            Some(ModuleState::Ready)
        );
    }

    #[test]
    fn untracked_modules_are_left_alone() {
        let modules = tracked_ready("other");
        // A refused reload with no `config` module: nothing to degrade, and
        // the tracked module is untouched.
        note_config_poll(&modules, ConfigPoll::Refused);
        assert_eq!(modules.read().unwrap().state("config"), None);
        assert_eq!(
            modules.read().unwrap().state("other"),
            Some(ModuleState::Ready)
        );
    }
}

/// The runtime driver swap: a configuration reload changes the cache
/// driver **under the running service**.
///
/// The deployment's infrastructure follows its configuration without a
/// rebuild and without a restart - the promise the driver registry was
/// built for.
#[cfg(test)]
mod cache_driver_tests {
    use super::cache_driver::CacheDriverReloader;
    use keel_caching::{CacheCapabilities, CacheDriver, CacheDriverRegistry, CachePort};
    use keel_config::ConfigReloader;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    /// A store that remembers what it was asked to hold.
    #[derive(Default)]
    struct FakeStore {
        entries: Mutex<BTreeMap<String, Vec<u8>>>,
    }

    impl CachePort for FakeStore {
        fn get(&self, key: &str) -> Option<Vec<u8>> {
            self.entries.lock().unwrap().get(key).cloned()
        }
        fn put(&self, key: &str, value: Vec<u8>, _ttl: Option<u64>) {
            self.entries.lock().unwrap().insert(key.to_string(), value);
        }
        fn delete(&self, key: &str) {
            self.entries.lock().unwrap().remove(key);
        }
        fn invalidate_prefix(&self, prefix: &str) {
            self.entries
                .lock()
                .unwrap()
                .retain(|k, _| !k.starts_with(prefix));
        }
        fn put_if_absent(&self, key: &str, value: Vec<u8>, _ttl: Option<u64>) -> bool {
            let mut entries = self.entries.lock().unwrap();
            if entries.contains_key(key) {
                false
            } else {
                entries.insert(key.to_string(), value);
                true
            }
        }
        fn delete_if_equals(&self, key: &str, expected: &[u8]) -> bool {
            let mut entries = self.entries.lock().unwrap();
            match entries.get(key) {
                Some(current) if current == expected => {
                    entries.remove(key);
                    true
                }
                _ => false,
            }
        }
    }

    /// A registry with the local driver active, and (optionally) the shared
    /// one registered alongside it.
    fn registry(shared_registered: bool) -> Arc<CacheDriverRegistry> {
        let mut registry = CacheDriverRegistry::new();
        registry.register(CacheDriver::with_builder(
            "memory",
            CacheCapabilities::process_local(16),
            || {
                let store: Arc<dyn CachePort> = Arc::new(FakeStore::default());
                Ok(store)
            },
        ));
        if shared_registered {
            registry.register(CacheDriver::with_builder(
                "redis",
                CacheCapabilities::shared(),
                || {
                    let store: Arc<dyn CachePort> = Arc::new(FakeStore::default());
                    Ok(store)
                },
            ));
        }
        registry
            .activate("memory")
            .expect("the local driver activates");
        Arc::new(registry)
    }

    /// A configuration snapshot that names a driver.
    fn snapshot(driver: keel_config::CacheDriver) -> keel_config::ConfigSnapshot {
        let mut config = keel_config::PlatformConfig::default();
        config.cache.driver = driver;
        keel_config::ConfigSnapshot {
            version: 2,
            config,
            hash: "cache-driver-test".to_string(),
        }
    }

    #[test]
    fn a_reload_swaps_the_active_cache_driver_under_the_running_service() {
        let registry = registry(true);
        let holder = registry.holder().expect("the holder exists");
        let service = keel_caching::CacheService::with_holder(holder.clone());
        service.put("k", &serde_json::json!({"driver": "memory"}), None);
        assert_eq!(
            service.get("k"),
            Some(serde_json::json!({"driver": "memory"}))
        );

        let reloader = CacheDriverReloader::new(Arc::clone(&registry));
        reloader.on_reload(&snapshot(keel_config::CacheDriver::Redis));

        assert_eq!(
            registry.active().unwrap().unwrap().name(),
            "redis",
            "the configuration named the shared driver"
        );
        assert!(
            registry.active_is_shared().unwrap(),
            "the capability manifest follows the driver"
        );
        assert_eq!(registry.swaps(), 1, "the swap is the operator's evidence");
        assert_eq!(
            service.get("k"),
            None,
            "the running service must read the NEW driver"
        );
        service.put("k", &serde_json::json!({"driver": "redis"}), None);
        assert_eq!(
            service.get("k"),
            Some(serde_json::json!({"driver": "redis"}))
        );
    }

    #[test]
    fn a_reload_that_names_an_unregistered_driver_keeps_the_current_one() {
        let registry = registry(false);
        let holder = registry.holder().expect("the holder exists");
        let service = keel_caching::CacheService::with_holder(holder);
        service.put("k", &serde_json::json!({"driver": "memory"}), None);

        let reloader = CacheDriverReloader::new(Arc::clone(&registry));
        reloader.on_reload(&snapshot(keel_config::CacheDriver::Redis));

        assert_eq!(
            registry.active().unwrap().unwrap().name(),
            "memory",
            "a refused swap leaves the current driver active"
        );
        assert_eq!(registry.swaps(), 0, "nothing changed");
        assert_eq!(
            service.get("k"),
            Some(serde_json::json!({"driver": "memory"})),
            "the service keeps reading the driver it had"
        );
    }
}

// Row 19 (auth mail): the `[mail]` failover chain behind the notifications
// `MailPort`, wired into `AppState::mail` at boot (harness leaves it `None`).
mod mail;

/// Harness boot with the appointments handlers bound to the caller's model
/// store (Row 19): the HTTP-over-PostgreSQL e2e seam — production's
/// `PersistenceProvider` binds the same handlers to `PgModelStore` when the
/// driver pool is up. Every other suite keeps the in-memory backend through
/// `build_app_state` below.
pub fn build_app_state_with_backend(
    storage_root: &std::path::Path,
    sessions_enabled: bool,
    registration_open: bool,
    appt_backend: std::sync::Arc<dyn keel_models::ModelStore>,
) -> (
    routes::AppState,
    keel_registry::PlatformGraph,
    HarnessAppStore,
) {
    build_app_state_inner(
        storage_root,
        sessions_enabled,
        registration_open,
        appt_backend,
    )
}

/// The harness boot every suite builds on: appointments over a fresh
/// in-memory model store (S7 test plan).
pub fn build_app_state(
    storage_root: &std::path::Path,
    sessions_enabled: bool,
    registration_open: bool,
) -> (
    routes::AppState,
    keel_registry::PlatformGraph,
    HarnessAppStore,
) {
    build_app_state_inner(
        storage_root,
        sessions_enabled,
        registration_open,
        // The harness default is the in-memory store every suite pins.
        std::sync::Arc::new(keel_models::InMemoryModelStore::new()),
    )
}

// ------------------------------------------------- module artifacts (C.2)
//
// Everything below is appended at the END of the file on purpose:
// `platform/docs/20-ARCHITECTURE-VERIFICATION.md` cites this file by exact
// line number, and appending is the only kind of edit that shifts none of
// them.

/// The prepared module artifacts, compiled ONCE per process.
///
/// Compiling a guest dominates everything else about loading one --
/// cranelift over a release artifact costs seconds, and a debug-built host
/// pays tens of seconds for the same bytes -- while what separates one
/// *instance* of a generation from another is a cell. So the plugins are
/// prepared here a single time, and each harness takes a
/// [`keel_wasm::WasmPlugin::reinstantiate`] of them: the compiled code is
/// shared, the services are this harness's own. Without that split the
/// integration harness would pay a full compile per `app()` call.
static PREPARED_MODULES: std::sync::OnceLock<keel_wasm::WasmHandlerBundle> =
    std::sync::OnceLock::new();

/// Build the host's root SecretProvider registry. Dev/test may resolve
/// secrets from environment variables and an optional mounted file root;
/// Staging/Production accept only a mounted file-secret root and never fall
/// back to process environment variables. Deployments that use a cloud vault
/// should inject its SecretProvider at this composition boundary.
fn host_secret_provider(
    env: &Environment,
) -> Result<Arc<dyn keel_contracts::SecretProvider>, Box<dyn std::error::Error>> {
    use keel_config::secrets::{CompositeProvider, EnvProvider, FileProvider};

    let composite = match env {
        Environment::Dev | Environment::Test => {
            let mut providers =
                CompositeProvider::new().register("env", Arc::new(EnvProvider::new(true)));
            if let Some(root) = std::env::var_os("KEEL_SECRETS_DIR") {
                let requested = std::path::PathBuf::from(root);
                let canonical = std::fs::canonicalize(&requested)
                    .map_err(|error| format!("KEEL_SECRETS_DIR cannot be resolved: {error}"))?;
                if !canonical.is_dir() {
                    return Err("KEEL_SECRETS_DIR must resolve to a directory".into());
                }
                providers = providers.register("file", Arc::new(FileProvider::new(canonical)));
            }
            providers
        }
        Environment::Staging | Environment::Prod => {
            let requested = std::env::var_os("KEEL_SECRETS_DIR")
                .ok_or("Staging/Production host security requires KEEL_SECRETS_DIR; environment-variable secret fallback is forbidden")?;
            let canonical = std::fs::canonicalize(std::path::PathBuf::from(requested))
                .map_err(|error| format!("KEEL_SECRETS_DIR cannot be resolved: {error}"))?;
            if !canonical.is_dir() {
                return Err("KEEL_SECRETS_DIR must resolve to a directory".into());
            }
            CompositeProvider::new().register("file", Arc::new(FileProvider::new(canonical)))
        }
    };
    Ok(Arc::new(composite))
}

/// A tenant application pool is deliberately smaller than the control-plane
/// pool. It is bounded independently and cannot be expanded beyond 16
/// connections by environment configuration.
fn mysql_tenant_pool_max_connections() -> Result<u32, Box<dyn std::error::Error>> {
    let configured =
        std::env::var("KEEL_MYSQL_TENANT_POOL_MAX_CONNECTIONS").unwrap_or_else(|_| "4".to_string());
    let parsed: u32 = configured
        .parse()
        .map_err(|_| "KEEL_MYSQL_TENANT_POOL_MAX_CONNECTIONS must be an integer")?;
    if !(1..=16).contains(&parsed) {
        return Err("KEEL_MYSQL_TENANT_POOL_MAX_CONNECTIONS must be in the range 1..=16".into());
    }
    Ok(parsed)
}

/// The workspace root this crate was built from.
///
/// `packages.toml` resolves every path in it against the workspace root, so
/// this is what makes the index load the same from a test binary's working
/// directory (the crate dir) and from whatever directory an operator chose
/// to run `cargo run` in.
fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Register every indexed application module on this harness's bus.
///
/// Each generation is a fresh instance of the cached compilation, committed
/// and wired to THIS harness's stores before its handlers are built -- the
/// ordering the boot path follows, because the stores a plugin's seam
/// imports reach are created here and the plugin has to see these ones.
fn install_wasm_modules(
    bus: &mut keel_command::CommandBus,
    tenant_backend: std::sync::Arc<dyn keel_models::ModelStore>,
    global_backend: std::sync::Arc<dyn keel_models::ModelStore>,
    token_store: std::sync::Arc<dyn keel_tokens::TokenStore>,
    notify_hub: std::sync::Arc<keel_notifications::NotifyHub>,
    phi: &keel_appointments_contract::PhiSealer,
) {
    let prepared = PREPARED_MODULES.get_or_init(|| {
        load_wasm_plugins(&workspace_root())
            .expect("the indexed module artifacts prepare")
            .expect("packages.toml indexes the application modules")
    });

    for plugin in &prepared.1 {
        let fresh = std::sync::Arc::new(plugin.reinstantiate());
        // `oauth_clients` is global, never tenant keyed, so that module gets a
        // backend of its own rather than sharing the appointments one.
        let backend = if plugin.manifest().name() == "oauth2" {
            global_backend.clone()
        } else {
            tenant_backend.clone()
        };
        fresh
            .install_services(
                keel_wasm::ModuleHostServices::new(backend, token_store.clone())
                    .with_notifications(std::sync::Arc::new(HubSink(std::sync::Arc::clone(
                        &notify_hub,
                    ))))
                    .with_phi_sealer(phi.0.clone()),
            )
            .expect("a fresh instance has no services installed yet");
        fresh.commit().expect("a fresh generation commits");
        let built = keel_wasm::handlers(std::sync::Arc::clone(&fresh))
            .expect("a committed generation's declared capabilities build");
        for handler in built {
            bus.register(handler).expect("module handler registers");
        }
    }
}

/// The platform notify hub behind the seam's fifth import (ADR 0020 §5).
///
/// The runtime owns this adapter for the same reason it owns the job-queue
/// port: the service crate cannot depend on the seam's contract, and the
/// seam's contract cannot depend on the notification service. One small
/// type in between keeps both crates pointing the way they already did.
struct HubSink(std::sync::Arc<keel_notifications::NotifyHub>);

/// The registry that makes a module's event name mean something.
///
/// A name nothing is registered under is a loud dispatch error, never a
/// silent drop -- the same posture the queued-delivery port takes, so a
/// typo in a guest is refused where it is declared rather than discovered
/// in an inbox that quietly stayed empty.
fn notification_def_for(
    event: &str,
    payload: &serde_json::Value,
    locale: Option<String>,
) -> Result<Box<dyn keel_notifications::NotificationDef>, keel_foundation::AppError> {
    let field = |name: &str| {
        payload
            .get(name)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    match event {
        keel_appointments_contract::EVENT_BOOKED => {
            Ok(Box::new(keel_appointments_contract::AppointmentBooked {
                patient: field("patient"),
                slot: field("slot"),
                locale,
            }))
        }
        keel_appointments_contract::EVENT_CANCELLED => {
            Ok(Box::new(keel_appointments_contract::AppointmentCancelled {
                patient: field("patient"),
                slot: field("slot"),
                locale,
            }))
        }
        keel_orders_contract::EVENT_ORDER_PLACED => {
            Ok(Box::new(keel_orders_contract::OrderPlacedNotification {
                order_id: field("order_id"),
                total_amount: payload
                    .get("total_amount")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                currency: field("currency"),
                locale,
            }))
        }
        keel_orders_contract::EVENT_ORDER_PAID => {
            Ok(Box::new(keel_orders_contract::OrderPaidNotification {
                order_id: field("order_id"),
                total_amount: payload
                    .get("total_amount")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                currency: field("currency"),
                locale,
            }))
        }
        keel_orders_contract::EVENT_INVOICE_ISSUED => {
            Ok(Box::new(keel_orders_contract::InvoiceIssuedNotification {
                order_id: field("order_id"),
                invoice_id: field("invoice_id"),
                total_amount: payload
                    .get("total_amount")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                currency: field("currency"),
                locale,
            }))
        }
        other => Err(keel_foundation::AppError::not_implemented(format!(
            "no notification is registered under the name {other}"
        ))),
    }
}

impl keel_module_contract::NotificationSink for HubSink {
    fn deliver(
        &self,
        request: keel_module_contract::NotificationRequest,
        envelope: keel_module_contract::NotificationEnvelope,
    ) -> keel_module_contract::DeliveryFuture {
        let hub = std::sync::Arc::clone(&self.0);
        Box::pin(async move {
            let ctx = keel_notifications::NotificationContext {
                principal_id: envelope.principal_id,
                tenant_id: envelope.tenant_id,
                locale: envelope.locale.clone(),
                // The envelope's correlation rides along: a queued delivery
                // stamps it onto the durable job row.
                origin: keel_notifications::DeliveryOrigin {
                    correlation_id: envelope.correlation_id,
                    causation_id: envelope.causation_id,
                },
            };
            let def = notification_def_for(&request.event, &request.payload, envelope.locale)?;
            hub.dispatch_notification(
                def.as_ref(),
                keel_notifications::Channel::Database,
                None,
                &ctx,
            )
            .await
        })
    }
}

#[cfg(test)]
mod kf09_session_secret_tests {
    use super::*;

    #[test]
    fn durable_session_secret_is_mandatory_outside_dev_test() {
        assert!(session_secret_for(&Environment::Prod, true, None).is_err());
        assert!(session_secret_for(&Environment::Staging, true, None).is_err());
        assert!(session_secret_for(&Environment::Prod, true, Some("short")).is_err());
        let stable_key = "x".repeat(32);
        assert!(session_secret_for(&Environment::Prod, true, Some(stable_key.as_str())).is_ok());
    }

    #[test]
    fn ephemeral_session_secret_is_limited_to_dev_test_or_disabled_sessions() {
        assert!(
            session_secret_for(&Environment::Dev, true, None)
                .unwrap()
                .len()
                >= 32
        );
        assert!(
            session_secret_for(&Environment::Test, true, None)
                .unwrap()
                .len()
                >= 32
        );
        assert!(
            session_secret_for(&Environment::Prod, false, None)
                .unwrap()
                .len()
                >= 32
        );
    }
}
