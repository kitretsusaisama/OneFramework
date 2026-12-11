//! # kelson-postgres
//! The resource fabric for PostgreSQL (11-SPEC §5): pool + migrations + the
//! transaction engine + delta/audit/outbox writers + execution-level idempotency.
//!
//! Invariants implemented here:
//! - tenant anchor via `SET LOCAL kelson.tenant_id` + RLS (final containment barrier)
//! - single transaction: business state → DeltaStone → Audit → Outbox → COMMIT
//! - events dispatch only after commit (D-53)
//! - per-stream monotonic delta sequences
//! - runtime role never owns tables (see ../../database/roles.sql)

#[cfg(feature = "kf23-key-agent-postgres")]
pub mod hpke_key_agent;

pub mod authorizationstore;
pub mod batchledger;
pub mod bind;
pub mod bridge;
pub mod context_replay;
pub mod delegationstore;
pub mod elevationstore;
pub mod erasure;
pub mod fencing;
pub mod inbox_storage;
pub mod jobstore;
pub mod jwt_revocation_store;
pub mod membershipstore;
pub mod modelstore;
pub mod notificationstore;
pub mod outbox_storage;
pub mod outboxstore;
pub mod pairs;
pub mod principalstore;
pub mod readmodel;
pub mod runtime_activation;
pub mod runtime_fleet_trust;
pub mod runtime_serving_admission;
pub mod runtime_serving_fleet;
pub mod runtime_serving_node;
pub mod scheduler_store;
pub mod seeders;
pub mod sessionstore;
pub mod store;
pub mod tenant_lifecycle;
pub mod test_support;
pub mod tokenstore;
pub mod tx;
pub mod txport;
pub mod upgrade;
pub mod workflow_storage;

pub use authorizationstore::PgAuthorizationGrantStore;
pub use batchledger::PgBatchLedger;
pub use context_replay::PgContextReplayGuard;
pub use delegationstore::PgDelegationGrantStore;
pub use erasure::{
    ErasureReport, PgErasureJob, RetentionReport, RetentionSchedule, RetentionTable,
    ERASURE_ACTION, ERASURE_AUTHORITY,
};
pub use fencing::PgFencingAuthority;
#[cfg(feature = "kf23-key-agent-postgres")]
pub use hpke_key_agent::PgHpkeKeyAgentStore;
pub use inbox_storage::PgInboxStorage;
pub use jobstore::PgJobStore;
pub use jwt_revocation_store::PgJwtRevocationStore;
pub use membershipstore::PgMembershipStore;
pub use modelstore::{PgModelStore, PgModelTransaction};
pub use notificationstore::PgNotificationStore;
pub use outbox_storage::PgOutboxStorage;
pub use outboxstore::PgOutboxStore;
pub use principalstore::{PgCredentialStore, PgPrincipalStore};
pub use readmodel::PostgresReadModelStore;
pub use runtime_activation::PgRuntimeActivationAuthority;
pub use runtime_fleet_trust::PgRuntimeFleetTrustLedger;
pub use runtime_serving_admission::PgRuntimeServingAdmissionAuthority;
pub use runtime_serving_fleet::PgRuntimeServingFleetAuthority;
pub use runtime_serving_node::PgRuntimeServingNodeLedger;
pub use seeders::{DevTenantSeeder, SeedReport, Seeder, SeederRegistry};
pub use sessionstore::PgSessionStore;
pub use sqlx::postgres::{PgPool, PgPoolOptions};
pub use store::PgIdempotency;
pub use tokenstore::PgTokenStore;
pub use tx::PostgresBackend;
pub use txport::{PgTxHandle, PostgresTransactions};
// MNC-031: the schema-version contract, the Postgres twin of the MySQL one.
pub use scheduler_store::PgScheduleStore;
pub use upgrade::{assert_current, schema_state, SchemaState};
pub use workflow_storage::PgWorkflowStorage;

use keel_context::ExecutionContext;
use keel_foundation::AppError;
use sqlx::Acquire;
use std::collections::BTreeSet;
use uuid::Uuid;

/// MNC-016: the pool posture every deployment inherits.
///
/// * `max_lifetime` — a connection behind a load balancer dies when the
///   balancer's idle timeout fires; the pool retires its own connections on
///   a schedule instead of handing a caller a socket that is already gone.
/// * `idle_timeout` — an idle connection is closed rather than pinned for the
///   life of the process.
/// * `min_connections` — a floor of ready connections, so a burst does not
///   pay the connect handshake while the request waits.
/// * `test_before_acquire` — a connection that died while idle is detected
///   before a query rides it.
///
/// The values are the platform's defaults, not tuning knobs: a deployment
/// that needs different numbers changes them at its own pool site, and the
/// constants stay the one place the posture is written down.
pub const POOL_MAX_LIFETIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);
pub const POOL_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const POOL_MIN_CONNECTIONS: u32 = 2;

pub async fn create_pool(url: &str, max_connections: u32) -> Result<PgPool, AppError> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(POOL_MIN_CONNECTIONS.min(max_connections))
        .max_lifetime(POOL_MAX_LIFETIME)
        .idle_timeout(POOL_IDLE_TIMEOUT)
        .test_before_acquire(true)
        .acquire_timeout(std::time::Duration::from_secs(10))
        // MNC-030: bound every statement so a hung query cannot block a
        // bridge `recv` forever. A query that runs past the ceiling errors
        // out instead of pinning a connection and a caller indefinitely.
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET statement_timeout = '30s'")
                    .execute(&mut *conn)
                    .await?;
                // Pin EVERY connection to UTC, mirroring the MySQL pool's
                // `SET time_zone = '+00:00'` and for the same reason: the
                // framework's timestamp contract is "store instants, render
                // them UTC", and a session whose TimeZone is the server's
                // local zone makes `now()` and `timestamptz` displays depend
                // on deployment config. Postgres stores `timestamptz` as a
                // true instant either way, so this fixes the RENDERED value
                // and any `now()`-derived local arithmetic — which is exactly
                // where two engines otherwise diverge silently.
                sqlx::query("SET TIME ZONE 'UTC'")
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .map_err(|e| AppError::persistence(format!("pool connect: {e}")))
}

/// Probe the connected server and answer what it can actually do.
///
/// The twin of [`crate::database::mysql::probe_capabilities`]. Postgres
/// answers `version()` with its build suffix (`16.2 (Ubuntu ...)`), which
/// [`crate::database::ServerVersion::parse`] strips.
///
/// An unparseable or unreachable server falls back to the conservative set
/// with `server_version: None` rather than a guess.
pub async fn probe_capabilities(pool: &PgPool) -> crate::database::DriverCapabilities {
    match sqlx::query_scalar::<_, String>("SELECT version()")
        .fetch_one(pool)
        .await
    {
        Ok(raw) => {
            let parsed = crate::database::ServerVersion::parse(&raw).ok();
            crate::database::DriverCapabilities::postgres(parsed)
        }
        Err(_) => crate::database::DriverCapabilities::postgres(None),
    }
}

/// Advisory-lock key guarding every migration run (docs/19 Wave 5): two
/// concurrent runs serialize instead of corrupting the bookkeeping.
pub const MIGRATION_LOCK_KEY: i64 = 7259;
/// Fail-closed acquisition deadline: a lock holder wedged this long refuses
/// the run with an error instead of hanging it.
pub const MIGRATION_LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Poll interval while waiting for the migration lock.
pub const MIGRATION_LOCK_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// Take the session-scoped migration advisory lock ([`MIGRATION_LOCK_KEY`])
/// on `conn`, polling until [`MIGRATION_LOCK_TIMEOUT`] — fail-closed: a
/// wedged holder errors out instead of hanging the run. Session-scoped (not
/// xact), so the unlock must run on this same connection — callers pair
/// this with [`release_migration_lock`] on the connection they passed here.
pub async fn acquire_migration_lock(conn: &mut sqlx::PgConnection) -> Result<(), AppError> {
    acquire_migration_lock_within(conn, MIGRATION_LOCK_TIMEOUT, MIGRATION_LOCK_POLL).await
}

/// Testable core of the lock acquisition with an explicit deadline and poll
/// interval (the contention test uses a short deadline so the fail-closed
/// path runs fast).
pub async fn acquire_migration_lock_within(
    conn: &mut sqlx::PgConnection,
    timeout: std::time::Duration,
    poll: std::time::Duration,
) -> Result<(), AppError> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(MIGRATION_LOCK_KEY)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| AppError::persistence(format!("migrate: advisory lock: {e}")))?;
        if acquired {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(AppError::persistence(format!(
                "migrate: timed out after {}ms waiting for advisory lock {} (another migration run holds it; fail-closed)",
                timeout.as_millis(),
                MIGRATION_LOCK_KEY
            )));
        }
        tokio::time::sleep(poll).await;
    }
}

/// Release the migration advisory lock on `conn` (the same connection it
/// was taken on). A false unlock means the session did not hold the lock —
/// surfaced as an error rather than swallowed (the invariant is lock/run
/// pairing).
pub async fn release_migration_lock(conn: &mut sqlx::PgConnection) -> Result<(), AppError> {
    let released: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
        .bind(MIGRATION_LOCK_KEY)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| AppError::persistence(format!("migrate: advisory unlock: {e}")))?;
    if released {
        Ok(())
    } else {
        Err(AppError::persistence(format!(
            "migrate: advisory lock {} was not held by this connection",
            MIGRATION_LOCK_KEY
        )))
    }
}

/// MNC-017: the migration set this deployment boots with.
///
/// Order, first set-that-exists wins:
///
///   1. `<root>/assets/database/migrations` -- the fused D17 layout
///      (a shipped bundle and the console's `workspace_root()` agree on root),
///   2. `<root>/database/migrations` -- the workspace layout,
///   3. the embedded `sqlx::migrate!` literal -- no runtime directory at all
///      (unit tests that pass `CARGO_MANIFEST_DIR` or `.` stay pinned to the
///      compile-time set).
///
/// A directory that exists but holds no `.sql` files is NOT a set: the probe
/// falls through to the next candidate instead of silently migrating zero
/// files. An existing-but-unreadable directory fails closed -- the run must
/// never fall back to a set that differs from what sits on disk.
fn active_pair_versions(root: &std::path::Path) -> Result<BTreeSet<i64>, AppError> {
    pairs::scan_pairs(root)?
        .into_iter()
        .map(|pair| {
            let version = pair
                .migration
                .split_once('_')
                .and_then(|(timestamp, _)| timestamp.parse::<i64>().ok())
                .ok_or_else(|| {
                    AppError::persistence(format!(
                        "migrate: invalid pair migration version {}",
                        pair.migration
                    ))
                })?;
            Ok(version)
        })
        .collect()
}

fn filter_pair_owned_migrations(
    migrations: Vec<sqlx::migrate::Migration>,
    pair_versions: &BTreeSet<i64>,
) -> Vec<sqlx::migrate::Migration> {
    migrations
        .into_iter()
        .filter(|migration| !pair_versions.contains(&migration.version))
        .collect()
}

pub(crate) fn singles_migrator(
    root: &std::path::Path,
) -> Result<sqlx::migrate::Migrator, AppError> {
    // Reversible migrations are pair-runner-owned. Legacy irreversible
    // migrations remain SQLx-owned. Filtering by numeric version avoids
    // executing a reversible migration twice during fresh installation.
    let pair_versions = active_pair_versions(root)?;
    let candidates = [
        root.join("assets").join("database").join("migrations"),
        root.join("database").join("migrations"),
    ];
    for dir in candidates {
        let resolved = match sqlx::migrate::resolve_blocking(&dir) {
            Ok(resolved) => resolved,
            // Missing directory (sqlx resolves it as empty or an error
            // depending on version -- existence is the discriminator, not
            // the error text): not a candidate.
            Err(_) if !dir.exists() => continue,
            Err(e) => {
                return Err(AppError::persistence(format!(
                    "migrate: mnc_017: unreadable migration directory {}: {e}",
                    dir.display()
                )));
            }
        };
        if resolved.is_empty() {
            continue; // an empty directory is not a migration set.
        }
        let migrations = filter_pair_owned_migrations(
            resolved
                .into_iter()
                .map(|(migration, _)| migration)
                .collect(),
            &pair_versions,
        );
        return Ok(sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(migrations),
            ..sqlx::migrate::Migrator::DEFAULT
        });
    }
    let embedded = sqlx::migrate!("../../database/migrations");
    let migrations = filter_pair_owned_migrations(
        embedded.migrations.iter().cloned().collect(),
        &pair_versions,
    );
    Ok(sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(migrations),
        ..sqlx::migrate::Migrator::DEFAULT
    })
}

/// Migrations from ../../database/migrations (boot-time, idempotent),
/// and reversible pairs under `database/migrations-pairs`, merged into one
/// numeric-version stream (validated fail-closed before any DDL; pairs carry
/// the batch bookkeeping and return their applied names). The whole run holds
/// [`MIGRATION_LOCK_KEY`] on a single pooled connection, so concurrent runs
/// serialize (fail-closed on timeout).
pub async fn run_migrations(
    pool: &PgPool,
    root: &std::path::Path,
) -> Result<Vec<String>, AppError> {
    // Validate the pairs directory first: a broken pair shipment refuses
    // the run before the first statement (sqlx singles included).
    let _validated = pairs::scan_pairs(root)?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("migrate: connect: {e}")))?;
    acquire_migration_lock(&mut conn).await?;
    // The run's outcome wins over a release failure, but the release is
    // always attempted first — a held lock would wedge every later run.
    let outcome = run_migrations_held(&mut conn, root).await;
    let released = release_migration_lock(&mut conn).await;
    let names = outcome?;
    released?;
    Ok(names)
}

/// The migration run proper — sqlx singles, then pairs — on a connection
/// the caller already holds [`MIGRATION_LOCK_KEY`] on. External callers
/// (the console's `migrate:refresh`, which locks across rollback + apply)
/// must take the lock first via [`acquire_migration_lock`]; prefer
/// [`run_migrations`] otherwise.
pub async fn run_migrations_held(
    conn: &mut sqlx::PgConnection,
    root: &std::path::Path,
) -> Result<Vec<String>, AppError> {
    // Build one ordered stream across SQLx-owned forward-only migrations and
    // rollback-capable pair migrations. Running all singles and then all
    // pairs would invert chronology where an older pair predates a newer
    // SQLx single (for example 20261112 vs 20261119).
    let migrator = singles_migrator(root)?;
    let pair_migrations = pairs::scan_pairs(root)?;
    let all_pair_migrations = pair_migrations.clone();
    let pair_batch = pairs::prepare_ordered_run(conn, &all_pair_migrations).await?;
    enum Event {
        Single(sqlx::migrate::Migration),
        Pair(pairs::PairMigration),
    }
    let mut events: Vec<(i64, Event)> = Vec::new();
    for migration in migrator.migrations.iter().cloned() {
        events.push((migration.version, Event::Single(migration)));
    }
    for pair in pair_migrations {
        let version = pair
            .migration
            .split_once('_')
            .and_then(|(timestamp, _)| timestamp.parse::<i64>().ok())
            .ok_or_else(|| {
                AppError::persistence(format!(
                    "migrate: invalid pair migration version {}",
                    pair.migration
                ))
            })?;
        events.push((version, Event::Pair(pair)));
    }
    events.sort_by_key(|(version, _)| *version);
    let mut seen_versions = BTreeSet::new();
    let mut applied_pairs = Vec::new();
    for (version, event) in events {
        if !seen_versions.insert(version) {
            return Err(AppError::persistence(format!(
                "migrate: duplicate migration version {version} across SQLx and pair inventories"
            )));
        }
        match event {
            Event::Single(migration) => {
                let one = sqlx::migrate::Migrator {
                    migrations: std::borrow::Cow::Owned(vec![migration]),
                    ..sqlx::migrate::Migrator::DEFAULT
                };
                one.run(&mut *conn).await.map_err(|error| {
                    AppError::persistence(format!("migrate: SQLx migration {version}: {error}"))
                })?;
            }
            Event::Pair(pair) => {
                let mut done = pairs::apply_selected(
                    &mut *conn,
                    std::slice::from_ref(&pair),
                    &all_pair_migrations,
                    Some(pair_batch),
                )
                .await?;
                applied_pairs.append(&mut done);
            }
        }
    }
    Ok(applied_pairs)
}

/// Dev seeder: tenant row (platform plane writes — run with a platform context).
pub async fn seed_tenant(pool: &PgPool, id: Uuid, slug: &str, name: &str) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO tenants (id, slug, name, status, plan, created_at)
         VALUES ($1,$2,$3,'active','standard', now())
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(slug)
    .bind(name)
    .execute(pool)
    .await
    .map_err(|e| AppError::persistence(format!("seed tenant: {e}")))?;
    Ok(())
}

/// Tenant-guarded pool: wraps both pools and ensures session state is reset
/// on connection release (MNC-010, no GUC leakage). Pooled connections
/// guarded by tenant context (RLS enforcement).
///
/// Two pools: tenant (a distinct `kelson_t_<tenant-uuid>` LOGIN role mapped
/// to exactly one tenant and inheriting the NOLOGIN `kelson_tenant` group) and
/// platform (`kelson_platform`). The former shared tenant LOGIN is disabled.
pub struct TenantGuardedPool {
    tenant_pool: PgPool,
    platform_pool: PgPool,
}

/// Boxed async task bound to a borrowed transaction: the callback passed to
/// [`TenantGuardedPool::with_tenant`] / [`TenantGuardedPool::platform`] returns
/// this so queries can `.await` inside while the transaction is alive.
pub type TxnTask<'a, T> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<T, kernel::error::AppError>> + Send + 'a>,
>;

impl TenantGuardedPool {
    /// Create the pools from separate connection strings. `tenant_url` MUST
    /// authenticate as the unique tenant principal provisioned for the tenant
    /// passed to `with_tenant`; the runtime verifies the database-side mapping
    /// on each acquired connection. `platform_url` uses `kelson_platform`.
    pub async fn new(
        tenant_url: &str,
        platform_url: &str,
        max_connections: u32,
    ) -> Result<Self, kernel::error::AppError> {
        let tenant_pool = create_pool(tenant_url, max_connections)
            .await
            .map_err(|e| kernel::error::AppError::persistence(e.to_string()))?;
        let platform_pool = create_pool(platform_url, max_connections)
            .await
            .map_err(|e| kernel::error::AppError::persistence(e.to_string()))?;
        Ok(Self {
            tenant_pool,
            platform_pool,
        })
    }

    /// Context-bound tenant transaction. The tenant id is taken only from a
    /// host-attested execution context; caller-supplied header/body/queue ids
    /// cannot select another tenant pool.
    pub async fn with_verified_tenant<T, F>(
        &self,
        execution: &ExecutionContext,
        f: F,
    ) -> Result<T, kernel::error::AppError>
    where
        T: Send,
        F: for<'a, 'b> FnOnce(&'a mut sqlx::Transaction<'b, sqlx::Postgres>) -> TxnTask<'a, T>
            + Send,
    {
        let tenant_id = execution.ensure_verified_tenant()?;
        self.with_tenant(tenant_id, f).await
    }

    /// Execute an async closure within a tenant transaction. The GUC is set
    /// transaction-locally, verified before commit, and therefore rolls back
    /// automatically if the handler fails or is cancelled. Session hygiene on
    /// successful release is additionally enforced with `DISCARD ALL`.
    ///
    /// Callers write `|tx| Box::pin(async move { ... })` — the future
    /// borrows the transaction for its whole execution:
    ///
    /// ```ignore
    /// pool.with_tenant(tenant, |tx| Box::pin(async move {
    ///     sqlx::query("SELECT 1").fetch_all(&mut *tx).await.map_err(...)
    /// })).await?
    /// ```
    pub async fn with_tenant<T, F>(
        &self,
        tenant_id: kernel::identity::TenantId,
        f: F,
    ) -> Result<T, kernel::error::AppError>
    where
        T: Send,
        F: for<'a, 'b> FnOnce(&'a mut sqlx::Transaction<'b, sqlx::Postgres>) -> TxnTask<'a, T>
            + Send,
    {
        let mut conn = self
            .tenant_pool
            .acquire()
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("acquire: {e}")))?;

        // The tenant identity comes from the authenticated PostgreSQL login,
        // not from this caller-controlled function argument or a mutable GUC.
        // A shared tenant login has no mapping and fails closed here.
        let bound_tenant: Option<String> =
            sqlx::query_scalar("SELECT public.kelson_session_tenant()::text")
                .fetch_one(&mut *conn)
                .await
                .map_err(|e| {
                    kernel::error::AppError::persistence(format!(
                        "tenant principal binding lookup: {e}"
                    ))
                })?;
        if bound_tenant.as_deref() != Some(tenant_id.to_string().as_str()) {
            return Err(kernel::error::AppError::denied(
                "database login is not bound to the requested tenant",
            ));
        }

        let mut tx = conn
            .begin()
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("begin: {e}")))?;

        // The GUC is consistency metadata only; identity comes from session_user.
        // `true` makes the value transaction-local so rollback/cancellation cannot
        // leave another tenant's state on a pooled connection.
        sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("set tenant guc: {e}")))?;

        let result = f(&mut tx).await?;

        // Verify GUC still set before commit (catches handler bugs that RESET it)
        let guc: Option<String> = sqlx::query_scalar("SHOW kelson.tenant_id")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("verify guc: {e}")))?;
        if guc != Some(tenant_id.to_string()) {
            return Err(kernel::error::AppError::persistence(
                "tenant GUC mismatch: handler must not RESET kelson.tenant_id",
            ));
        }

        tx.commit()
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("commit: {e}")))?;

        // DISCARD ALL on release: resets GUC, advisory locks, prepared statements, etc.
        sqlx::query("DISCARD ALL")
            .execute(&mut *conn)
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("discard all: {e}")))?;

        Ok(result)
    }

    /// Execute an async closure within a platform (break-glass) transaction.
    /// NEVER sets `kelson.tenant_id` — uses separate pool with `kelson_platform` role.
    /// RLS policies do NOT apply to this role. Same call shape as
    /// [`with_tenant`](Self::with_tenant): `|tx| Box::pin(async move { ... })`.
    pub async fn platform<T, F>(&self, f: F) -> Result<T, kernel::error::AppError>
    where
        T: Send,
        F: for<'a, 'b> FnOnce(&'a mut sqlx::Transaction<'b, sqlx::Postgres>) -> TxnTask<'a, T>
            + Send,
    {
        let mut conn =
            self.platform_pool.acquire().await.map_err(|e| {
                kernel::error::AppError::persistence(format!("platform acquire: {e}"))
            })?;

        let mut tx = conn
            .begin()
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("platform begin: {e}")))?;

        let result = f(&mut tx).await?;

        tx.commit()
            .await
            .map_err(|e| kernel::error::AppError::persistence(format!("platform commit: {e}")))?;

        // DISCARD ALL for hygiene (no GUC was set, but cleans advisory locks etc.)
        sqlx::query("DISCARD ALL")
            .execute(&mut *conn)
            .await
            .map_err(|e| {
                kernel::error::AppError::persistence(format!("platform discard all: {e}"))
            })?;

        Ok(result)
    }

    /// Low-level tenant pool handle. Prefer `with_tenant`, which verifies the
    /// authenticated database principal and resets session state. Direct use
    /// is only safe for a query path that independently checks the same binding.
    pub fn tenant_pool(&self) -> &PgPool {
        &self.tenant_pool
    }

    /// Get reference to platform pool for break-glass operations.
    pub fn platform_pool(&self) -> &PgPool {
        &self.platform_pool
    }
}

/// Runtime role privilege verdict (`MNC-P6-2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolePrivilegeStatus {
    pub role_name: String,
    pub is_superuser: bool,
    pub bypass_rls: bool,
}

impl RolePrivilegeStatus {
    /// Fails closed if the runtime connection is superuser, `BYPASSRLS`, or `kelson_owner`.
    ///
    /// `kelson_tenant` and `kelson_platform` are the two *intended* runtime
    /// principals: the tenant role is what makes RLS binding meaningful, so
    /// refusing it would deny every legitimate tenant connection while the
    /// remediation text below happily recommends it. Only the owner role is
    /// privileged enough to be refused here.
    pub fn ensure_non_privileged(&self) -> Result<(), AppError> {
        if self.is_superuser || self.bypass_rls || self.role_name == "kelson_owner" {
            return Err(AppError::validation(format!(
                "MNC-P6-2: application runtime must not connect as privileged/owner role '{}' \
                 (rolsuper={}, rolbypassrls={}); use kelson_tenant or kelson_platform via DATABASE_URL \
                 and reserve kelson_owner for KEEL_MIGRATIONS_URL",
                self.role_name, self.is_superuser, self.bypass_rls
            )));
        }
        Ok(())
    }
}

/// Verify at boot that the given application pool does not connect as superuser,
/// `BYPASSRLS`, or `kelson_owner` (`MNC-P6-2`).
pub async fn verify_non_privileged_role(pool: &PgPool) -> Result<RolePrivilegeStatus, AppError> {
    let row: (String, bool, bool) = sqlx::query_as(
        "SELECT current_user::text, r.rolsuper, r.rolbypassrls \
         FROM pg_roles r WHERE r.rolname = current_user",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::persistence(format!("role privilege introspection failed: {e}")))?;

    let status = RolePrivilegeStatus {
        role_name: row.0,
        is_superuser: row.1,
        bypass_rls: row.2,
    };
    status.ensure_non_privileged()?;
    Ok(status)
}

#[cfg(test)]
mod mnc_016_pool_posture {
    use super::*;

    /// MNC-016: the posture constants are the platform's stated defaults -
    /// the finding was that only `max_connections` + a 10s acquire timeout
    /// were set, so a connection behind a load balancer died in the pool and
    /// an idle one was pinned for the life of the process.
    #[test]
    fn mnc_016_the_posture_constants_are_the_platform_defaults() {
        assert_eq!(
            POOL_MAX_LIFETIME.as_secs(),
            15 * 60,
            "connections retire on a schedule"
        );
        assert_eq!(
            POOL_IDLE_TIMEOUT.as_secs(),
            60,
            "idle connections are closed"
        );
        assert_eq!(POOL_MIN_CONNECTIONS, 2, "a floor of ready connections");
    }

    /// MNC-016: `create_pool` WIRES the posture. The constants existing is
    /// not the fix - a builder that never reads them is the finding all over
    /// again - so the function's own source is asserted directly (the same
    /// read-own-source shape the console gates use): without a live server
    /// there is no other honest way to pin a builder call, and live pool
    /// behaviour is exercised by the pg-tests lanes.
    #[test]
    fn mnc_016_create_pool_wires_the_posture() {
        let source = include_str!("mod.rs");
        let start = source
            .find("pub async fn create_pool")
            .expect("create_pool is in this file");
        let rest = &source[start..];
        let body = &rest[..rest
            .find("\n}")
            .expect("create_pool has a column-0 closing brace")];
        for wired in [
            ".max_connections(max_connections)",
            ".min_connections(POOL_MIN_CONNECTIONS",
            ".max_lifetime(POOL_MAX_LIFETIME)",
            ".idle_timeout(POOL_IDLE_TIMEOUT)",
            ".test_before_acquire(true)",
            ".acquire_timeout(",
        ] {
            assert!(
                body.contains(wired),
                "create_pool no longer wires {wired:?}; the MNC-016 posture was dropped:\n{body}"
            );
        }
    }

    /// The session zone is pinned at connect, exactly like the MySQL pool.
    ///
    /// The finding this closes: MySQL's DATETIME carries no zone, so that
    /// pool has always pinned `time_zone='+00:00'`; the PostgreSQL pool did
    /// not pin `TimeZone`, so `now()` and any `timestamptz` rendering
    /// followed the SERVER's configured zone. Two engines with two different
    /// session zones cannot be said to share a timestamp contract. The
    /// assertion is on the source because a live session is the only other
    /// honest way to observe it, and the pg lanes are CI-gated.
    #[test]
    fn the_session_zone_is_pinned_to_utc_like_the_mysql_pool() {
        let source = include_str!("mod.rs");
        let start = source
            .find("pub async fn create_pool")
            .expect("create_pool is in this file");
        let rest = &source[start..];
        let body = &rest[..rest
            .find("\n}")
            .expect("create_pool has a column-0 closing brace")];
        assert!(
            body.contains("SET TIME ZONE 'UTC'"),
            "create_pool no longer pins the session time zone; the timestamp \
             contract now depends on the server's configured zone:\n{body}"
        );
    }

    #[test]
    fn mnc_p6_2_rejects_superuser_bypassrls_and_owner_roles() {
        assert!(RolePrivilegeStatus {
            role_name: "kelson_tenant".into(),
            is_superuser: false,
            bypass_rls: false,
        }
        .ensure_non_privileged()
        .is_ok());

        for bad in [
            RolePrivilegeStatus {
                role_name: "postgres".into(),
                is_superuser: true,
                bypass_rls: false,
            },
            RolePrivilegeStatus {
                role_name: "kelson_tenant".into(),
                is_superuser: false,
                bypass_rls: true,
            },
            RolePrivilegeStatus {
                role_name: "kelson_owner".into(),
                is_superuser: false,
                bypass_rls: false,
            },
        ] {
            let err = bad.ensure_non_privileged().unwrap_err();
            assert!(err.to_string().contains("MNC-P6-2"));
        }
    }
}

pub use elevationstore::PgElevationRepository;
pub use tenant_lifecycle::PgTenantLifecycleRepository;
