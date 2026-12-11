//! PostgreSQL execution backend: BEGIN → SET LOCAL kelson.tenant_id → handler →
//! guards → DeltaStone + Audit + Outbox writes → COMMIT (one transaction, D-53).

use super::outbox_storage::PgOutboxStorage;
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
use sqlx::postgres::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// Apply plan-driven transaction options (S1): isolation before any statement,
/// then the statement budget from `plan.timeout_secs`.
async fn apply_tx_options(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    opts: &TxOptions,
) -> Result<(), AppError> {
    match opts.isolation {
        IsolationLevel::Serializable => {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut **tx)
                .await
                .map_err(|e| AppError::persistence(format!("isolation: {e}")))?;
        }
        IsolationLevel::RepeatableRead => {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
                .execute(&mut **tx)
                .await
                .map_err(|e| AppError::persistence(format!("isolation: {e}")))?;
        }
        IsolationLevel::ReadCommitted => {} // postgres default
    }
    if opts.readonly {
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut **tx)
            .await
            .map_err(|e| AppError::persistence(format!("readonly: {e}")))?;
    }
    if let Some(ms) = opts.statement_timeout_ms {
        sqlx::query(&format!("SET LOCAL statement_timeout = {ms}"))
            .execute(&mut **tx)
            .await
            .map_err(|e| AppError::persistence(format!("statement_timeout: {e}")))?;
    }
    Ok(())
}

struct PgUnit<'c> {
    tx: sqlx::Transaction<'c, sqlx::Postgres>,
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

impl ExecutionUnit for PgUnit<'_> {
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

pub struct PostgresBackend {
    pool: PgPool,
    outbox_storage: PgOutboxStorage,
}

impl PostgresBackend {
    pub fn new(pool: PgPool) -> Self {
        let outbox_storage = PgOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform)
            .expect("platform outbox scope is valid");
        Self {
            pool,
            outbox_storage,
        }
    }
}

impl ExecutionBackend for PostgresBackend {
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
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| AppError::persistence(format!("begin: {e}")))?;
            eghil_execution::QueryTap::record("pg:tx.begin", "BEGIN", t_begin.elapsed());

            // Plan-driven transaction options (S1): isolation + statement budget.
            // MNC-021: never READ ONLY. A read-profile execution appends its
            // audit rows in this same transaction (a PHI read is audited), and
            // `SET TRANSACTION READ ONLY` refuses those INSERTs — every
            // audited read would fail closed. The handler's "no writes" rule
            // is enforced by the unit guard (READ_MUTATED); the audit append
            // is the framework's own, deliberate write.
            let opts = TxOptions::from_plan_fields(
                plan.concurrency.strategy == ConcurrencyStrategy::Serialized,
                plan.timeout_secs,
                false,
            );
            apply_tx_options(&mut tx, &opts).await?;

            // The signed host attestation is the source of tenant authority.
            // The DB session's login-principal map is then compared to it; the
            // transaction GUC is only a consistency hint and cannot widen RLS.
            let tenant_id = if ctx.plane == SecurityPlane::Tenant {
                Some(ctx.ensure_verified_tenant()?)
            } else {
                if ctx.tenant_id().is_some() {
                    return Err(AppError::denied(
                        "platform execution cannot carry tenant-plane authority",
                    ));
                }
                None
            };
            if let Some(tenant) = tenant_id {
                let db_tenant: Option<String> =
                    sqlx::query_scalar("SELECT public.eghil_session_tenant()::text")
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(|e| {
                            AppError::persistence(format!("tenant principal binding lookup: {e}"))
                        })?;
                if db_tenant.as_deref() != Some(tenant.to_string().as_str()) {
                    return Err(AppError::denied(
                        "authenticated database principal is not bound to the execution tenant",
                    ));
                }
                sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
                    .bind(tenant.to_string())
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("set tenant guc: {e}")))?;
            } else {
                let database_role: String = sqlx::query_scalar("SELECT current_user::text")
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("platform role lookup: {e}")))?;
                if database_role != "eghil_platform" {
                    return Err(AppError::denied(
                        "platform-plane execution requires the dedicated eghil_platform database role",
                    ));
                }
            }

            // Claim the durable idempotency row in this transaction before
            // handler execution. FOR UPDATE serializes stale-lease recovery
            // against the owner that is currently executing business work.
            if let Some(claim) = idempotency_claim {
                if claim.tenant_id != tenant_id || claim.operation != plan.operation {
                    return Err(AppError::denied(
                        "idempotency claim does not match the verified tenant and operation",
                    ));
                }
                let scope = tenant_id
                    .map(|value| *value.as_uuid())
                    .unwrap_or_else(Uuid::nil);
                let row: Option<(String, String, Option<Uuid>)> = sqlx::query_as(
                    r"SELECT payload_hash, status, claim_token
                      FROM idempotency_keys
                      WHERE tenant_scope = $1 AND operation = $2 AND key = $3
                      FOR UPDATE",
                )
                .bind(scope)
                .bind(plan.operation.as_str())
                .bind(&claim.key.0)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|error| {
                    AppError::persistence(format!("idempotency claim lock: {error}"))
                })?;
                match row {
                    Some((hash, status, Some(token)))
                        if hash == claim.payload_hash
                            && status == "reserved"
                            && token == claim.token => {}
                    _ => {
                        return Err(AppError::denied(
                            "idempotency reservation token is stale, expired or no longer owned by this execution",
                        ));
                    }
                }
            }

            // Centralized sequencing (Serialized plans): transaction-scoped
            // advisory lock keyed by tenant + plan key template (S1 locks).
            if plan.concurrency.strategy == ConcurrencyStrategy::Serialized
                && plan.transaction.required
            {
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
                sqlx::query("SELECT pg_advisory_xact_lock($1)")
                    .bind(advisory_lock_key(&partition, &key))
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| AppError::persistence(format!("advisory lock: {e}")))?;
            }

            let scope_paths = ctx
                .scope
                .as_ref()
                .map(|s| s.nodes.iter().map(|n| n.path.clone()).collect())
                .unwrap_or_default();

            let mut unit = PgUnit {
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
                let seq: i64 = sqlx::query_scalar(
                    "INSERT INTO delta_streams (stream_key, next_seq) VALUES ($1, 1)
                     ON CONFLICT (stream_key) DO UPDATE SET next_seq = delta_streams.next_seq + 1
                     RETURNING next_seq",
                )
                .bind(&key)
                .fetch_one(&mut *unit.tx)
                .await
                .map_err(|e| AppError::persistence(format!("stream sequence: {e}")))?;

                sqlx::query(
                    r"INSERT INTO delta_stones
                        (id, stream_key, sequence, resource_type, resource_id, resource_version,
                         execution_id, principal_id, tenant_id, scope_snapshot, ownership_snapshot,
                         before, command, after, causation_id, correlation_id, at)
                      VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)",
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
                    "pg:delta.write",
                    "INSERT delta_stones",
                    t_delta.elapsed(),
                );
            }

            let deltas_written = unit.mutations.len();
            let audit_written = unit.audits.len();
            let outbox_queued = unit.outbox.len();

            // Sentinel (S5): audit hash-chaining (D-74). Each row hashes
            // prev_hash || canonical(row) inside this transaction — no side
            // channels. Segments anchor per (tenant, day); legacy rows stay
            // NULL and are skipped by verification.
            let mut chain_prev: std::collections::HashMap<Uuid, [u8; 32]> =
                std::collections::HashMap::new();
            // MNC-021: chains this transaction has already locked. Reads
            // append to the same chain as writes now, so concurrent requests
            // that both read the tail and hash onto it would fork the chain;
            // the per-chain xact-scoped advisory lock makes that
            // read-modify-write atomic and releases at COMMIT/ROLLBACK.
            let mut chain_locked: std::collections::HashSet<Uuid> =
                std::collections::HashSet::new();
            for a in unit.audits.iter() {
                let t_audit = std::time::Instant::now();
                let at = truncate_to_micros(OffsetDateTime::now_utc());
                let tenant_uuid = unit.tenant_id.map(|t| *t.as_uuid());
                let tenant_str = unit.tenant_id.map(|t| t.to_string());
                let principal_str = unit.principal_id.map(|p| p.to_string());
                let day = at.date().to_string();
                let chain_id = eghil_integrity::chain_id_for(tenant_str.as_deref(), &day);

                if chain_locked.insert(chain_id) {
                    let lock_key =
                        format!("{}:{chain_id}", tenant_str.as_deref().unwrap_or("platform"));
                    sqlx::query("SELECT pg_advisory_xact_lock($1)")
                        .bind(advisory_lock_key("audit-chain", &lock_key))
                        .execute(&mut *unit.tx)
                        .await
                        .map_err(|e| AppError::persistence(format!("audit chain lock: {e}")))?;
                }

                let prev_hash: [u8; 32] = match chain_prev.get(&chain_id) {
                    Some(h) => *h,
                    None => {
                        let fetched: Option<Vec<u8>> = match tenant_uuid {
                            Some(tid) => sqlx::query_scalar(
                                "SELECT chain_hash FROM audit_records
                                      WHERE tenant_id = $1 AND chain_id = $2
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
                                      WHERE tenant_id IS NULL AND chain_id = $1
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
                let merged_detail =
                    serde_json::json!({ "detail": a.detail, "outcome": outcome_str });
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
                      VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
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
                    "pg:audit.write",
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
                        let key = eghil_event::idempotency_key(
                            &message.event,
                            unit.tenant_id,
                            &message.payload,
                        );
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
                self.outbox_storage
                    .enqueue_batch_in_transaction_scoped(
                        &mut unit.tx,
                        records,
                        unit.tenant_id.map(|tenant| *tenant.as_uuid()),
                    )
                    .await
                    .map_err(|error| {
                        AppError::persistence(format!("durable outbox append: {error}"))
                    })?;
                eghil_execution::QueryTap::record(
                    "pg:outbox.write",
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
                      SET status = 'completed', result = $1,
                          claim_token = NULL, lease_expires_at = NULL
                      WHERE tenant_scope = $2 AND operation = $3 AND key = $4
                        AND payload_hash = $5 AND claim_token = $6 AND status = 'reserved'",
                )
                .bind(&result)
                .bind(scope)
                .bind(claim.operation.as_str())
                .bind(&claim.key.0)
                .bind(&claim.payload_hash)
                .bind(claim.token)
                .execute(&mut *unit.tx)
                .await
                .map_err(|error| {
                    AppError::persistence(format!("idempotency receipt completion: {error}"))
                })?;
                if updated.rows_affected() != 1 {
                    return Err(AppError::denied(
                        "idempotency reservation lost ownership before transaction commit",
                    ));
                }
                eghil_execution::QueryTap::record(
                    "pg:idempotency.complete",
                    "UPDATE idempotency_keys",
                    std::time::Duration::ZERO,
                );
            }

            let t_commit = std::time::Instant::now();
            // The claim lease is renewed/re-authorized after handler execution
            // and all staged writes, at the last safe point before COMMIT.
            permit.ensure_active().await?;
            unit.tx
                .commit()
                .await
                .map_err(|e| AppError::persistence(format!("commit: {e}")))?;
            eghil_execution::QueryTap::record("pg:tx.commit", "COMMIT", t_commit.elapsed());

            Ok(RunOutcome {
                result,
                receipt: CommitReceipt {
                    deltas_written,
                    audit_written,
                    outbox_queued,
                    replayed: false,
                },
            })
        })
    }
}
/// Truncate to microsecond precision so the canonical RFC3339 string survives
/// the Postgres `timestamptz` roundtrip unchanged (S5 audit chain contract).
fn truncate_to_micros(at: OffsetDateTime) -> OffsetDateTime {
    let micros = at.unix_timestamp_nanos() / 1_000;
    OffsetDateTime::from_unix_timestamp_nanos(micros * 1_000).unwrap_or(at)
}
