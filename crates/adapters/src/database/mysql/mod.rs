//! # kelson-mysql
//! The resource fabric for MySQL 8.0.19+ (Wave 9 B-31, docs/19): pool +
//! SQL-first migrations + the second driver behind the existing store ports.
//! `kelson-postgres` stays the Postgres fabric; this crate never depends on it
//! (the shared sync-store bridge and the pool handle are deliberate copies /
//! a neutral enum, so neither publishable fabric reaches the other).
//!
//! Divergences from the Postgres blade, all documented in docs/05-DATABASE:
//! - **no RLS** — tenant isolation rests solely on the tenant-guarded query
//!   builders (every port keeps the explicit `tenant_id` predicate it already
//!   carried for the `SET LOCAL kelson.tenant_id` anchor);
//! - **no `RETURNING`** — writes re-select by key on the same connection;
//! - **no advisory-lock keys** — the migration lock is `GET_LOCK()`, the
//!   same session-scoped fail-closed contract as `pg_try_advisory_lock`;
//! - **rollback-capable pairs are transaction-free** — the same
//!   `database/migrations-pairs` shipment, `eghil_migrations` bookkeeping and
//!   Laravel batches as `eghil_postgres::pairs`, but applied statement by
//!   statement with fail-stop-and-report, because MySQL DDL auto-commits
//!   (see [`pairs`] for the whole divergence list);
//! - uuid columns are `BINARY(16)` (sqlx's MySQL `Uuid` codec is binary),
//!   timestamps are `DATETIME(6)` (sqlx stores `OffsetDateTime` as UTC).

#[cfg(feature = "kf23-key-agent-mysql")]
pub mod hpke_key_agent;

pub mod authorizationstore;
pub mod batchledger;
pub mod bind;
pub mod bridge;
pub mod cost;
pub mod delegationstore;
pub mod elevationstore;
pub mod explain;
pub mod fencing;
pub mod guarded;
pub mod inbox_storage;
pub mod jobstore;
pub mod jwt_revocation_store;
pub mod membershipstore;
pub mod modelstore;
pub mod notificationstore;
pub mod online;
pub mod outbox_storage;
pub mod outboxstore;
pub mod pairs;
pub mod plane_store;
pub mod principalstore;
pub mod readmodel;
pub mod runtime_activation;
pub mod runtime_fleet_trust;
pub mod runtime_serving_admission;
pub mod runtime_serving_fleet;
pub mod runtime_serving_node;
pub mod scheduler_store;
pub mod schema;
pub mod seeders;
pub mod sessionstore;
pub mod store;
pub mod tenant_jobstore;
pub mod tenant_lifecycle;
pub mod tenant_migrations;
pub mod tenant_pool;
pub mod tenant_store;
pub mod test_support;
pub mod tokenstore;
pub mod tx;
pub mod txport;
pub mod upgrade;
pub mod workflow_storage;

pub use authorizationstore::MySqlAuthorizationGrantStore;
pub use batchledger::MySqlBatchLedger;
pub use cost::{CostBudget, CostGuard, MySqlCostLedger, StatementCost, StatementKind, TenantCost};
pub use delegationstore::MySqlDelegationGrantStore;
pub use explain::{explain_analyze, ExplainPlan};
pub use fencing::MySqlFencingAuthority;
pub use guarded::{
    apply_pair_guarded, auto_commits, checksum, split_statements, PairVerdict, StepRecord,
    STEPS_TABLE,
};
#[cfg(feature = "kf23-key-agent-mysql")]
pub use hpke_key_agent::MySqlHpkeKeyAgentStore;
pub use inbox_storage::MySqlInboxStorage;
pub use jobstore::MySqlJobStore;
pub use jwt_revocation_store::MySqlJwtRevocationStore;
pub use membershipstore::MySqlMembershipStore;
pub use modelstore::{MySqlModelStore, MySqlModelTransaction};
pub use notificationstore::MySqlNotificationStore;
pub use online::{apply_online, qualifies_for_instant, OnlineChange, OnlineReport, Strategy};
pub use outbox_storage::MySqlOutboxStorage;
pub use outboxstore::MySqlOutboxStore;
pub use plane_store::{MySqlControlPlaneModelStore, MySqlControlPlaneReadModelStore};
pub use principalstore::{MySqlCredentialStore, MySqlPrincipalStore};
pub use readmodel::MySqlReadModelStore;
pub use runtime_activation::MySqlRuntimeActivationAuthority;
pub use runtime_fleet_trust::MySqlRuntimeFleetTrustLedger;
pub use runtime_serving_admission::MySqlRuntimeServingAdmissionAuthority;
pub use runtime_serving_fleet::MySqlRuntimeServingFleetAuthority;
pub use runtime_serving_node::MySqlRuntimeServingNodeLedger;
pub use scheduler_store::MySqlScheduleStore;
pub use seeders::{DevTenantSeeder, SeedReport, Seeder, SeederRegistry};
pub use sessionstore::MySqlSessionStore;
pub use sqlx::mysql::{MySqlPool, MySqlPoolOptions};
pub use store::MySqlIdempotency;
pub use tenant_jobstore::{MySqlTenantJobStore, MySqlTenantJobStoreResolver};
pub use tenant_pool::{MySqlTenantPoolRegistry, MySqlTenantSchemaCoordinator};
pub use tenant_store::{
    MySqlTenantModelStore, MySqlTenantModelTransaction, MySqlTenantPoolHandle,
    MySqlTenantReadModelStore,
};
pub use tokenstore::MySqlTokenStore;
pub use tx::MySqlBackend;
pub use txport::{MySqlTransactions, MySqlTxHandle};
pub use upgrade::{assert_current, schema_state, upgrade_pairs, SchemaState};
pub use workflow_storage::MySqlWorkflowStorage;

use eghil_contracts::{ErasurePort, ErasureReport};
use eghil_foundation::{AppError, BoxFuture, PrincipalId, TenantId};
use std::collections::BTreeSet;
use uuid::Uuid;

/// The MySQL driver's capability answer.
///
/// This used to be a one-field struct whose only statement was
/// `erasure = false`; it now re-exports the shared, version-aware registry at
/// [`crate::database::capabilities`]. The old shape is kept as a type alias so
/// existing callers (and the erasure refusal below) keep compiling, but there
/// is ONE capability vocabulary for both engines — a second struct per engine
/// is how two answers to the same question start to disagree.
pub use crate::database::capabilities::{DriverCapabilities, EngineKind, ServerVersion};

/// The MySQL 8 capability set at the supported floor.
///
/// "At the floor" is deliberate: a `const` cannot know the server it will
/// meet, so it declares the conservative answers. A live pool probes
/// `version()` and calls [`DriverCapabilities::mysql`] with the result.
pub const MYSQL_CAPABILITIES: DriverCapabilities = DriverCapabilities {
    engine: EngineKind::MySql,
    server_version: None,
    returning: false,
    json: true,
    jsonb: false,
    json_path: true,
    native_arrays: false,
    range_types: false,
    generated_columns: true,
    partial_indexes: false,
    expression_indexes: false,
    gin_gist_indexes: false,
    fulltext_match_against: true,
    recursive_cte: true,
    window_functions: true,
    distinct_on: false,
    intersect_except: false,
    lateral_joins: false,
    skip_locked: true,
    savepoints: true,
    transactional_ddl: false,
    row_level_security: false,
    advisory_locks: true,
    erasure: false,
};

/// Probe the connected server and answer what it can actually do.
///
/// The declaration is only as good as the version it was computed against, so
/// this reads `version()` from the live pool rather than trusting a build-time
/// constant. An unparseable version string is NOT silently floored: it falls
/// back to the conservative set (which under-promises) and the caller can see
/// `server_version: None` and say so.
///
/// This is a cheap one-statement probe, so it belongs at boot and in
/// `db:show`/`db:doctor`, not on the request path.
pub async fn probe_capabilities(pool: &MySqlPool) -> DriverCapabilities {
    match sqlx::query_scalar::<_, String>("SELECT version()")
        .fetch_one(pool)
        .await
    {
        Ok(raw) => {
            let parsed = ServerVersion::parse(&raw).ok();
            DriverCapabilities::mysql(parsed)
        }
        // An unreachable server cannot answer; the conservative set is what a
        // caller should assume until it can.
        Err(_) => DriverCapabilities::mysql(None),
    }
}

/// Explicit refusal stub for MySQL erasure (`capabilities.erasure = false`).
#[derive(Debug, Clone, Copy, Default)]
pub struct MySqlUnsupportedErasure;

impl ErasurePort for MySqlUnsupportedErasure {
    fn erase(
        &self,
        _tenant: TenantId,
        _subject: PrincipalId,
    ) -> BoxFuture<'_, Result<ErasureReport, AppError>> {
        Box::pin(async {
            Err(AppError::validation(
                "GDPR erasure is not supported on the MySQL driver (capabilities.erasure = false)",
            ))
        })
    }
}

/// The boot-time driver switch (B-31): boot constructs exactly one variant
/// from `[database].driver` + the probe, then hands it to the store
/// constructors in kelson-demo / kelson-worker / kelson-console. The Postgres
/// variant carries `sqlx::PgPool` — the same type `eghil_postgres::PgPool`
/// aliases — which is what keeps the two publishable fabrics independent.
#[derive(Clone, Debug)]
pub enum DbPool {
    Postgres(sqlx::PgPool),
    MySql(MySqlPool),
}

impl DbPool {
    /// `[database].driver` spelling for health messages and logs.
    pub fn driver_name(&self) -> &'static str {
        match self {
            DbPool::Postgres(_) => "postgres",
            DbPool::MySql(_) => "mysql",
        }
    }
}

/// MNC-016: the pool posture every deployment inherits — the MySQL twin of
/// the Postgres one (`eghil_postgres::POOL_MAX_LIFETIME` and friends):
/// connections retire on a schedule, idle ones are closed, a floor of ready
/// connections absorbs a burst, and a connection that died while idle is
/// detected before a query rides it.
pub const POOL_MAX_LIFETIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);
pub const POOL_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const POOL_MIN_CONNECTIONS: u32 = 2;

pub async fn create_pool(url: &str, max_connections: u32) -> Result<MySqlPool, AppError> {
    MySqlPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(POOL_MIN_CONNECTIONS.min(max_connections))
        .max_lifetime(POOL_MAX_LIFETIME)
        .idle_timeout(POOL_IDLE_TIMEOUT)
        .test_before_acquire(true)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                // Pin EVERY connection to UTC, explicitly.
                //
                // MySQL's `DATETIME` carries no timezone, so a server-side
                // `NOW(6)` (or a `DEFAULT CURRENT_TIMESTAMP(6)`) lands as
                // whatever the SERVER's zone says. The driver decodes it back
                // as UTC, so on a server whose zone is not UTC the stored
                // instant is off by the zone offset — measured on this host:
                // +5h30m (19800s). sqlx's connect options pin
                // `time_zone='+00:00'` today; doing it HERE makes the
                // guarantee the framework's own rather than a dependency's
                // default that could change underneath it.
                sqlx::query("SET time_zone = '+00:00'")
                    .execute(&mut *conn)
                    .await?;
                // MySQL's max_execution_time is a SELECT execution ceiling
                // (milliseconds), not a universal deadline for writes or DDL.
                // InnoDB lock waits receive their own bounded timeout. The
                // application still needs caller deadlines/cancellation for
                // complete request-level enforcement.
                sqlx::query("SET SESSION max_execution_time = 30000")
                    .execute(&mut *conn)
                    .await?;
                sqlx::query("SET SESSION innodb_lock_wait_timeout = 30")
                    .execute(&mut *conn)
                    .await?;
                // Authorization hydration reads membership, grants, scope and
                // auth_rev in separate statements. Pin a consistent InnoDB
                // snapshot for the transaction rather than relying on a server
                // default that may vary by deployment.
                sqlx::query("SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ")
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .map_err(|e| AppError::persistence(format!("pool connect: {e}")))
}

/// Migration lock name (server-wide, session-scoped): the MySQL counterpart
/// of the Postgres advisory key — two concurrent runs serialize instead of
/// corrupting the bookkeeping.
pub const MIGRATION_LOCK_NAME: &str = "kelson:migrate";

/// Fail-closed acquisition deadline: a lock holder wedged this long refuses
/// the run with an error instead of hanging it.
pub const MIGRATION_LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Poll interval while waiting for the migration lock.
pub const MIGRATION_LOCK_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// How long a runner waits for ANOTHER runner to finish the migrations
/// before it re-checks the state.
///
/// The lock's own deadline ([`MIGRATION_LOCK_TIMEOUT`]) is deliberately
/// short: it refuses a wedged holder instead of hanging the boot. But a
/// **cold** migration (a fresh database, a large schema) can take far longer
/// than that, so a rolling deploy with several instances booting at once
/// would fail every instance but the first. The loser therefore waits for
/// the holder to finish (up to this deadline) and then re-checks whether
/// the migrations it wanted are now applied — the standard "lock, then
/// re-check" pattern.
pub const MIGRATION_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// Take the session-scoped migration lock ([`MIGRATION_LOCK_NAME`]) on
/// `conn`, polling `GET_LOCK(name, 0)` until [`MIGRATION_LOCK_TIMEOUT`] —
/// fail-closed: a wedged holder errors out instead of hanging the run.
/// Session-scoped, so the release must run on this same connection.
pub async fn acquire_migration_lock(conn: &mut sqlx::MySqlConnection) -> Result<(), AppError> {
    acquire_migration_lock_within(conn, MIGRATION_LOCK_TIMEOUT, MIGRATION_LOCK_POLL).await
}

/// Testable core of the lock acquisition with an explicit deadline and poll
/// interval (the contention path mirrors the Postgres lock tests).
pub async fn acquire_migration_lock_within(
    conn: &mut sqlx::MySqlConnection,
    timeout: std::time::Duration,
    poll: std::time::Duration,
) -> Result<(), AppError> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let acquired: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK(?, 0)")
            .bind(MIGRATION_LOCK_NAME)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| AppError::persistence(format!("migrate: lock: {e}")))?;
        match acquired {
            Some(1) => return Ok(()),
            Some(0) => {}
            // GET_LOCK only ever returns 1, 0 or NULL; anything else is an
            // unexpected server reply - fail-closed like the NULL arm.
            Some(other) => {
                return Err(AppError::persistence(format!(
                    "migrate: GET_LOCK returned unexpected value {other}; fail-closed"
                )));
            }
            None => {
                return Err(AppError::persistence(
                    "migrate: GET_LOCK returned no result (invalid lock name or no privilege); fail-closed",
                ));
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(AppError::persistence(format!(
                "migrate: timed out after {}ms waiting for migration lock {} (another migration run holds it; fail-closed)",
                timeout.as_millis(),
                MIGRATION_LOCK_NAME
            )));
        }
        tokio::time::sleep(poll).await;
    }
}

/// Release the migration lock on `conn` (the same connection it was taken
/// on). A false release means the session did not hold the lock — surfaced
/// as an error rather than swallowed (the invariant is lock/run pairing).
pub async fn release_migration_lock(conn: &mut sqlx::MySqlConnection) -> Result<(), AppError> {
    let released: Option<i64> = sqlx::query_scalar("SELECT RELEASE_LOCK(?)")
        .bind(MIGRATION_LOCK_NAME)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| AppError::persistence(format!("migrate: lock release: {e}")))?;
    if released == Some(1) {
        Ok(())
    } else {
        Err(AppError::persistence(format!(
            "migrate: migration lock {} was not held by this connection",
            MIGRATION_LOCK_NAME
        )))
    }
}

/// MNC-017: the migration set this deployment boots with.
///
/// Order, first set-that-exists wins:
///
///   1. `<root>/assets/database/migrations-mysql` -- the fused D17 layout
///      (a shipped bundle and the console's `workspace_root()` agree on root),
///   2. `<root>/database/migrations-mysql` -- the workspace layout,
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
        root.join("assets")
            .join("database")
            .join("migrations-mysql"),
        root.join("database").join("migrations-mysql"),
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
    let embedded = sqlx::migrate!("../../database/migrations-mysql");
    let migrations = filter_pair_owned_migrations(
        embedded.migrations.iter().cloned().collect(),
        &pair_versions,
    );
    Ok(sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(migrations),
        ..sqlx::migrate::Migrator::DEFAULT
    })
}

/// SQLx-owned legacy migrations and reversible pairs under
/// `database/migrations-pairs`, merged into one numeric-version stream
/// (validated fail-closed before any DDL; pairs carry the batch bookkeeping
/// and return their applied names). The whole run holds [`MIGRATION_LOCK_NAME`] on a
/// single pooled connection, so concurrent runs serialize (fail-closed on
/// timeout).
pub async fn run_migrations(
    pool: &MySqlPool,
    root: &std::path::Path,
) -> Result<Vec<String>, AppError> {
    // Validate the pairs directory first: a broken pair shipment refuses
    // the run before the first statement (sqlx singles included).
    let _validated = pairs::scan_pairs(root)?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("migrate: connect: {e}")))?;
    match acquire_migration_lock(&mut conn).await {
        Ok(()) => {}
        Err(lock_error) => {
            // Another runner holds the lock. It may be a wedged holder (the
            // fail-closed case: refuse) OR a runner that is simply still
            // working (the cold-start case: wait for it and re-check).
            // The distinction is made by RE-CHECKING THE STATE, not by
            // guessing: if the migrations are applied by the time the holder
            // releases the lock, this runner's work is done.
            if !wait_for_lock_release(&mut *conn, MIGRATION_LOCK_WAIT).await {
                return Err(lock_error);
            }
            // The observed lock release is only a hint: another process may
            // acquire it between the check and this point. Re-acquire the
            // named lock before inspecting or mutating migration state.
            acquire_migration_lock(&mut *conn).await?;
            let outcome = run_migrations_held(&mut *conn, root).await;
            let released = release_migration_lock(&mut conn).await;
            let names = outcome?;
            released?;
            return Ok(names);
        }
    }
    // The run's outcome wins over a release failure, but the release is
    // always attempted first — a held lock would wedge every later run.
    let outcome = run_migrations_held(&mut *conn, root).await;
    let released = release_migration_lock(&mut *conn).await;
    let names = outcome?;
    released?;
    Ok(names)
}

/// Wait until the migration lock is free (the holder released it or died).
///
/// Returns whether the lock became free within the deadline.
pub async fn wait_for_lock_release(
    conn: &mut sqlx::MySqlConnection,
    timeout: std::time::Duration,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let held: Option<i64> = sqlx::query_scalar("SELECT IS_USED_LOCK(?)")
            .bind(MIGRATION_LOCK_NAME)
            .fetch_one(&mut *conn)
            .await
            .unwrap_or(None);
        // IS_USED_LOCK returns NULL when the lock is free (no holder).
        if held.is_none() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(MIGRATION_LOCK_POLL).await;
    }
}

/// The migration run proper — sqlx singles, then pairs — on a connection
/// the caller already holds [`MIGRATION_LOCK_NAME`] on. External callers
/// take the lock first via [`acquire_migration_lock`]; prefer
/// [`run_migrations`] otherwise.
pub async fn run_migrations_held(
    conn: &mut sqlx::MySqlConnection,
    root: &std::path::Path,
) -> Result<Vec<String>, AppError> {
    // Keep SQLx singles and reversible pair migrations in one version-ordered
    // stream. Splitting into "all singles, then all pairs" is unsafe because
    // some current reversible migrations precede later SQLx-owned versions.
    let migrator = singles_migrator(root)?;
    let pair_migrations = pairs::scan_pairs(root)?;
    let all_pair_migrations = pair_migrations.clone();
    let pair_batch = upgrade::prepare_ordered_run(conn, &all_pair_migrations).await?;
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
                let mut done = upgrade::upgrade_pairs_selected_held(
                    conn,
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

/// Dev seeder: tenant row (platform plane writes — run with a platform
/// context). The `WHERE NOT EXISTS` guard keeps the Postgres conflict
/// target exact: a duplicate id skips, a slug collision still errors.
pub async fn seed_tenant(
    pool: &MySqlPool,
    id: Uuid,
    slug: &str,
    name: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO tenants (id, slug, name, status, plan, created_at)
         SELECT ?, ?, ?, 'active', 'standard', NOW(6)
         FROM DUAL WHERE NOT EXISTS (SELECT 1 FROM tenants WHERE id = ?)",
    )
    .bind(id)
    .bind(slug)
    .bind(name)
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| AppError::persistence(format!("seed tenant: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod mnc_016_pool_posture {
    use super::*;

    /// MNC-016: the MySQL twin of the Postgres posture constants — the
    /// finding was that only `max_connections` + a 10s acquire timeout were
    /// set, so connections died behind LBs / `wait_timeout` churn and the
    /// pool handed callers dead sockets.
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
    /// not the fix — a builder that never reads them is the finding all over
    /// again — so the function's own source is asserted directly (the same
    /// read-own-source shape the console gates use): without a live server
    /// there is no other honest way to pin a builder call, and live pool
    /// behaviour is exercised by the MySQL CI lanes.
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
}

pub use elevationstore::MySqlElevationRepository;
pub use tenant_lifecycle::MySqlTenantLifecycleRepository;
