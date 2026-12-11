//! Boot topology for kelson-demo (11-SPEC §10/G03/G04).
//! Providers boot in phase order: Foundation -> Kernel -> Platform -> Modules.
//! DB probing happens BEFORE host boot (init must stay I/O-free); the probe
//! result selects the postgres or in-memory backend (degraded boot, D-52).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use adapters::database::mysql::DbPool;
use adapters::database::mysql::{MySqlTenantPoolRegistry, MySqlTenantSchemaCoordinator};
use adapters::database::postgres::{PgIdempotency, PostgresBackend};
use eghil_command::CommandBus;
use eghil_config::FrozenConfig;
use eghil_context::{ExecutionContext, PrincipalContext, ScopeSnapshot, TenantContext};
use eghil_contracts::SecretProvider;
use eghil_execution::{
    AuthorizationPort, AuthzRequest, BoxFuture, ExecutionBackend, ExecutionPlan, ExecutionUnit,
    IdempotencyPort, InMemoryBackend, InMemoryIdempotency, OperationHandler,
};
use eghil_foundation::{
    AppError, AuthorizationRevision, ExecutionProfileKind, OperationId, PrincipalId, SecurityPlane,
    TenantId,
};
use eghil_lifecycle::{BootError, Phase, Provider, ServiceRegistry};
use eghil_policy::{PlatformPolicyAuthz, PolicyAuthz, PolicyEngine};
use serde_json::Value;
use std::path::PathBuf;
use time::OffsetDateTime;

/// Dev-only fixed identities for the demo.echo golden path (never used in prod).
pub const DEV_TENANT_UUID: &str = "00000000-0000-0000-0000-0000000000d1";
pub const DEV_PRINCIPAL_UUID: &str = "00000000-0000-0000-0000-0000000000a1";
/// Synthetic internal actor for boot-time flag evaluation (the host itself).
pub const BOOT_ACTOR_UUID: &str = "00000000-0000-0000-0000-0000000000fe";
/// Wave 1: synthetic principal for anonymous reach on public routes whose
/// handler plan does not require authorization (never used outside that
/// narrow path).
pub const ANONYMOUS_PRINCIPAL_UUID: &str = "00000000-0000-0000-0000-0000000000a0";

/// The anonymous principal identity (public-route dispatch only).
pub fn anonymous_principal() -> PrincipalId {
    PrincipalId::from_uuid(uuid::Uuid::parse_str(ANONYMOUS_PRINCIPAL_UUID).expect("static uuid"))
}

/// Liveness/readiness carrier shared between kernel providers and routes.
pub struct SystemHealth {
    pub degraded: AtomicBool,
    pub reason: Mutex<String>,
    pub services: Mutex<Vec<String>>,
}

impl SystemHealth {
    pub fn new(degraded: bool, reason: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            degraded: AtomicBool::new(degraded),
            reason: Mutex::new(reason.into()),
            services: Mutex::new(Vec::new()),
        })
    }
    pub fn is_degraded(&self) -> bool {
        self.degraded.load(Ordering::SeqCst)
    }
}

pub struct ConfigProvider {
    pub config: FrozenConfig,
    pub health: Arc<SystemHealth>,
}

impl Provider for ConfigProvider {
    fn name(&self) -> &str {
        "config"
    }
    fn phase(&self) -> Phase {
        Phase::Foundation
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("platform.config", self.config.shared())?;
        r.insert("system.health", self.health.clone())
    }
}

/// Wave 2 error rendering: publishes the shared error-render registry so
/// modules register per-code status/view/reportable overrides and custom
/// renderers from their own `Provider::init`. Foundation phase, so every
/// module provider sees it; the dispatch edge reads the same `Arc`.
pub struct ErrorRenderProvider {
    pub registry: Arc<eghil_http::ErrorRenderRegistry>,
}

impl Provider for ErrorRenderProvider {
    fn name(&self) -> &str {
        "error-renders"
    }
    fn phase(&self) -> Phase {
        Phase::Foundation
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("platform.error_renders", self.registry.clone())
    }
}

/// Wave 2 terminating hooks: publishes the post-response callback registry
/// so modules register observers (metrics, audit trails) from their own
/// `Provider::init`. Foundation phase, so every module provider sees it; the
/// edge layer runs the very same `Arc` once each response is final.
pub struct TerminatingProvider {
    pub hooks: Arc<crate::edge::TerminatingHooks>,
}

impl Provider for TerminatingProvider {
    fn name(&self) -> &str {
        "terminating-hooks"
    }
    fn phase(&self) -> Phase {
        Phase::Foundation
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("platform.terminating_hooks", self.hooks.clone())
    }
}

/// Driver-specific durable KF10 administration services published to the
/// application service graph. The repositories use the control-plane pool;
/// tenant database pools are deliberately not reused for lifecycle/elevation
/// ledgers.
pub enum TenantAuthorityServiceBackend {
    Postgres(Arc<adapters::PgTenantAuthorityServices>),
    MySql(Arc<adapters::MySqlTenantAuthorityServices>),
}

#[derive(Clone)]
pub struct TenantAuthorityServicesRef(pub Option<Arc<TenantAuthorityServiceBackend>>);

/// The single authenticated MySQL tenant-pool registry owned by this host.
/// Tenant-facing adapters must resolve their pool through this registry; a
/// missing tenant registration is a deny, never a shared-pool fallback.
#[derive(Clone)]
pub struct MySqlTenantPoolRegistryRef(pub MySqlTenantPoolRegistry);

impl MySqlTenantPoolRegistryRef {
    /// Resolve a request-bound MySQL tenant data-plane capability from the
    /// host-attested execution context. Consumers obtain model/read-model
    /// stores from the returned handle; the raw pool is never published.
    pub async fn resolve_for_execution(
        &self,
        execution: Arc<ExecutionContext>,
    ) -> Result<adapters::database::mysql::MySqlTenantPoolHandle, AppError> {
        self.0.pool_for_execution(execution).await
    }
}

/// Context-gated facade for tenant jobs stored in the shared control-plane
/// queue table. Unlike the tenant schema pool, this queue is deliberately a
/// shared physical service with a mandatory `tenant_id` row predicate; the
/// resolver exposes only tenant-bound operations, never platform dequeue or
/// queue-admin methods.
#[derive(Clone)]
pub struct MySqlTenantJobStoreResolverRef(
    pub Option<adapters::database::mysql::MySqlTenantJobStoreResolver>,
);

impl MySqlTenantJobStoreResolverRef {
    pub fn resolve_for_execution(
        &self,
        execution: Arc<ExecutionContext>,
    ) -> Result<adapters::database::mysql::MySqlTenantJobStore, AppError> {
        self.0
            .as_ref()
            .ok_or_else(|| AppError::not_implemented("MySQL tenant job store is not configured"))?
            .resolve_for_execution(execution)
    }
}

/// Application-facing MySQL tenant database orchestration. The service is
/// intentionally separate from the connection registry: only a verified
/// Platform-plane operator with the specific capability can run tenant schema
/// migrations or enroll a ready tenant pool.
pub struct MySqlTenantDatabaseOrchestrator {
    control_pool: adapters::database::mysql::MySqlPool,
    control_database_url: String,
    migration_root: PathBuf,
    registry: MySqlTenantPoolRegistry,
    schema_coordinator: MySqlTenantSchemaCoordinator,
    secrets: Arc<dyn SecretProvider>,
    authorization: Arc<dyn AuthorizationPort>,
    max_connections: u32,
}

#[derive(Clone)]
pub struct MySqlTenantDatabaseOrchestratorRef(pub Option<Arc<MySqlTenantDatabaseOrchestrator>>);

impl MySqlTenantDatabaseOrchestrator {
    pub fn new(
        control_pool: adapters::database::mysql::MySqlPool,
        control_database_url: String,
        migration_root: PathBuf,
        registry: MySqlTenantPoolRegistry,
        secrets: Arc<dyn SecretProvider>,
        authorization: Arc<dyn AuthorizationPort>,
        max_connections: u32,
    ) -> Result<Self, AppError> {
        if !(1..=16).contains(&max_connections) {
            return Err(AppError::validation(
                "tenant database pool max_connections must be between 1 and 16",
            ));
        }
        Ok(Self {
            schema_coordinator: MySqlTenantSchemaCoordinator::new(control_pool.clone()),
            control_pool,
            control_database_url,
            migration_root,
            registry,
            secrets,
            authorization,
            max_connections,
        })
    }

    fn require_platform_operator(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        capability: &'static str,
    ) -> Result<PrincipalId, AppError> {
        context.ensure_verified_host()?;
        if context.plane != SecurityPlane::Platform || context.tenant.is_some() {
            return Err(AppError::denied(
                "tenant database administration requires verified Platform-plane context without tenant authority",
            ));
        }
        if target_tenant.is_system() {
            return Err(AppError::denied(
                "tenant database administration cannot target the reserved system tenant",
            ));
        }
        let actor = context.principal.id;
        if actor.is_anonymous() || actor == PrincipalId::system() {
            return Err(AppError::denied(
                "tenant database administration requires an authenticated platform principal",
            ));
        }
        let attributes = serde_json::json!({ "target_tenant": target_tenant });
        let decision = self.authorization.authorize(
            context,
            &AuthzRequest {
                capability: Some(capability),
                resource_owner_path: None,
                resource_state: None,
                module_enabled: Some(true),
                attributes: Some(&attributes),
            },
        );
        if !decision.allowed {
            return Err(AppError::denied(format!(
                "tenant database authorization denied: {}",
                decision.reason.unwrap_or_else(|| decision.via.to_string()),
            )));
        }
        Ok(actor)
    }

    /// Run the tenant-scoped DDL migration principal, verify the final schema
    /// digest, and atomically mark the control-plane binding ready with an
    /// append-only actor-attributed receipt. Does not activate the tenant.
    pub async fn migrate_tenant_schema(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
        operation_key: &str,
    ) -> Result<String, AppError> {
        let actor =
            self.require_platform_operator(context, target_tenant, "tenant.database.migrate")?;
        if self.registry.is_registered(target_tenant)? {
            return Err(AppError::conflict(
                "tenant application pool must be lifecycle-fenced and drained before schema migration",
            ));
        }
        self.schema_coordinator
            .migrate_and_mark_ready(
                target_tenant,
                actor,
                operation_key,
                &self.control_database_url,
                &self.migration_root,
                self.secrets.as_ref(),
            )
            .await
    }

    /// Enroll the runtime principal only after the lifecycle has independently
    /// reached Active and the binding is marked ready with the expected digest.
    pub async fn enroll_active_tenant(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
    ) -> Result<(), AppError> {
        let _actor =
            self.require_platform_operator(context, target_tenant, "tenant.database.enroll")?;
        self.registry
            .enroll_ready_binding_from_control_plane(
                &self.control_pool,
                target_tenant,
                &self.control_database_url,
                &self.migration_root,
                self.secrets.as_ref(),
                self.max_connections,
            )
            .await
    }

    /// Remove an already-registered tenant pool after a governed lifecycle
    /// transition. This is an explicit drain primitive, not a state mutation.
    pub async fn unregister_tenant(
        &self,
        context: &ExecutionContext,
        target_tenant: TenantId,
    ) -> Result<bool, AppError> {
        let _actor =
            self.require_platform_operator(context, target_tenant, "tenant.database.drain")?;
        self.registry
            .unregister_after_lifecycle_fence(&self.control_pool, target_tenant)
            .await
    }
}

/// Kernel phase: policy engine, execution backend, idempotency port, engine.
/// Wave 9 B-31: the pool is the boot-selected [`DbPool`] variant (postgres
/// or mysql, from `[database].driver`); `None` keeps the in-memory
/// degradation posture (D-52).
pub struct KernelProvider {
    pub pool: Option<DbPool>,
    pub mysql_tenant_pools: MySqlTenantPoolRegistry,
    pub mysql_control_database_url: String,
    pub mysql_migration_root: PathBuf,
    pub mysql_secret_provider: Option<Arc<dyn SecretProvider>>,
    pub mysql_tenant_pool_max_connections: u32,
    /// The verifier is pinned during trusted boot and shared by the execution
    /// engine; no request can supply or replace its trust root.
    pub context_verifier: Arc<eghil_context::ContextVerifier>,
    pub env: eghil_config::Environment,
    pub feature_revision: eghil_foundation::FeatureRevision,
    /// The module registry is currently immutable during one process lifetime;
    /// dynamic generation promotion must advance this revision when wired.
    pub module_revision: eghil_foundation::ModuleRevision,
}

impl Provider for KernelProvider {
    fn name(&self) -> &str {
        "kernel"
    }
    fn phase(&self) -> Phase {
        Phase::Kernel
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        if matches!(self.pool.as_ref(), Some(DbPool::MySql(_)))
            && (self.env.is_prod() || matches!(&self.env, eghil_config::Environment::Staging))
        {
            return Err(BootError::ProviderFailed {
                provider: self.name().into(),
                source: "KF10 MySQL data-plane routing is incomplete: not every tenant-facing repository, worker, cache, event, storage, search and replica path is bound to the authenticated tenant-pool registry; refusing Staging/Production boot".into(),
            });
        }
        let policy = Arc::new(PolicyEngine::new());
        policy.set_runtime_revisions(self.feature_revision, self.module_revision);
        let authz: Arc<dyn AuthorizationPort> = Arc::new(PolicyAuthz {
            engine: policy.clone(),
        });
        // Platform lifecycle/elevation authorization is resolved against the
        // system-tenant operator snapshot. It is a separate adapter: never add
        // customer tenant authority to a platform context to make PolicyAuthz
        // accept it.
        let platform_authz: Arc<dyn AuthorizationPort> = Arc::new(PlatformPolicyAuthz {
            engine: policy.clone(),
        });
        let tenant_authority = match &self.pool {
            Some(DbPool::Postgres(pool)) => {
                Some(Arc::new(TenantAuthorityServiceBackend::Postgres(Arc::new(
                    adapters::PgTenantAuthorityServices::new(pool.clone(), platform_authz.clone()),
                ))))
            }
            Some(DbPool::MySql(pool)) => Some(Arc::new(TenantAuthorityServiceBackend::MySql(
                Arc::new(adapters::MySqlTenantAuthorityServices::new(
                    pool.clone(),
                    platform_authz.clone(),
                )),
            ))),
            None if self.env.is_prod()
                || matches!(&self.env, eghil_config::Environment::Staging) =>
            {
                return Err(BootError::ProviderFailed {
                    provider: self.name().into(),
                    source: "staging/production require durable KF10 lifecycle and elevation repositories".into(),
                });
            }
            None => None,
        };
        r.insert(
            "tenant.authority",
            Arc::new(TenantAuthorityServicesRef(tenant_authority)),
        )?;
        r.insert(
            "database.mysql_tenant_pools",
            Arc::new(MySqlTenantPoolRegistryRef(self.mysql_tenant_pools.clone())),
        )?;
        let mysql_tenant_jobs = match &self.pool {
            Some(DbPool::MySql(pool)) => {
                Some(adapters::database::mysql::MySqlTenantJobStoreResolver::new(
                    adapters::database::mysql::MySqlJobStore::new(pool.clone()),
                    authz.clone(),
                ))
            }
            _ => None,
        };
        r.insert(
            "database.mysql_tenant_jobs",
            Arc::new(MySqlTenantJobStoreResolverRef(mysql_tenant_jobs)),
        )?;
        let mysql_tenant_database = match (&self.pool, &self.mysql_secret_provider) {
            (Some(DbPool::MySql(control_pool)), Some(secrets)) => Some(Arc::new(
                MySqlTenantDatabaseOrchestrator::new(
                    control_pool.clone(),
                    self.mysql_control_database_url.clone(),
                    self.mysql_migration_root.clone(),
                    self.mysql_tenant_pools.clone(),
                    secrets.clone(),
                    platform_authz.clone(),
                    self.mysql_tenant_pool_max_connections,
                )
                .map_err(|error| BootError::ProviderFailed {
                    provider: self.name().into(),
                    source: error.to_string(),
                })?,
            )),
            (Some(DbPool::MySql(_)), None) => {
                return Err(BootError::ProviderFailed {
                    provider: self.name().into(),
                    source: "MySQL tenant database orchestration requires an injected SecretProvider; refusing a non-enrollable tenant database runtime".into(),
                });
            }
            _ => None,
        };
        r.insert(
            "database.mysql_tenant_orchestrator",
            Arc::new(MySqlTenantDatabaseOrchestratorRef(mysql_tenant_database)),
        )?;

        let (backend, idem): (Arc<dyn ExecutionBackend>, Arc<dyn IdempotencyPort>) =
            match &self.pool {
                Some(DbPool::Postgres(pool)) => (
                    Arc::new(PostgresBackend::new(pool.clone())),
                    Arc::new(PgIdempotency::new(pool.clone())),
                ),
                Some(DbPool::MySql(pool)) => (
                    Arc::new(adapters::database::mysql::MySqlBackend::with_tenant_pools(
                        pool.clone(),
                        self.mysql_tenant_pools.clone(),
                    )),
                    Arc::new(
                        adapters::database::mysql::MySqlIdempotency::with_tenant_pools(
                            pool.clone(),
                            self.mysql_tenant_pools.clone(),
                        ),
                    ),
                ),
                None => (
                    Arc::new(InMemoryBackend::new()),
                    Arc::new(InMemoryIdempotency::new()),
                ),
            };
        let engine = Arc::new(
            eghil_execution::Engine::new(authz, backend, idem)
                .with_context_verifier(self.context_verifier.clone()),
        );
        r.insert("policy.engine", policy)?;
        r.insert("execution.engine", engine)
    }
}
/// Platform phase: framework services (cache, notify hub). CommandBus is built in
/// the Modules phase because handlers are module-owned.
pub struct PlatformProvider {
    /// The cache driver the CONFIGURATION selected, through the driver
    /// registry.
    ///
    /// The registry carries the selection, the capability manifest (is the
    /// cache SHARED across the instances?) and the active store. The
    /// selection used to be an implicit environment variable read at the
    /// boot, with no way to see which driver was active.
    ///
    /// The registry is shared with the configuration subscriber, so a
    /// reload can swap the active driver under the running service.
    pub cache_registry: Arc<eghil_caching::CacheDriverRegistry>,
    /// Wave 6 P3: the boot-loaded message catalog — the notify hub
    /// resolves notification strings through the same catalog as views
    /// and validation.
    pub messages: Arc<eghil_foundation::MessageCatalog>,
    /// Wave 6 P5: the boot's database-channel store — the hub writes rows
    /// through it (the very instance the HTTP feed reads).
    pub notifications: Arc<dyn eghil_notifications::NotificationStore>,
    /// Wave 6 P5: views engine for notification HTML mail bodies
    /// (`views/notifications/...`); `None` keeps mail text-only.
    pub views: Option<Arc<eghil_views::ViewsEngine>>,
    /// KF13: the business producer publishes `notification.send` through
    /// the canonical local job-intent outbox. `None` leaves `queue_via`
    /// fail-closed when no database-backed outbox exists.
    pub notification_queue: Option<(
        adapters::job_intent::JobIntentPublisher,
        Arc<eghil_jobs::JobRegistry>,
    )>,
}

/// Wave 6 P5: the Wave 2 views engine behind the notification HTML port —
/// the service layer cannot depend on the web layer, so the runtime
/// adapts and maps render failures onto the error channel.
pub(crate) struct ViewsNotificationRenderer(pub(crate) Arc<eghil_views::ViewsEngine>);

impl eghil_notifications::NotificationViewRenderer for ViewsNotificationRenderer {
    fn render(&self, template: &str, context: Value) -> Result<String, AppError> {
        self.0
            .render(template, context)
            .map_err(|e| AppError::internal(format!("notification view render failed: {e}")))
    }
}

/// KF13 business producer adapter. Rendering and queue-def validation
/// happen at dispatch; accepted jobs are published into the local durable
/// outbox and materialized by the worker handoff pump. This deliberately
/// does not enqueue directly into `JobStore`.
pub(crate) struct JobQueuePort {
    publisher: adapters::job_intent::JobIntentPublisher,
    registry: Arc<eghil_jobs::JobRegistry>,
}

impl JobQueuePort {
    pub(crate) fn new(
        publisher: adapters::job_intent::JobIntentPublisher,
        registry: Arc<eghil_jobs::JobRegistry>,
    ) -> Self {
        Self {
            publisher,
            registry,
        }
    }
}

impl eghil_notifications::NotificationQueuePort for JobQueuePort {
    fn enqueue<'a>(
        &'a self,
        job_type: &'a str,
        delivery: &'a eghil_notifications::QueuedNotificationDelivery,
        origin: &'a eghil_notifications::DeliveryOrigin,
    ) -> eghil_notifications::BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let payload = serde_json::to_value(delivery)
                .map_err(|e| AppError::validation(format!("notification.send payload: {e}")))?;
            let mut job =
                self.registry
                    .build(job_type, payload, time::OffsetDateTime::now_utc())?;
            // Preserve tenant authority on the durable job envelope; the
            // handoff and every later claim remain scoped to this tenant.
            job.tenant_id = delivery.tenant_id;
            // The durable intent carries the originating request's
            // correlation and causation IDs through the worker handoff.
            let job = job.with_origin(origin.correlation_id, origin.causation_id);
            self.publisher
                .enqueue(&job, adapters::job_intent::system_epoch_ms())
                .await
                .map_err(|error| {
                    AppError::internal(format!("notification job intent publish failed: {error}"))
                })
        })
    }
}

impl Provider for PlatformProvider {
    fn name(&self) -> &str {
        "platform-services"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    /// MNC-022: the consent ledger is built over the platform model store,
    /// so persistence must have registered it first. Both providers sit in
    /// the Platform phase, and the deterministic tie-break would otherwise
    /// init `platform-services` before `platform.persistence` — the edge
    /// makes the real requirement explicit (and cycle-checked).
    fn dependencies(&self) -> Vec<&'static str> {
        vec!["platform.persistence"]
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        // The CONFIGURED driver is the cache port: the registry is the
        // selection, and the active driver provides the store. A deployment
        // that selected a shared driver gets the shared cache - and one that
        // selected the process-local one gets that, deliberately.
        //
        // The service reads THROUGH the registry's runtime holder, so a
        // configuration reload that swaps the driver changes what this
        // running service sees - no restart, no re-wiring.
        let holder = self
            .cache_registry
            .holder()
            .ok_or_else(|| BootError::ProviderFailed {
                provider: "platform.cache".to_string(),
                source: "no cache driver is active (the boot selects one)".to_string(),
            })?;
        r.insert(
            "cache.service",
            Arc::new(eghil_caching::CacheService::with_holder(holder.clone())),
        )?;
        // The exposed port is the holder too, so a consumer that holds it
        // follows the swap.
        let port: Arc<dyn eghil_caching::CachePort> = holder.clone();
        r.insert("cache.port", Arc::new(CachePortRef(port.clone())))?;
        // The physical cache remains a platform capability. Tenant modules
        // resolve a request-scoped cache handle from the verified execution
        // context; they never receive a caller-selected tenant namespace.
        r.insert(
            "cache.tenant_resolver",
            Arc::new(VerifiedTenantCacheResolverRef(Arc::new(
                adapters::VerifiedTenantCacheResolver::new(port),
            ))),
        )?;
        let mut hub = eghil_notifications::NotifyHub::with_catalog(self.messages.clone())
            .with_store(self.notifications.clone());
        // MNC-022: the consent gate. Every principal-addressed routing-
        // channel dispatch consults the ledger over the platform model store;
        // the ledger is registered too so a producer (an HTTP/CLI grant
        // surface) can write grants against the same store.
        let model = r.get::<eghil_models::ModelStoreRef>()?;
        let ledger = eghil_consents::ConsentLedger::new(Arc::clone(&model.0));
        hub = hub.with_consent(Arc::new(ledger.clone()));
        if let Some(views) = &self.views {
            hub = hub.with_view_renderer(Arc::new(ViewsNotificationRenderer(views.clone())));
        }
        if let Some((publisher, registry)) = &self.notification_queue {
            hub = hub.with_queue(Box::new(JobQueuePort::new(
                publisher.clone(),
                registry.clone(),
            )));
        }
        r.insert("notify.hub", Arc::new(hub))?;
        r.insert("consent.ledger", Arc::new(ledger))
    }
}

/// Demo module (Modules phase): builds the command bus on the kernel engine and
/// registers the dev golden-path handler. In dev/test it also installs a dev
/// access snapshot so demo.echo is authorized without full identity wiring.
pub struct DemoModuleProvider {
    pub dev_snapshot: bool,
}

impl Provider for DemoModuleProvider {
    fn name(&self) -> &str {
        "module.demo"
    }
    fn phase(&self) -> Phase {
        Phase::Modules
    }
    /// Wave 9 B-30: the bus assembles strictly AFTER every handler bundle
    /// provider has inserted its bundle. (Init used to run in plain
    /// (phase, name) order — `module.demo` sorts BEFORE `module.oauth2`
    /// and `module.wasm`, so those bundles would have been registered
    /// into the registry too late to join the bus. The lifecycle host now
    /// inits in dependency order; declaring the edges makes that edge
    /// real and cycle-checked.)
    ///
    /// The edges MUST mirror what is actually registered: `module.wasm` always
    /// is, and Stage C.2 routed both application modules through it rather
    /// than through their own providers, so this list names the seams the
    /// graph binds rather than the crates a build happens to contain.
    fn dependencies(&self) -> Vec<&'static str> {
        vec!["module.wasm"]
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        let engine = r.get::<eghil_execution::Engine>()?;
        let mut bus = CommandBus::new(engine);
        bus.register(Arc::new(EchoHandler::new()))
            .map_err(|e| BootError::ProviderFailed {
                provider: "module.demo".into(),
                source: e.to_string(),
            })?;
        // S7: the bus is assembled here (Modules phase) from every handler
        // bundle registered by module providers (appointments ships first).
        if let Ok(bundle) = r.get::<Vec<Arc<dyn OperationHandler>>>() {
            for handler in bundle.iter() {
                bus.register(handler.clone())
                    .map_err(|e| BootError::ProviderFailed {
                        provider: "module.demo".into(),
                        source: e.to_string(),
                    })?;
            }
        }
        // Wave 8 P5 (B-21) the oauth2 module rode its own newtype bundle here;
        // Stage C.2 moved that module behind the seam, so nothing inserts the
        // newtype any more and the slot is gone with it.
        // Wave 9 B-30: WASM plugins ride their own newtype bundle too —
        // one handler per sidecar-verified READ capability. Registered
        // through the same provider graph, so the bus sees them exactly
        // like first-party handlers (Design C: sidecar manifests; the
        // console never links kelson-wasm).
        if let Ok(bundle) = r.get::<eghil_wasm::WasmHandlerBundle>() {
            for handler in bundle.0.iter() {
                bus.register(handler.clone())
                    .map_err(|e| BootError::ProviderFailed {
                        provider: "module.demo".into(),
                        source: e.to_string(),
                    })?;
            }
        }
        r.insert("command.bus", Arc::new(bus))?;
        if self.dev_snapshot {
            let policy = r.get::<PolicyEngine>()?;
            let principal =
                PrincipalId::from_uuid(uuid::Uuid::parse_str(DEV_PRINCIPAL_UUID).unwrap());
            let tenant = TenantId::from_uuid(uuid::Uuid::parse_str(DEV_TENANT_UUID).unwrap());
            // MNC-001: the dev snapshot is granted, not fabricated - the
            // membership bit comes back out of the store like it does for a
            // real login. Dev/test only (the provider flag is never set in
            // prod), and the edge is idempotent across boots.
            let memberships = r.get::<MembershipStoreRef>()?;
            let boot = |e: AppError| BootError::ProviderFailed {
                provider: "module.demo".into(),
                source: e.to_string(),
            };
            if memberships
                .0
                .find(principal, tenant)
                .map_err(boot)?
                .is_none()
            {
                memberships
                    .0
                    .grant(eghil_identity::Membership {
                        id: eghil_foundation::MembershipId::new(),
                        principal_id: principal,
                        tenant_id: tenant,
                        status: eghil_identity::MembershipStatus::Active,
                        joined_at: OffsetDateTime::now_utc(),
                    })
                    .map_err(boot)?;
            }
            crate::auth_routes::install_snapshot_fields(
                &policy,
                &["demo.echo".to_string()],
                memberships.0.as_ref(),
                principal,
                tenant,
            )
            .map_err(boot)?;
        }
        Ok(())
    }
}

/// WASM plugin module (Modules phase, Wave 9 B-30): publishes the
/// pre-loaded, drift-checked plugin handlers so the demo provider's bus
/// assembly picks them up. Loading happens BEFORE `host.boot()` (a plugin
/// that fails to compile, link, or whose guest manifest drifts from the
/// reviewed sidecar refuses the boot outright), so `init` only registers
/// — it never touches the filesystem or wasmtime.
pub struct WasmModulesProvider {
    /// `None` when the index declares no plugins — the provider still
    /// registers so `module.demo`'s declared dependency always resolves.
    pub bundle: Option<eghil_wasm::WasmHandlerBundle>,
    /// C3 / MNC-037: what boot prepared, recorded for the promote reloader
    /// and the activation edge; also the store set a promoted generation is
    /// wired to.
    pub runtime: Arc<crate::wasm_runtime::WasmRuntime>,
}

impl Provider for WasmModulesProvider {
    fn name(&self) -> &str {
        "module.wasm"
    }
    fn phase(&self) -> Phase {
        Phase::Modules
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        // ADR 0020: hand every generation the stores its seam imports
        // read and write. This runs at Modules phase, after Platform —
        // where `PersistenceProvider` and `IdentityProvider` create those
        // stores — and that ordering is the whole reason the wiring sits
        // here rather than in `load_wasm_plugins`, which runs BEFORE boot.
        //
        // Both are required. A bundle with no store behind it would still
        // serve, and a module would discover at first dispatch that it
        // reads nothing; failing here says which store was missing.
        let model = r.get::<eghil_models::ModelStoreRef>()?;
        let tokens = r.get::<TokenStoreRef>()?;
        // ADR 0020 §5: the fifth import reaches the same hub the
        // framework registered in the Platform phase, so a module that
        // declares a booking announces it through exactly the catalog,
        // locale and channels every other notification uses. A boot with
        // no hub wired still serves — the import then refuses loudly at
        // the first declaration, which is the posture the seam takes for
        // a store it was never given.
        let notify = r.get::<eghil_notifications::NotifyHub>().ok();
        let services =
            eghil_wasm::ModuleHostServices::new(Arc::clone(&model.0), Arc::clone(&tokens.0));
        let services = match notify {
            Some(hub) => services.with_notifications(Arc::new(crate::HubSink(hub))),
            None => services,
        };
        // MNC-019: the same sealer the first-party contract store opens
        // with. A module that declares an `encrypted` field reaches it
        // through `host.phi`; a host with no PHI lane in custody would
        // leave that import refusing, which is the loud answer rather
        // than a column nobody can ever open.
        let services = match r.get::<eghil_appointments_contract::PhiSealer>() {
            Ok(phi) => services.with_phi_sealer(phi.0.clone()),
            Err(_) => services,
        };
        // C3 / MNC-037: record the stores before any generation exists. A
        // boot with no bundle still keeps the seam, so a module dropped into
        // the index later can be promoted without a restart; a boot with a
        // bundle installs the same instance on it below, so every generation
        // shares one view of the stores.
        self.runtime
            .set_services(services.clone())
            .map_err(|_| BootError::ProviderFailed {
                provider: "module.wasm".into(),
                source: "module host services were already installed".into(),
            })?;
        if let Some(bundle) = &self.bundle {
            bundle
                .install_services(services)
                .map_err(|e| BootError::ProviderFailed {
                    provider: "module.wasm".into(),
                    source: e.to_string(),
                })?;
            // The map never names a generation the seam cannot reach: the
            // services above landed first.
            self.runtime.record(&bundle.1);
            r.insert("module.wasm.handlers", Arc::new(bundle.clone()))?;
        }
        Ok(())
    }
}

/// Golden-path read operation: `demo.echo` (Read profile, tenant plane).
pub struct EchoHandler {
    plan: ExecutionPlan,
}

impl EchoHandler {
    pub fn new() -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static("demo.echo"),
                ExecutionProfileKind::Read,
            ),
        }
    }
}

impl Default for EchoHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl OperationHandler for EchoHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }
    fn handle(
        &self,
        _ctx: Arc<ExecutionContext>,
        input: Value,
        _unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        Box::pin(async move { Ok(serde_json::json!({ "echo": input })) })
    }
}

/// Platform phase: feature-flag service (L33, item 32). Registry and store
/// are chosen BEFORE boot (main.rs) so provider init stays I/O-free.
pub struct FeatureFlagsProvider {
    pub registry: Arc<eghil_feature_flags::FlagRegistry>,
    pub store: Arc<dyn eghil_feature_flags::FlagStore>,
}

impl Provider for FeatureFlagsProvider {
    fn name(&self) -> &str {
        "platform.flags"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        let service = Arc::new(eghil_feature_flags::FlagService::new(
            self.registry.clone(),
            self.store.clone(),
        ));
        r.insert("flags.service", service)
    }
}

/// Platform phase: opt-in server sessions (L26/D-66). Registered under the
/// REQUEST lifetime: session backing serves per-request scopes, never pools.
pub struct SessionsProvider {
    pub secret: Vec<u8>,
    /// Backing store: in-memory (degraded boot) or PgSessionStore (durable,
    /// survives restart + multi-instance).
    pub store: Arc<dyn eghil_session::SessionStore>,
}

impl Provider for SessionsProvider {
    fn name(&self) -> &str {
        "platform.sessions"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        let manager = Arc::new(
            eghil_session::SessionManager::try_new(
                self.store.clone(),
                eghil_session::SessionPolicy::default(),
                self.secret.clone(),
            )
            .map_err(|error| BootError::ProviderFailed {
                provider: "platform.sessions".to_string(),
                source: error.to_string(),
            })?,
        );
        r.insert_with_lifetime(
            "sessions.manager",
            eghil_lifecycle::ServiceLifetime::Request,
            manager,
        )
    }
}

/// Platform phase: opt-in realtime hub (L42/L43). Endpoints are merged into
/// the edge router in main.rs only when the `app.realtime` flag is on.
pub struct RealtimeProvider;

impl Provider for RealtimeProvider {
    fn name(&self) -> &str {
        "platform.realtime"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("realtime.hub", Arc::new(eghil_realtime::BroadcastHub::new()))
    }
}

/// Build the dev golden-path execution context (demo route only).
pub fn dev_context() -> Result<Arc<ExecutionContext>, AppError> {
    ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
        .principal(PrincipalContext {
            id: PrincipalId::from_uuid(uuid::Uuid::parse_str(DEV_PRINCIPAL_UUID).unwrap()),
            display: Some("dev-principal".into()),
        })
        .tenant(TenantContext {
            id: TenantId::from_uuid(uuid::Uuid::parse_str(DEV_TENANT_UUID).unwrap()),
            slug: "dev".into(),
            plan: "standard".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: OffsetDateTime::now_utc(),
        })
        .build()
}

// --------------------------------------------------------------- S7 wiring

/// Typed-registry carriers for trait-object edge services. The lifecycle
/// registry is keyed by TypeId (one slot per concrete type), so port
/// implementations ride inside these newtype refs.
#[derive(Clone)]
pub struct PrincipalStoreRef(pub Arc<dyn eghil_identity::PrincipalStore>);

#[derive(Clone)]
pub struct CredentialStoreRef(pub Arc<dyn eghil_identity::CredentialStore>);

/// MNC-001: the (principal, tenant) membership edge carrier. Login and
/// snapshot install read it; register grants. Backed by the fabric when the
/// pool is up, in-memory on degraded boot (D-52).
#[derive(Clone)]
pub struct MembershipStoreRef(pub Arc<dyn eghil_identity::MembershipStore>);

/// Durable or dev/test identity authorization grant repository.
#[derive(Clone)]
pub struct AuthorizationGrantStoreRef(pub Arc<dyn eghil_identity::AuthorizationGrantStore>);

/// Database-backed snapshot hydrator shared by login, JWT and session paths.
#[derive(Clone)]
pub struct AuthorizationSnapshotHydratorRef(pub Arc<eghil_policy::AuthorizationSnapshotHydrator>);

/// Authenticated, tenant-scoped role and capability administration service.
#[derive(Clone)]
pub struct AuthorizationAdministrationRef(
    pub Arc<platform_services::identity::AuthorizationAdministrationService>,
);

/// The token store *behind* `security.tokens`. `TokenService` holds its
/// store privately, and the module seam needs the port rather than the
/// service — a guest implementing `TokenStore` must reach the same rows PAT
/// issuance writes, not a second copy of them (ADR 0020).
#[derive(Clone)]
pub struct TokenStoreRef(pub Arc<dyn eghil_tokens::TokenStore>);

#[derive(Clone)]
pub struct StorageRef(pub Arc<dyn eghil_storage::StoragePort>);

/// Resolver for object-storage handles bound to verified tenant contexts.
#[derive(Clone)]
pub struct VerifiedTenantStorageResolverRef(pub Arc<adapters::VerifiedTenantStorageResolver>);

/// Wave 6 P2: the named-disk registry carrier — one registry per boot,
/// built from `[storage]` by `crate::disk_registry`.
#[derive(Clone)]
pub struct DiskRegistryRef(pub Arc<eghil_storage::DiskRegistry>);

/// Carrier for the active cache port (memory or redis; S10 B-12).
#[derive(Clone)]
pub struct CachePortRef(pub Arc<dyn eghil_caching::CachePort>);

/// Resolver for cache handles bound to verified tenant execution contexts.
#[derive(Clone)]
pub struct VerifiedTenantCacheResolverRef(pub Arc<adapters::VerifiedTenantCacheResolver>);

/// Platform phase: identity + token services (S7 C2/B-02). Fabric-backed
/// when the driver-selected pool is up; in-memory on degraded boot (D-52).
pub struct DelegationAuthorityProvider {
    pub pool: Option<DbPool>,
    pub env: eghil_config::Environment,
}

impl Provider for DelegationAuthorityProvider {
    fn name(&self) -> &str {
        "platform.delegation_authority"
    }

    fn phase(&self) -> Phase {
        Phase::Platform
    }

    fn dependencies(&self) -> Vec<&'static str> {
        vec!["platform.identity"]
    }

    fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
        let store: Arc<dyn platform_services::identity::DelegationGrantStore> = match &self.pool {
            Some(DbPool::Postgres(pool)) => Arc::new(
                adapters::database::postgres::PgDelegationGrantStore::new(pool.clone()),
            ),
            Some(DbPool::MySql(pool)) => Arc::new(
                adapters::database::mysql::MySqlDelegationGrantStore::new(pool.clone()),
            ),
            None if self.env.is_prod() => {
                return Err(BootError::ProviderFailed {
                    provider: self.name().into(),
                    source: "production delegated authority requires a durable PostgreSQL or MySQL store".into(),
                });
            }
            None => Arc::new(platform_services::identity::InMemoryDelegationGrantStore::new()),
        };
        registry.insert(
            "identity.delegation_authority",
            Arc::new(platform_services::identity::DelegationAuthorityService::new(store)),
        )
    }
}

pub struct IdentityProvider {
    pub pool: Option<DbPool>,
    pub env: eghil_config::Environment,
}

impl Provider for IdentityProvider {
    fn name(&self) -> &str {
        "platform.identity"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        let (principals, credentials, token_store): (
            Arc<dyn eghil_identity::PrincipalStore>,
            Arc<dyn eghil_identity::CredentialStore>,
            Arc<dyn eghil_tokens::TokenStore>,
        ) = match &self.pool {
            Some(DbPool::Postgres(pool)) => (
                Arc::new(adapters::database::postgres::PgPrincipalStore::new(
                    pool.clone(),
                )),
                Arc::new(adapters::database::postgres::PgCredentialStore::new(
                    pool.clone(),
                )),
                Arc::new(adapters::database::postgres::PgTokenStore::new(
                    pool.clone(),
                )),
            ),
            Some(DbPool::MySql(pool)) => (
                Arc::new(adapters::database::mysql::MySqlPrincipalStore::new(
                    pool.clone(),
                )),
                Arc::new(adapters::database::mysql::MySqlCredentialStore::new(
                    pool.clone(),
                )),
                Arc::new(adapters::database::mysql::MySqlTokenStore::new(
                    pool.clone(),
                )),
            ),
            None => (
                Arc::new(eghil_identity::InMemoryPrincipalStore::new()),
                Arc::new(eghil_identity::InMemoryCredentialStore::new()),
                Arc::new(eghil_tokens::InMemoryTokenStore::new()),
            ),
        };
        r.insert(
            "identity.principals",
            Arc::new(PrincipalStoreRef(principals)),
        )?;
        r.insert(
            "identity.credentials",
            Arc::new(CredentialStoreRef(credentials)),
        )?;
        // MNC-001: the membership edge. Durable on either driver when a pool
        // is up; the in-memory port is a degraded-boot dev/test fallback and
        // prod refuses it (a membership that vanishes on restart would
        // silently re-open the tenant gate).
        let memberships: Arc<dyn eghil_identity::MembershipStore> = match &self.pool {
            Some(DbPool::Postgres(pool)) => Arc::new(
                adapters::database::postgres::PgMembershipStore::new(pool.clone()),
            ),
            Some(DbPool::MySql(pool)) => Arc::new(
                adapters::database::mysql::MySqlMembershipStore::new(pool.clone()),
            ),
            None if self.env.is_prod() => {
                return Err(BootError::ProviderFailed {
                    provider: "platform.identity".into(),
                    source: "prod boot requires a database-backed MembershipStore (S-001): \
                             in-memory membership edges are refused"
                        .into(),
                });
            }
            None => Arc::new(eghil_identity::InMemoryMembershipStore::new()),
        };
        r.insert(
            "identity.memberships",
            Arc::new(MembershipStoreRef(memberships.clone())),
        )?;

        // Capability catalogue entries describe possible operations, not
        // principal grants. Staging/Prod must hydrate only durable direct and
        // role assignments from the selected SQL adapter.
        let authorization_grants: Arc<dyn eghil_identity::AuthorizationGrantStore> = match &self.pool
        {
            Some(DbPool::Postgres(pool)) => {
                Arc::new(adapters::database::postgres::PgAuthorizationGrantStore::new(pool.clone()))
            }
            Some(DbPool::MySql(pool)) => {
                Arc::new(adapters::database::mysql::MySqlAuthorizationGrantStore::new(pool.clone()))
            }
            None if self.env.is_prod()
                || matches!(&self.env, eghil_config::Environment::Staging) =>
            {
                return Err(BootError::ProviderFailed {
                    provider: "platform.identity".into(),
                    source: "staging/production require durable per-principal authorization grants"
                        .into(),
                });
            }
            None => Arc::new(eghil_identity::InMemoryAuthorizationGrantStore::new()),
        };
        let policy = r.get::<PolicyEngine>()?;
        let hydrator = Arc::new(eghil_policy::AuthorizationSnapshotHydrator::new(
            memberships,
            authorization_grants.clone(),
            policy.clone(),
        ));
        let authorization: Arc<dyn eghil_contracts::AuthorizationPort> =
            Arc::new(PolicyAuthz { engine: policy });
        let authorization_admin = Arc::new(
            platform_services::identity::AuthorizationAdministrationService::new(
                authorization_grants.clone(),
                authorization,
            ),
        );
        r.insert(
            "identity.authorization_admin",
            Arc::new(AuthorizationAdministrationRef(authorization_admin)),
        )?;
        r.insert(
            "identity.authorization_grants",
            Arc::new(AuthorizationGrantStoreRef(authorization_grants)),
        )?;
        r.insert(
            "identity.authorization_hydrator",
            Arc::new(AuthorizationSnapshotHydratorRef(hydrator)),
        )?;
        r.insert(
            "security.token_store",
            Arc::new(TokenStoreRef(token_store.clone())),
        )?;
        r.insert(
            "security.tokens",
            Arc::new(eghil_tokens::TokenService::new(token_store)),
        )
    }
}

/// Platform phase: object storage for the upload edge (S7 C5). Wave 6 P2:
/// the disk registry is built from `[storage]` — declared disks resolve to
/// their adapters, or one synthetic `local` disk under
/// <root>/storage/local when nothing is declared. The default disk's port
/// also rides as `storage.port`; the full registry as `storage.registry`.
/// An invalid section (missing root/bucket, unknown default) refuses boot.
pub struct StorageProvider {
    pub root: std::path::PathBuf,
    pub disks: eghil_config::StorageConfig,
}

impl Provider for StorageProvider {
    fn name(&self) -> &str {
        "platform.storage"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        let registry = crate::disk_registry(&self.disks, &self.root.join("storage").join("local"))
            .map_err(|e| BootError::ProviderFailed {
                provider: "platform.storage".into(),
                source: e.public_message.clone(),
            })?;
        let port = registry
            .get(registry.default_name())
            .map_err(|e| BootError::ProviderFailed {
                provider: "platform.storage".into(),
                source: e.public_message.clone(),
            })?
            .port
            .clone();
        r.insert("storage.port", Arc::new(StorageRef(port.clone())))?;
        r.insert(
            "storage.tenant_resolver",
            Arc::new(VerifiedTenantStorageResolverRef(Arc::new(
                adapters::VerifiedTenantStorageResolver::new(port.clone()),
            ))),
        )?;
        r.insert(
            "storage.registry",
            Arc::new(DiskRegistryRef(Arc::new(registry))),
        )
    }
}

/// Platform phase: semantic model store port (S8 C3/B-04). Domain modules
/// (appointments first) consume the [`eghil_models::ModelStoreRef`] carrier;
/// fabric-backed when the driver-selected pool is up, in-memory on degraded
/// boot (D-52).
pub struct PersistenceProvider {
    pub pool: Option<DbPool>,
    /// An optional read replica pool. When present, the model store serves
    /// the reads that opt in (`ListOpts::replica_ok`) from it; every other
    /// read and every write stays on the primary.
    pub read_pool: Option<DbPool>,
    /// MNC-019: the `app.key` material the PHI lane's master key is derived
    /// from. The production boot passes the configured key (a prod boot with
    /// an empty or placeholder key is already refused in the configuration
    /// phase); a test host passes a fixture string.
    pub app_key: String,
}

impl Provider for PersistenceProvider {
    fn name(&self) -> &str {
        "platform.persistence"
    }
    fn phase(&self) -> Phase {
        Phase::Platform
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        let store: Arc<dyn eghil_models::ModelStore> = match &self.pool {
            Some(DbPool::Postgres(pool)) => {
                let store = adapters::database::postgres::PgModelStore::new(pool.clone());
                let store = match &self.read_pool {
                    Some(DbPool::Postgres(read)) => store.with_read_pool(read.clone()),
                    _ => store,
                };
                Arc::new(store)
            }
            Some(DbPool::MySql(pool)) => {
                // Shared MySQL control-plane connections must never become a
                // tenant ModelStore fallback. Tenant routes must resolve the
                // request-bound handle from `database.mysql_tenant_pools`.
                let store =
                    adapters::database::mysql::MySqlControlPlaneModelStore::new(pool.clone());
                let store = match &self.read_pool {
                    Some(DbPool::MySql(read)) => store.with_read_pool(read.clone()),
                    _ => store,
                };
                Arc::new(store)
            }
            None => Arc::new(eghil_models::InMemoryModelStore::new()),
        };
        r.insert("model.store", Arc::new(eghil_models::ModelStoreRef(store)))?;
        // MNC-019: the PHI lane. The master key is a purpose-derived child of
        // `app.key` (never the app key itself, so a chain signer cannot open a
        // patient name), and the appointments module refuses its boot without
        // this service registered.
        let phi = if self.app_key.is_empty() {
            // No app key means no secret to derive from — and deriving from
            // the empty string would hand out a publicly-known PHI key. Seal
            // with a process-ephemeral one instead: PHI still never rests in
            // the clear. A prod boot cannot reach here (the configuration
            // phase refuses an empty or placeholder `app.key`).
            eghil_appointments_contract::PhiSealer::ephemeral()
        } else {
            eghil_appointments_contract::PhiSealer::from_app_key(&self.app_key)
        };
        r.insert("security.phi_sealer", Arc::new(phi))?;
        // Wave 1 model binding: the well-known route.bindings registry.
        // Modules register one resolver per bound model in Provider::init;
        // the GRAPH-BINDING-RESOLVER boot gate refuses routes whose model
        // has no resolver (fail closed).
        r.insert(
            "route.bindings",
            Arc::new(eghil_models::RouteBindingsRef(Arc::new(
                eghil_models::RouteBindingRegistry::new(),
            ))),
        )?;
        // Wave 4 Phase 4: well-known model.probes registry — modules
        // register one row probe per model in Provider::init; the
        // `unique`/`exists` validation rules fail closed (503) when their
        // model has no probe.
        r.insert(
            "model.probes",
            Arc::new(eghil_models::ProbeRegistryRef::default()),
        )?;
        // Wave 3 Phase 6: well-known model.prune registry — modules register
        // `with_prunable` runtimes; `kelson model:prune` sweeps them through
        // this store (empty registry → the CLI reports "none").
        r.insert(
            "model.prune",
            Arc::new(eghil_models::PruneRegistryRef::default()),
        )
    }
}

#[cfg(test)]
mod error_render_tests {
    use super::*;
    use eghil_http::ErrorRenderRegistry;
    use eghil_lifecycle::ServiceRegistry;

    /// Wave 2: the error-render registry is published to the ServiceRegistry
    /// during `Provider::init`, so a module provider registers per-code
    /// status/view/reportable overrides and custom renderers into the very
    /// Arc the dispatch edge reads at request time.
    #[test]
    fn error_render_registry_reaches_modules_and_the_edge() {
        let registry = Arc::new(ErrorRenderRegistry::new());
        let provider = ErrorRenderProvider {
            registry: registry.clone(),
        };
        let mut services = ServiceRegistry::new();
        provider
            .init(&mut services)
            .expect("provider init succeeds");

        let published = services
            .get::<ErrorRenderRegistry>()
            .expect("registry published to modules");
        published.set_status("KSN_NOT_FOUND", axum::http::StatusCode::GONE);
        published.register(
            "KSN_NOT_FOUND",
            Arc::new(|err: &eghil_foundation::AppError| {
                Some(serde_json::json!({ "code": err.code }))
            }),
        );

        // Same instance: what a module registered is what the edge serves.
        assert_eq!(
            registry.status_for(&eghil_foundation::AppError::not_found("x")),
            axum::http::StatusCode::GONE
        );
        let detail = registry
            .detail(&eghil_foundation::AppError::not_found("x"))
            .expect("renderer registered");
        assert_eq!(detail["code"], serde_json::json!("KSN_NOT_FOUND"));
    }
}

#[cfg(test)]
mod demo_module_dependency_tests {
    use super::*;

    /// Stage C.2 routed both application modules through `module.wasm`, so
    /// neither has a provider of its own to depend on. The declared edges
    /// must mirror what is actually registered in EITHER direction: naming a
    /// provider that no longer registers is refused by the lifecycle host as
    /// `UnknownDependency`, which took `kelson serve`, `call`, `shell` and
    /// `model:prune` down with it back when the mismatch first appeared.
    #[test]
    fn demo_module_dependencies_mirror_the_registered_providers() {
        let deps = DemoModuleProvider {
            dev_snapshot: false,
        }
        .dependencies();
        assert!(
            deps.contains(&"module.wasm"),
            "the wasm provider is registered unconditionally, so the edge stays"
        );

        let demo_edges = deps
            .iter()
            .any(|d| matches!(*d, "module.appointments" | "module.oauth2"));
        assert!(
            !demo_edges,
            "Stage C.2 removed those providers, so naming them would be a dead edge"
        );
    }
}
