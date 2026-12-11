//! MySQL execution backend: SET TRANSACTION characteristics -> BEGIN ->
//! GET_LOCK (Serialized plans) -> handler -> guards -> DeltaStone + Audit +
//! Outbox writes -> COMMIT -> RELEASE_LOCK (one transaction, D-53).
//!
//! MySQL port notes (divergences from `eghil_postgres::tx`):
//! - No RLS / no `SET LOCAL kelson.tenant_id` / no `set_config` (rule 11): the
//!   pg tenant GUC statement is dropped. Tenant isolation rests on the
//!   explicit `tenant_id` binds of the delta_stones / outbox / audit_records
//!   INSERTs and the explicit `tenant_id = ?` (or `tenant_id IS NULL`)
//!   predicate on both audit-chain lookups. Every pg statement in this file
//!   already carried its tenant anchor, so no predicate had to be ADDED;
//!   `delta_streams` has no tenant column in either driver (its `stream_key`
//!   embeds the tenant), so no predicate applies there either.
//! - Transaction characteristics run as ONE
//!   `SET TRANSACTION ISOLATION LEVEL ..., READ WRITE|READ ONLY` statement
//!   BEFORE `BEGIN`: MySQL rejects `SET TRANSACTION` inside a transaction
//!   (ERROR 1568), and `SET SESSION TRANSACTION` would not affect the current
//!   transaction. `ReadCommitted` (the kernel default) is set explicitly
//!   because MySQL's own default is REPEATABLE READ - the audit hash-chain
//!   lookups depend on read-committed freshness (a stale snapshot would fork
//!   the chain). The access mode is always spelled out so a stale
//!   next-transaction value on a pooled connection can never leak in.
//! - That statement is sent over the simple query path (COM_QUERY) with
//!   `sqlx::raw_sql`, not `sqlx::query`: MySQL's prepared-statement protocol
//!   accepts only a documented list of statement types (error 1295 "not
//!   supported in the prepared statement protocol") and `SET TRANSACTION` is
//!   not on it, while `sqlx::query` prepares even a zero-bind statement. The
//!   pg twin runs it over the extended protocol, which has no such list.
//!   Every other statement here binds at least one parameter and is an
//!   INSERT or SELECT - both preparable - so they keep the normal path.
//! - `raw_sql` is therefore always invoked in RECEIVER form -
//!   `conn.execute(sqlx::raw_sql(stmt))` through `sqlx::Executor`, never
//!   `sqlx::raw_sql(stmt).execute(conn)`: the inherent `RawSql::execute`
//!   folds the query borrow and the executor lifetime into one bound
//!   (`'q: 'e, E: Executor<'e>`), whose region goal fails to generalize when
//!   the future is boxed into the trait `BoxFuture`s (rustc: "implementation
//!   of `Executor` is not general enough"). `Executor::execute` keeps the
//!   lifetimes apart (`'e, 'q: 'e`, `E: Execute<'q, ..>`) and compiles.
//! - The pg `SET LOCAL statement_timeout` budget is dropped: MySQL has no
//!   per-statement/per-transaction timeout (`MAX_EXECUTION_TIME` is
//!   session-scoped and SELECT-only; setting it would leak a kill timer onto
//!   every pooled connection).
//! - `pg_advisory_xact_lock` -> `SELECT GET_LOCK(?, -1)` (session-scoped,
//!   negative timeout = infinite wait, so it blocks like pg) inside the
//!   transaction, released with `SELECT RELEASE_LOCK(?)` AFTER COMMIT on the
//!   same connection: MySQL user locks survive commit/rollback, so the hold
//!   window is a superset of pg's (acquire after BEGIN, release after the
//!   transaction ended), never a subset. The pooled connection is therefore
//!   held outside the transaction object until the release runs. Lock NAMES
//!   are server-wide in MySQL (they span every database on the instance),
//!   whereas pg's advisory key space is per database - the name embeds the
//!   tenant partition, so cross-database collisions cannot mix tenants.
//! - Stream sequence (rule 10): pg's single
//!   `INSERT ... ON CONFLICT DO UPDATE ... RETURNING next_seq` becomes two
//!   statements on this same transaction connection: the upsert
//!   `INSERT ... ON DUPLICATE KEY UPDATE next_seq = delta_streams.next_seq + 1`
//!   takes the row X lock (held to COMMIT, serializing concurrent
//!   incrementers exactly like pg), then `SELECT next_seq ... WHERE
//!   stream_key = ?` reads our own increment (read-your-own-writes holds in
//!   every MySQL isolation level).
//! - `before` is a reserved word in MySQL and is backticked in the
//!   delta_stones column list (`after` and `at` are not reserved).
//! - `now()` becomes `NOW(6)`; `QueryTap` sources are `mysql:*` instead of
//!   `pg:*` (the same five probe points, so query budgets are unchanged).
//! - The audit hash chain hashes byte-identical inputs in the identical
//!   order as pg (same `truncate_to_micros`, `chain_id_for`,
//!   `canonical_audit_row`, `audit_hash`, `GENESIS_HASH`), so both drivers
//!   produce the same chain for the same logical rows.

use super::outbox_storage::MySqlOutboxStorage;
use super::tenant_pool::MySqlTenantPoolRegistry;
use crate::database::outbox_scope::OutboxAccessScope;
use eghil_context::ExecutionContext;
use eghil_execution::concurrency::expand_key;
use eghil_execution::idempotency::IdempotencyClaim;
use eghil_execution::plan::ExecutionPlan;
use eghil_execution::unit::{
    guard, AuditRecord, BoxFuture, CommitReceipt, ExecutionBackend, ExecutionPermit, ExecutionUnit,
    HandlerFn, MutationRecord, OutboxMessage, RunOutcome,
};
use eghil_foundation::{AppError, ConcurrencyStrategy, DeltaId, SecurityPlane, StreamRef};
use eghil_transaction::{advisory_lock_key, IsolationLevel, TxOptions};
use platform_services::events::OutboxRecord;
use sqlx::mysql::MySqlPool;
use sqlx::Executor;
use time::OffsetDateTime;
use uuid::Uuid;

/// Apply plan-driven transaction options (S1): isolation first, before any
/// statement of the transaction. MySQL divergence: the characteristics must
/// be set BEFORE `BEGIN` (the pg twin sets them after), and the pg statement
/// budget has no equivalent, so it is dropped here (see module docs).
async fn apply_tx_options(
    conn: &mut sqlx::MySqlConnection,
    opts: &TxOptions,
) -> Result<(), AppError> {
    let level = match opts.isolation {
        IsolationLevel::Serializable => "SERIALIZABLE",
        IsolationLevel::RepeatableRead => "REPEATABLE READ",
        // Explicit: MySQL's own default is REPEATABLE READ while the kernel
        // default is READ COMMITTED - omitting it would silently change the
        // read-committed freshness the audit chain depends on.
        IsolationLevel::ReadCommitted => "READ COMMITTED",
    };
    let access = if opts.readonly {
        "READ ONLY"
    } else {
        "READ WRITE"
    };
    // `raw_sql` binds nothing, so sqlx takes the COM_QUERY (simple) path -
    // `SET TRANSACTION` is not preparable on MySQL (module docs). Receiver
    // form via `sqlx::Executor` - see the module docs note on why
    // `raw_sql(...).execute(conn)` cannot be boxed into a `BoxFuture`.
    let set = format!("SET TRANSACTION ISOLATION LEVEL {level}, {access}");
    conn.execute(sqlx::raw_sql(&set))
        .await
        .map_err(|e| AppError::persistence(format!("isolation: {e}")))?;
    // opts.statement_timeout_ms: dropped (no MySQL equivalent; the
    // session-scoped SELECT-only MAX_EXECUTION_TIME would leak a kill timer
    // onto the pooled connection) - documented divergence.
    Ok(())
}

/// Release the serialized-plan lock taken with `GET_LOCK` (session-scoped on
/// MySQL, unlike pg's transaction-scoped advisory lock). Fail-closed: a false
/// release means this connection does not hold the lock - surfaced rather than
/// swallowed (same contract as the migration lock release in `lib.rs`).
async fn release_advisory_lock(
    conn: &mut sqlx::MySqlConnection,
    name: &str,
) -> Result<(), AppError> {
    let released: Option<i64> = sqlx::query_scalar("SELECT RELEASE_LOCK(?)")
        .bind(name)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| AppError::persistence(format!("advisory lock release: {e}")))?;
    if released == Some(1) {
        Ok(())
    } else {
        Err(AppError::persistence(format!(
            "advisory lock release: RELEASE_LOCK returned {released:?} for {name} (lock not held by this connection)"
        )))
    }
}

struct MySqlUnit<'c> {
    tx: sqlx::Transaction<'c, sqlx::MySql>,
    tenant_id: Option<eghil_foundation::TenantId>,
    execution_id: eghil_foundation::ExecutionId,
    principal_id: Option<eghil_foundation::PrincipalId>,
    correlation_id: eghil_foundation::CorrelationId,
    command: String,
    default_stream: Option<StreamRef>,
    scope_paths: Vec<String>,
    mutations: Vec<MutationRecord>,
    audits: Vec<AuditRecord>,
    outbox: Vec<OutboxMessage>,
}

impl ExecutionUnit for MySqlUnit<'_> {
    fn tenant_id(&self) -> Option<eghil_foundation::TenantId> {
        self.tenant_id
    }
    fn record_mutation(&mut self, mutation: MutationRecord) {
        self.mutations.push(mutation);
    }
    fn record_audit(&mut self, audit: AuditRecord) {
        self.audits.push(audit);
    }
    fn queue_outbox(&mut self, message: OutboxMessage) {
        self.outbox.push(message);
    }
    fn mutation_count(&self) -> usize {
        self.mutations.len()
    }
}

pub struct MySqlBackend {
    /// Platform/control-plane pool. It is never used for tenant-plane requests.
    pool: MySqlPool,
    /// Optional registry of one authenticated schema/principal pool per tenant.
    tenant_pools: Option<MySqlTenantPoolRegistry>,
    outbox_storage: MySqlOutboxStorage,
}

impl MySqlBackend {
    /// Construct a platform-only backend. Tenant-plane execution fails closed;
    /// callers must use `with_tenant_pools` after provisioning dedicated
    /// tenant principals and registering their isolated pools.
    pub fn new(pool: MySqlPool) -> Self {
        let outbox_storage = MySqlOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform)
            .expect("platform outbox scope is valid");
        Self {
            pool,
            tenant_pools: None,
            outbox_storage,
        }
    }

    /// Construct a backend with an explicit tenant-pool registry. The platform
    /// pool remains available only to Platform-plane contexts; Tenant-plane
    /// contexts are routed to the principal/schema bound to their verified host
    /// execution context.
    pub fn with_tenant_pools(pool: MySqlPool, tenant_pools: MySqlTenantPoolRegistry) -> Self {
        let outbox_storage = MySqlOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform)
            .expect("platform outbox scope is valid");
        Self {
            pool,
            tenant_pools: Some(tenant_pools),
            outbox_storage,
        }
    }
}

impl ExecutionBackend for MySqlBackend {
    fn supports_transactional_idempotency(&self) -> bool {
        true
    }

    fn run<'a>(
        &'a self,
        permit: &'a ExecutionPermit,
        ctx: &'a ExecutionContext,
        plan: &'a ExecutionPlan,
        idempotency_claim: Option<&'a IdempotencyClaim>,
        handler: HandlerFn<'a>,
    ) -> BoxFuture<'a, Result<RunOutcome, AppError>> {
        Box::pin(async move {
            permit.ensure_matches(ctx, plan).await?;
            let t_begin = std::time::Instant::now();
            // The pooled connection is held OUTSIDE the transaction object:
            // MySQL user locks are session-scoped, so RELEASE_LOCK must run
            // on this same connection AFTER the transaction has ended.
            let mut conn = match ctx.plane {
                SecurityPlane::Platform if ctx.tenant.is_none() => {
                    self.pool.acquire().await.map_err(|e| {
                        AppError::persistence(format!("begin platform transaction: {e}"))
                    })?
                }
                SecurityPlane::Platform => {
                    return Err(AppError::denied(
                        "platform-plane MySQL execution must not carry tenant authority",
                    ));
                }
                SecurityPlane::Tenant => {
                    let registry = self.tenant_pools.as_ref().ok_or_else(|| {
                        AppError::denied(
                            "tenant-plane MySQL execution requires a dedicated tenant pool registry; shared pool fallback is disabled",
                        )
                    })?;
                    registry.acquire_for_execution(ctx).await?
                }
                SecurityPlane::Edge => {
                    return Err(AppError::denied(
                        "edge-plane execution cannot open a MySQL domain transaction",
                    ));
                }
            };

            // Plan-driven transaction options (S1): isolation + access mode.
            // MySQL sets them before BEGIN (see apply_tx_options); the pg
            // statement budget has no equivalent and is dropped.
            // MNC-021: never READ ONLY — a read-profile execution appends its
            // audit rows in this same transaction (a PHI read is audited), and
            // READ ONLY refuses those INSERTs (same posture as the pg twin).
            let opts = TxOptions::from_plan_fields(
                plan.concurrency.strategy == ConcurrencyStrategy::Serialized,
                plan.timeout_secs,
                false,
            );
            apply_tx_options(&mut conn, &opts).await?;

            // Set when GET_LOCK was taken on this transaction; released after
            // the transaction ends, on this same connection. A run can hold
            // more than one: the serialized-plan lock plus one per audit
            // chain it appends to (MNC-021).
            let mut lock_names: Vec<String> = Vec::new();

            // The transaction body mirrors the pg twin statement-for-statement
            // (`run_body` below): any early error drops `tx`, which queues the
            // ROLLBACK on `conn` (sqlx contract), and the release below still
            // runs.
            let outcome = run_body(
                &mut conn,
                &self.outbox_storage,
                permit,
                plan,
                ctx,
                idempotency_claim,
                handler,
                t_begin,
                &mut lock_names,
            )
            .await;

            // Release the session-scoped locks only AFTER the transaction has
            // ended (COMMIT, or the ROLLBACK sqlx queues when the unit is
            // dropped on an error path), then return the connection.
            let mut released = Ok(());
            for name in &lock_names {
                if let Err(err) = release_advisory_lock(&mut conn, name).await {
                    released = Err(err);
                }
            }
            drop(conn);

            // The run's outcome wins over a release failure, but the release
            // is always attempted first (same contract as the migration lock
            // in `lib.rs`).
            let outcome = outcome?;
            released?;
            Ok(outcome)
        })
    }
}

/// The transaction body of `ExecutionBackend::run` - the pg twin mirrored
/// statement-for-statement: BEGIN, the serialized-plan advisory lock, unit
/// construction, handler + guard, delta/audit/outbox writes and COMMIT, all
/// on `conn`'s transaction. The caller releases the session-scoped GET_LOCK
/// after this returns, on success AND error (an early error here drops `tx`,
/// which queues the ROLLBACK on `conn` - sqlx contract).
#[allow(clippy::too_many_arguments)]
async fn run_body(
    conn: &mut sqlx::mysql::MySqlConnection,
    outbox_storage: &MySqlOutboxStorage,
    permit: &ExecutionPermit,
    plan: &ExecutionPlan,
    ctx: &ExecutionContext,
    idempotency_claim: Option<&IdempotencyClaim>,
    handler: HandlerFn<'_>,
    t_begin: std::time::Instant,
    lock_names: &mut Vec<String>,
) -> Result<RunOutcome, AppError> {
    let mut tx: sqlx::Transaction<'_, sqlx::MySql> = sqlx::Transaction::begin(&mut *conn, None)
        .await
        .map_err(|e| AppError::persistence(format!("begin: {e}")))?;
    eghil_execution::QueryTap::record("mysql:tx.begin", "BEGIN", t_begin.elapsed());

    // RLS anchor: pg sets a session GUC for the whole transaction
    // scope; MySQL has no RLS (rule 11), so there is no statement
    // here - tenant isolation is the explicit tenant_id bind on
    // every delta/audit/outbox write and the explicit tenant_id
    // predicate on every audit-chain read below.
    //
    // That makes a missing tenant MORE dangerous than in pg, not less: the
    // predicates are built from `ctx.tenant_id()`, so a tenant-plane execution
    // that arrives without one silently loses its filter instead of matching
    // zero rows. The same assertion `postgres/tx.rs` makes therefore has to be
    // made here too - deliberately duplicated, because each engine fails in a
    // different shape and there is no shared anchor statement to hang it on.
    if ctx.tenant_id().is_none() && ctx.plane != SecurityPlane::Platform {
        return Err(AppError::denied(format!(
            "unanchored transaction refused: a {}-plane execution carries no tenant, and only \
             the platform plane may run without a tenant predicate (ADR 0050 §3)",
            ctx.plane.as_str()
        )));
    }

    // Lock and validate the durable reservation in this same transaction.
    // The row lock prevents lease reclamation until this transaction either
    // commits the receipt with domain writes or rolls back all of them.
    if let Some(claim) = idempotency_claim {
        if claim.tenant_id != ctx.tenant_id() || claim.operation != plan.operation {
            return Err(AppError::denied(
                "idempotency claim does not match the verified tenant and operation",
            ));
        }
        let scope = claim
            .tenant_id
            .map(|value| *value.as_uuid())
            .unwrap_or_else(Uuid::nil);
        let row: Option<(String, String, Option<Uuid>)> = sqlx::query_as(
            r"SELECT payload_hash, status, claim_token
              FROM idempotency_keys
              WHERE tenant_scope = ? AND operation = ? AND `key` = ?
              FOR UPDATE",
        )
        .bind(scope)
        .bind(plan.operation.as_str())
        .bind(&claim.key.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| AppError::persistence(format!("MySQL idempotency claim lock: {error}")))?;
        match row {
            Some((hash, status, Some(token)))
                if hash == claim.payload_hash && status == "reserved" && token == claim.token => {}
            _ => {
                return Err(AppError::denied(
                    "MySQL idempotency reservation token is stale, expired or no longer owned by this execution",
                ));
            }
        }
    }

    // Centralized sequencing (Serialized plans): transaction-scoped
    // advisory lock keyed by tenant + plan key template (S1 locks).
    // MySQL has no transaction-scoped advisory lock: GET_LOCK is
    // session-scoped and survives COMMIT/ROLLBACK, so it is
    // released explicitly after the transaction ends (module docs).
    if plan.concurrency.strategy == ConcurrencyStrategy::Serialized && plan.transaction.required {
        let partition = ctx
            .tenant_id()
            .map(|t| t.to_string())
            .unwrap_or_else(|| "platform".into());
        let key = expand_key(
            plan.concurrency
                .serialized_key
                .as_deref()
                .unwrap_or("{operation}"),
            ctx.tenant_id(),
            &plan.operation,
        );
        let name = format!("kelson.serialized:{}", advisory_lock_key(&partition, &key));
        let acquired: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK(?, -1)")
            .bind(&name)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("advisory lock: {e}")))?;
        if acquired != Some(1) {
            return Err(AppError::persistence(format!(
                "advisory lock: GET_LOCK did not acquire (returned {acquired:?}); fail-closed"
            )));
        }
        lock_names.push(name);
    }

    let scope_paths = ctx
        .scope
        .as_ref()
        .map(|s| s.nodes.iter().map(|n| n.path.clone()).collect())
        .unwrap_or_default();

    let mut unit = MySqlUnit {
        tx,
        tenant_id: ctx.tenant_id(),
        execution_id: ctx.execution_id,
        principal_id: Some(ctx.principal.id),
        correlation_id: ctx.correlation_id,
        command: plan.operation.to_string(),
        default_stream: plan.delta.stream.clone(),
        scope_paths,
        mutations: Vec::new(),
        audits: Vec::new(),
        outbox: Vec::new(),
    };

    let result = handler(&mut unit).await?;
    guard(plan, unit.mutation_count())?;

    // DeltaStones with per-stream monotonic sequences.
    for m in unit.mutations.iter() {
        let t_delta = std::time::Instant::now();
        let stream = m
            .stream
            .clone()
            .or_else(|| unit.default_stream.clone())
            .unwrap_or_else(|| {
                StreamRef::data(
                    unit.tenant_id
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| "platform".into()),
                )
            });
        let key = stream.to_string();

        // Stream sequence (rule 10): pg does the upsert and
        // `RETURNING next_seq` in ONE statement; MySQL has no
        // RETURNING, so it is an upsert + select-back on this same
        // transaction connection. The upsert holds the row X lock
        // until COMMIT (serializing concurrent incrementers like
        // pg's ON CONFLICT), and the select-back reads our own
        // increment.
        sqlx::query(
            "INSERT INTO delta_streams (stream_key, next_seq) VALUES (?, 1)
                         ON DUPLICATE KEY UPDATE next_seq = delta_streams.next_seq + 1",
        )
        .bind(&key)
        .execute(&mut *unit.tx)
        .await
        .map_err(|e| AppError::persistence(format!("stream sequence: {e}")))?;
        let seq: i64 =
            sqlx::query_scalar("SELECT next_seq FROM delta_streams WHERE stream_key = ?")
                .bind(&key)
                .fetch_one(&mut *unit.tx)
                .await
                .map_err(|e| AppError::persistence(format!("stream sequence: {e}")))?;

        sqlx::query(
                        r"INSERT INTO delta_stones
                            (id, stream_key, sequence, resource_type, resource_id, resource_version,
                             execution_id, principal_id, tenant_id, scope_snapshot, ownership_snapshot,
                             `before`, command, after, causation_id, correlation_id, at)
                          VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    )
                    .bind(*DeltaId::new().as_uuid())
                    .bind(&key)
                    .bind(seq)
                    .bind(&m.resource_type)
                    .bind(m.resource_id)
                    .bind(m.resource_version)
                    .bind(*unit.execution_id.as_uuid())
                    .bind(unit.principal_id.map(|p| *p.as_uuid()))
                    .bind(unit.tenant_id.map(|t| *t.as_uuid()))
                    .bind(serde_json::to_value(&unit.scope_paths).unwrap_or_default())
                    .bind(serde_json::json!([]))
                    .bind(m.before.clone().unwrap_or(serde_json::Value::Null))
                    .bind(&unit.command)
                    .bind(&m.after)
                    .bind(None::<Uuid>)
                    .bind(*unit.correlation_id.as_uuid())
                    .bind(OffsetDateTime::now_utc())
                    .execute(&mut *unit.tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("delta stone: {e}")))?;
        eghil_execution::QueryTap::record(
            "mysql:delta.write",
            "INSERT delta_stones",
            t_delta.elapsed(),
        );
    }

    let deltas_written = unit.mutations.len();
    let audit_written = unit.audits.len();
    let outbox_queued = unit.outbox.len();

    // Sentinel (S5): audit hash-chaining (D-74). Each row hashes
    // prev_hash || canonical(row) inside this transaction - no side
    // channels. Segments anchor per (tenant, day); legacy rows stay
    // NULL and are skipped by verification. Chain inputs and their
    // order are byte-identical to the pg twin.
    let mut chain_prev: std::collections::HashMap<Uuid, [u8; 32]> =
        std::collections::HashMap::new();
    // MNC-021: chains this transaction has already locked (same posture as
    // the pg twin's xact-scoped locks; GET_LOCK is released by `run` after
    // the transaction ends).
    let mut chain_locked: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    for a in unit.audits.iter() {
        let t_audit = std::time::Instant::now();
        let at = truncate_to_micros(OffsetDateTime::now_utc());
        let tenant_uuid = unit.tenant_id.map(|t| *t.as_uuid());
        let tenant_str = unit.tenant_id.map(|t| t.to_string());
        let principal_str = unit.principal_id.map(|p| p.to_string());
        let day = at.date().to_string();
        let chain_id = eghil_integrity::chain_id_for(tenant_str.as_deref(), &day);

        if chain_locked.insert(chain_id) {
            let lock_key = format!("{}:{chain_id}", tenant_str.as_deref().unwrap_or("platform"));
            let name = format!(
                "kelson.audit-chain:{}",
                advisory_lock_key("audit-chain", &lock_key)
            );
            let acquired: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK(?, -1)")
                .bind(&name)
                .fetch_one(&mut *unit.tx)
                .await
                .map_err(|e| AppError::persistence(format!("audit chain lock: {e}")))?;
            if acquired != Some(1) {
                return Err(AppError::persistence(format!(
                    "audit chain lock: GET_LOCK did not acquire (returned {acquired:?}); fail-closed"
                )));
            }
            lock_names.push(name);
        }

        let prev_hash: [u8; 32] = match chain_prev.get(&chain_id) {
            Some(h) => *h,
            None => {
                let fetched: Option<Vec<u8>> = match tenant_uuid {
                    Some(tid) => sqlx::query_scalar(
                        "SELECT chain_hash FROM audit_records
                                          WHERE tenant_id = ? AND chain_id = ?
                                            AND chain_hash IS NOT NULL
                                          ORDER BY at DESC, id DESC LIMIT 1",
                    )
                    .bind(tid)
                    .bind(chain_id)
                    .fetch_optional(&mut *unit.tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("audit chain: {e}")))?,
                    None => sqlx::query_scalar(
                        "SELECT chain_hash FROM audit_records
                                          WHERE tenant_id IS NULL AND chain_id = ?
                                            AND chain_hash IS NOT NULL
                                          ORDER BY at DESC, id DESC LIMIT 1",
                    )
                    .bind(chain_id)
                    .fetch_optional(&mut *unit.tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("audit chain: {e}")))?,
                };
                fetched
                    .and_then(|b| b.try_into().ok())
                    .unwrap_or(eghil_integrity::GENESIS_HASH)
            }
        };

        let outcome_str = format!("{:?}", a.outcome);
        let merged_detail = serde_json::json!({ "detail": a.detail, "outcome": outcome_str });
        let at_iso = at
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| AppError::persistence(format!("audit chain time: {e}")))?;
        let canonical = eghil_integrity::canonical_audit_row(
            tenant_str.as_deref(),
            principal_str.as_deref(),
            &a.action,
            &a.resource,
            &a.authority,
            &merged_detail,
            &at_iso,
        );
        let chain_hash = eghil_integrity::audit_hash(&prev_hash, &canonical);

        sqlx::query(
                        r"INSERT INTO audit_records
                            (id, execution_id, tenant_id, principal_id, action, resource, authority, outcome, detail, at, chain_id, prev_hash, chain_hash)
                          VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    )
                    .bind(Uuid::now_v7())
                    .bind(*unit.execution_id.as_uuid())
                    .bind(tenant_uuid)
                    .bind(unit.principal_id.map(|p| *p.as_uuid()))
                    .bind(&a.action)
                    .bind(&a.resource)
                    .bind(&a.authority)
                    .bind(&outcome_str)
                    .bind(&a.detail)
                    .bind(at)
                    .bind(chain_id)
                    .bind(prev_hash.to_vec())
                    .bind(chain_hash.to_vec())
                    .execute(&mut *unit.tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("audit: {e}")))?;
        chain_prev.insert(chain_id, chain_hash);
        eghil_execution::QueryTap::record(
            "mysql:audit.write",
            "INSERT audit_records",
            t_audit.elapsed(),
        );
    }

    if !unit.outbox.is_empty() {
        let t_outbox = std::time::Instant::now();
        // Canonical cutover: domain mutations and durable KF-04 outbox
        // rows commit on this same transaction. Do not dual-write the
        // legacy `outbox` table; two relays would double-deliver.
        let records = unit
            .outbox
            .iter()
            .map(|message| {
                let key =
                    eghil_event::idempotency_key(&message.event, unit.tenant_id, &message.payload);
                OutboxRecord::new(
                    key.0,
                    unit.tenant_id.map(|tenant| tenant.to_string()),
                    message.event.clone(),
                    message.payload.clone(),
                    0,
                )
                .with_topic(message.topic.clone())
            })
            .collect();
        outbox_storage
            .enqueue_batch_in_transaction_scoped(
                &mut unit.tx,
                records,
                unit.tenant_id.map(|tenant| *tenant.as_uuid()),
            )
            .await
            .map_err(|error| AppError::persistence(format!("durable outbox append: {error}")))?;
        eghil_execution::QueryTap::record(
            "mysql:outbox.write",
            "INSERT platform_outbox batch",
            t_outbox.elapsed(),
        );
    }

    if let Some(claim) = idempotency_claim {
        let scope = claim
            .tenant_id
            .map(|value| *value.as_uuid())
            .unwrap_or_else(Uuid::nil);
        let updated = sqlx::query(
            r"UPDATE idempotency_keys
              SET status = 'completed', result = ?,
                  claim_token = NULL, lease_expires_at = NULL
              WHERE tenant_scope = ? AND operation = ? AND `key` = ?
                AND payload_hash = ? AND claim_token = ? AND status = 'reserved'",
        )
        .bind(result.clone())
        .bind(scope)
        .bind(claim.operation.as_str())
        .bind(&claim.key.0)
        .bind(&claim.payload_hash)
        .bind(claim.token)
        .execute(&mut *unit.tx)
        .await
        .map_err(|error| {
            AppError::persistence(format!("MySQL idempotency receipt completion: {error}"))
        })?;
        if updated.rows_affected() != 1 {
            return Err(AppError::denied(
                "MySQL idempotency reservation lost ownership before transaction commit",
            ));
        }
        eghil_execution::QueryTap::record(
            "mysql:idempotency.complete",
            "UPDATE idempotency_keys",
            std::time::Duration::ZERO,
        );
    }

    let t_commit = std::time::Instant::now();
    // Final fenced renewal/reauthorization after all staged writes and before
    // MySQL makes this transaction visible.
    permit.ensure_active().await?;
    unit.tx
        .commit()
        .await
        .map_err(|e| AppError::persistence(format!("commit: {e}")))?;
    eghil_execution::QueryTap::record("mysql:tx.commit", "COMMIT", t_commit.elapsed());

    Ok(RunOutcome {
        result,
        receipt: CommitReceipt {
            deltas_written,
            audit_written,
            outbox_queued,
            replayed: false,
        },
    })
}
/// Truncate to microsecond precision so the canonical RFC3339 string survives
/// the `DATETIME(6)` roundtrip unchanged (S5 audit chain contract).
fn truncate_to_micros(at: OffsetDateTime) -> OffsetDateTime {
    let micros = at.unix_timestamp_nanos() / 1_000;
    OffsetDateTime::from_unix_timestamp_nanos(micros * 1_000).unwrap_or(at)
}
