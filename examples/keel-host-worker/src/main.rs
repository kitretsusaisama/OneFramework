//! kelson-worker: durable job runner host (11-SPEC §29/§41, item 23). Boots the
//! same lifecycle host as kelson-demo, then runs a claim loop: claims due jobs,
//! dispatches them to registered handlers, records completion or failure
//! (retry budget and backoff live in the store), and drains the outbox via a
//! concurrent pump. Degraded boot (D-52): without postgres the worker runs on
//! the in-memory store and only sees jobs enqueued in-process.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use clap::Parser;
use keel_config::{Environment, FrozenConfig, PlatformConfig};
use keel_event::{
    DeliveryMode, ListenerHandler, ListenerRegistry, ListenerSpec, Ordering as ListenerOrdering,
    OutboxEvent, OutboxPump, OutboxStore, OutboxStoreService,
};
use keel_foundation::{codes, AppError, Boundary, ErrorCategory, Retryability, Severity};
use keel_jobs::{
    BatchRuntime, BoxFuture, ChainRuntime, Control, DurableJob, InMemoryJobStore, JobDef,
    JobHandler, JobMiddlewareStacks, JobRegistry, JobStatus, JobStore, JobStoreAdmin,
    JobStoreAdminService, JobStoreService, UniqueLock, WorkerRegistry,
};
use keel_lifecycle::{BootError, LifecycleBoot, Phase, Provider, ServiceRegistry};
use keel_runtime_data_plane::{RuntimeSnapshot, SnapshotCell};
use keel_scheduling::{ScheduleItem, ScheduleLock, ScheduleRegistry, SchedulerRunner};
use platform_services::workflows::{
    CompensationStore, DurableWorkflowExecutionLeaseStore, InMemoryWorkflowCompensationRegistry,
    InMemoryWorkflowHandlerRegistry, StepAttemptStore, WorkerId, WorkflowCheckpointStore,
    WorkflowCompensationRunner, WorkflowCompensationRunnerConfig,
    WorkflowCompensationWorkDiscovery, WorkflowDefinitionRegistry, WorkflowDispatcher,
    WorkflowDispatcherConfig, WorkflowOperatorRecoveryExecutionStore,
    WorkflowOperatorRecoveryStore, WorkflowRecoveryOperationCommitStore,
    WorkflowRecoverySourceStore, WorkflowRepository,
};
use time::OffsetDateTime;

mod job_handoff;
mod local_disk;
mod mail;
mod memory_cache;
mod trust;

#[derive(Debug, Parser)]
#[command(name = "kelson-worker", about = "Kelson durable job worker")]
struct Args {
    /// Claim until the queues drain, then exit.
    #[arg(long)]
    once: bool,
    /// Idle poll interval in milliseconds when no job is claimable.
    #[arg(long, default_value_t = 3000)]
    poll_ms: u64,
    /// Worker identity recorded on claimed jobs (claimed_by).
    #[arg(long)]
    worker_name: Option<String>,
    /// Exit after processing this many jobs (0 = unlimited).
    #[arg(long, default_value_t = 0)]
    max_jobs: usize,
    /// Mint a worker token instead of running: sign `<worker_name>` with the
    /// signing key and print the token JSON to stdout. Write it to
    /// `<secrets-dir>/worker-token.json`; the worker then presents it.
    #[arg(long)]
    mint_token: bool,
    /// `key_id` the minted token is signed under; must match a `[[key]]` id in
    /// the worker's `worker-tokens.toml` trust root.
    #[arg(long, default_value = "worker-tokens-v1")]
    token_key_id: String,
    /// Lifetime of the minted token in seconds.
    #[arg(long, default_value_t = 86_400)]
    token_ttl_secs: i64,
}

fn cluster_mode_enabled(value: Option<&str>) -> bool {
    value
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

/// Job store fallback chain shared by the REDIS_URL failure path and the
/// no-redis default (S10 B-13). Wave 9 B-31: driver-selected — the pool is
/// the boot-selected `DbPool` variant (postgres or mysql).
fn fallback_job_stores(
    pool: &Option<adapters::database::mysql::DbPool>,
) -> (
    Arc<dyn JobStore>,
    Arc<dyn JobStoreAdmin>,
    Arc<dyn job_handoff::JobEnqueueStore>,
    Arc<dyn keel_jobs::JobClaimStore>,
) {
    match pool {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => {
            let store = Arc::new(adapters::database::postgres::PgJobStore::new(pool.clone()));
            (store.clone(), store.clone(), store.clone(), store)
        }
        Some(adapters::database::mysql::DbPool::MySql(pool)) => {
            let store = Arc::new(adapters::database::mysql::MySqlJobStore::new(pool.clone()));
            (store.clone(), store.clone(), store.clone(), store)
        }
        None => {
            let store = Arc::new(InMemoryJobStore::new());
            (store.clone(), store.clone(), store.clone(), store)
        }
    }
}

/// Construct the platform-scoped outbox adapter from the host's selected
/// database pool. Degraded mode receives a process-local outbox so every
/// producer still follows the same intent/handoff contract; it is not durable
/// across process loss and is never represented as such.
fn durable_job_outbox(
    pool: &adapters::database::mysql::DbPool,
) -> Result<Arc<dyn platform_services::events::OutboxStorage>, AppError> {
    match pool {
        adapters::database::mysql::DbPool::Postgres(pool) => {
            let storage = adapters::database::postgres::PgOutboxStorage::new(
                pool.clone(),
                adapters::database::OutboxAccessScope::Platform,
            )
            .map_err(|_| {
                AppError::internal("PostgreSQL job outbox adapter could not be initialized")
            })?;
            Ok(Arc::new(storage))
        }
        adapters::database::mysql::DbPool::MySql(pool) => {
            let storage = adapters::database::mysql::MySqlOutboxStorage::new(
                pool.clone(),
                adapters::database::OutboxAccessScope::Platform,
            )
            .map_err(|_| AppError::internal("MySQL job outbox adapter could not be initialized"))?;
            Ok(Arc::new(storage))
        }
    }
}

#[derive(Clone)]
enum WorkflowWakeupHandoffAdapter {
    Postgres(adapters::workflow_job_bridge::PgWorkflowWakeupHandoff),
    MySql(adapters::workflow_job_bridge::MySqlWorkflowWakeupHandoff),
}

impl WorkflowWakeupHandoffAdapter {
    fn from_pool(pool: &adapters::database::mysql::DbPool) -> Result<Self, AppError> {
        match pool {
            adapters::database::mysql::DbPool::Postgres(pool) => {
                let adapter = adapters::workflow_job_bridge::PgWorkflowWakeupHandoff::new(
                    pool.clone(),
                    adapters::database::WorkflowAccessScope::Platform,
                )
                .map_err(|error| {
                    AppError::internal(format!(
                        "workflow wake-up handoff configuration failed: {error}"
                    ))
                })?;
                Ok(Self::Postgres(adapter))
            }
            adapters::database::mysql::DbPool::MySql(pool) => {
                let adapter = adapters::workflow_job_bridge::MySqlWorkflowWakeupHandoff::new(
                    pool.clone(),
                    adapters::database::WorkflowAccessScope::Platform,
                )
                .map_err(|error| {
                    AppError::internal(format!(
                        "workflow wake-up handoff configuration failed: {error}"
                    ))
                })?;
                Ok(Self::MySql(adapter))
            }
        }
    }

    async fn consume_outbox_payload(&self, payload: &[u8]) -> Result<(), AppError> {
        let outcome = match self {
            Self::Postgres(adapter) => adapter.consume_outbox_payload(payload).await,
            Self::MySql(adapter) => adapter.consume_outbox_payload(payload).await,
        }
        .map_err(|error| {
            AppError::internal(format!("workflow inbox-to-job handoff failed: {error}"))
        })?;
        tracing::debug!(?outcome, "workflow wake-up inbox handoff committed");
        Ok(())
    }

    async fn repump_pending(
        &self,
        limit: u16,
    ) -> Result<adapters::workflow_job_bridge::WorkflowWakeupRepumpReport, AppError> {
        match self {
            Self::Postgres(adapter) => adapter.repump_pending(limit).await,
            Self::MySql(adapter) => adapter.repump_pending(limit).await,
        }
        .map_err(|error| AppError::internal(format!("workflow wake-up re-pump failed: {error}")))
    }
}

struct WorkflowWakeupListener {
    handoff: Arc<WorkflowWakeupHandoffAdapter>,
}

impl ListenerHandler for WorkflowWakeupListener {
    fn handle(&self, event: &OutboxEvent) -> keel_event::BoxFuture<'_, Result<(), AppError>> {
        // Own every event-derived value before constructing the future. The
        // ListenerHandler contract ties the returned future to `self`, not to
        // the independent `event` borrow.
        let event_type = event.event.clone();
        let topic = event.topic.clone();
        let event_id = event.id;
        let tenant_id = event.tenant_id;
        let payload = serde_json::to_vec(&event.payload).map_err(|_| {
            AppError::validation("workflow wake-up outbox payload could not be encoded")
        });
        let handoff = self.handoff.clone();

        Box::pin(async move {
            if event_type != adapters::workflow_job_bridge::WORKFLOW_WAKEUP_OUTBOX_SCHEMA
                || topic != "kelson.workflow.wakeup"
            {
                return Err(AppError::validation(
                    "workflow wake-up listener received an unexpected event envelope",
                ));
            }
            let payload = payload?;
            let decoded = adapters::workflow_job_bridge::WorkflowWakeupOutboxEvent::parse(&payload)
                .map_err(|_| {
                    AppError::validation("workflow wake-up outbox payload failed schema validation")
                })?;
            if decoded.event_id != event_id
                || decoded.tenant_id != tenant_id.map(|tenant| *tenant.as_uuid())
            {
                return Err(AppError::denied(
                    "workflow wake-up outbox metadata does not match its payload identity",
                ));
            }
            // Return success only after inbox receipt + durable job + wake-up
            // consumption have committed in one database transaction.
            handoff.consume_outbox_payload(&payload).await
        })
    }
}

struct WorkflowHostRuntime {
    handoff: Arc<WorkflowWakeupHandoffAdapter>,
    dispatcher: Arc<WorkflowDispatcher>,
    worker: Arc<adapters::workflow_job_bridge::WorkflowJobWorker>,
    handler_registry: Arc<InMemoryWorkflowHandlerRegistry>,
    definitions: Arc<dyn WorkflowDefinitionRegistry>,
    repository: Arc<dyn WorkflowRepository>,
    health: WorkflowWorkerHealth,
    compensation_runner: Arc<WorkflowCompensationRunner>,
    compensation_handlers: Arc<InMemoryWorkflowCompensationRegistry>,
    compensation_discovery: Arc<dyn WorkflowCompensationWorkDiscovery>,
    recovery_governance: Arc<dyn WorkflowOperatorRecoveryStore>,
    recovery_executions: Arc<dyn WorkflowOperatorRecoveryExecutionStore>,
    recovery_sources: Arc<dyn WorkflowRecoverySourceStore>,
    recovery_commits: Arc<dyn WorkflowRecoveryOperationCommitStore>,
}

fn build_workflow_dispatcher<S>(
    storage: Arc<S>,
    worker_name: &str,
    jobs: Arc<dyn JobStore>,
    jobs_admin: Arc<dyn JobStoreAdmin>,
) -> Result<
    (
        Arc<WorkflowDispatcher>,
        Arc<adapters::workflow_job_bridge::WorkflowJobWorker>,
        Arc<InMemoryWorkflowHandlerRegistry>,
        Arc<dyn WorkflowDefinitionRegistry>,
        Arc<dyn WorkflowRepository>,
        Arc<WorkflowCompensationRunner>,
        Arc<InMemoryWorkflowCompensationRegistry>,
        Arc<dyn WorkflowCompensationWorkDiscovery>,
        Arc<dyn WorkflowOperatorRecoveryStore>,
        Arc<dyn WorkflowOperatorRecoveryExecutionStore>,
        Arc<dyn WorkflowRecoverySourceStore>,
        Arc<dyn WorkflowRecoveryOperationCommitStore>,
    ),
    AppError,
>
where
    S: WorkflowDefinitionRegistry
        + WorkflowRepository
        + DurableWorkflowExecutionLeaseStore
        + StepAttemptStore
        + WorkflowCheckpointStore
        + CompensationStore
        + WorkflowCompensationWorkDiscovery
        + WorkflowOperatorRecoveryStore
        + WorkflowOperatorRecoveryExecutionStore
        + WorkflowRecoverySourceStore
        + WorkflowRecoveryOperationCommitStore
        + Send
        + Sync
        + 'static,
{
    let worker_id = WorkerId::parse(worker_name.to_owned()).map_err(|error| {
        AppError::validation(format!("invalid workflow worker identity: {error}"))
    })?;
    let definitions: Arc<dyn WorkflowDefinitionRegistry> = storage.clone();
    let repository: Arc<dyn WorkflowRepository> = storage.clone();
    let leases: Arc<dyn DurableWorkflowExecutionLeaseStore> = storage.clone();
    let attempts: Arc<dyn StepAttemptStore> = storage.clone();
    let checkpoints: Arc<dyn WorkflowCheckpointStore> = storage.clone();
    let compensations: Arc<dyn CompensationStore> = storage.clone();
    let compensation_discovery: Arc<dyn WorkflowCompensationWorkDiscovery> = storage.clone();
    let recovery_governance: Arc<dyn WorkflowOperatorRecoveryStore> = storage.clone();
    let recovery_executions: Arc<dyn WorkflowOperatorRecoveryExecutionStore> = storage.clone();
    let recovery_sources: Arc<dyn WorkflowRecoverySourceStore> = storage.clone();
    let recovery_commits: Arc<dyn WorkflowRecoveryOperationCommitStore> = storage.clone();
    let compensation_handlers = Arc::new(InMemoryWorkflowCompensationRegistry::new());
    let compensation_runner = Arc::new(
        WorkflowCompensationRunner::new(
            definitions.clone(),
            repository.clone(),
            leases.clone(),
            compensations,
            compensation_handlers.clone(),
            WorkflowCompensationRunnerConfig {
                worker_id: worker_id.clone(),
                max_in_flight: 16,
                lease_ttl_ms: 60_000,
            },
        )
        .map_err(|error| {
            AppError::internal(format!(
                "workflow compensation runner configuration failed: {error}"
            ))
        })?,
    );
    let handler_registry = Arc::new(InMemoryWorkflowHandlerRegistry::new());
    let dispatcher = Arc::new(
        WorkflowDispatcher::new(
            definitions.clone(),
            repository.clone(),
            leases,
            attempts,
            checkpoints,
            handler_registry.clone(),
            WorkflowDispatcherConfig {
                worker_id: worker_id.clone(),
                max_in_flight: 32,
                lease_ttl_ms: 60_000,
            },
        )
        .map_err(|error| {
            AppError::internal(format!("workflow dispatcher configuration failed: {error}"))
        })?,
    );
    let worker = Arc::new(adapters::workflow_job_bridge::WorkflowJobWorker::new(
        jobs,
        jobs_admin,
        dispatcher.clone(),
        adapters::workflow_job_bridge::WorkflowJobWorkerConfig {
            worker_id,
            heartbeat_interval_ms: 30_000,
        },
    )?);
    Ok((
        dispatcher,
        worker,
        handler_registry,
        definitions,
        repository,
        compensation_runner,
        compensation_handlers,
        compensation_discovery,
        recovery_governance,
        recovery_executions,
        recovery_sources,
        recovery_commits,
    ))
}

fn build_workflow_host_runtime(
    pool: &adapters::database::mysql::DbPool,
    worker_name: &str,
    jobs: Arc<dyn JobStore>,
    jobs_admin: Arc<dyn JobStoreAdmin>,
) -> Result<WorkflowHostRuntime, AppError> {
    let handoff = Arc::new(WorkflowWakeupHandoffAdapter::from_pool(pool)?);
    let (
        dispatcher,
        worker,
        handler_registry,
        definitions,
        repository,
        compensation_runner,
        compensation_handlers,
        compensation_discovery,
        recovery_governance,
        recovery_executions,
        recovery_sources,
        recovery_commits,
    ) = match pool {
        adapters::database::mysql::DbPool::Postgres(pool) => {
            let storage = Arc::new(
                adapters::database::postgres::PgWorkflowStorage::new(
                    pool.clone(),
                    adapters::database::WorkflowAccessScope::Platform,
                )
                .map_err(|error| {
                    AppError::internal(format!(
                        "PostgreSQL workflow storage configuration failed: {error}"
                    ))
                })?,
            );
            build_workflow_dispatcher(storage, worker_name, jobs, jobs_admin)?
        }
        adapters::database::mysql::DbPool::MySql(pool) => {
            let storage = Arc::new(
                adapters::database::mysql::MySqlWorkflowStorage::new(
                    pool.clone(),
                    adapters::database::WorkflowAccessScope::Platform,
                )
                .map_err(|error| {
                    AppError::internal(format!(
                        "MySQL workflow storage configuration failed: {error}"
                    ))
                })?,
            );
            build_workflow_dispatcher(storage, worker_name, jobs, jobs_admin)?
        }
    };
    Ok(WorkflowHostRuntime {
        handoff,
        dispatcher,
        worker,
        handler_registry,
        definitions,
        repository,
        health: WorkflowWorkerHealth::default(),
        compensation_runner,
        compensation_handlers,
        compensation_discovery,
        recovery_governance,
        recovery_executions,
        recovery_sources,
        recovery_commits,
    })
}

#[derive(Clone, Default)]
struct WorkflowWorkerHealth {
    ready: Arc<AtomicBool>,
    failures: Arc<AtomicUsize>,
    completed_pumps: Arc<AtomicUsize>,
}

impl WorkflowWorkerHealth {
    fn set_ready(&self, ready: bool) {
        self.ready.store(ready, Ordering::SeqCst);
    }
    fn record_failure(&self) {
        self.failures.fetch_add(1, Ordering::SeqCst);
    }
    fn record_pump(&self) {
        self.completed_pumps.fetch_add(1, Ordering::SeqCst);
    }
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
    pub fn failures(&self) -> usize {
        self.failures.load(Ordering::SeqCst)
    }
    pub fn completed_pumps(&self) -> usize {
        self.completed_pumps.load(Ordering::SeqCst)
    }
}

/// Runs critical background services under a restart boundary. A normal return
/// before shutdown and a panic are both treated as unexpected task death. The
/// child is awaited so panics are observed, then restarted with bounded
/// exponential backoff. The shared stop flag prevents restart during drain.
fn spawn_supervised<F, Fut>(
    name: &'static str,
    stop: Arc<AtomicBool>,
    task_factory: F,
) -> tokio::task::JoinHandle<()>
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        let mut consecutive_failures = 0u32;
        while !stop.load(Ordering::SeqCst) {
            let result = tokio::spawn(task_factory()).await;
            if stop.load(Ordering::SeqCst) {
                break;
            }
            consecutive_failures = consecutive_failures.saturating_add(1);
            let delay_ms = 250u64
                .saturating_mul(1u64 << consecutive_failures.saturating_sub(1).min(7))
                .min(30_000);
            match result {
                Ok(()) => tracing::error!(
                    task = name,
                    consecutive_failures,
                    delay_ms,
                    "critical worker task returned before shutdown; restarting"
                ),
                Err(error) if error.is_panic() => tracing::error!(task = name, %error,
                    consecutive_failures, delay_ms, "critical worker task panicked; restarting"),
                Err(error) => tracing::error!(task = name, %error, consecutive_failures,
                    delay_ms, "critical worker task was cancelled unexpectedly; restarting"),
            }
            // Keep supervisor shutdown responsive even during the maximum backoff.
            // Polling the shared stop flag bounds the extra drain latency to 100 ms.
            let backoff_deadline =
                std::time::Instant::now() + std::time::Duration::from_millis(delay_ms);
            while !stop.load(Ordering::SeqCst) {
                let remaining =
                    backoff_deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    break;
                }
                tokio::time::sleep(remaining.min(std::time::Duration::from_millis(100))).await;
            }
        }
    })
}

struct ConfigProvider {
    config: FrozenConfig,
    snapshot_cell: Arc<SnapshotCell>,
}

impl Provider for ConfigProvider {
    fn name(&self) -> &str {
        "worker.config"
    }
    fn phase(&self) -> Phase {
        Phase::Foundation
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("platform.config", self.config.shared())?;
        r.insert("runtime.snapshot_cell", self.snapshot_cell.clone())
    }
}

/// Kernel phase: job store ports (+ outbox when a database pool exists),
/// plus the S3 group runtimes (batches/chains/scheduler).
struct KernelProvider {
    jobs: Arc<dyn JobStore>,
    jobs_admin: Arc<dyn JobStoreAdmin>,
    outbox: Option<Arc<dyn OutboxStore>>,
    pump: Option<Arc<OutboxPump>>,
    job_intents: Option<job_handoff::JobIntentPublisher>,
    batches: Arc<BatchRuntime>,
    chains: Arc<ChainRuntime>,
    scheduler: Arc<SchedulerRunner>,
    schedule_registry: Arc<ScheduleRegistry>,
}

impl Provider for KernelProvider {
    fn name(&self) -> &str {
        "worker.kernel"
    }
    fn phase(&self) -> Phase {
        Phase::Kernel
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("jobs.store", Arc::new(JobStoreService(self.jobs.clone())))?;
        r.insert(
            "jobs.admin",
            Arc::new(JobStoreAdminService(self.jobs_admin.clone())),
        )?;
        if let Some(store) = &self.outbox {
            r.insert("outbox.store", Arc::new(OutboxStoreService(store.clone())))?;
        }
        if let Some(pump) = &self.pump {
            r.insert("outbox.pump", pump.clone())?;
        }
        if let Some(job_intents) = &self.job_intents {
            r.insert("jobs.intent_publisher", Arc::new(job_intents.clone()))?;
        }
        r.insert("jobs.batches", self.batches.clone())?;
        r.insert("jobs.chains", self.chains.clone())?;
        r.insert("jobs.scheduler", self.scheduler.clone())?;
        // Modules receive the live catalog and may register/replace schedules
        // after the runner is shared. The worker reconciles snapshots into the
        // durable schedule store before each occurrence-claim pass.
        r.insert("jobs.schedule_registry", self.schedule_registry.clone())?;
        Ok(())
    }
}

/// Modules phase: handler and listener registries.
struct ModulesProvider {
    handlers: Arc<WorkerRegistry>,
    listeners: Arc<ListenerRegistry>,
    workflow_handlers: Option<Arc<InMemoryWorkflowHandlerRegistry>>,
    workflow_definitions: Option<Arc<dyn WorkflowDefinitionRegistry>>,
    workflow_repository: Option<Arc<dyn WorkflowRepository>>,
    workflow_dispatcher: Option<Arc<WorkflowDispatcher>>,
    workflow_health: Option<WorkflowWorkerHealth>,
    workflow_compensation_handlers: Option<Arc<InMemoryWorkflowCompensationRegistry>>,
    workflow_compensation_runner: Option<Arc<WorkflowCompensationRunner>>,
    workflow_recovery_governance: Option<Arc<dyn WorkflowOperatorRecoveryStore>>,
    workflow_recovery_executions: Option<Arc<dyn WorkflowOperatorRecoveryExecutionStore>>,
    workflow_recovery_sources: Option<Arc<dyn WorkflowRecoverySourceStore>>,
    workflow_recovery_commits: Option<Arc<dyn WorkflowRecoveryOperationCommitStore>>,
}

impl Provider for ModulesProvider {
    fn name(&self) -> &str {
        "worker.modules"
    }
    fn phase(&self) -> Phase {
        Phase::Modules
    }
    fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
        r.insert("worker.registry", self.handlers.clone())?;
        r.insert("listener.registry", self.listeners.clone())?;
        if let Some(workflow_handlers) = &self.workflow_handlers {
            // Application modules bind executable handlers to exact immutable
            // definition digests before the worker admits workflow jobs.
            r.insert("workflow.handler_registry", workflow_handlers.clone())?;
        }
        if let Some(workflow_definitions) = &self.workflow_definitions {
            r.insert(
                "workflow.definition_registry",
                Arc::new(workflow_definitions.clone()),
            )?;
        }
        if let Some(workflow_repository) = &self.workflow_repository {
            r.insert("workflow.repository", Arc::new(workflow_repository.clone()))?;
        }
        if let Some(workflow_dispatcher) = &self.workflow_dispatcher {
            r.insert("workflow.dispatcher", workflow_dispatcher.clone())?;
        }
        if let Some(workflow_health) = &self.workflow_health {
            r.insert("workflow.worker.health", Arc::new(workflow_health.clone()))?;
        }
        if let Some(handlers) = &self.workflow_compensation_handlers {
            r.insert("workflow.compensation_handler_registry", handlers.clone())?;
        }
        if let Some(runner) = &self.workflow_compensation_runner {
            r.insert("workflow.compensation_runner", runner.clone())?;
        }
        if let Some(store) = &self.workflow_recovery_governance {
            r.insert(
                "workflow.recovery.governance_store",
                Arc::new(store.clone()),
            )?;
        }
        if let Some(store) = &self.workflow_recovery_executions {
            r.insert("workflow.recovery.execution_store", Arc::new(store.clone()))?;
        }
        if let Some(store) = &self.workflow_recovery_sources {
            r.insert("workflow.recovery.source_store", Arc::new(store.clone()))?;
        }
        if let Some(store) = &self.workflow_recovery_commits {
            r.insert("workflow.recovery.commit_store", Arc::new(store.clone()))?;
        }
        Ok(())
    }
}

/// Built-in smoke handler: logs the payload's SHAPE and succeeds (MNC-042:
/// never the payload's values). Real modules register their own handlers;
/// this one proves the claim/dispatch path.
struct DemoJobHandler;

/// KF05: scheduler guard over the configured cache port. This worker currently
/// wires only its process-local memory cache; it is safe for single-node mode
/// and deliberately rejected by the cluster-mode startup gate.
struct CacheScheduleLock {
    cache: keel_caching::CacheService,
}

impl ScheduleLock for CacheScheduleLock {
    fn try_acquire(&self, key: &str, ttl_secs: u64) -> Option<keel_scheduling::ScheduleLockLease> {
        let token = self.cache.try_acquire_lock(key, ttl_secs)?;
        keel_scheduling::ScheduleLockLease::from_parts(token.name, token.token).ok()
    }

    fn release(&self, lease: &keel_scheduling::ScheduleLockLease) -> bool {
        self.cache.release_lock(&keel_caching::LockToken {
            name: lease.key().to_string(),
            token: lease.token().to_string(),
        })
    }
}

/// KF05: unique-job claim guard over the same process-local cache seam. It
/// preserves exact cache acquisition tokens through middleware completion;
/// it does not claim cross-process coordination.
struct CacheUniqueLock {
    cache: keel_caching::CacheService,
}

fn cache_lock_ttl_ceil_seconds(ttl: time::Duration) -> Result<u64, AppError> {
    let ttl = std::time::Duration::try_from(ttl)
        .map_err(|_| AppError::validation("unique-lock TTL must be positive and representable"))?;
    if ttl.is_zero() {
        return Err(AppError::validation("unique-lock TTL must be positive"));
    }
    let fractional_second = if ttl.subsec_nanos() > 0 { 1 } else { 0 };
    let seconds = ttl
        .as_secs()
        .checked_add(fractional_second)
        .ok_or_else(|| AppError::validation("unique-lock TTL exceeds cache lock range"))?;
    if std::time::Instant::now()
        .checked_add(std::time::Duration::from_secs(seconds))
        .is_none()
    {
        return Err(AppError::validation(
            "unique-lock TTL exceeds monotonic clock range",
        ));
    }
    Ok(seconds)
}

impl UniqueLock for CacheUniqueLock {
    fn try_acquire(
        &self,
        key: &str,
        ttl: time::Duration,
    ) -> Result<Option<keel_jobs::UniqueLockLease>, AppError> {
        let ttl_secs = cache_lock_ttl_ceil_seconds(ttl)?;
        let Some(token) = self.cache.try_acquire_lock(key, ttl_secs) else {
            return Ok(None);
        };
        Ok(Some(keel_jobs::UniqueLockLease::from_parts(
            token.name,
            token.token,
        )?))
    }

    fn release(&self, lease: &keel_jobs::UniqueLockLease) -> Result<bool, AppError> {
        Ok(self.cache.release_lock(&keel_caching::LockToken {
            name: lease.key().to_string(),
            token: lease.token().to_string(),
        }))
    }
}

/// The guard backend: in-memory cache port (single-process only).
fn schedule_cache_port() -> Arc<dyn keel_caching::CachePort> {
    crate::memory_cache::MemoryCache::shared(4096)
}

impl JobHandler for DemoJobHandler {
    fn name(&self) -> &str {
        "demo.job"
    }
    fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            // MNC-042: the payload's SHAPE, never its values. A job payload is
            // an envelope and an envelope carries a rendered message body with
            // the patient's name in it; printing the payload printed the name,
            // and no key-name redactor can reach inside a string.
            tracing::info!(
                job_id = %job.id,
                execution_id = %job.execution_id,
                attempt = job.attempt,
                payload = %job.payload_shape(),
                "demo.job executed"
            );
            Ok(())
        })
    }
}

/// **F-25**: the worker's panic boundary — a panic inside a job handler
/// becomes a job FAILURE instead of unwinding the claim loop.
///
/// The HTTP edge has the same boundary (F-2, `CatchPanicLayer`): the panic
/// payload is logged server-side and never reaches the caller. Here the
/// payload is logged at ERROR with the job id, and the job's durable
/// `last_error` gets a **redacted** message — a panic payload can carry a
/// secret, and that row is admin-visible.
///
/// With the boundary in place the failed attempt is an ordinary failure:
/// the backoff and the retry budget apply, and the worker keeps claiming.
fn panic_boundary(fut: BoxFuture<'_, Result<(), AppError>>) -> BoxFuture<'_, Result<(), AppError>> {
    Box::pin(PanicBoundary { inner: fut })
}

/// A future that turns a panic into an error. Hand-rolled (no `futures`
/// dependency): the inner future is polled inside `catch_unwind`, so a
/// panic in it is caught at the innermost poll.
struct PanicBoundary<'a> {
    inner: BoxFuture<'a, Result<(), AppError>>,
}

impl std::future::Future for PanicBoundary<'_> {
    type Output = Result<(), AppError>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        // `PanicBoundary` is Unpin (it holds a `Pin<Box<..>>`), so the inner
        // future can be projected without `unsafe`.
        let inner = self.get_mut().inner.as_mut();
        let polled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::future::Future::poll(inner, cx)
        }));
        match polled {
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Ok(std::task::Poll::Ready(result)) => std::task::Poll::Ready(result),
            Err(payload) => {
                // The payload is logged server-side, never stored on the job.
                let msg = payload
                    .downcast_ref::<String>()
                    .map(|s| s.as_str())
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("internal error");
                tracing::error!(panic = %msg, "job handler panicked; failing the attempt");
                std::task::Poll::Ready(Err(Boundary::Worker.error("job handler panicked")))
            }
        }
    }
}

/// Enforce the job execution deadline; an overrun counts as a failed attempt
/// so the store applies backoff and the retry budget.
///
/// A deadline that has **already passed** fails the attempt immediately: the
/// job must not run at all. (The guard used to hand an expired job a
/// one-second grace, so a job whose deadline was long gone still executed.)
async fn deadline_guard(
    job: &DurableJob,
    fut: BoxFuture<'_, Result<(), AppError>>,
) -> Result<(), AppError> {
    let remaining = job.deadline - OffsetDateTime::now_utc();
    if !remaining.is_positive() {
        return Err(AppError::new(
            codes::DEADLINE,
            ErrorCategory::Workflow,
            Severity::Medium,
            Retryability::Retryable,
            "job exceeded its execution deadline",
        ));
    }
    let wait = std::time::Duration::try_from(remaining)
        .unwrap_or_else(|_| std::time::Duration::from_secs(1));
    match tokio::time::timeout(wait, fut).await {
        Ok(result) => result,
        Err(_) => Err(AppError::new(
            codes::DEADLINE,
            ErrorCategory::Workflow,
            Severity::Medium,
            Retryability::Retryable,
            "job exceeded its execution deadline",
        )),
    }
}

/// Wave 6 P1: convert the `[mail]` section into the adapter's failover chain.
/// The conversion lives in the runtime because the layer matrix forbids
/// adapters -> application; an unknown chain member, a duplicate name, or an
/// smtp mailer without a host refuses boot (the chain builder owns those
/// checks, `MailChain::new`).
fn mail_chain(section: &keel_config::MailSection) -> Result<crate::mail::MailChain, AppError> {
    use crate::mail::{MailerSpec, TransportKind};
    let specs = section
        .mailers
        .iter()
        .map(|(name, mailer)| MailerSpec {
            name: name.clone(),
            transport: match mailer.transport {
                keel_config::MailerTransport::Log => TransportKind::Log,
                keel_config::MailerTransport::Smtp => TransportKind::Smtp,
            },
            host: mailer.host.clone(),
            port: mailer.port,
            username: mailer.username.clone(),
            password: mailer.password.clone(),
            from: mailer.from.clone(),
            timeout_ms: mailer.timeout_ms,
        })
        .collect();
    crate::mail::MailChain::new(&section.default, specs)
}

/// Wave 6 P2: build the named-disk registry from `[storage]` — a mirror of
/// kelson-demo's builder (each runtime owns this mapping because the layer
/// matrix keeps adapter constructors out of the config and service crates).
/// No declared disks yields one synthetic `local` disk at `fallback_root`;
/// a `local` disk without `root`, an `s3` disk without `bucket`, or a
/// `storage.default` naming no registered disk refuses boot.
fn disk_registry(
    section: &keel_config::StorageConfig,
    fallback_root: &std::path::Path,
) -> Result<keel_storage::DiskRegistry, AppError> {
    let mut registry = keel_storage::DiskRegistry::new(section.default.clone());
    if section.disks.is_empty() {
        let port: std::sync::Arc<dyn keel_storage::StoragePort> =
            std::sync::Arc::new(crate::local_disk::LocalDisk::new(fallback_root)?);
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
        let port: std::sync::Arc<dyn keel_storage::StoragePort> = match disk.driver {
            keel_config::DiskDriver::Local => {
                let root = disk.root.as_deref().ok_or_else(|| {
                    AppError::validation(format!("storage disk {name:?} (local) needs a `root`"))
                })?;
                std::sync::Arc::new(crate::local_disk::LocalDisk::new(root)?)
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

/// Wave 6 P1/P2: the queued-mail job def + handler every worker boots with,
/// built from the frozen config. Kept out of `main` so the registration
/// surface is unit-testable. P2: the handler reads attachments through the
/// default disk of the registry built from `[storage]` — `mail.send`
/// object refs resolve against the same disk the upload edge writes to,
/// and a missing object still fails the attempt explicitly (retry, then
/// dead) instead of being dropped.
fn mail_job(
    cfg: &FrozenConfig,
    storage_root: &std::path::Path,
) -> Result<(JobDef, crate::mail::MailSendHandler), AppError> {
    let disks = disk_registry(cfg.storage(), storage_root)?;
    let storage = disks.get(disks.default_name())?.port.clone();
    let handler = crate::mail::MailSendHandler::new(mail_chain(cfg.mail())?, Some(storage));
    Ok((JobDef::new(crate::mail::MAIL_SEND_JOB), handler))
}

/// Wave 6 P6: the worker hub's mail port — `MailChain` speaks its own
/// failover API and does not implement the hub's `MailPort`, so the
/// runtime adapts: the rich path delegates untouched (the mailable
/// validator runs before the transport) and the simple sync path becomes
/// a text-only mailable. The chain itself is the P1-tested component;
/// this wrapper is the layer-matrix seam (runtime owns both sides).
struct ChainMail(crate::mail::MailChain);

impl keel_notifications::MailPort for ChainMail {
    fn send(&self, msg: &keel_notifications::NotifyMessage, subject: &str) -> Result<(), AppError> {
        let mail = keel_notifications::Mailable {
            to: vec![msg.to.clone()],
            cc: vec![],
            bcc: vec![],
            from: None,
            reply_to: None,
            subject: subject.to_string(),
            text: Some(msg.template.clone()),
            html: None,
            headers: vec![],
            attachments: vec![],
        };
        mail.validate()?;
        self.0.send_mailable(&mail, &[])
    }

    fn send_mailable(
        &self,
        mail: &keel_notifications::Mailable,
        attachments: &[keel_notifications::ResolvedMailAttachment],
    ) -> Result<(), AppError> {
        self.0.send_mailable(mail, attachments)
    }
}

/// Wave 6 P6: the queued-notification def + drain handler — the
/// counterpart to [`mail_job`], built from the frozen config so the
/// registration surface stays unit-testable. The envelope is pre-rendered
/// at enqueue (request-time locale, target, views); this hub performs I/O
/// only: the `[mail]` failover chain behind the hub's `MailPort`, the
/// database-channel store (postgres when reachable, in-memory otherwise)
/// for `Database` payloads, and the boot catalog for shape parity with
/// the api hub (drain never re-resolves — text was rendered at enqueue;
/// a malformed `[i18n]` source refuses boot here the same way serve()
/// refuses it). The database store arrives from `main` so tests inject
/// their own observable instance.
fn notification_job(
    cfg: &FrozenConfig,
    i18n_root: &std::path::Path,
    store: Arc<dyn keel_notifications::NotificationStore>,
) -> Result<(JobDef, NotificationDeliveryHandler), AppError> {
    let messages = Arc::new(keel_config::load_messages(i18n_root, cfg.i18n())?);
    let mut hub = keel_notifications::NotifyHub::with_catalog(messages).with_store(store);
    hub.mail = Some(Box::new(ChainMail(mail_chain(cfg.mail())?)));
    Ok((
        JobDef::new(keel_notifications::NOTIFICATION_SEND_JOB),
        NotificationDeliveryHandler { hub },
    ))
}

/// Wave 6 P6: `notification.send` drain — deserialize the v1 envelope (a
/// version this build does not know refuses the attempt: retry →
/// dead-letter, never a guess) and hand it to the hub. Any Err maps to
/// `JobStore::fail` (retry with backoff, then dead-letter), the
/// `mail.send` posture.
struct NotificationDeliveryHandler {
    hub: keel_notifications::NotifyHub,
}

impl JobHandler for NotificationDeliveryHandler {
    fn name(&self) -> &str {
        keel_notifications::NOTIFICATION_SEND_JOB
    }

    fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let delivery: keel_notifications::QueuedNotificationDelivery =
                serde_json::from_value(job.payload.clone())
                    .map_err(|e| AppError::validation(format!("notification.send payload: {e}")))?;
            self.hub.deliver_queued(delivery).await
        })
    }
}

/// P4.3.4: `erasure_sweep` durable job — executes tenant-scoped GDPR Art.17
/// erasure through [`keel_contracts::ErasurePort`].
pub const ERASURE_SWEEP_JOB: &str = "erasure_sweep";

struct ErasureSweepHandler {
    port: Arc<dyn keel_contracts::ErasurePort>,
}

impl JobHandler for ErasureSweepHandler {
    fn name(&self) -> &str {
        ERASURE_SWEEP_JOB
    }

    fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let payload_tenant: Option<keel_foundation::TenantId> = job
                .payload
                .get("tenant_id")
                .filter(|v| !v.is_null())
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| AppError::validation(format!("erasure_sweep tenant_id: {e}")))?;
            let subject_val = job
                .payload
                .get("subject_id")
                .cloned()
                .ok_or_else(|| AppError::validation("erasure_sweep requires subject_id"))?;
            let subject_id: keel_foundation::PrincipalId = serde_json::from_value(subject_val)
                .map_err(|e| AppError::validation(format!("erasure_sweep subject_id: {e}")))?;
            let tenant = match (job.tenant_id, payload_tenant) {
                (Some(a), Some(b)) if a != b => {
                    return Err(AppError::validation(
                        "erasure_sweep tenant mismatch between job and payload",
                    ));
                }
                (Some(t), _) | (None, Some(t)) => t,
                (None, None) => {
                    return Err(AppError::validation(
                        "erasure_sweep requires an explicit tenant_id",
                    ));
                }
            };
            self.port.erase(tenant, subject_id).await.map(|_| ())
        })
    }
}

struct NoPoolErasurePort;
impl keel_contracts::ErasurePort for NoPoolErasurePort {
    fn erase(
        &self,
        _tenant: keel_foundation::TenantId,
        _subject: keel_foundation::PrincipalId,
    ) -> BoxFuture<'_, Result<keel_contracts::ErasureReport, AppError>> {
        Box::pin(async {
            Err(AppError::not_implemented(
                "erasure_sweep requires a configured database pool",
            ))
        })
    }
}

/// Wave 6 P8: everything one claim+dispatch pass reads — handlers and the
/// middleware composition up front, the store in both trait views, and the
/// batch/chain books that close on terminal outcomes (L33/L34, S3).
struct DispatchCtx<'a> {
    handlers: &'a WorkerRegistry,
    defs: &'a JobRegistry,
    /// The worker credential verifier and the host's claim signer/verifier.
    /// `None` means this host has no trust path, so handlers must not run.
    /// Modelled as a value rather than a bool so "untrusted" cannot be
    /// mistaken for "configured but disabled".
    trust: Option<&'a crate::trust::WorkerTrust>,
    /// The attestation boundary. Built over the same store whose claim `once`
    /// holds, so heartbeat renewal and fenced release hit this worker's row.
    broker: Option<&'a keel_jobs::claim_broker::JobClaimBroker>,
    /// The engine runner, pinned with the host trust root. Without it the
    /// engine refuses every attested context, so it travels with `broker`.
    runner: Option<&'a keel_jobs::JobEngineRunner>,
    stacks: &'a JobMiddlewareStacks,
    store: &'a dyn JobStore,
    admin: &'a dyn JobStoreAdmin,
    batches: &'a BatchRuntime,
    chains: &'a ChainRuntime,
}

impl DispatchCtx<'_> {
    /// Fail closed unless a dispatch trust path exists.
    ///
    /// Returned as an error rather than a silent skip so the operator sees
    /// *why* the queue is not draining; the poll loop logs it and backs off.
    ///
    /// This must be checked BEFORE `claim`. Claiming advances `attempt`, and a
    /// refusal routed through `fail_claim` burns one retry of every queued job
    /// — with `max_attempts = 3` that marches the whole queue to `dead` in
    /// three polls (~6s at the default interval). Checking first leaves the
    /// queue untouched: no attempt consumed, no lease taken, no book closed.
    /// Fail closed unless a dispatch trust path exists. Returns the trust and
    /// its broker together: a host with a credential verifier but no broker
    /// cannot attest, and one with a broker but no credential can never match.
    fn ensure_dispatch_trust(
        &self,
    ) -> Result<
        (
            &crate::trust::WorkerTrust,
            &keel_jobs::claim_broker::JobClaimBroker,
            &keel_jobs::JobEngineRunner,
        ),
        AppError,
    > {
        match (self.trust, self.broker, self.runner) {
            (Some(trust), Some(broker), Some(runner)) => Ok((trust, broker, runner)),
            _ => Err(AppError::denied(
                "job execution is disabled: authenticated JobClaimBroker bootstrap is not configured",
            )),
        }
    }

    /// One claim+dispatch pass. Returns the claimed job, if any.
    ///
    /// Admission runs BEFORE the handler — a `Hold` returns the claim
    /// (`defer`: attempt untouched, requeued at now + delay, no work
    /// reported), an `Abort` kills the job terminal (batch/chain books
    /// close like a dead failure), and the composed post-hooks observe
    /// every Proceeded execution.
    async fn once(&self, worker_name: &str) -> Result<Option<DurableJob>, AppError> {
        // Fail closed and do not busy-loop: the caller polls every `poll_ms`,
        // so a refusal is a quiet no-op per pass until a trust path exists.
        // This check MUST run before `claim` (see `ensure_dispatch_trust`).
        let (_trust, broker, runner) = self.ensure_dispatch_trust()?;
        let Some(job) = self.store.claim(worker_name)? else {
            return Ok(None);
        };
        let id = job.id;
        let name = job.name.clone();
        // The claim token, captured before `job` is consumed by migration:
        // every terminal write is fenced on it (see JobStore::complete_claim),
        // so a worker whose claim was reclaimed after its lease expired cannot
        // finish (or burn a retry on) a job another worker now owns. The token
        // is (epoch, owner): `defer` hands an attempt back, so the epoch alone
        // could repeat for a deferred job that is later re-claimed.
        let claim_generation = job.claim_generation;
        let claim_owner = worker_name.to_string();
        // Phase 3 §5.1 (KEEL-005): the claimed row may predate the
        // handler's schema — migrate BEFORE admission and dispatch. A
        // refusal (newer-than-known, or a migrator failure) takes the
        // normal fail path (retry budget + backoff), never a blind run of
        // a schema the handler cannot read.
        let job = match self.defs.apply_migrations(job) {
            Ok(job) => {
                // A migration is a durable rewrite, not a view: the broker's
                // lease fence compares the immutable snapshot against the row
                // at every heartbeat, so the migrated payload must reach the
                // store before it is attested and executed.
                if self.store.migrate_claim(id, claim_generation, &claim_owner, job.clone()).is_err()
                {
                    // A refused migration means the claim moved under us; the
                    // fence will reject completion too, so fail and let the
                    // store's retry/lease path decide.
                    let message = "job schema migration could not be persisted under the live claim fence";
                    let _ = self
                        .store
                        .fail_claim(id, claim_generation, &claim_owner, message);
                    tracing::warn!(job_id = %id, job = %name, "{message}");
                    return Ok(None);
                }
                job
            }
            Err(e) => {
                let next =
                    self.store
                        .fail_claim(id, claim_generation, &claim_owner, &e.public_message)?;
                if next == JobStatus::Dead {
                    if let Some(run) = self.batches.finish_by_job(id, true)? {
                        tracing::warn!(batch_id = %run.id, batch = %run.name, ok = run.ok(), "batch finished with dead member");
                    }
                    if let Err(e) = self.chains.finish_by_job(id, false) {
                        tracing::warn!(error = %e.public_message, "chain halt failed");
                    }
                }
                tracing::warn!(
                    job_id = %id,
                    job = %name,
                    error = %e.public_message,
                    next = ?next,
                    "job schema migration refused; failed without running"
                );
                return Ok(None);
            }
        };
        let started = std::time::Instant::now();
        let stack = self.stacks.for_job(&name, self.defs.get(&name));
        let outcome: Result<(), AppError> = match stack.before(&job).await {
            Ok(Control::Proceed) => {
                let ran = match self.handlers.get(&name) {
                    None => Err(AppError::not_found(format!(
                        "no handler registered for {name}"
                    ))),
                    Some(handler) => {
                        // The claim is already ours; the broker only *attests*
                        // it, so there is no second claim and no attempt burnt.
                        attest_and_run(&claim_owner, runner, broker, &job, handler).await
                    }
                };
                if let Some(err) = stack.after(&job, &ran).await {
                    tracing::warn!(
                        job_id = %id,
                        job = %name,
                        error = %err.public_message,
                        "job middleware post-hook failed"
                    );
                }
                ran
            }
            Ok(Control::Hold(delay)) => {
                let at = OffsetDateTime::now_utc() + delay;
                self.admin
                    .defer_claim(id, claim_generation, &claim_owner, at)?;
                tracing::info!(
                    job_id = %id,
                    job = %name,
                    retry_at = %at,
                    "job held by admission; requeued without failing"
                );
                return Ok(None);
            }
            Ok(Control::Abort(reason)) => {
                self.admin
                    .kill_claim(id, claim_generation, &claim_owner, reason)?;
                // Terminal, like a dead failure: close the batch/chain books.
                if let Some(run) = self.batches.finish_by_job(id, true)? {
                    tracing::warn!(batch_id = %run.id, batch = %run.name, "batch member killed by admission");
                }
                if let Err(e) = self.chains.finish_by_job(id, false) {
                    tracing::warn!(error = %e.public_message, "chain halt failed");
                }
                tracing::warn!(
                    job_id = %id,
                    job = %name,
                    reason,
                    "job killed by admission (dead)"
                );
                return Ok(None);
            }
            // Admission backend failure (e.g. the lock cache is down): the
            // normal fail path — backoff and retry budget — rather than a
            // blind run.
            Err(e) => Err(e),
        };
        match outcome {
            Ok(()) => {
                self.store
                    .complete_claim(id, claim_generation, &claim_owner)?;
                if let Some(run) = self.batches.finish_by_job(id, false)? {
                    tracing::info!(batch_id = %run.id, batch = %run.name, "batch finished");
                }
                match self.chains.finish_by_job(id, true) {
                    Ok(Some(next_id)) => tracing::info!(chain_next = %next_id, "chain advanced"),
                    Ok(None) => {}
                    Err(e) => tracing::warn!(error = %e.public_message, "chain advance failed"),
                }
                tracing::info!(
                    job_id = %id,
                    job = %name,
                    ms = started.elapsed().as_millis() as u64,
                    "job succeeded"
                );
            }
            Err(e) => {
                let next =
                    self.store
                        .fail_claim(id, claim_generation, &claim_owner, &e.public_message)?;
                if next == JobStatus::Dead {
                    if let Some(run) = self.batches.finish_by_job(id, true)? {
                        tracing::warn!(batch_id = %run.id, batch = %run.name, ok = run.ok(), "batch finished with dead member");
                    }
                    if let Err(e) = self.chains.finish_by_job(id, false) {
                        tracing::warn!(error = %e.public_message, "chain halt failed");
                    }
                }
                tracing::warn!(
                    job_id = %id,
                    job = %name,
                    error = %e.public_message,
                    next = ?next,
                    "job failed"
                );
            }
        }
        Ok(Some(job))
    }
}

/// Attest the claim this worker already owns and run it through the verified
/// engine.
///
/// The broker holds the *same* store the claim came from (`claim_store` built
/// from the one `Arc<T>`), so its heartbeat renewal and its fail-closed release
/// address the exact claim fence this worker holds. A refusal mutates nothing;
/// the ordinary retry/lease path owns what happens next.
async fn attest_and_run(
    worker_name: &str,
    runner: &keel_jobs::JobEngineRunner,
    broker: &keel_jobs::claim_broker::JobClaimBroker,
    job: &DurableJob,
    handler: std::sync::Arc<dyn keel_jobs::JobHandler>,
) -> Result<(), AppError> {
    // The claim's owner is the worker name `once` claimed under, so the
    // credential must resolve to that same identity — `attest_claim` refuses a
    // claim whose `claimed_by` is not the authenticated worker.
    let claim = broker.attest_owned_claim(worker_name.as_bytes(), job)?;
    match claim
        .execute_with_heartbeat(
            runner,
            handler,
            keel_jobs::claim_broker::HeartbeatPolicy::default(),
        )
        .await
    {
        Ok((_job, outcome)) if outcome.result["status"] == "succeeded" => Ok(()),
        Ok((_job, outcome)) => Err(AppError::internal(format!(
            "job engine reported a non-success outcome: {}",
            outcome.result
        ))),
        Err(error) => Err(error),
    }
}

/// The production stop trigger: SIGINT (Ctrl+C) **or** SIGTERM (the production
/// orchestrator). Unix gets both; elsewhere only Ctrl+C exists. Mirrors the
/// demo host's shutdown signal so a k8s rollout drains the worker's in-flight
/// job, outbox and telemetry instead of killing it mid-write (MNC-041).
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
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    if args.mint_token {
        // Operator path: sign a token for this worker and print it. The key is
        // the same Ed25519 PKCS#8 the host signs contexts with, so a holder of
        // the host key can also mint worker credentials — treat it as one.
        let worker = args
            .worker_name
            .clone()
            .ok_or("--mint-token requires --worker-name")?;
        let secrets_dir = std::env::var_os("KEEL_SECRETS_DIR").map(std::path::PathBuf::from);
        let secrets =
            crate::trust::WorkerTrust::secret_provider(&Environment::Dev, secrets_dir)?;
        let provider = &*secrets;
        let der = match provider.fetch(&keel_contracts::SecretRef::new(
            "file",
            "context-attestation-ed25519.pkcs8.hex",
        )) {
            Ok(secret) => crate::trust::decode_hex_public(secret.expose().trim())?,
            Err(error) => {
                return Err(format!(
                    "--mint-token needs context-attestation-ed25519.pkcs8.hex in KEEL_SECRETS_DIR: {error}"
                )
                .into())
            }
        };
        let signing = keel_integrity::signature::SigningKey::from_pkcs8_der(&der)?;
        let now_ms = OffsetDateTime::now_utc().unix_timestamp() * 1_000;
        let claims = crate::trust::WorkerTokenClaims {
            worker_id: worker,
            platform_queue_access: true,
            issued_at: now_ms,
            expires_at: now_ms + args.token_ttl_secs * 1_000,
            nonce: uuid::Uuid::new_v4().to_string(),
        };
        let claims_json = serde_json::to_string(&claims)?;
        let envelope = signing.sign(&args.token_key_id, claims_json.as_bytes());
        let token = crate::trust::WorkerToken {
            claims: claims_json,
            envelope: envelope.to_json_pretty(),
        };
        println!("{}", serde_json::to_string_pretty(&token)?);
        return Ok(());
    }
    let cfg_path = std::env::var("KEEL_CONFIG").unwrap_or_else(|_| "config/dev.toml".into());
    let cfg = PlatformConfig::load(Some(std::path::Path::new(&cfg_path)))?.freeze();

    // Sentinel (S5): the telemetry runtime replaces S1 `init_logging` as the
    // single logging init point. Layering: compiled defaults <- `[telemetry]`
    // section <- env overlay; the S1 env conventions stay honored (RUST_LOG,
    // KEEL_LOG_FILE, environment-driven console format).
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

    let env = cfg.app().env.clone();
    // The current worker source wires process-local cache coordination only.
    // Never silently deploy that fallback as a cluster-wide unique-job or
    // scheduler lock: there is no cross-process cache adapter in this binary.
    //
    // This gate also protects the outbox pump, for a second and independent
    // reason: `PgOutboxStore`/`MySqlOutboxStore::claim_unpublished` take no row
    // lock and no lease, so a second worker would dispatch the same events and
    // run every listener twice. One pump per database is the only safe
    // configuration until that claim is leased — do not lift this gate for the
    // lock alone.
    let cluster_mode = cluster_mode_enabled(std::env::var("KEEL_CLUSTER_MODE").ok().as_deref());
    if cluster_mode {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "KEEL_CLUSTER_MODE is enabled but the worker is wired to process-local coordination and an unleased outbox pump; configure an approved distributed lock adapter and a leased outbox claim before cluster deployment",
        ).into());
    }
    // Wave 4 Phase 5: frozen here — post-boot mutation is impossible by type.

    // Resolve telemetry storage paths against the workspace root, then
    // construct + start the runtime BEFORE the lifecycle host boots so
    // boot-time events flow through it; the provider boot() is idempotent.
    let root = std::env::current_dir()?;
    telemetry_config.rebase(&root);
    // Wave 5: queue:restart signals written after this point stop the worker
    // between jobs; stale files from before boot are ignored (no restart
    // loop when queue:listen respawns us).
    let worker_started = std::time::SystemTime::now();
    let telemetry_runtime = keel_observability::ObservabilityRuntime::new(
        telemetry_config,
        keel_observability::ServiceIdentity::new("kelson-worker", env.as_str()),
        &[],
    )
    .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    telemetry_runtime
        .start()
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    // MNC-036: flush telemetry on every exit path, not only the one that
    // reaches the loop's own shutdown call. The runtime's Drop needs the last
    // Arc and boot shares clones with the provider and the host state, so a
    // refused boot could leave the failure unsaid in the operator's telemetry.
    let _telemetry_drain = telemetry_runtime.drain_guard();

    // Database probe (same semantics as kelson-demo; degraded boot D-52).
    // Wave 9 B-31: `[database].driver` selects the probe + runner; `postgres`
    // (the default) keeps the existing path byte-identical.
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
                    }
                    Some(pool)
                }
                other => {
                    if db.required {
                        eprintln!("boot refused: database required but unreachable ({other:?})");
                        // MNC-036: `process::exit` runs no destructors, so the
                        // drain guard would never fire. Flush the refusal
                        // before leaving.
                        telemetry_runtime.shutdown(std::time::Duration::from_secs(2));
                        std::process::exit(1);
                    }
                    tracing::warn!("database unreachable; running on in-memory job store");
                    None
                }
            }
        }
        None => None,
    };

    let worker_name = args
        .worker_name
        .clone()
        .unwrap_or_else(|| format!("kelson-worker-{}", std::process::id()));

    // Stores (S10 B-13): postgres when reachable; else in-memory (D-52 degraded boot).
    let (jobs, jobs_admin, job_handoff_store, claim_store) = fallback_job_stores(&pool);

    // Dispatch trust (L16 A14). The credential verifier, the claim signer and
    // the broker all come from the secrets directory; a host that cannot load
    // them runs with `None` and refuses every claim *before* claiming, so the
    // queue is never poisoned by a refusal (see `ensure_dispatch_trust`).
    // The one sanctioned read of the secrets location: hand the resolved
    // directory to the trust bootstrap, which must not touch the environment.
    let secrets_dir = std::env::var_os("KEEL_SECRETS_DIR").map(std::path::PathBuf::from);
    let worker_trust = match crate::trust::WorkerTrust::secret_provider(&env, secrets_dir.clone()) {
        Ok(provider) => match crate::trust::WorkerTrust::bootstrap(&env, &*provider).await {
            Ok(trust) => Some(trust),
            Err(error) => {
                tracing::error!(error = %error, "worker trust bootstrap failed; job execution is disabled");
                None
            }
        },
        Err(error) => {
            tracing::error!(error = %error, "worker secret provider unavailable; job execution is disabled");
            None
        }
    };
    let job_runner = worker_trust.as_ref().map(|trust| {
        keel_jobs::JobEngineRunner::default_in_memory_with_verifier(trust.verifier.clone(), None)
    });
let job_broker = worker_trust.as_ref().map(|trust| {
        keel_jobs::claim_broker::JobClaimBroker::new(
            claim_store,
            trust.authenticator.clone(),
            trust.issuer.clone(),
            None,
        )
    });
    let job_intent_outbox: Arc<dyn platform_services::events::OutboxStorage> = match &pool {
        Some(db_pool) => durable_job_outbox(db_pool)?,
        None => Arc::new(platform_services::events::InMemoryOutboxStore::new()),
    };
    let job_intent_publisher = Some(job_handoff::JobIntentPublisher::new(
        job_intent_outbox.clone(),
    ));
    let job_handoff_pump = Some(Arc::new(job_handoff::JobOutboxHandoffPump::new(
        job_intent_outbox,
        job_handoff_store.clone(),
        worker_name.clone(),
    )?));

    // S3 enterprise runtime: batches, chains, scheduler tick (L33/L34/L35).
    // Wave 6 P9 (B-32): batch membership mirrors to the durable ledger —
    // postgres when a pool exists, memory on the degraded boot (D-52) — so
    // kelson-demo's batch operations and the console batch commands resolve
    // batches this worker dispatches, and a restart never loses a fan-out.
    let batch_ledger: Arc<dyn keel_jobs::BatchLedger> = match &pool {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => Arc::new(
            adapters::database::postgres::PgBatchLedger::new(pool.clone()),
        ),
        Some(adapters::database::mysql::DbPool::MySql(pool)) => Arc::new(
            adapters::database::mysql::MySqlBatchLedger::new(pool.clone()),
        ),
        None => Arc::new(keel_jobs::MemoryBatchLedger::new()),
    };
    let batches = Arc::new(BatchRuntime::with_ledger(jobs.clone(), batch_ledger));
    let chains = Arc::new(ChainRuntime::new(jobs.clone()));
    let schedules = Arc::new(ScheduleRegistry::new());
    // Wave 6 P1/P2: the queued-mail def + handler, built from `[mail]` and
    // the disk registry (an unknown chain member, a malformed mailer, or a
    // bad `[storage]` section refuses boot right here).
    let (mail_def, mail_handler) = mail_job(&cfg, &root.join("storage").join("local"))?;
    // Wave 6 P6: the queued-notification def + drain handler — the
    // database-channel store mirrors kelson-demo's inbox (postgres when
    // reachable, in-memory otherwise, D-52), so a `Database` envelope
    // drained here lands in the same table the HTTP feed reads.
    let notification_store: Arc<dyn keel_notifications::NotificationStore> = match &pool {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => Arc::new(
            adapters::database::postgres::PgNotificationStore::new(pool.clone()),
        ),
        Some(adapters::database::mysql::DbPool::MySql(pool)) => Arc::new(
            adapters::database::mysql::MySqlNotificationStore::new(pool.clone()),
        ),
        None => Arc::new(keel_notifications::InMemoryNotificationStore::new()),
    };
    let (notification_def, notification_handler) =
        notification_job(&cfg, &root, notification_store)?;
    // Modules register schedules + job defs here at boot; the framework ships
    // the runner so the first module only adds entries, not machinery. The
    // def registration makes `mail.send` and `notification.send` buildable
    // through the registry (def-owned retry budget) for queued producers.
    let mut job_defs = JobRegistry::new();
    job_defs.register(mail_def)?;
    job_defs.register(notification_def)?;
    job_defs.register(JobDef::new(ERASURE_SWEEP_JOB))?;
    let job_defs = Arc::new(job_defs);
    let guard_port = schedule_cache_port();
    let scheduler = Arc::new(SchedulerRunner::new(schedules.clone()).with_lock(Arc::new(
        CacheScheduleLock {
            cache: keel_caching::CacheService::new(guard_port.clone()),
        },
    )));
    // KF13.04: persistent schedule definitions and occurrence claims are the
    // production authority. The in-memory SchedulerRunner remains available to
    // framework consumers and is used only in explicitly degraded no-DB mode.
    let durable_schedule_store: Option<Arc<dyn keel_scheduling::DurableScheduleStore>> = match &pool
    {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => Some(Arc::new(
            adapters::database::postgres::PgScheduleStore::new(pool.clone()),
        )),
        Some(adapters::database::mysql::DbPool::MySql(pool)) => Some(Arc::new(
            adapters::database::mysql::MySqlScheduleStore::new(pool.clone()),
        )),
        None => None,
    };
    if let Some(store) = &durable_schedule_store {
        for item in schedules.items() {
            store.register(item.clone()).await.map_err(|error| {
                AppError::internal(format!("durable schedule registration refused: {error}"))
            })?;
        }
    } else {
        tracing::warn!("durable scheduler unavailable in degraded no-database mode; scheduled production dispatch is disabled");
    }
    // Wave 6 P8: admission + middleware composition — the built-ins (unique
    // / rate-limit / retry-limit) compose lazily per job name from each
    // registered def; module middleware registers before first dispatch.
    // The unique claim guard shares the schedule-lock cache seam.
    let stacks = JobMiddlewareStacks::new(Arc::new(CacheUniqueLock {
        cache: keel_caching::CacheService::new(guard_port),
    }));

    // KF06 CONT-04-03: compose the workflow persistence, dispatcher, inbox
    // handoff and worker from the same boot-selected durable database pool.
    // Degraded in-memory boot deliberately disables workflow dispatch because
    // it cannot provide durable wake-up/inbox/job semantics.
    let workflow_runtime = match &pool {
        Some(pool) => Some(build_workflow_host_runtime(
            pool,
            &worker_name,
            jobs.clone(),
            jobs_admin.clone(),
        )?),
        None => None,
    };

    let mut listener_registry = ListenerRegistry::new();
    if let Some(runtime) = &workflow_runtime {
        listener_registry.register(
            ListenerSpec {
                event: adapters::workflow_job_bridge::WORKFLOW_WAKEUP_OUTBOX_SCHEMA.to_owned(),
                handler: "workflow.wakeup.to_durable_job.v1".to_owned(),
                delivery: DeliveryMode::AtLeastOnce,
                ordering: ListenerOrdering::BestEffort,
                retry_max: 32,
                idempotent: true,
                // A global listener is intentional: one platform-authorized
                // handoff adapter applies the exact tenant/platform scope from
                // each signed-by-database outbox envelope.
                tenant: None,
            },
            Arc::new(WorkflowWakeupListener {
                handoff: runtime.handoff.clone(),
            }),
        )?;
    }
    let listeners = Arc::new(listener_registry);
    let outbox: Option<Arc<dyn OutboxStore>> = pool.as_ref().map(|pool| match pool {
        adapters::database::mysql::DbPool::Postgres(p) => {
            Arc::new(adapters::database::postgres::PgOutboxStore::new(p.clone()))
                as Arc<dyn OutboxStore>
        }
        adapters::database::mysql::DbPool::MySql(p) => {
            Arc::new(adapters::database::mysql::MySqlOutboxStore::new(p.clone()))
                as Arc<dyn OutboxStore>
        }
    });
    let pump: Option<Arc<OutboxPump>> = outbox
        .as_ref()
        .map(|store| Arc::new(OutboxPump::new(store.clone(), listeners.clone())));

    let mut handlers = WorkerRegistry::new();
    handlers.register(Arc::new(DemoJobHandler))?;
    // Wave 6 P2: `mail.send` dispatch — the handler carries the default
    // disk port, so attachment refs resolve through the same registry the
    // upload edge uses.
    handlers.register(Arc::new(mail_handler))?;
    // Wave 6 P6: `notification.send` dispatch — pre-rendered envelope in,
    // I/O out (mail chain / database store).
    handlers.register(Arc::new(notification_handler))?;
    let erasure_port: Arc<dyn keel_contracts::ErasurePort> = match &pool {
        Some(adapters::database::mysql::DbPool::Postgres(pool)) => Arc::new(
            adapters::database::postgres::PgErasureJob::new(pool.clone()),
        ),
        Some(adapters::database::mysql::DbPool::MySql(_)) => {
            Arc::new(adapters::database::mysql::MySqlUnsupportedErasure)
        }
        None => Arc::new(NoPoolErasurePort),
    };
    handlers.register(Arc::new(ErasureSweepHandler { port: erasure_port }))?;
    let handlers = Arc::new(handlers);
    // Modules register job middleware alongside their handler/def entries
    // (boot-time `register`, before the first dispatch); none exists yet,
    // so the built-in-ready composition arms here as-is.
    let stacks = Arc::new(stacks);

    let snapshot_cell = Arc::new(
        SnapshotCell::new(Arc::new(RuntimeSnapshot::boot()))
            .expect("boot runtime snapshot is valid"),
    );

    let mut host = LifecycleBoot::new();
    // Sentinel runtime is adopted, not rebuilt, by the provider (boot() is
    // idempotent; the runtime was started above for boot-time logging).
    host.add_provider(Box::new(
        keel_observability::ObservabilityProvider::from_runtime(telemetry_runtime.clone()),
    ));
    host.add_provider(Box::new(ConfigProvider {
        config: cfg.clone(),
        snapshot_cell: snapshot_cell.clone(),
    }));
    host.add_provider(Box::new(KernelProvider {
        jobs: jobs.clone(),
        jobs_admin: jobs_admin.clone(),
        outbox,
        pump: pump.clone(),
        job_intents: job_intent_publisher.clone(),
        batches: batches.clone(),
        chains: chains.clone(),
        scheduler: scheduler.clone(),
        schedule_registry: schedules.clone(),
    }));
    host.add_provider(Box::new(ModulesProvider {
        handlers: handlers.clone(),
        listeners,
        workflow_handlers: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.handler_registry.clone()),
        workflow_definitions: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.definitions.clone()),
        workflow_repository: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.repository.clone()),
        workflow_dispatcher: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.dispatcher.clone()),
        workflow_health: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.health.clone()),
        workflow_compensation_handlers: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.compensation_handlers.clone()),
        workflow_compensation_runner: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.compensation_runner.clone()),
        workflow_recovery_governance: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.recovery_governance.clone()),
        workflow_recovery_executions: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.recovery_executions.clone()),
        workflow_recovery_sources: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.recovery_sources.clone()),
        workflow_recovery_commits: workflow_runtime
            .as_ref()
            .map(|runtime| runtime.recovery_commits.clone()),
    }));
    host.boot()
        .await
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
    tracing::info!(
        services = ?host.registry().service_names(),
        worker = %worker_name,
        degraded = pool.is_none(),
        "kelson-worker booted"
    );

    let stop = Arc::new(AtomicBool::new(false));
    // The scheduler has a separate wake-up channel so shutdown does not wait
    // for the next 30-second tick and never drops an in-flight publication by
    // default. Other legacy loops still observe the shared atomic stop flag.
    let (scheduler_shutdown_tx, scheduler_shutdown_rx) = tokio::sync::watch::channel(false);
    {
        let stop = stop.clone();
        let scheduler_shutdown_tx = scheduler_shutdown_tx.clone();
        tokio::spawn(async move {
            // MNC-041: stop on SIGINT **or** SIGTERM. Previously only Ctrl+C
            // was handled, so a k8s rollout (SIGTERM) killed the worker
            // mid-job and skipped the outbox drain and telemetry flush — lost
            // jobs and mail on every rollout. A SIGTERM now stops the same
            // cooperative loop, so the in-flight job finishes and the drain
            // paths below run.
            shutdown_signal().await;
            tracing::info!("shutdown signal received; in-flight job will finish");
            stop.store(true, Ordering::SeqCst);
            let _ = scheduler_shutdown_tx.send(true);
        });
    }

    let poll = std::time::Duration::from_millis(args.poll_ms.max(50));
    let processed = AtomicUsize::new(0);

    // Scheduler tick (KF13.04): the database owns due cursors, occurrences,
    // uniqueness, leases and fencing. Deterministic job IDs make a lost
    // publication acknowledgement safe to retry through the KF04 outbox.
    let clock = host.clock().clone();
    let mut scheduler_handle = {
        let scheduler = scheduler.clone();
        let durable_schedule_store = durable_schedule_store.clone();
        let job_defs = job_defs.clone();
        let job_intents = job_intent_publisher
            .clone()
            .expect("job intent publisher is installed in durable and degraded modes");
        let worker_id = worker_name.clone();
        let clock = clock.clone();
        let scheduler_shutdown_rx = scheduler_shutdown_rx.clone();
        let task_stop = stop.clone();
        let supervisor_stop = stop.clone();
        let scheduler_task = move || {
            let scheduler = scheduler.clone();
            let durable_schedule_store = durable_schedule_store.clone();
            let job_defs = job_defs.clone();
            let job_intents = job_intents.clone();
            let worker_id = worker_id.clone();
            let clock = clock.clone();
            let stop = task_stop.clone();
            let mut scheduler_shutdown = scheduler_shutdown_rx.clone();
            async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
                interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        _ = interval.tick() => {}
                        changed = scheduler_shutdown.changed() => {
                            if changed.is_err() || *scheduler_shutdown.borrow() { break; }
                            continue;
                        }
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Some(store) = &durable_schedule_store {
                        // A live module may register or replace a schedule after
                        // boot. Reconcile the latest catalog snapshot before any
                        // claim so changed digests become immutable DB revisions
                        // and newly registered schedules become claimable.
                        let mut registration_failed = false;
                        for item in scheduler.registry().items() {
                            if let Err(error) = store.register(item.clone()).await {
                                registration_failed = true;
                                tracing::error!(schedule = %item.name, error = %error,
                                    "durable schedule registration/revision failed; claim pass withheld");
                            }
                        }
                        if registration_failed {
                            continue;
                        }
                        let claims = match store.claim_due(&worker_id, 64, 120_000).await {
                            Ok(claims) => claims,
                            Err(error) => {
                                tracing::error!(error = %error, "durable scheduler claim failed");
                                continue;
                            }
                        };
                        for claim in claims {
                            let Some(definition) = job_defs.get(&claim.item.operation).cloned()
                            else {
                                let _ = store
                                    .mark_failed(
                                        &claim,
                                        60_000,
                                        "scheduled operation has no registered job definition",
                                    )
                                    .await;
                                tracing::error!(schedule = %claim.schedule_key, operation = %claim.item.operation,
                                    "scheduled operation has no registered job definition");
                                continue;
                            };
                            let mut job = keel_jobs::build_from_def(
                                &definition,
                                claim.item.payload.clone(),
                                clock.now(),
                            );
                            job.id = claim.job_id;
                            job.tenant_id = claim.item.tenant;
                            match job_intents
                                .enqueue(&job, job_handoff::system_epoch_ms())
                                .await
                            {
                                Ok(()) => {
                                    if let Err(error) = store.mark_published(&claim).await {
                                        tracing::error!(schedule = %claim.schedule_key, occurrence = %claim.occurrence_id,
                                            fence = claim.fence_epoch, error = %error,
                                            "schedule intent published but occurrence acknowledgement failed; lease replay will reconcile");
                                    }
                                }
                                Err(error) => {
                                    let exponent = claim.attempt_count.saturating_sub(1).min(8);
                                    let retry_ms =
                                        (1_000u64.saturating_mul(1u64 << exponent)).min(300_000);
                                    if let Err(mark_error) = store
                                        .mark_failed(&claim, retry_ms, &error.to_string())
                                        .await
                                    {
                                        tracing::error!(schedule = %claim.schedule_key, occurrence = %claim.occurrence_id,
                                            error = %mark_error, "scheduler publication and failure acknowledgement both failed");
                                    }
                                }
                            }
                        }
                    } else {
                        let now = clock.now();
                        let defs = job_defs.clone();
                        let intents = job_intents.clone();
                        match scheduler
                            .tick_async(now, move |item: &ScheduleItem| {
                                let def = defs.get(&item.operation).cloned();
                                let payload = item.payload.clone();
                                let tenant_id = item.tenant;
                                let intents = intents.clone();
                                async move {
                                    let def = def.ok_or_else(|| {
                                        AppError::validation(
                                            "scheduled operation has no registered job definition",
                                        )
                                    })?;
                                    let mut job = keel_jobs::build_from_def(&def, payload, now);
                                    job.tenant_id = tenant_id;
                                    intents
                                        .enqueue(&job, job_handoff::system_epoch_ms())
                                        .await
                                        .map_err(|error| {
                                            AppError::internal(format!(
                                                "degraded schedule publication failed: {error}"
                                            ))
                                        })
                                }
                            })
                            .await
                        {
                            Ok(fired) if !fired.is_empty() => {
                                tracing::info!(fired = ?fired, "degraded in-memory scheduler tick")
                            }
                            Err(error) => {
                                tracing::warn!(error = %error.public_message, "degraded scheduler tick failed")
                            }
                            _ => {}
                        }
                    }
                }
            }
        };
        spawn_supervised("scheduler", supervisor_stop, scheduler_task)
    };

    // Concurrent outbox drain (only meaningful with a database-backed store).
    let pump_handle = pump.as_ref().map(|pump| {
        let pump = pump.clone();
        let task_stop = stop.clone();
        spawn_supervised("outbox-pump", stop.clone(), move || {
            let pump = pump.clone();
            let stop = task_stop.clone();
            async move {
                while !stop.load(Ordering::SeqCst) {
                    match pump.run_once().await {
                        Ok(report) if report.fetched > 0 => tracing::info!(
                            fetched = report.fetched,
                            dispatched = report.dispatched,
                            failed = report.failed,
                            "outbox pump pass"
                        ),
                        Err(e) => {
                            tracing::warn!(error = %e.public_message, "outbox pump pass failed")
                        }
                        Ok(_) => {}
                    }
                    tokio::time::sleep(poll).await;
                }
            }
        })
    });

    // The local job-intent topic is consumed from platform_outbox, not from
    // the legacy `outbox` table. Generic broker relays exclude this topic at
    // their SQL claim predicate; this worker acknowledges only after the
    // stable job UUID is present in the durable job store.
    let job_handoff_handle = if !args.once {
        job_handoff_pump.as_ref().map(|handoff| {
            let handoff = handoff.clone();
            let task_stop = stop.clone();
            spawn_supervised("job-intent-handoff", stop.clone(), move || {
                let handoff = handoff.clone();
                let stop = task_stop.clone();
                async move {
                    while !stop.load(Ordering::SeqCst) {
                        match handoff.run_once(job_handoff::system_epoch_ms()).await {
                            Ok(report) if report.claimed > 0 => tracing::info!(
                                claimed = report.claimed,
                                enqueued = report.enqueued,
                                reconciled = report.reconciled,
                                retried = report.retried,
                                dead_lettered = report.dead_lettered,
                                indeterminate = report.indeterminate,
                                "durable job outbox handoff pass"
                            ),
                            Ok(_) => {}
                            Err(error) => {
                                tracing::warn!(error = %error, "durable job outbox handoff failed")
                            }
                        }
                        tokio::time::sleep(poll).await;
                    }
                }
            })
        })
    } else {
        None
    };

    // The repumper closes the crash gap where an internal wake-up row commits
    // but the outbox consumer/job insertion does not. It writes the exact
    // persisted due timestamp to jobs_queue and is safe alongside the listener.
    let workflow_repump_handle = if !args.once {
        workflow_runtime.as_ref().map(|runtime| {
            let handoff = runtime.handoff.clone();
            let task_stop = stop.clone();
            spawn_supervised("workflow-wakeup-repump", stop.clone(), move || {
                let handoff = handoff.clone();
                let stop = task_stop.clone();
                async move {
                    while !stop.load(Ordering::SeqCst) {
                        match handoff.repump_pending(adapters::workflow_job_bridge::MAX_REPUMP_BATCH).await {
                            Ok(report) if report.scanned > 0 => tracing::info!(
                                scanned = report.scanned, enqueued = report.enqueued, duplicates = report.duplicates,
                                "workflow wake-up re-pump pass"
                            ),
                            Ok(_) => {}
                            Err(error) => tracing::warn!(error = %error.public_message, "workflow wake-up re-pump failed"),
                        }
                        tokio::time::sleep(poll).await;
                    }
                }
            })
        })
    } else {
        None
    };

    // Workflow queue has its own bounded worker loop and the same boot-selected
    // database authority as the inbox consumer. It never claims non-workflow jobs.
    let workflow_worker_handle = if !args.once {
        workflow_runtime.as_ref().map(|runtime| {
            let worker = runtime.worker.clone();
            let dispatcher = runtime.dispatcher.clone();
            let health = runtime.health.clone();
            let task_stop = stop.clone();
            let handler_registry = runtime.handler_registry.clone();
            spawn_supervised("workflow-dispatcher", stop.clone(), move || {
                let worker = worker.clone();
                let dispatcher = dispatcher.clone();
                let health = health.clone();
                let stop = task_stop.clone();
                let handler_registry = handler_registry.clone();
                async move {
                    while !stop.load(Ordering::SeqCst) {
                        let handlers_ready = handler_registry.is_empty().map(|empty| !empty).unwrap_or(false);
                        if !handlers_ready {
                            health.set_ready(false);
                            tokio::time::sleep(poll).await;
                            continue;
                        }
                        health.set_ready(true);
                        match worker.pump_once().await {
                            Ok(true) => health.record_pump(),
                            Ok(false) => tokio::time::sleep(poll).await,
                            Err(error) => {
                                health.record_failure();
                                tracing::warn!(error = %error.public_message, "workflow worker pump failed");
                                tokio::time::sleep(poll).await;
                            }
                        }
                    }
                    dispatcher.close_for_drain();
                    match tokio::time::timeout(std::time::Duration::from_secs(30), dispatcher.wait_for_drain()).await {
                        Ok(Ok(())) => tracing::info!("workflow dispatcher drained"),
                        Ok(Err(error)) => tracing::error!(error = %error, "workflow dispatcher drain failed"),
                        Err(_) => tracing::error!("workflow dispatcher drain deadline exceeded; persisted attempts require recovery"),
                    }
                    health.set_ready(false);
                }
            })
        })
    } else {
        None
    };

    // Saga compensation is a first-class supervised worker. Discovery returns
    // exact platform/tenant scope pairs; the runner reloads the immutable
    // definition and durable ledger before each attempt. Running/indeterminate
    // rows are reconciled, never blindly re-executed.
    let workflow_compensation_handle = if !args.once {
        workflow_runtime.as_ref().map(|runtime| {
            let runner = runtime.compensation_runner.clone();
            let handlers = runtime.compensation_handlers.clone();
            let discovery = runtime.compensation_discovery.clone();
            let task_stop = stop.clone();
            spawn_supervised("workflow-saga-compensation", stop.clone(), move || {
                let runner = runner.clone();
                let handlers = handlers.clone();
                let discovery = discovery.clone();
                let stop = task_stop.clone();
                async move {
                    while !stop.load(Ordering::SeqCst) {
                        let handlers_ready = handlers.is_empty().map(|empty| !empty).unwrap_or(false);
                        if handlers_ready {
                            match discovery.list_compensating_work(64).await {
                                Ok(work) => {
                                    for (scope, instance_id) in work {
                                        if stop.load(Ordering::SeqCst) { break; }
                                        match runner.run_next(scope, instance_id).await {
                                            Ok(report) => tracing::info!(
                                                instance = ?report.instance.id,
                                                outcome = ?report.outcome,
                                                "workflow compensation pass"
                                            ),
                                            Err(error) => tracing::error!(
                                                instance = ?instance_id,
                                                error = %error,
                                                "workflow compensation execution failed; durable ledger retained for retry or reconciliation"
                                            ),
                                        }
                                    }
                                }
                                Err(error) => tracing::error!(error = %error,
                                    "workflow compensation discovery failed; scanner will retry"),
                            }
                        }
                        tokio::time::sleep(poll).await;
                    }
                    runner.close_for_drain();
                    match tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        runner.wait_for_drain(),
                    ).await {
                        Ok(Ok(())) => tracing::info!("workflow compensation runner drained"),
                        Ok(Err(error)) => tracing::error!(error = %error, "workflow compensation drain failed"),
                        Err(_) => tracing::error!("workflow compensation drain deadline exceeded; durable compensation ledger remains authoritative"),
                    }
                }
            })
        })
    } else {
        None
    };

    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        if args.once {
            if let Some(handoff) = &job_handoff_pump {
                match handoff.run_once(job_handoff::system_epoch_ms()).await {
                    Ok(report) if report.claimed > 0 => tracing::info!(
                        enqueued = report.enqueued,
                        reconciled = report.reconciled,
                        dead_lettered = report.dead_lettered,
                        indeterminate = report.indeterminate,
                        "one-shot durable job outbox handoff"
                    ),
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(error = %error, "one-shot job outbox handoff failed")
                    }
                }
            }
            if let Some(pump) = &pump {
                if let Err(error) = pump.run_once().await {
                    tracing::warn!(error = %error.public_message, "one-shot outbox pump failed");
                }
            }
            if let Some(runtime) = &workflow_runtime {
                match runtime
                    .handoff
                    .repump_pending(adapters::workflow_job_bridge::MAX_REPUMP_BATCH)
                    .await
                {
                    Ok(report) if report.scanned > 0 => tracing::info!(
                        scanned = report.scanned,
                        enqueued = report.enqueued,
                        duplicates = report.duplicates,
                        "one-shot workflow wake-up re-pump"
                    ),
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(error = %error.public_message, "one-shot workflow re-pump failed")
                    }
                }
                let handlers_ready = runtime
                    .handler_registry
                    .is_empty()
                    .map(|empty| !empty)
                    .unwrap_or(false);
                runtime.health.set_ready(handlers_ready);
                if handlers_ready {
                    match runtime.worker.pump_once().await {
                        Ok(true) => {
                            runtime.health.record_pump();
                            continue;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            runtime.health.record_failure();
                            tracing::warn!(error = %error.public_message, "one-shot workflow worker failed");
                        }
                    }
                } else {
                    tracing::warn!("workflow jobs were not claimed: no immutable handler bindings were registered by application modules");
                }
            }
        }
        // Cooperative queue:restart stop — checked between jobs so an
        // in-flight dispatch always finishes first.
        if keel_jobs::queue_restart_requested(&root, worker_started) {
            tracing::info!("queue:restart signal observed; stopping after the current job");
            stop.store(true, Ordering::SeqCst);
            break;
        }
        let dispatch = DispatchCtx {
            handlers: &handlers,
            defs: &job_defs,
            trust: worker_trust.as_ref(),
            broker: job_broker.as_ref(),
            runner: job_runner.as_ref(),
            stacks: &stacks,
            store: &*jobs,
            admin: &*jobs_admin,
            batches: &batches,
            chains: &chains,
        };
        match dispatch.once(&worker_name).await {
            Ok(Some(_)) => {
                let done = processed.fetch_add(1, Ordering::SeqCst) + 1;
                if args.max_jobs > 0 && done >= args.max_jobs {
                    tracing::info!(count = done, "max-jobs reached; exiting");
                    break;
                }
            }
            Ok(None) => {
                if args.once {
                    break;
                }
                tokio::time::sleep(poll).await;
            }
            Err(e) => {
                tracing::error!(error = %e.public_message, "claim loop error; backing off");
                if args.once {
                    break;
                }
                tokio::time::sleep(poll).await;
            }
        }
    }

    // Stop background subsystems cooperatively before final drains. The
    // workflow worker finishes its current dispatch and waits for bounded
    // dispatcher drain; wake-up re-pump and outbox pump stop admitting new work.
    stop.store(true, Ordering::SeqCst);
    let _ = scheduler_shutdown_tx.send(true);
    if let Some(runtime) = &workflow_runtime {
        runtime.health.set_ready(false);
        runtime.dispatcher.close_for_drain();
    }
    if let Some(handle) = workflow_worker_handle {
        match tokio::time::timeout(std::time::Duration::from_secs(35), handle).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::error!(error = %error, "workflow worker task failed during shutdown")
            }
            Err(_) => tracing::error!("workflow worker shutdown deadline exceeded"),
        }
    }
    if let Some(handle) = workflow_compensation_handle {
        match tokio::time::timeout(std::time::Duration::from_secs(35), handle).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::error!(error = %error, "workflow compensation task failed during shutdown"),
            Err(_) => tracing::error!("workflow compensation shutdown deadline exceeded; persisted compensation intents require recovery"),
        }
    }
    if let Some(handle) = workflow_repump_handle {
        match tokio::time::timeout(std::time::Duration::from_secs(5), handle).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "workflow wake-up re-pump task failed during shutdown")
            }
            Err(_) => tracing::warn!("workflow wake-up re-pump shutdown deadline exceeded"),
        }
    }
    if let Some(handle) = job_handoff_handle {
        match tokio::time::timeout(std::time::Duration::from_secs(5), handle).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(error = %error, "job outbox handoff task failed during shutdown"),
            Err(_) => tracing::warn!("job outbox handoff shutdown deadline exceeded; lease recovery remains authoritative"),
        }
    }
    if let Some(handle) = pump_handle {
        match tokio::time::timeout(std::time::Duration::from_secs(5), handle).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "outbox pump task failed during shutdown")
            }
            Err(_) => tracing::warn!("outbox pump shutdown deadline exceeded"),
        }
    }
    // Let an in-flight schedule publication finish before the worker exits.
    // If it exceeds the shutdown budget, abort only after recording the
    // timeout; database lease/idempotency recovery remains authoritative.
    match tokio::time::timeout(std::time::Duration::from_secs(35), &mut scheduler_handle).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(error = %error, "scheduler task failed during shutdown"),
        Err(_) => {
            tracing::error!("scheduler shutdown deadline exceeded; aborting in-flight tick");
            scheduler_handle.abort();
            let _ = scheduler_handle.await;
        }
    }

    // Final drain for bounded runs.
    if let Some(pump) = &pump {
        match pump.run_once().await {
            Ok(report) if report.fetched > 0 => {
                tracing::info!(dispatched = report.dispatched, "final outbox drain")
            }
            Err(e) => tracing::warn!(error = %e.public_message, "final outbox drain failed"),
            Ok(_) => {}
        }
    }
    tracing::info!(
        jobs = processed.load(Ordering::SeqCst),
        "kelson-worker stopped"
    );
    // Drain telemetry before exit (S5 graceful shutdown: flush buffers + WAL
    // within the deadline; exporters close even on timeout).
    telemetry_runtime.shutdown(std::time::Duration::from_secs(5));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_config::{MailSection, MailerConfig, MailerTransport};

    #[tokio::test]
    async fn supervised_worker_restarts_after_panic_and_stops_cleanly() {
        let stop = Arc::new(AtomicBool::new(false));
        let runs = Arc::new(AtomicUsize::new(0));
        let task_stop = stop.clone();
        let task_runs = runs.clone();
        let supervisor = spawn_supervised("supervisor-test", stop.clone(), move || {
            let stop = task_stop.clone();
            let runs = task_runs.clone();
            async move {
                let run = runs.fetch_add(1, Ordering::SeqCst);
                if run == 0 {
                    panic!("intentional supervision restart test");
                }
                stop.store(true, Ordering::SeqCst);
            }
        });
        tokio::time::timeout(std::time::Duration::from_secs(3), supervisor)
            .await
            .expect("supervisor should stop after the second run")
            .expect("supervisor task should join");
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    fn section(default: &str) -> MailSection {
        MailSection {
            default: default.into(),
            ..Default::default()
        }
    }

    fn mailer(transport: MailerTransport, host: &str) -> MailerConfig {
        MailerConfig {
            transport,
            host: host.into(),
            port: 587,
            username: "u".into(),
            password: "p".into(),
            from: "Kelson <no-reply@example.com>".into(),
            timeout_ms: 750,
        }
    }

    /// Per-process temp storage root for the mail job's disk registry —
    /// `LocalDisk` creates it, and `create_dir_all` is idempotent under
    /// parallel tests.
    fn mail_storage_root() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("kelson-worker-mail-disk-{}", std::process::id()))
    }

    /// Wave 6 P1: the default config boots the mail job (built-in `log`
    /// chain), the def carries the job-policy retry budget, and declared
    /// mailers convert field-for-field. A log-transport mailer with no host
    /// boots while an smtp one refuses — together proving the transport
    /// mapping (an inverted mapping would fail one of the two halves).
    #[test]
    fn mail_job_boots_from_default_config_and_converts_mailers() {
        let cfg = PlatformConfig::default().freeze();
        let (def, handler) =
            mail_job(&cfg, &mail_storage_root()).expect("default config builds the mail job");
        assert_eq!(def.name, crate::mail::MAIL_SEND_JOB);
        assert_eq!(def.max_attempts, 3, "job policy owns retry/backoff/dead");
        assert_eq!(handler.name(), crate::mail::MAIL_SEND_JOB);

        let mut cfg = PlatformConfig {
            mail: section("relay,log"),
            ..Default::default()
        };
        cfg.mail
            .mailers
            .insert("relay".into(), mailer(MailerTransport::Log, ""));
        let frozen = cfg.freeze();
        let chain = mail_chain(frozen.mail()).expect("relay,log chain converts");
        assert_eq!(chain.names().join(","), "relay,log");
    }

    /// Config errors refuse boot: unknown chain member (typo), empty chain,
    /// and an smtp mailer without a host.
    #[test]
    fn mail_chain_refuses_bad_sections() {
        let err = mail_chain(&section("primry")).expect_err("typo refuses boot");
        assert!(
            err.public_message.contains("unknown mailer"),
            "{}",
            err.public_message
        );

        let err = mail_chain(&section(" , ")).expect_err("empty chain refuses boot");
        assert!(
            err.public_message.contains("empty"),
            "{}",
            err.public_message
        );

        let mut bad = section("relay");
        bad.mailers
            .insert("relay".into(), mailer(MailerTransport::Smtp, ""));
        let err = mail_chain(&bad).expect_err("smtp without host refuses boot");
        assert!(
            err.public_message.contains("no host"),
            "{}",
            err.public_message
        );
    }

    /// The def + handler register exactly once each — the boot-time guard
    /// both registries enforce (duplicates refuse).
    #[test]
    fn registries_accept_the_mail_job_once() {
        let cfg = PlatformConfig::default().freeze();
        let (def, handler) = mail_job(&cfg, &mail_storage_root()).unwrap();

        let mut defs = JobRegistry::new();
        defs.register(def).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers.register(Arc::new(handler)).unwrap();
        assert_eq!(defs.names(), vec![crate::mail::MAIL_SEND_JOB]);
        assert_eq!(handlers.names(), vec![crate::mail::MAIL_SEND_JOB]);

        let (dup_def, dup_handler) = mail_job(&cfg, &mail_storage_root()).unwrap();
        assert!(defs.register(dup_def).is_err(), "def refuses duplicates");
        assert!(
            handlers.register(Arc::new(dup_handler)).is_err(),
            "handler refuses duplicates"
        );
    }

    /// Wave 6 P2: the worker's copy of the disk-registry builder — an empty
    /// `[storage]` yields the synthetic `local` disk (mail-job parity with
    /// the pre-P2 behavior), declared disks map drivers to adapters with
    /// their visibility/url policy, and malformed sections refuse boot.
    #[test]
    fn disk_registry_builds_synthetic_default_and_refuses_bad_sections() {
        let root = std::env::temp_dir().join(format!("kelson-worker-disks-{}", std::process::id()));
        let registry = disk_registry(&keel_config::StorageConfig::default(), &root)
            .expect("synthetic local disk");
        assert_eq!(registry.default_name(), "local");
        let (name, _) = registry.resolve(None).expect("default resolves");
        assert_eq!(name, "local");

        // Declared disks: driver -> adapter mapping + url/visibility policy.
        let mut section = keel_config::StorageConfig {
            default: "cdn".into(),
            ..Default::default()
        };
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
        let registry = disk_registry(&section, &root).expect("declared local cdn disk");
        let obj = keel_storage::ObjectRef {
            bucket: "b".into(),
            key: "k".into(),
        };
        assert_eq!(
            registry.url_for("cdn", &obj, 30).unwrap(),
            "https://cdn.example.com/b/k"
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
        let err = disk_registry(&bad, &root).expect_err("root missing");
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
        let err = disk_registry(&bad, &root).expect_err("bucket missing");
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
        let err = disk_registry(&bad, &root).expect_err("unknown default");
        assert!(
            err.public_message.contains("nope"),
            "{}",
            err.public_message
        );
    }

    // ------------------------------------------- Wave 6 P6: notification drain

    /// Per-process i18n root for the notification job — a directory that
    /// (deliberately) does not exist yields the empty default catalog,
    /// exactly like a fresh deploy with no `lang/` yet.
    fn i18n_root() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("kelson-worker-i18n-{}", std::process::id()))
    }

    /// Wave 6 P6: the default config boots the notification job (built-in
    /// `log` chain; the database store is injected by the caller) and the
    /// def + handler register exactly once each — the boot-time guard both
    /// registries enforce (duplicates refuse), mirroring `mail.send`.
    #[test]
    fn notification_job_boots_and_registers_once() {
        let cfg = PlatformConfig::default().freeze();
        let store: Arc<dyn keel_notifications::NotificationStore> =
            Arc::new(keel_notifications::InMemoryNotificationStore::new());
        let (def, handler) = notification_job(&cfg, &i18n_root(), store)
            .expect("default config builds the notification job");
        assert_eq!(def.name, keel_notifications::NOTIFICATION_SEND_JOB);
        assert_eq!(def.max_attempts, 3, "job policy owns retry/backoff/dead");
        assert_eq!(handler.name(), keel_notifications::NOTIFICATION_SEND_JOB);

        let mut defs = JobRegistry::new();
        defs.register(def).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers.register(Arc::new(handler)).unwrap();
        assert_eq!(
            defs.names(),
            vec![keel_notifications::NOTIFICATION_SEND_JOB]
        );
        assert_eq!(
            handlers.names(),
            vec![keel_notifications::NOTIFICATION_SEND_JOB]
        );

        let store: Arc<dyn keel_notifications::NotificationStore> =
            Arc::new(keel_notifications::InMemoryNotificationStore::new());
        let (dup_def, dup_handler) = notification_job(&cfg, &i18n_root(), store).unwrap();
        assert!(defs.register(dup_def).is_err(), "def refuses duplicates");
        assert!(
            handlers.register(Arc::new(dup_handler)).is_err(),
            "handler refuses duplicates"
        );
    }

    /// Wave 6 P6: the drain round trip — a serialized v1 envelope (exactly
    /// what kelson-demo's enqueue port builds) deserializes and delivers
    /// through the worker hub: the `Database` payload lands as a row in
    /// the very store the caller injected (the HTTP feed's twin in
    /// production), addressed to the envelope's principal under the
    /// envelope's type.
    #[tokio::test]
    async fn notification_drain_lands_a_database_envelope_in_the_store() {
        use keel_notifications::{
            DeliveryPayload, NotificationRow, NotificationStore, QueuedNotificationDelivery,
        };

        let cfg = PlatformConfig::default().freeze();
        let store = Arc::new(keel_notifications::InMemoryNotificationStore::new());
        let (_def, handler) =
            notification_job(&cfg, &i18n_root(), store.clone()).expect("builds the drain");

        let principal = keel_foundation::PrincipalId::new();
        let envelope = QueuedNotificationDelivery {
            v: QueuedNotificationDelivery::VERSION,
            type_key: "appointment.booked".into(),
            locale: Some("fr".into()),
            principal_id: Some(principal),
            tenant_id: None,
            at: OffsetDateTime::now_utc(),
            payload: DeliveryPayload::Database(NotificationRow {
                id: *principal.as_uuid(),
                principal_id: principal,
                tenant_id: None,
                kind: "appointment.booked".into(),
                data: serde_json::json!({ "patient": "Ada", "locale": "fr" }),
                read_at: None,
                created_at: OffsetDateTime::now_utc(),
            }),
        };
        // The durable job exactly as the enqueue side builds it …
        let mut defs = JobRegistry::new();
        defs.register(JobDef::new(keel_notifications::NOTIFICATION_SEND_JOB))
            .unwrap();
        let job = defs
            .build(
                keel_notifications::NOTIFICATION_SEND_JOB,
                serde_json::to_value(&envelope).unwrap(),
                OffsetDateTime::now_utc(),
            )
            .unwrap();
        // … and the drain performs the I/O.
        handler.handle(&job).await.expect("drains the envelope");

        let page = store.list(principal, 0, 10).await.expect("inbox reads");
        assert_eq!(page.total, 1);
        let row = &page.rows[0];
        assert_eq!(row.kind, "appointment.booked");
        assert_eq!(row.principal_id, principal);
        assert_eq!(row.data["patient"], "Ada");
        assert_eq!(row.data["locale"], "fr");
        assert!(row.read_at.is_none());
    }

    /// Wave 6 P6: an envelope version this build does not know refuses
    /// the attempt (retry → dead-letter) instead of being guessed at.
    #[tokio::test]
    async fn notification_drain_refuses_unknown_envelope_versions() {
        use keel_notifications::{DeliveryPayload, QueuedNotificationDelivery};

        let cfg = PlatformConfig::default().freeze();
        let store: Arc<dyn keel_notifications::NotificationStore> =
            Arc::new(keel_notifications::InMemoryNotificationStore::new());
        let (_def, handler) = notification_job(&cfg, &i18n_root(), store).unwrap();

        let principal = keel_foundation::PrincipalId::new();
        let envelope = QueuedNotificationDelivery {
            v: 99,
            type_key: "appointment.booked".into(),
            locale: None,
            principal_id: Some(principal),
            tenant_id: None,
            at: OffsetDateTime::now_utc(),
            payload: DeliveryPayload::Mail(keel_notifications::Mailable {
                to: vec!["ada@example.com".into()],
                cc: vec![],
                bcc: vec![],
                from: None,
                reply_to: None,
                subject: "x".into(),
                text: Some("x".into()),
                html: None,
                headers: vec![],
                attachments: vec![],
            }),
        };
        let mut defs = JobRegistry::new();
        defs.register(JobDef::new(keel_notifications::NOTIFICATION_SEND_JOB))
            .unwrap();
        let job = defs
            .build(
                keel_notifications::NOTIFICATION_SEND_JOB,
                serde_json::to_value(&envelope).unwrap(),
                OffsetDateTime::now_utc(),
            )
            .unwrap();

        let err = handler.handle(&job).await.expect_err("v99 refuses");
        assert!(err.public_message.contains("v99"), "{}", err.public_message);
    }

    /// Wave 6 P6: the worker's `MailPort` adapter over the P1 failover
    /// chain — the rich path delegates (the mailable validator refuses an
    /// empty recipient list and an address without `@` BEFORE the
    /// transport), and the simple sync path becomes a text-only mailable.
    /// The chain's own behaviour is the P1 suite's contract; this pins
    /// the seam.
    #[test]
    fn chain_mail_adapts_the_failover_chain() {
        use keel_notifications::{Channel, MailPort, Mailable, NotifyMessage};

        let port = ChainMail(mail_chain(&section("log")).expect("builtin log chain"));

        let mail = Mailable {
            to: vec!["ada@example.com".into()],
            cc: vec![],
            bcc: vec![],
            from: None,
            reply_to: None,
            subject: "Rendez-vous réservé pour Ada".into(),
            text: Some("Rendez-vous réservé pour Ada".into()),
            html: None,
            headers: vec![],
            attachments: vec![],
        };
        port.send_mailable(&mail, &[])
            .expect("delegates to the chain");

        let no_recipients = Mailable {
            to: vec![],
            ..mail.clone()
        };
        assert!(
            port.send_mailable(&no_recipients, &[]).is_err(),
            "validate refuses before the transport"
        );

        let msg = NotifyMessage {
            channel: Channel::Email,
            to: "ada@example.com".into(),
            template: "subject and body".into(),
            vars: Default::default(),
            tenant_id: None,
            locale: None,
        };
        port.send(&msg, "subject and body")
            .expect("simple path delegates");
        let bad_msg = NotifyMessage {
            to: "nope".into(),
            ..msg.clone()
        };
        assert!(
            port.send(&bad_msg, "s").is_err(),
            "recipient validation first"
        );
    }

    // ------------------------------- Wave 6 P8: dispatch admission + middleware

    use keel_jobs::{
        build_from_def, unique_lock_key, JobMiddleware, JobMigrator, MemoryUniqueLock, RateLimit,
        RETRY_LIMIT_ABORT,
    };
    use std::sync::Mutex;

    struct TraceHandler {
        name: String,
        trace: Arc<Mutex<Vec<String>>>,
    }

    impl JobHandler for TraceHandler {
        fn name(&self) -> &str {
            &self.name
        }

        fn handle<'a>(&'a self, _job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
            let trace = self.trace.clone();
            Box::pin(async move {
                trace.lock().unwrap().push("handler".into());
                Ok(())
            })
        }
    }

    /// A handler that explodes: the job worker's counterpart of a panicking
    /// HTTP handler.
    struct PanickingHandler;

    impl JobHandler for PanickingHandler {
        fn name(&self) -> &str {
            "p8.panicking"
        }

        fn handle<'a>(&'a self, _job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
            Box::pin(async move {
                panic!("the handler exploded");
            })
        }
    }

    struct TraceMiddleware {
        trace: Arc<Mutex<Vec<String>>>,
    }

    impl JobMiddleware for TraceMiddleware {
        fn name(&self) -> &str {
            "trace"
        }

        fn before<'a>(&'a self, _job: &'a DurableJob) -> BoxFuture<'a, Result<Control, AppError>> {
            let trace = self.trace.clone();
            Box::pin(async move {
                trace.lock().unwrap().push("before".into());
                Ok(Control::Proceed)
            })
        }

        fn after<'a>(
            &'a self,
            _job: &'a DurableJob,
            _result: &'a Result<(), AppError>,
        ) -> BoxFuture<'a, Result<(), AppError>> {
            let trace = self.trace.clone();
            Box::pin(async move {
                trace.lock().unwrap().push("after".into());
                Ok(())
            })
        }
    }

    /// Regression: the untrusted-dispatch refusal must not consume the queue.
    ///
    /// The refusal used to sit AFTER `claim`, so every poll claimed a job,
    /// advanced its `attempt`, and failed it — marching the whole queue to
    /// `dead` (max_attempts = 3) while the worker reported "disabled". The
    /// guard now runs first: repeated passes leave every job pending with its
    /// attempt budget untouched.
    #[tokio::test]
    async fn untrusted_dispatch_refuses_without_consuming_the_queue() {
        let mut def = JobDef::new("p8.trust_job");
        def.max_attempts = 3;
        let mut defs = JobRegistry::new();
        defs.register(def.clone()).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(TraceHandler {
                name: "p8.trust_job".into(),
                trace: Arc::new(Mutex::new(Vec::new())),
            }))
            .unwrap();
        let stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
        let store = Arc::new(InMemoryJobStore::new());
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());

        store
            .enqueue(build_from_def(
                &def,
                serde_json::Value::Null,
                OffsetDateTime::now_utc(),
            ))
            .unwrap();

        // More passes than max_attempts: the old order would have killed it.
        // Built directly with `authenticator: None` — the production shape —
        // rather than through `p8_dispatch`, which supplies a test verifier.
        for _ in 0..5 {
            let outcome = DispatchCtx {
                handlers: &handlers,
                defs: &defs,
                trust: None,
                broker: None,
                runner: None,
                stacks: &stacks,
                store: &*store,
                admin: &*store,
                batches: &batches,
                chains: &chains,
            }
            .once("untrusted-worker")
            .await;
            assert!(
                outcome.is_err(),
                "untrusted dispatch must refuse, not silently report no work"
            );
        }

        let pending = store.list(Some(JobStatus::Pending), 10).unwrap();
        assert_eq!(pending.len(), 1, "the job is still pending");
        assert_eq!(pending[0].attempt, 0, "no retry attempt was consumed");
        assert!(
            store.list(Some(JobStatus::Dead), 10).unwrap().is_empty(),
            "the refusal must never dead-letter the queue"
        );
    }

    /// Test-only credential adapter: the in-memory harness has no real trust
    /// root, and production is the code that must never do this. Confining the
    /// permissive verifier to this module is what keeps the production
    /// `DispatchCtx` honest — it is constructed with `authenticator: None`.
    fn permissive_test_authenticator() -> Arc<dyn keel_jobs::claim_broker::WorkerAuthenticator> {
        struct TestAuthenticator;
        impl keel_jobs::claim_broker::WorkerAuthenticator for TestAuthenticator {
            fn authenticate(
                &self,
                credential: &[u8],
            ) -> Result<keel_jobs::claim_broker::WorkerPrincipal, AppError> {
                let worker_id = std::str::from_utf8(credential)
                    .map_err(|_| AppError::denied("invalid test worker credential"))?;
                Ok(keel_jobs::claim_broker::WorkerPrincipal {
                    worker_id: worker_id.to_string(),
                    platform_queue_access: true,
                })
            }
        }
        Arc::new(TestAuthenticator)
    }

    /// One P8 claim+dispatch pass against the in-memory store (the store is
    /// its own admin twin, so both trait views point at one instance).
    async fn p8_dispatch(
        handlers: &WorkerRegistry,
        defs: &JobRegistry,
        stacks: &JobMiddlewareStacks,
        store: &Arc<InMemoryJobStore>,
        batches: &BatchRuntime,
        chains: &ChainRuntime,
    ) -> Result<Option<DurableJob>, AppError> {
        let (trust, broker, runner) = test_trust_and_broker(store);
        DispatchCtx {
            handlers,
            defs,
            trust: Some(&trust),
            broker: Some(&broker),
            runner: Some(&runner),
            stacks,
            store: &**store,
            admin: &**store,
            batches,
            chains,
        }
        .once("p8-test")
        .await
    }

    /// A real signer, verifier and broker for tests that must run handlers.
    ///
    /// The broker is built over the *same* `Arc` allocates the store the
    /// dispatch claims from, so the heartbeat renews the real claim fence (the
    /// blanket `JobClaimStore` impl covers `Arc<T>`). The credential
    /// authenticator is the permissive test double; the context signer is a
    /// genuine Ed25519 key, because that half is what the engine verifies.
    fn test_trust_and_broker(
        store: &Arc<InMemoryJobStore>,
    ) -> (
        crate::trust::WorkerTrust,
        keel_jobs::claim_broker::JobClaimBroker,
        keel_jobs::JobEngineRunner,
    ) {
        use keel_context::{
            ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
            InMemoryContextReplayGuard,
        };
        let der = {
            let mut d = vec![
                0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04,
                0x22, 0x04, 0x20,
            ];
            d.extend_from_slice(&[0x42; 32]);
            d
        };
        let issuer = Arc::new(
            ContextIssuer::from_pkcs8_der(
                "kelson-host",
                "kelson-host-ed25519-v1",
                "kelson-worker",
                60_000,
                &der,
            )
            .expect("static test signing key"),
        );
        let trust_root = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "kelson-host".into(),
                key_id: "kelson-host-ed25519-v1".into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec!["kelson-worker".into()],
                max_ttl_ms: 60_000,
                revoked: false,
            }],
        };
        let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
        let verifier = Arc::new(
            ContextVerifier::new_local_for_development(trust_root, "kelson-worker", 2_500, replay)
                .expect("test verifier"),
        );
        let trust = crate::trust::WorkerTrust {
            authenticator: Arc::new(crate::trust::Ed25519TokenAuthenticator::new(
                keel_integrity::signature::TrustRoot::from_toml(
                    "[[key]]\nid = \"test\"\npublic_key = \"0000000000000000000000000000000000000000000000000000000000000000\"\n",
                )
                .expect("placeholder trust root"),
                2_500,
            )
            .expect("test authenticator")),
            issuer: issuer.clone(),
            verifier,
            token: b"p8-test".to_vec(),
        };
        let broker = keel_jobs::claim_broker::JobClaimBroker::new(
            store.clone(),
            permissive_test_authenticator(),
            issuer,
            None,
        );
        let runner = keel_jobs::JobEngineRunner::default_in_memory_with_verifier(
            trust.verifier.clone(),
            None,
        );
        (trust, broker, runner)
    }

    /// Wave 6 P8: an exhausted rate bucket HOLDS the claim — the job is
    /// requeued without failing (attempt given back, no last_error), the
    /// handler never ran for it, and nothing dead-lettered.
    #[tokio::test]
    async fn dispatch_holds_a_rate_limited_job_without_failing_it() {        let trace = Arc::new(Mutex::new(Vec::new()));
        let mut def = JobDef::new("p8.rate_job");
        def.rate_limit = Some(RateLimit {
            capacity: 1,
            refill_per_sec: 0.001,
        });
        let mut defs = JobRegistry::new();
        defs.register(def.clone()).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(TraceHandler {
                name: "p8.rate_job".into(),
                trace: trace.clone(),
            }))
            .unwrap();
        let stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
        let store = Arc::new(InMemoryJobStore::new());
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());

        store
            .enqueue(build_from_def(
                &def,
                serde_json::Value::Null,
                OffsetDateTime::now_utc(),
            ))
            .unwrap();
        store
            .enqueue(build_from_def(
                &def,
                serde_json::Value::Null,
                OffsetDateTime::now_utc(),
            ))
            .unwrap();

        let first = p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
            .await
            .unwrap();
        assert!(first.is_some(), "the burst claim runs");
        let held = p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
            .await
            .unwrap();
        assert!(held.is_none(), "the exhausted claim reports no work");
        assert_eq!(
            *trace.lock().unwrap(),
            vec!["handler"],
            "the held job never ran"
        );

        let pending = store.list(Some(JobStatus::Pending), 10).unwrap();
        assert_eq!(pending.len(), 1, "the held job returned to pending");
        assert_eq!(pending[0].attempt, 0, "the claim attempt was given back");
        assert!(pending[0].last_error.is_none(), "held is not failed");
        assert!(
            pending[0].available_at > OffsetDateTime::now_utc(),
            "requeued for the refill"
        );
        assert_eq!(
            store.list(Some(JobStatus::Dead), 10).unwrap().len(),
            0,
            "nothing dead-lettered"
        );
    }

    /// Phase 3 §5.1 (the §10 DoD row): a v1 job in flight while v2
    /// deploys — the dispatch migrates the payload BEFORE the handler
    /// runs. Zero deserialization errors; the handler observes the v2
    /// shape and the returned job carries the current stamp.
    #[tokio::test]
    async fn dispatch_migrates_v1_job_to_v2_before_handler_runs() {
        struct SchemaProbeHandler {
            seen: Arc<Mutex<Vec<serde_json::Value>>>,
        }

        impl JobHandler for SchemaProbeHandler {
            fn name(&self) -> &str {
                "p8.schema_job"
            }

            fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
                let seen = self.seen.clone();
                let payload = job.payload.clone();
                Box::pin(async move {
                    seen.lock().unwrap().push(payload);
                    Ok(())
                })
            }
        }

        struct V1ToV2;

        impl JobMigrator for V1ToV2 {
            fn job_name(&self) -> &str {
                "p8.schema_job"
            }

            fn current_version(&self) -> u32 {
                2
            }

            fn migrate(
                &self,
                from: u32,
                mut payload: serde_json::Value,
            ) -> Result<serde_json::Value, AppError> {
                assert_eq!(from, 1, "only v1 rows exist in this probe");
                payload["locale"] = serde_json::json!("en");
                Ok(payload)
            }
        }

        let def = JobDef::new("p8.schema_job");
        // Enqueued by the OLD code: v1 stamp, v1 shape.
        let v1 = build_from_def(
            &def,
            serde_json::json!({"to": "a@test.dev"}),
            OffsetDateTime::now_utc(),
        );
        assert_eq!(v1.schema_version, 1);

        // Claimed after the v2 deploy (migrator registered).
        let mut defs = JobRegistry::new();
        defs.register(def).unwrap();
        defs.register_migrator(Arc::new(V1ToV2)).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(SchemaProbeHandler { seen: seen.clone() }))
            .unwrap();
        let stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
        let store = Arc::new(InMemoryJobStore::new());
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());
        store.enqueue(v1).unwrap();

        let ran = p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
            .await
            .unwrap()
            .expect("the migrated job ran");
        assert_eq!(ran.schema_version, 2, "returned job carries the stamp");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![serde_json::json!({"to": "a@test.dev", "locale": "en"})],
            "the handler observed the v2 shape"
        );
        assert_eq!(
            store.list(Some(JobStatus::Succeeded), 10).unwrap().len(),
            1,
            "migrated job completed"
        );
    }

    /// Wave 6 P8: skip-if-locked — a peer-held unique key defers the claim
    /// (attempt returned, handler never runs); once the key releases a
    /// fresh claim of the same type runs.
    #[tokio::test]
    async fn dispatch_skips_a_locked_unique_job() {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let mut def = JobDef::new("p8.unique_job");
        def.unique_key = Some("row-7".into());
        let mut defs = JobRegistry::new();
        defs.register(def.clone()).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(TraceHandler {
                name: "p8.unique_job".into(),
                trace: trace.clone(),
            }))
            .unwrap();
        let lock = Arc::new(MemoryUniqueLock::new());
        let stacks = JobMiddlewareStacks::new(lock.clone());
        let store = Arc::new(InMemoryJobStore::new());
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());
        let key = unique_lock_key("p8.unique_job", "row-7");

        // A peer worker holds the key.
        let peer_lease = lock
            .try_acquire(&key, time::Duration::seconds(60))
            .unwrap()
            .expect("the peer takes the lock");
        store
            .enqueue(build_from_def(
                &def,
                serde_json::Value::Null,
                OffsetDateTime::now_utc(),
            ))
            .unwrap();
        assert!(
            p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
                .await
                .unwrap()
                .is_none(),
            "a locked claim skips"
        );
        let pending = store.list(Some(JobStatus::Pending), 10).unwrap();
        assert_eq!(pending.len(), 1, "the skipped job stays pending");
        assert_eq!(pending[0].attempt, 0, "the claim attempt was given back");
        assert!(pending[0].last_error.is_none(), "skipped is not failed");
        assert!(
            pending[0].available_at > OffsetDateTime::now_utc(),
            "requeued on the unique-poll cadence"
        );
        assert!(trace.lock().unwrap().is_empty(), "the locked job never ran");

        // Released: a fresh claim of the same type runs.
        assert!(lock.release(&peer_lease).unwrap());
        store
            .enqueue(build_from_def(
                &def,
                serde_json::Value::Null,
                OffsetDateTime::now_utc(),
            ))
            .unwrap();
        assert!(
            p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
                .await
                .unwrap()
                .is_some(),
            "an unlocked claim runs"
        );
        assert_eq!(*trace.lock().unwrap(), vec!["handler"]);
    }

    /// Wave 6 P8: a registered module middleware wraps the execution —
    /// before → handler → after, in stack order around the real handler.
    #[tokio::test]
    async fn dispatch_runs_module_middleware_around_the_handler() {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let def = JobDef::new("p8.mw_job");
        let mut defs = JobRegistry::new();
        defs.register(def.clone()).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(TraceHandler {
                name: "p8.mw_job".into(),
                trace: trace.clone(),
            }))
            .unwrap();
        let mut stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
        stacks
            .register(
                "p8.mw_job",
                Arc::new(TraceMiddleware {
                    trace: trace.clone(),
                }),
            )
            .unwrap();
        let store = Arc::new(InMemoryJobStore::new());
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());
        store
            .enqueue(build_from_def(
                &def,
                serde_json::Value::Null,
                OffsetDateTime::now_utc(),
            ))
            .unwrap();

        assert!(
            p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
                .await
                .unwrap()
                .is_some(),
            "the job ran"
        );
        assert_eq!(
            *trace.lock().unwrap(),
            vec!["before", "handler", "after"],
            "pre-hook, handler, post-hook in order"
        );
    }

    /// Wave 6 P8: an over-budget claim is killed terminal — the handler
    /// never runs, the job lands dead with the retry-limit reason.
    #[tokio::test]
    async fn dispatch_kills_an_over_budget_job() {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let mut def = JobDef::new("p8.retry_job");
        def.retry_limit = Some(1); // two executions allowed
        let mut defs = JobRegistry::new();
        defs.register(def.clone()).unwrap();
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(TraceHandler {
                name: "p8.retry_job".into(),
                trace: trace.clone(),
            }))
            .unwrap();
        let stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
        let store = Arc::new(InMemoryJobStore::new());
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());

        let mut job = build_from_def(&def, serde_json::Value::Null, OffsetDateTime::now_utc());
        job.attempt = 2; // claim() bumps to 3 — over the two-execution cap
        store.enqueue(job).unwrap();

        assert!(
            p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
                .await
                .unwrap()
                .is_none(),
            "a killed claim reports no work"
        );
        assert!(
            trace.lock().unwrap().is_empty(),
            "the over-budget handler never ran"
        );
        let dead = store.list(Some(JobStatus::Dead), 10).unwrap();
        assert_eq!(dead.len(), 1, "kill is terminal");
        assert_eq!(dead[0].last_error.as_deref(), Some(RETRY_LIMIT_ABORT));
        assert!(dead[0].finished_at.is_some(), "kill stamps finished_at");
    }

    /// LF-051 (background-job authorization): a job whose capability has **no
    /// registered handler** is REFUSED at the worker boundary. The attempt
    /// fails — so the retry budget applies and the job can dead-letter — and it
    /// never "succeeds" silently. Authorization is enforced where the work
    /// runs, not only at the route middleware that enqueued it.
    #[tokio::test]
    async fn dispatch_refuses_a_job_with_no_registered_handler() {
        use keel_jobs::{JobStore, JobStoreAdmin};

        let store = Arc::new(InMemoryJobStore::new());
        let mut defs = JobRegistry::new();
        defs.register(JobDef::new("known.job"))
            .expect("def registers");
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(DemoJobHandler))
            .expect("handler registers");

        let memory: Arc<dyn keel_caching::CachePort> = crate::memory_cache::MemoryCache::shared(64);
        let stacks = JobMiddlewareStacks::new(Arc::new(CacheUniqueLock {
            cache: keel_caching::CacheService::new(memory),
        }));
        let batches = Arc::new(BatchRuntime::with_ledger(
            store.clone(),
            Arc::new(keel_jobs::MemoryBatchLedger::new()),
        ));
        let chains = Arc::new(ChainRuntime::new(store.clone()));

        // A job for a capability nobody registered a handler for.
        let now = OffsetDateTime::now_utc();
        let mut job = keel_jobs::build_from_def(
            &JobDef::new("unknown.capability"),
            serde_json::json!({}),
            now,
        );
        job.available_at = now - time::Duration::seconds(60);
        let id = store.enqueue(job).expect("the job enqueues");

        let (trust, broker, runner) = test_trust_and_broker(&store);
        let ctx = DispatchCtx {
            handlers: &handlers,
            defs: &defs,
            trust: Some(&trust),
            broker: Some(&broker),
            runner: Some(&runner),
            stacks: &stacks,
            store: &*store,
            admin: &*store,
            batches: &batches,
            chains: &chains,
        };
        ctx.once("soak-worker")
            .await
            .expect("the dispatch pass runs");

        let row = store.get(id).expect("the store reads").expect("the row");
        assert_ne!(
            row.status,
            JobStatus::Succeeded,
            "an unauthorized job never succeeds silently"
        );
        assert_eq!(
            row.status,
            JobStatus::Pending,
            "the refusal re-queues the attempt (the retry budget governs it now)"
        );
        assert_eq!(
            row.attempt, 1,
            "the attempt was consumed by the refusal — the budget shrinks"
        );
        let error = row.last_error.expect("the failure is recorded");
        assert!(
            error.contains("no handler registered"),
            "the failure names the refusal: {error}"
        );

        // It is visible to the admin as a failed attempt, not as work done.
        let listed = store
            .list(Some(JobStatus::Pending), 10)
            .expect("the admin list runs");
        assert_eq!(listed.len(), 1, "the re-queued job is visible to the admin");
    }

    /// LF-061 (the **timeout** case): the job deadline is enforced. A job that
    /// runs past its deadline is a FAILED attempt (so the retry budget and the
    /// backoff apply ✓) — never a job that hangs the worker ✓.
    #[tokio::test]
    async fn a_job_that_passes_its_deadline_fails_the_attempt() {
        let now = OffsetDateTime::now_utc();
        let mut job =
            keel_jobs::build_from_def(&JobDef::new("deadline.probe"), serde_json::json!({}), now);
        // A deadline already in the past: the guard must refuse the run.
        job.deadline = now - time::Duration::seconds(1);
        let slow: BoxFuture<'static, Result<(), keel_foundation::AppError>> = Box::pin(async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok(())
        });
        let err = deadline_guard(&job, slow)
            .await
            .expect_err("a job past its deadline fails");
        assert_eq!(
            err.public_message, "job exceeded its execution deadline",
            "the failure names the deadline"
        );
    }

    /// **F-25 — a PANICKING job handler does not take the worker down.**
    ///
    /// The HTTP edge has a panic boundary (F-2: a panicking handler answers a
    /// stable 500 envelope), and the job worker now has the same posture: a
    /// panic inside a handler becomes a job FAILURE, so the retry budget and
    /// the backoff apply and the worker keeps claiming.
    #[tokio::test]
    async fn a_panicking_job_handler_does_not_take_the_worker_down() {
        let dispatched = tokio::spawn(async move {
            let def = JobDef::new("p8.panicking");
            let mut defs = JobRegistry::new();
            defs.register(def.clone()).expect("the def registers");
            let mut handlers = WorkerRegistry::new();
            handlers
                .register(Arc::new(PanickingHandler))
                .expect("the handler registers");
            let stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
            let store = Arc::new(InMemoryJobStore::new());
            let batches = BatchRuntime::new(store.clone());
            let chains = ChainRuntime::new(store.clone());
            let now = OffsetDateTime::now_utc();
            let mut job = build_from_def(&def, serde_json::json!({}), now);
            job.available_at = now - time::Duration::seconds(60);
            let id = store.enqueue(job).expect("the job enqueues");
            let outcome = p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains).await;
            (id, store, outcome)
        })
        .await;

        let (id, store, outcome) = match dispatched {
            Ok(out) => out,
            Err(join) => panic!("the worker task died: {join}"),
        };
        assert!(
            outcome.is_ok(),
            "a panicking handler must not unwind the worker's dispatch pass"
        );
        let row = store.get(id).expect("the store reads").expect("the row");
        assert_ne!(
            row.status,
            JobStatus::Running,
            "the panicking job must not stay claimed — it must be a FAILED attempt"
        );
        assert!(
            row.last_error.is_some(),
            "the panic is recorded as the job's failure, not lost"
        );
        assert!(
            !row.last_error
                .as_deref()
                .unwrap_or_default()
                .contains("exploded"),
            "the durable error never carries the panic payload: {:?}",
            row.last_error
        );
    }

    /// **F-25** — a panicking handler fails ITS OWN job and nothing else: the
    /// next job in the queue still runs with its own attempt budget.
    #[tokio::test]
    async fn a_panicking_handler_does_not_consume_the_next_jobs_attempt() {
        let store = Arc::new(InMemoryJobStore::new());
        let mut defs = JobRegistry::new();
        defs.register(JobDef::new("p8.panicking"))
            .expect("the def registers");
        defs.register(JobDef::new("p8.after"))
            .expect("the def registers");
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(PanickingHandler))
            .expect("the handler registers");
        handlers
            .register(Arc::new(TraceHandler {
                name: "p8.after".into(),
                trace: Arc::new(Mutex::new(Vec::new())),
            }))
            .expect("the handler registers");
        let stacks = JobMiddlewareStacks::new(Arc::new(MemoryUniqueLock::new()));
        let batches = BatchRuntime::new(store.clone());
        let chains = ChainRuntime::new(store.clone());

        let now = OffsetDateTime::now_utc();
        for name in ["p8.panicking", "p8.after"] {
            let mut job = build_from_def(&JobDef::new(name), serde_json::json!({}), now);
            job.available_at = now - time::Duration::seconds(60);
            store.enqueue(job).expect("the job enqueues");
        }

        // The panicking job is claimed first (equal priority, FIFO).
        let first = p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
            .await
            .expect("the dispatch pass runs")
            .expect("a job was claimed");
        assert_eq!(first.name, "p8.panicking");
        let panicking = store
            .get(first.id)
            .expect("the store reads")
            .expect("the row");
        assert!(
            panicking.last_error.is_some(),
            "the panicking job is a failed attempt"
        );

        // The next job still runs, with its own attempt.
        let second = p8_dispatch(&handlers, &defs, &stacks, &store, &batches, &chains)
            .await
            .expect("the dispatch pass runs")
            .expect("a job was claimed");
        assert_eq!(second.name, "p8.after", "the next job is not blocked");
        assert_eq!(
            second.attempt, 1,
            "the panicking job consumed only its OWN attempt"
        );
    }

    // ------------------------------------------- long-lived worker: no leak

    /// The handler records what it was given, so the soak can prove that each
    /// dispatch saw ONLY its own job.
    struct RecordingHandler {
        seen: Arc<std::sync::Mutex<Vec<(String, String)>>>,
    }

    impl JobHandler for RecordingHandler {
        fn name(&self) -> &str {
            "soak.job"
        }
        fn handle<'a>(&'a self, job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
            let seen = self.seen.clone();
            Box::pin(async move {
                let marker = job
                    .payload
                    .get("marker")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                seen.lock().unwrap().push((job.id.to_string(), marker));
                Ok(())
            })
        }
    }

    /// Row 6: a **long-lived worker** that processes many jobs must not leak
    /// state from one job into the next.
    ///
    /// The soak enqueues many jobs, each in its OWN tenant with its OWN
    /// payload marker and its OWN correlation, and drains them through the
    /// worker's real claim+dispatch pass (`DispatchCtx::once`). It then
    /// asserts:
    ///
    /// 1. every dispatch saw its OWN job (the payload marker matches the job
    ///    id) — a cross-job leak would show a marker from another job;
    /// 2. every job ended **Succeeded** — the fencing is per claim, so a
    ///    leaked claim token from the previous job would make the completion
    ///    a CONFLICT and the job would not be Succeeded;
    /// 3. the queue is empty afterwards (nothing was double-dispatched);
    /// 4. every row kept its own correlation (the origin does not bleed).
    #[tokio::test]
    async fn a_long_lived_worker_leaks_nothing_between_jobs() {
        use keel_jobs::{JobStore, JobStoreAdmin, TenantJobStore};

        const JOBS: usize = 40;

        let store = Arc::new(InMemoryJobStore::new());
        let mut defs = JobRegistry::new();
        defs.register(JobDef::new("soak.job"))
            .expect("def registers");

        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut handlers = WorkerRegistry::new();
        handlers
            .register(Arc::new(RecordingHandler { seen: seen.clone() }))
            .expect("handler registers");

        let memory: Arc<dyn keel_caching::CachePort> = crate::memory_cache::MemoryCache::shared(64);
        let stacks = JobMiddlewareStacks::new(Arc::new(CacheUniqueLock {
            cache: keel_caching::CacheService::new(memory),
        }));

        let batches = Arc::new(BatchRuntime::with_ledger(
            store.clone(),
            Arc::new(keel_jobs::MemoryBatchLedger::new()),
        ));
        let chains = Arc::new(ChainRuntime::new(store.clone()));

        // Each job: its own tenant, its own payload marker, its own
        // correlation.
        let now = OffsetDateTime::now_utc();
        let mut expected = std::collections::HashMap::new();
        for i in 0..JOBS {
            let tenant = keel_foundation::TenantId::new();
            let correlation = keel_foundation::CorrelationId::new();
            let mut job = keel_jobs::build_from_def(
                &JobDef::new("soak.job"),
                serde_json::json!({ "marker": format!("job-{i}") }),
                now,
            );
            job.available_at = now - time::Duration::seconds(60);
            let job = job.with_origin(Some(correlation), Some(correlation));
            let id = store.enqueue_for(tenant, job).expect("the job enqueues");
            expected.insert(id.to_string(), (format!("job-{i}"), correlation, tenant));
        }

        let (trust, broker, runner) = test_trust_and_broker(&store);
        let ctx = DispatchCtx {
            handlers: &handlers,
            defs: &defs,
            trust: Some(&trust),
            broker: Some(&broker),
            runner: Some(&runner),
            stacks: &stacks,
            store: &*store,
            admin: &*store,
            batches: &batches,
            chains: &chains,
        };

        for _ in 0..JOBS {
            let claimed = ctx
                .once("soak-worker")
                .await
                .expect("the dispatch pass runs")
                .expect("a job was claimable");
            assert!(
                expected.contains_key(&claimed.id.to_string()),
                "the worker claimed a job it never enqueued"
            );
        }

        // 1. Every dispatch saw its OWN job.
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), JOBS, "every job was dispatched exactly once");
        for (id, marker) in seen.iter() {
            let (want_marker, _, _) = expected.get(id).expect("the dispatched job is one of ours");
            assert_eq!(
                marker, want_marker,
                "job {id} saw another job's payload — state leaked between jobs"
            );
        }
        drop(seen);

        // 2. Every job ended Succeeded — the per-claim fencing held (a leaked
        // token would have made the completion a CONFLICT).
        let rows = store.list(None, JOBS * 2).expect("the admin list runs");
        assert_eq!(rows.len(), JOBS, "no job was dispatched twice");
        for row in &rows {
            assert_eq!(
                row.status,
                JobStatus::Succeeded,
                "job {} did not succeed (a leaked claim token would show here)",
                row.id
            );
        }

        // 3. The queue is empty afterwards.
        assert!(
            store
                .claim("soak-worker")
                .expect("the claim runs")
                .is_none(),
            "the queue is drained — nothing was left behind"
        );

        // 4. Every row kept its OWN correlation.
        for row in &rows {
            let (_, correlation, _) = expected
                .get(&row.id.to_string())
                .expect("the row is one of ours");
            assert_eq!(
                row.correlation_id,
                Some(*correlation),
                "job {} carries another job's correlation",
                row.id
            );
        }
    }

    /// The same soak, tenant-scoped: a worker that claims for tenant A must
    /// never see tenant B's job, no matter how many jobs it has already run.
    #[tokio::test]
    async fn a_long_lived_worker_never_crosses_tenants() {
        use keel_jobs::TenantJobStore;

        const JOBS: usize = 20;

        let store = Arc::new(InMemoryJobStore::new());
        let tenant = keel_foundation::TenantId::new();
        let other = keel_foundation::TenantId::new();
        let now = OffsetDateTime::now_utc();

        // The other tenant's job is enqueued FIRST, so a worker that ignored
        // the tenant scope would take it before the tenant's own.
        let mut foreign = keel_jobs::build_from_def(
            &JobDef::new("soak.job"),
            serde_json::json!({ "marker": "foreign" }),
            now,
        );
        foreign.available_at = now - time::Duration::seconds(60);
        store
            .enqueue_for(other, foreign)
            .expect("the foreign job enqueues");

        for i in 0..JOBS {
            let mut job = keel_jobs::build_from_def(
                &JobDef::new("soak.job"),
                serde_json::json!({ "marker": format!("job-{i}") }),
                now,
            );
            job.available_at = now - time::Duration::seconds(60);
            store.enqueue_for(tenant, job).expect("the job enqueues");
        }

        for i in 0..JOBS {
            let claimed = store
                .claim_for(tenant, "soak-worker")
                .expect("the claim runs")
                .expect("the tenant's job is claimable");
            assert_eq!(
                claimed.tenant_id,
                Some(tenant),
                "the worker claimed another tenant's job"
            );
            let marker = claimed
                .payload
                .get("marker")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                marker,
                format!("job-{i}"),
                "the tenant's job came back with another job's payload"
            );
        }

        // The foreign job is untouched: the tenant-scoped claim never saw it.
        assert!(
            store
                .claim_for(other, "other-worker")
                .expect("the foreign claim runs")
                .is_some(),
            "the other tenant's job is still there, unclaimed"
        );
    }

    /// A tracing subscriber that keeps what the line said, so a test can read
    /// the log instead of trusting the code that wrote it.
    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<String>>>);

    impl Capture {
        fn lines(&self) -> Vec<String> {
            self.0.lock().expect("capture lock").clone()
        }
    }

    /// Records every field of an event as `name=value`.
    struct FieldVisitor<'a>(&'a mut String);

    impl tracing::field::Visit for FieldVisitor<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            use std::fmt::Write;
            let _ = write!(self.0, " {}={:?}", field.name(), value);
        }
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            use std::fmt::Write;
            let _ = write!(self.0, " {}={}", field.name(), value);
        }
    }

    impl tracing::Subscriber for Capture {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut line = String::new();
            event.record(&mut FieldVisitor(&mut line));
            self.0.lock().expect("capture lock").push(line);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    /// MNC-042: the worker's job log prints the payload's SHAPE, never the
    /// payload. A job payload is an envelope, and the notification envelope's
    /// rendered body carries the patient's name — the line used to print the
    /// payload verbatim, so the name reached the log.
    #[test]
    fn mnc_042_the_job_log_prints_the_shape_and_not_the_patient_name() {
        let capture = Capture::default();
        let def = JobDef::new("demo.job");
        let job = keel_jobs::build_from_def(
            &def,
            serde_json::json!({
                "patient": "Jane Doe",
                "slot": "09:00",
                "text": "your visit with Jane Doe is booked",
            }),
            OffsetDateTime::now_utc(),
        );
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        tracing::subscriber::with_default(capture.clone(), || {
            runtime.block_on(async {
                DemoJobHandler.handle(&job).await.expect("the handler runs");
            });
        });
        let lines = capture.lines();
        assert!(!lines.is_empty(), "the handler logged nothing");
        for line in &lines {
            assert!(
                !line.contains("Jane Doe"),
                "the patient's name reached the log: {line}"
            );
            assert!(
                !line.contains("your visit with"),
                "the rendered body reached the log: {line}"
            );
            assert!(line.contains("object{"), "the shape is missing: {line}");
            assert!(
                line.contains("patient"),
                "the field names are missing: {line}"
            );
        }
    }

    /// MNC-042: a payload keyed by a person's name prints its count and not
    /// its key — the shape only shows names that are schema.
    #[test]
    fn mnc_042_a_payload_keyed_by_a_name_does_not_print_the_key() {
        let shape = keel_jobs::payload_shape(&serde_json::json!({
            "Jane Doe": {"slot": "09:00"},
            "slot": "09:00",
        }));
        assert!(
            !shape.contains("Jane"),
            "the name reached the shape: {shape}"
        );
        assert!(
            shape.contains("slot"),
            "the schema name is missing: {shape}"
        );
    }

    #[tokio::test]
    async fn p4_3_4_erasure_sweep_is_idempotent_tenant_scoped_and_audited() {
        use std::collections::BTreeMap;
        use std::sync::Mutex;

        struct InMemoryErasurePort {
            rows: Mutex<BTreeMap<(keel_foundation::TenantId, keel_foundation::PrincipalId), u64>>,
            audits: Mutex<Vec<(keel_foundation::TenantId, keel_foundation::PrincipalId)>>,
        }

        impl keel_contracts::ErasurePort for InMemoryErasurePort {
            fn erase(
                &self,
                tenant: keel_foundation::TenantId,
                subject: keel_foundation::PrincipalId,
            ) -> BoxFuture<'_, Result<keel_contracts::ErasureReport, AppError>> {
                let removed = self
                    .rows
                    .lock()
                    .unwrap()
                    .remove(&(tenant, subject))
                    .unwrap_or(0);
                self.audits.lock().unwrap().push((tenant, subject));
                Box::pin(async move {
                    Ok(keel_contracts::ErasureReport {
                        appointments: removed,
                        ..Default::default()
                    })
                })
            }
        }

        let t1 = keel_foundation::TenantId::new();
        let t2 = keel_foundation::TenantId::new();
        let subj = keel_foundation::PrincipalId::new();
        let port = Arc::new(InMemoryErasurePort {
            rows: Mutex::new(BTreeMap::from([((t1, subj), 2), ((t2, subj), 3)])),
            audits: Mutex::new(Vec::new()),
        });
        let handler = ErasureSweepHandler { port: port.clone() };
        let defs = {
            let mut r = JobRegistry::new();
            r.register(JobDef::new(ERASURE_SWEEP_JOB)).unwrap();
            r
        };
        let mut job = defs
            .build(
                ERASURE_SWEEP_JOB,
                serde_json::json!({ "tenant_id": t1, "subject_id": subj }),
                OffsetDateTime::now_utc(),
            )
            .unwrap();
        job.tenant_id = Some(t1);

        // First run erases only t1's rows and records an audit entry.
        handler.handle(&job).await.unwrap();
        assert_eq!(port.rows.lock().unwrap().get(&(t1, subj)), None);
        assert_eq!(port.rows.lock().unwrap().get(&(t2, subj)), Some(&3));
        assert_eq!(port.audits.lock().unwrap().len(), 1);

        // Second run is idempotent and leaves t2 untouched.
        handler.handle(&job).await.unwrap();
        assert_eq!(port.rows.lock().unwrap().get(&(t2, subj)), Some(&3));
        assert_eq!(port.audits.lock().unwrap().len(), 2);

        // Cross-tenant payload mismatch is refused.
        job.payload = serde_json::json!({ "tenant_id": t2, "subject_id": subj });
        assert!(handler.handle(&job).await.is_err());
    }
}

#[cfg(test)]
mod kf05_worker_mode_tests {
    use super::{cache_lock_ttl_ceil_seconds, cluster_mode_enabled};

    #[test]
    fn cache_unique_ttl_rounds_up_without_shortening_the_lease() {
        assert_eq!(
            cache_lock_ttl_ceil_seconds(time::Duration::milliseconds(1_500)).unwrap(),
            2
        );
        assert_eq!(
            cache_lock_ttl_ceil_seconds(time::Duration::seconds(2)).unwrap(),
            2
        );
        assert!(cache_lock_ttl_ceil_seconds(time::Duration::ZERO).is_err());
        assert!(cache_lock_ttl_ceil_seconds(time::Duration::milliseconds(-1)).is_err());
    }

    #[test]
    fn cluster_mode_parser_is_explicit_and_case_insensitive() {
        assert!(cluster_mode_enabled(Some("true")));
        assert!(cluster_mode_enabled(Some(" YES ")));
        assert!(cluster_mode_enabled(Some("1")));
        assert!(!cluster_mode_enabled(Some("false")));
        assert!(!cluster_mode_enabled(Some("no")));
        assert!(!cluster_mode_enabled(None));
    }
}
