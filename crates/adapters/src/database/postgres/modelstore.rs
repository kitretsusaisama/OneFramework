//! Durable model store on PostgreSQL (S8 C3/B-04/B-05): implements the
//! kelson-models `ModelStore` port by compiling records/filters through the
//! typed query builders and executing them here. Tenant isolation is applied
//! on EVERY path (`tenant_scope`); soft deletes honor `ModelDef::soft_deletes`.

use keel_foundation::{codes, AppError, ErrorCategory, Retryability, Severity, TenantId};
use keel_models::store::{
    require_write_filters, validate_aggregate, validate_counter, validate_list_opts,
};
use keel_models::{
    json_value_to_bind, record_to_columns_for, ExistsFilter, FieldFilter, FieldType, FilterOp,
    ListOpts, ModelDef, ModelStore, Record,
};
use keel_query::select::{Direction, Ident, Operator, SqlCondition};
use keel_query::{
    CompiledSelect, CompiledWrite, ConflictPolicy, Delete, Insert, Select, Update, Value as Bind,
};
use serde_json::Value as Json;
use sqlx::postgres::{PgArguments, PgPool, PgRow};
use sqlx::{Column, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::bridge::block_on;

/// Hard execution budget for the tenant-scoped raw-query escape hatch.
/// Rich reporting queries must use a separate, governed analytics surface.
const MAX_RAW_QUERY_ROWS: u64 = 500;
const MAX_RAW_QUERY_OFFSET: u64 = 10_000;

pub struct PgModelStore {
    /// The primary pool: every write, and every read that must be fresh.
    pool: PgPool,
    /// An optional **read replica** pool. It serves ONLY the reads that opt in
    /// (`ListOpts::replica_ok`); without the opt-in every read stays on the
    /// primary, so a read that follows a write still sees it.
    read_pool: Option<PgPool>,
}

impl PgModelStore {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            read_pool: None,
        }
    }

    /// Attach a read replica. Reads that opt in (`ListOpts::replica_ok`) are
    /// served from this pool; everything else stays on the primary.
    pub fn with_read_pool(mut self, pool: PgPool) -> Self {
        self.read_pool = Some(pool);
        self
    }

    /// Begin a transaction-bound model session. PostgreSQL tenant authority is
    /// established with transaction-local `set_config` and remains attached
    /// to the same connection until commit/rollback. Use this API for
    /// read-modify-write operations that rely on `FOR UPDATE`.
    pub async fn begin_transaction(
        &self,
        tenant: Option<TenantId>,
    ) -> Result<PgModelTransaction, AppError> {
        let mut tx = self.pool.begin().await.map_err(pg)?;
        set_tenant_context(&mut tx, tenant).await?;
        Ok(PgModelTransaction {
            tx: Some(tx),
            tenant,
            locked_rows: std::collections::HashSet::new(),
            identity_map: std::collections::HashMap::new(),
        })
    }

    /// The pool a read must use: the replica only for an explicitly
    /// replica-eligible read, the primary otherwise.
    fn pool_for_read(&self, opts: &ListOpts) -> &PgPool {
        match (&self.read_pool, opts.replica_ok) {
            (Some(read), true) => read,
            _ => &self.pool,
        }
    }
}

fn pg(e: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("model store: {e}"))
}

/// MNC-011: the write arbiter. A unique-key collision (pg `23505`) is not a
/// platform fault - it is the database settling a contention the application
/// could not see, so it answers CONFLICT (409, not retryable) and the schema
/// detail stays in `internal`. The appointments slot guard is the case this
/// exists for: the probe and the insert are two statements, and whoever loses
/// the race must be told "taken", not "storage error".
fn write_error(e: sqlx::Error) -> AppError {
    if matches!(
        &e,
        sqlx::Error::Database(db) if db.is_unique_violation()
    ) {
        let mut conflict = AppError::new(
            codes::CONFLICT,
            ErrorCategory::Conflict,
            Severity::Low,
            Retryability::NotRetryable,
            "a concurrent write already holds a unique key on this table",
        );
        conflict.internal = Some(format!("model store: {e}"));
        return conflict;
    }
    pg(e)
}

fn ident(name: &str) -> Result<Ident, AppError> {
    Ident::new(name.to_string())
}

fn bind_params<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, PgArguments>,
    params: &'q [Bind],
) -> sqlx::query::Query<'q, sqlx::Postgres, PgArguments> {
    for param in params {
        query = match param {
            Bind::Null => query.bind(None::<String>),
            Bind::Bool(b) => query.bind(b),
            Bind::Int(i) => query.bind(i),
            Bind::Float(f) => query.bind(f),
            Bind::Text(t) => query.bind(t),
            Bind::Uuid(u) => query.bind(u),
            Bind::Timestamp(ts) => query.bind(ts),
            Bind::Json(j) => query.bind(j),
        };
    }
    query
}

/// Map one row into the canonical Record encoding using the model's field
/// types (framework timestamp columns are typed by convention).
fn row_to_record(row: &PgRow, model: &ModelDef) -> Result<Record, AppError> {
    let mut record = Record::new();
    for column in row.columns() {
        let name = column.name();
        let value = decode_column(row, name, model)?;
        record.insert(name.to_string(), value);
    }
    Ok(record)
}

fn decode_column(row: &PgRow, name: &str, model: &ModelDef) -> Result<Json, AppError> {
    let column_type = model
        .field_named(name)
        .map(|f| f.field_type.clone())
        .unwrap_or_else(|| match name {
            "id" | "tenant_id" => FieldType::Uuid,
            "created_at" | "updated_at" | "deleted_at" => FieldType::Timestamp,
            "version" => FieldType::Int64,
            _ => FieldType::Text,
        });
    Ok(match column_type {
        FieldType::Uuid => {
            let v: Option<Uuid> = row.try_get(name).map_err(pg)?;
            v.map(|u| Json::String(u.to_string())).unwrap_or(Json::Null)
        }
        FieldType::Bool => {
            let v: Option<bool> = row.try_get(name).map_err(pg)?;
            v.map(Json::Bool).unwrap_or(Json::Null)
        }
        FieldType::Int32 => {
            let v: Option<i32> = row.try_get(name).map_err(pg)?;
            v.map(|i| Json::from(i64::from(i))).unwrap_or(Json::Null)
        }
        FieldType::Int64 => {
            let v: Option<i64> = row.try_get(name).map_err(pg)?;
            v.map(Json::from).unwrap_or(Json::Null)
        }
        FieldType::Float | FieldType::Decimal => {
            let v: Option<f64> = row.try_get(name).map_err(pg)?;
            v.map(Json::from).unwrap_or(Json::Null)
        }
        FieldType::Text | FieldType::TextLarge | FieldType::Date | FieldType::Enum { .. } => {
            let v: Option<String> = row.try_get(name).map_err(pg)?;
            v.map(Json::String).unwrap_or(Json::Null)
        }
        FieldType::Timestamp => {
            let v: Option<OffsetDateTime> = row.try_get(name).map_err(pg)?;
            match v {
                Some(ts) => Json::String(
                    ts.format(&time::format_description::well_known::Rfc3339)
                        .map_err(pg)?,
                ),
                None => Json::Null,
            }
        }
        FieldType::Json => {
            let v: Option<Json> = row.try_get(name).map_err(pg)?;
            v.unwrap_or(Json::Null)
        }
    })
}

/// Single aggregate result value (column 0) in the canonical JSON encoding.
/// COUNT/SUM/AVG come back as int8, float8, or numeric depending on the
/// input column type, so numeric decoding sniffs int first, then float.
fn decode_aggregate(row: &PgRow, field_type: Option<&FieldType>) -> Result<Json, AppError> {
    // NULL aggregate (empty match set): Option<T> short-circuits on NULL.
    if let Ok(None) = row.try_get::<Option<i64>, _>(0) {
        return Ok(Json::Null);
    }
    match field_type {
        Some(FieldType::Int32 | FieldType::Int64) => {
            if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(0) {
                return Ok(Json::from(v));
            }
            match row.try_get::<Option<f64>, _>(0) {
                Ok(Some(v)) => Ok(Json::from(v)),
                Ok(None) => Ok(Json::Null),
                Err(e) => Err(pg(e)),
            }
        }
        Some(FieldType::Float | FieldType::Decimal) => {
            if let Ok(Some(v)) = row.try_get::<Option<f64>, _>(0) {
                return Ok(Json::from(v));
            }
            match row.try_get::<Option<i64>, _>(0) {
                Ok(Some(v)) => Ok(Json::from(v)),
                Ok(None) => Ok(Json::Null),
                Err(e) => Err(pg(e)),
            }
        }
        Some(field_type) => decode_typed_value(row, field_type),
        // COUNT(*): int8.
        None => match row.try_get::<Option<i64>, _>(0) {
            Ok(Some(v)) => Ok(Json::from(v)),
            Ok(None) => Ok(Json::Null),
            Err(e) => Err(pg(e)),
        },
    }
}

/// Typed single-value decode (column 0) for MIN/MAX aggregate results —
/// mirrors [`decode_column`]'s encoding for the field's type.
fn decode_typed_value(row: &PgRow, field_type: &FieldType) -> Result<Json, AppError> {
    Ok(match field_type {
        FieldType::Uuid => {
            let v: Option<Uuid> = row.try_get(0).map_err(pg)?;
            v.map(|u| Json::String(u.to_string())).unwrap_or(Json::Null)
        }
        FieldType::Bool => {
            let v: Option<bool> = row.try_get(0).map_err(pg)?;
            v.map(Json::Bool).unwrap_or(Json::Null)
        }
        FieldType::Int32 => {
            let v: Option<i32> = row.try_get(0).map_err(pg)?;
            v.map(|i| Json::from(i64::from(i))).unwrap_or(Json::Null)
        }
        FieldType::Int64 => {
            let v: Option<i64> = row.try_get(0).map_err(pg)?;
            v.map(Json::from).unwrap_or(Json::Null)
        }
        FieldType::Float | FieldType::Decimal => {
            let v: Option<f64> = row.try_get(0).map_err(pg)?;
            v.map(Json::from).unwrap_or(Json::Null)
        }
        FieldType::Text | FieldType::TextLarge | FieldType::Date | FieldType::Enum { .. } => {
            let v: Option<String> = row.try_get(0).map_err(pg)?;
            v.map(Json::String).unwrap_or(Json::Null)
        }
        FieldType::Timestamp => {
            let v: Option<OffsetDateTime> = row.try_get(0).map_err(pg)?;
            match v {
                Some(ts) => Json::String(
                    ts.format(&time::format_description::well_known::Rfc3339)
                        .map_err(pg)?,
                ),
                None => Json::Null,
            }
        }
        FieldType::Json => {
            let v: Option<Json> = row.try_get(0).map_err(pg)?;
            v.unwrap_or(Json::Null)
        }
    })
}

/// Semantic filter -> typed WHERE condition. `model` types the bind when the
/// field is declared on it; `None` (conditions inside an existence subquery,
/// whose model the store never sees) falls back to untyped JSON bind
/// detection (uuid/timestamp/number strings).
fn filter_condition(
    model: Option<&ModelDef>,
    filter: &FieldFilter,
) -> Result<SqlCondition, AppError> {
    let FieldFilter::Cmp { field, op, value } = filter else {
        return Err(AppError::validation(
            "existence filters compose through base_select, never as a bare condition",
        ));
    };
    let column = ident(field)?;
    let field_def = model.and_then(|m| m.field_named(field));
    let bind_of = |value: &Json| -> Result<Bind, AppError> {
        match field_def {
            Some(f) => keel_models::json_to_bind(value, f),
            None => json_value_to_bind(value),
        }
    };
    Ok(match op {
        FilterOp::Eq => SqlCondition {
            column,
            operator: Operator::Eq,
            values: vec![bind_of(value)?],
        },
        FilterOp::Ne => SqlCondition {
            column,
            operator: Operator::Ne,
            values: vec![bind_of(value)?],
        },
        FilterOp::In => {
            let list = value
                .as_array()
                .ok_or_else(|| AppError::validation("IN filter needs an array value"))?;
            if list.is_empty() {
                return Err(AppError::validation("IN filter needs at least one value"));
            }
            let mut values = Vec::with_capacity(list.len());
            for item in list {
                values.push(bind_of(item)?);
            }
            SqlCondition {
                column,
                operator: Operator::In,
                values,
            }
        }
        FilterOp::IsNull => SqlCondition {
            column,
            operator: Operator::IsNull,
            values: Vec::new(),
        },
        FilterOp::NotNull => SqlCondition {
            column,
            operator: Operator::NotNull,
            values: Vec::new(),
        },
        // Range terms (Wave 3 Phase 6): bind through the declared field type
        // like Eq; the SQL operator does the ordering (timestamps compare
        // chronologically, text lexicographically).
        FilterOp::Lt => SqlCondition {
            column,
            operator: Operator::Lt,
            values: vec![bind_of(value)?],
        },
        FilterOp::LtEq => SqlCondition {
            column,
            operator: Operator::LtEq,
            values: vec![bind_of(value)?],
        },
        FilterOp::Gt => SqlCondition {
            column,
            operator: Operator::Gt,
            values: vec![bind_of(value)?],
        },
        FilterOp::GtEq => SqlCondition {
            column,
            operator: Operator::GtEq,
            values: vec![bind_of(value)?],
        },
    })
}

/// Base SELECT for a model list: tenant scope + soft-delete veil (unless
/// `include_deleted`) + filters.
fn base_select(
    model: &ModelDef,
    tenant: Option<TenantId>,
    filters: &[FieldFilter],
    include_deleted: bool,
) -> Result<Select, AppError> {
    let table = ident(&model.table)?;
    let mut select = Select::from_table(table);
    if model.tenant_scoped {
        if let Some(t) = tenant {
            select = select.tenant_scope(ident("tenant_id")?, t);
        } else {
            // Tenant-scoped model without a tenant: match nothing.
            select = select.where_eq(ident("tenant_id")?, Bind::Null);
        }
    }
    if model.soft_deletes && !include_deleted {
        select = select.where_null(ident("deleted_at")?);
    }
    push_filters(select, model, tenant, filters)
}

/// Apply the **cursor** (keyset) anchor of a list to a SELECT: the page
/// starts *after* the anchor, so a concurrent insert cannot shift the window
/// the way OFFSET does. A descending sort flips the comparison.
///
/// The anchor is applied to the page query AND to the COUNT query, so `total`
/// is the size of the window that is left.
fn apply_keyset(select: Select, model: &ModelDef, opts: &ListOpts) -> Result<Select, AppError> {
    let Some(after) = &opts.after else {
        return Ok(select);
    };
    let (columns, values) = keel_models::keyset_predicate(model, after)?;
    let operator = match opts.sort.as_ref().map(|(_, d)| *d) {
        Some(true) => Operator::Lt,
        _ => Operator::Gt,
    };
    Ok(select.where_row_cmp(columns, operator, values))
}

/// Append the filter list as WHERE clauses. Every filter is prepared into a
/// clause pusher first (Ident/bind errors surface outside the group
/// closure); a list containing an OR-tagged existence term wraps in ONE
/// parenthesized group so OR can never escape the tenant/soft-delete scope
/// ahead of it — `tenant AND (a OR EXISTS (...))`.
fn push_filters(
    select: Select,
    model: &ModelDef,
    tenant: Option<TenantId>,
    filters: &[FieldFilter],
) -> Result<Select, AppError> {
    let pushers: Vec<Box<dyn FnOnce(Select) -> Select>> = filters
        .iter()
        .map(
            |filter| -> Result<Box<dyn FnOnce(Select) -> Select>, AppError> {
                match filter {
                    FieldFilter::Cmp { .. } => {
                        let cond = filter_condition(Some(model), filter)?;
                        Ok(Box::new(move |select| match cond.operator {
                            Operator::In => select.where_in(cond.column, cond.values),
                            Operator::IsNull => select.where_null(cond.column),
                            Operator::NotNull => select.where_not_null(cond.column),
                            other => select.where_op(
                                cond.column,
                                other,
                                cond.values.into_iter().next().unwrap_or(Bind::Null),
                            ),
                        }))
                    }
                    FieldFilter::Exists(ex) => {
                        let sub = exists_select(tenant, ex)?;
                        let (negated, or) = (ex.negated, ex.or);
                        Ok(Box::new(move |select| match (negated, or) {
                            (false, false) => select.where_exists(sub),
                            (true, false) => select.where_not_exists(sub),
                            (false, true) => select.or_where_exists(sub),
                            (true, true) => select.or_where_not_exists(sub),
                        }))
                    }
                }
            },
        )
        .collect::<Result<_, _>>()?;
    let has_or = filters
        .iter()
        .any(|f| matches!(f, FieldFilter::Exists(ex) if ex.or));
    if has_or {
        Ok(select.group(move |inner| pushers.into_iter().fold(inner, |acc, push| push(acc))))
    } else {
        Ok(pushers.into_iter().fold(select, |acc, push| push(acc)))
    }
}

/// The correlated subquery for an existence term: sub table + tenant scope +
/// soft veil + key correlation + field conditions.
fn exists_select(tenant: Option<TenantId>, ex: &ExistsFilter) -> Result<Select, AppError> {
    if ex
        .filters
        .iter()
        .any(|f| matches!(f, FieldFilter::Exists(_)))
    {
        return Err(AppError::validation(
            "relation filters cannot nest inside a relation filter (not supported)",
        ));
    }
    let mut sub = Select::from_table(ident(&ex.sub_table)?);
    if ex.sub_tenant_scoped {
        if let Some(t) = tenant {
            sub = sub.tenant_scope(ident("tenant_id")?, t);
        } else {
            sub = sub.where_eq(ident("tenant_id")?, Bind::Null);
        }
    }
    if ex.sub_soft_deletes {
        sub = sub.where_null(ident("deleted_at")?);
    }
    sub = sub.where_column(
        ident(&format!("{}.{}", ex.sub_table, ex.sub_key))?,
        ident(&format!("{}.{}", ex.outer_table, ex.outer_key))?,
    );
    for filter in &ex.filters {
        let cond = filter_condition(None, filter)?;
        sub = match cond.operator {
            Operator::In => sub.where_in(cond.column, cond.values),
            Operator::IsNull => sub.where_null(cond.column),
            Operator::NotNull => sub.where_not_null(cond.column),
            other => sub.where_op(
                cond.column,
                other,
                cond.values.into_iter().next().unwrap_or(Bind::Null),
            ),
        };
    }
    Ok(sub)
}

async fn set_tenant_context(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Option<TenantId>,
) -> Result<(), AppError> {
    // Transaction-local, parameterized and explicitly cleared for platform
    // or missing-tenant calls. This prevents a pooled connection's previous
    // session value from becoming another request's authority.
    let value = tenant
        .map(|tenant| tenant.as_uuid().to_string())
        .unwrap_or_default();
    sqlx::query("SELECT set_config('kelson.tenant_id', $1, true)")
        .bind(value)
        .execute(&mut **tx)
        .await
        .map_err(pg)?;
    Ok(())
}

fn fetch_rows(
    pool: &PgPool,
    compiled: &CompiledSelect,
    tenant: Option<TenantId>,
) -> Result<Vec<PgRow>, AppError> {
    let sql = compiled.sql.clone();
    let params = compiled.params.clone();
    let pool = pool.clone();
    block_on(async move {
        let mut tx = pool.begin().await.map_err(pg)?;
        set_tenant_context(&mut tx, tenant).await?;
        let query = bind_params(sqlx::query(&sql), &params);
        let rows = query.fetch_all(&mut *tx).await.map_err(pg)?;
        tx.commit().await.map_err(pg)?;
        Ok(rows)
    })
}

/// Execute a write compiled by the typed builders; returns RETURNING rows.
/// Tenant authority and the write share one transaction/connection.
fn write_rows(
    pool: &PgPool,
    compiled: &CompiledWrite,
    tenant: Option<TenantId>,
) -> Result<Vec<PgRow>, AppError> {
    let sql = if compiled.sql.contains(" RETURNING ") {
        compiled.sql.clone()
    } else {
        format!("{} RETURNING *", compiled.sql)
    };
    let params = compiled.params.clone();
    let pool = pool.clone();
    block_on(async move {
        let mut tx = pool.begin().await.map_err(pg)?;
        set_tenant_context(&mut tx, tenant).await?;
        let query = bind_params(sqlx::query(&sql), &params);
        let rows = query.fetch_all(&mut *tx).await.map_err(write_error)?;
        tx.commit().await.map_err(pg)?;
        Ok(rows)
    })
}

fn rls_tenant(model: &ModelDef, tenant: Option<TenantId>) -> Option<TenantId> {
    if model.tenant_scoped {
        tenant
    } else {
        None
    }
}

fn map_rows(rows: Vec<PgRow>, model: &ModelDef) -> Result<Vec<Record>, AppError> {
    rows.iter().map(|r| row_to_record(r, model)).collect()
}

/// A transaction-scoped ORM session. A row lock acquired by
/// [`find_for_update`](Self::find_for_update) is held until this session is
/// committed, rolled back, or dropped. This is deliberately async and owns a
/// single SQLx transaction; it must not be moved through the legacy
/// synchronous bridge between statements.
pub struct PgModelTransaction {
    tx: Option<sqlx::Transaction<'static, sqlx::Postgres>>,
    tenant: Option<TenantId>,
    locked_rows: std::collections::HashSet<(String, Uuid)>,
    /// Session-local identity map, populated only after a transactional read
    /// under lock or a successful write in this unit of work.
    identity_map: std::collections::HashMap<(String, String, Uuid), Record>,
}

impl PgModelTransaction {
    fn transaction(&mut self) -> Result<&mut sqlx::Transaction<'static, sqlx::Postgres>, AppError> {
        self.tx
            .as_mut()
            .ok_or_else(|| pg("model transaction is already completed"))
    }

    fn validate_tenant(
        &self,
        model: &ModelDef,
        requested: Option<TenantId>,
    ) -> Result<(), AppError> {
        if model.tenant_scoped && requested != self.tenant {
            return Err(AppError::validation(
                "model transaction tenant does not match the model operation tenant",
            ));
        }
        Ok(())
    }

    /// Lock and load one row on this session's connection. The returned
    /// record is safe to modify only while this session remains open.
    pub async fn find_for_update(
        &mut self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        self.validate_tenant(model, tenant)?;
        let identity_key = (model.name.clone(), model.table.clone(), id);
        if let Some(cached) = self.identity_map.get(&identity_key) {
            if model.soft_deletes
                && !include_deleted
                && cached
                    .get("deleted_at")
                    .is_some_and(|value| !value.is_null())
            {
                return Ok(None);
            }
            return Ok(Some(cached.clone()));
        }
        let mut select = Select::from_table(ident(&model.table)?)
            .select(all_columns(model)?)
            .where_eq(ident("id")?, Bind::Uuid(id))
            .lock_for_update();
        if model.tenant_scoped {
            match tenant {
                Some(value) => select = select.tenant_scope(ident("tenant_id")?, value),
                None => select = select.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        if model.soft_deletes && !include_deleted {
            select = select.where_null(ident("deleted_at")?);
        }
        let compiled = select.build(&keel_query::POSTGRES)?;
        let row = bind_params(sqlx::query(&compiled.sql), &compiled.params)
            .fetch_optional(&mut **self.transaction()?)
            .await
            .map_err(pg)?;
        match row {
            Some(row) => {
                self.locked_rows.insert((model.table.clone(), id));
                let record = row_to_record(&row, model)?;
                self.identity_map.insert(identity_key, record.clone());
                Ok(Some(record))
            }
            None => {
                self.identity_map.remove(&identity_key);
                Ok(None)
            }
        }
    }

    /// Update a row within the same transaction as its preceding lock.
    /// Versioned models require an explicit expected version and perform a
    /// compare-and-swap; unversioned models require `find_for_update` first.
    pub async fn update_locked(
        &mut self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        expected_version: Option<i64>,
        changes: &Record,
    ) -> Result<Option<Record>, AppError> {
        self.validate_tenant(model, tenant)?;
        if changes.is_empty() {
            return self.find_for_update(model, id, tenant, false).await;
        }
        if model.version_column.is_none() && !self.locked_rows.contains(&(model.table.clone(), id))
        {
            return Err(AppError::validation(
                "unversioned update requires find_for_update in this transaction",
            ));
        }
        let mut update = Update::table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(value) => update = update.tenant_scope(ident("tenant_id")?, value),
                None => update = update.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        for (key, value) in changes {
            if model.version_column.as_deref() == Some(key.as_str()) {
                return Err(AppError::validation(
                    "version column is managed by the transaction session",
                ));
            }
            let bind = match model.field_named(key) {
                Some(field) => keel_models::json_to_bind(value, field)?,
                None => json_value_to_bind(value)?,
            };
            update = update.set(ident(key)?, bind);
        }
        if let Some(version_column) = &model.version_column {
            let expected = expected_version.ok_or_else(|| {
                AppError::validation("versioned update requires expected_version")
            })?;
            let next = expected
                .checked_add(1)
                .ok_or_else(|| AppError::validation("version counter overflow"))?;
            update = update
                .where_eq(ident(version_column)?, Bind::Int(expected))
                .set(ident(version_column)?, Bind::Int(next));
        } else if expected_version.is_some() {
            return Err(AppError::validation(
                "expected_version supplied for a model without version_column",
            ));
        }
        let compiled = update
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let row = bind_params(sqlx::query(&compiled.sql), &compiled.params)
            .fetch_optional(&mut **self.transaction()?)
            .await
            .map_err(write_error)?;
        let record = row.map(|row| row_to_record(&row, model)).transpose()?;
        if let Some(record) = &record {
            self.identity_map.insert(
                (model.name.clone(), model.table.clone(), id),
                record.clone(),
            );
        } else {
            self.identity_map
                .remove(&(model.name.clone(), model.table.clone(), id));
        }
        Ok(record)
    }

    /// Insert a model inside this transaction. The inserted row is read back
    /// through the same connection and added to the session identity map.
    pub async fn insert(&mut self, model: &ModelDef, record: &Record) -> Result<Record, AppError> {
        let tenant = if model.tenant_scoped {
            let value = TenantId::from_uuid(record_uuid(record, "tenant_id")?);
            if self.tenant != Some(value) {
                return Err(AppError::validation(
                    "insert tenant does not match model transaction tenant",
                ));
            }
            Some(value)
        } else {
            None
        };
        let (columns, params) = record_to_columns_for(record, model)?;
        let mut insert = Insert::into_table(ident(&model.table)?)
            .columns(columns)
            .row(params);
        if let Some(value) = tenant {
            insert = insert.tenant_scope(ident("tenant_id")?, value);
        }
        let compiled = insert
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let row = bind_params(sqlx::query(&compiled.sql), &compiled.params)
            .fetch_optional(&mut **self.transaction()?)
            .await
            .map_err(write_error)?;
        let row = row.ok_or_else(|| pg("transactional insert returned no row"))?;
        let inserted = row_to_record(&row, model)?;
        let id = record_uuid(&inserted, "id")?;
        // The transaction owns the newly inserted row until commit. Mark it
        // locked so a subsequent unversioned update in this same unit of work
        // does not require a redundant SELECT FOR UPDATE.
        self.locked_rows.insert((model.table.clone(), id));
        self.identity_map.insert(
            (model.name.clone(), model.table.clone(), id),
            inserted.clone(),
        );
        Ok(inserted)
    }

    /// Delete a row while holding its transaction-scoped lock. Soft-deleted
    /// models are updated in-place; hard deletes are executed on this session.
    pub async fn delete_locked(
        &mut self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        let Some(current) = self.find_for_update(model, id, tenant, true).await? else {
            return Ok(false);
        };
        if model.soft_deletes {
            // Match the ModelStore delete contract: an already-trashed row is
            // a no-op and its original deletion timestamp is preserved.
            if current
                .get("deleted_at")
                .is_some_and(|value| !value.is_null())
            {
                return Ok(false);
            }
            let mut changes = Record::new();
            changes.insert(
                "deleted_at".to_string(),
                Json::String(
                    OffsetDateTime::now_utc()
                        .format(&time::format_description::well_known::Rfc3339)
                        .map_err(pg)?,
                ),
            );
            let expected = model
                .version_column
                .as_ref()
                .and_then(|column| current.get(column))
                .and_then(Json::as_i64);
            return self
                .update_locked(model, id, tenant, expected, &changes)
                .await
                .map(|row| row.is_some());
        }
        let mut delete =
            Delete::from_table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(value) => delete = delete.tenant_scope(ident("tenant_id")?, value),
                None => delete = delete.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        let compiled = delete
            .returning(vec![ident("id")?])
            .build(&keel_query::POSTGRES)?;
        let rows = bind_params(sqlx::query(&compiled.sql), &compiled.params)
            .fetch_all(&mut **self.transaction()?)
            .await
            .map_err(write_error)?;
        self.identity_map
            .remove(&(model.name.clone(), model.table.clone(), id));
        self.locked_rows.remove(&(model.table.clone(), id));
        Ok(!rows.is_empty())
    }

    /// Commit the complete unit of work and release all row locks.
    pub async fn commit(mut self) -> Result<(), AppError> {
        let tx = self
            .tx
            .take()
            .ok_or_else(|| pg("model transaction is already completed"))?;
        tx.commit().await.map_err(pg)
    }

    /// Roll back the complete unit of work and release all row locks.
    pub async fn rollback(mut self) -> Result<(), AppError> {
        let tx = self
            .tx
            .take()
            .ok_or_else(|| pg("model transaction is already completed"))?;
        tx.rollback().await.map_err(pg)
    }
}

impl ModelStore for PgModelStore {
    fn list(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        opts: &ListOpts,
    ) -> Result<keel_query::Page<Record>, AppError> {
        validate_list_opts(model, opts)?;
        let mut select = base_select(model, tenant, filters, opts.include_deleted)?;
        if let Some((field, desc)) = &opts.sort {
            select = select.order_by(
                ident(field)?,
                if *desc {
                    Direction::Desc
                } else {
                    Direction::Asc
                },
            );
        }
        // Cursor (keyset) mode: the page starts AFTER the anchor, so a
        // concurrent insert cannot shift the window the way OFFSET does.
        let mut select = apply_keyset(select, model, opts)?;
        let (page, per_page) = match opts.page {
            Some(req) => {
                let req = req.validate()?;
                select = select
                    .limit(u64::from(req.per_page))
                    .offset(u64::from(req.offset()));
                (req.page, req.per_page)
            }
            None => {
                if let Some(n) = opts.limit {
                    select = select.limit(u64::from(n));
                }
                (1, 0)
            }
        };
        let compiled = select.build(&keel_query::POSTGRES)?;
        // The read may be served by the replica (only when the caller opted in).
        let read_pool = self.pool_for_read(opts);
        let rows = fetch_rows(read_pool, &compiled, rls_tenant(model, tenant))?;
        let total = if opts.page.is_some() || opts.limit.is_some() {
            // COUNT over the same shape (rebuild without limit/offset). The
            // port pins `total` to the pre-limit match count: `ListOpts::limit`
            // is a row cap, so a capped eager fetch must still report how many
            // rows matched (kelson-models `store` list contract test). In
            // cursor mode the count carries the keyset too, so `total` is the
            // size of the window that is left — the number a cursor client
            // needs to know whether another page exists.
            let count_select = apply_keyset(
                base_select(model, tenant, filters, opts.include_deleted)?,
                model,
                opts,
            )?
            .build(&keel_query::POSTGRES)?;
            let count_sql = format!(
                "SELECT COUNT(*) FROM ({}) AS _kelson_count",
                count_select.sql
            );
            let params = count_select.params.clone();
            // The count is taken from the SAME pool as the page, so the two
            // agree even when the page came from the replica.
            let pool = read_pool.clone();
            let rls_scope = rls_tenant(model, tenant);
            let count: i64 = block_on(async move {
                let mut tx = pool.begin().await.map_err(pg)?;
                set_tenant_context(&mut tx, rls_scope).await?;
                let query = bind_params(sqlx::query(&count_sql), &params);
                let row: PgRow = query.fetch_one(&mut *tx).await.map_err(pg)?;
                let count = row.try_get::<i64, usize>(0).map_err(pg)?;
                tx.commit().await.map_err(pg)?;
                Ok::<i64, AppError>(count)
            })?;
            count.max(0) as u64
        } else {
            rows.len() as u64
        };
        let items = map_rows(rows, model)?;
        Ok(keel_query::Page::new(items, page, per_page, Some(total)))
    }

    fn find(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        let mut select =
            Select::from_table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(t) => select = select.tenant_scope(ident("tenant_id")?, t),
                None => select = select.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        if model.soft_deletes && !include_deleted {
            select = select.where_null(ident("deleted_at")?);
        }
        let rows = fetch_rows(
            &self.pool,
            &select.build(&keel_query::POSTGRES)?,
            rls_tenant(model, tenant),
        )?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }

    fn insert(&self, model: &ModelDef, record: &Record) -> Result<Record, AppError> {
        let (columns, params) = record_to_columns_for(record, model)?;
        let mut insert = Insert::into_table(ident(&model.table)?).columns(columns);
        insert = insert.row(params);
        if model.tenant_scoped {
            insert = insert.tenant_scope(
                ident("tenant_id")?,
                keel_foundation::TenantId::from_uuid(record_uuid(record, "tenant_id")?),
            );
        }
        let compiled = insert
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(
            &self.pool,
            &compiled,
            if model.tenant_scoped {
                Some(TenantId::from_uuid(record_uuid(record, "tenant_id")?))
            } else {
                None
            },
        )?;
        map_rows(rows, model)?
            .into_iter()
            .next()
            .ok_or_else(|| pg("insert returned no row"))
    }

    fn update(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        changes: &Record,
    ) -> Result<Option<Record>, AppError> {
        if changes.is_empty() {
            return self.find(model, id, tenant, false);
        }
        let mut update = Update::table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(t) => update = update.tenant_scope(ident("tenant_id")?, t),
                None => update = update.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        for (key, value) in changes {
            let bind = match model.field_named(key) {
                Some(f) => keel_models::json_to_bind(value, f)?,
                None => json_value_to_bind(value)?,
            };
            update = update.set(ident(key)?, bind);
        }
        let compiled = update
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }

    fn delete(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        if model.soft_deletes {
            let mut update = Update::table(ident(&model.table)?)
                .where_eq(ident("id")?, Bind::Uuid(id))
                .where_is_null(ident("deleted_at")?)
                .set(
                    ident("deleted_at")?,
                    Bind::Timestamp(OffsetDateTime::now_utc()),
                );
            if model.tenant_scoped {
                match tenant {
                    Some(t) => update = update.tenant_scope(ident("tenant_id")?, t),
                    None => update = update.where_eq(ident("tenant_id")?, Bind::Null),
                }
            }
            let compiled = update
                .returning(vec![ident("id")?])
                .build(&keel_query::POSTGRES)?;
            let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
            return Ok(!rows.is_empty());
        }
        let mut delete =
            Delete::from_table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(t) => delete = delete.tenant_scope(ident("tenant_id")?, t),
                None => delete = delete.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        let compiled = delete
            .returning(vec![ident("id")?])
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(!rows.is_empty())
    }

    /// Run a statement the app built, under this store's tenant scope and
    /// soft-delete veil.
    ///
    /// The scope is applied HERE, by the store, and the statement is
    /// refused if it reads a table other than the model's - so the escape
    /// cannot become a way to forget the tenant scope.
    fn query_raw(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        query: keel_models::RawQuery,
    ) -> Result<Vec<Record>, AppError> {
        let select = query.into_select();
        let table = ident(&model.table)?;
        match select.source_table() {
            Some(source) if source.as_str() == table.as_str() => {}
            Some(other) => {
                return Err(AppError::validation(format!(
                "the statement reads {} but the model is {}: the tenant scope cannot be applied \
                     to a different table",
                other.as_str(),
                table.as_str()
            )))
            }
            None => {
                return Err(AppError::validation(
                    "a raw statement needs a table to read",
                ))
            }
        }

        if !select.is_single_source_read() {
            return Err(AppError::validation(
                "tenant-scoped raw queries must read exactly one physical table; joins, CTEs, derived sources, set operations and subqueries are refused",
            ));
        }
        if select
            .requested_offset()
            .is_some_and(|offset| offset > MAX_RAW_QUERY_OFFSET)
        {
            return Err(AppError::validation(format!(
                "raw query offset exceeds the maximum of {MAX_RAW_QUERY_OFFSET}"
            )));
        }

        let mut select = select.limit_at_most(MAX_RAW_QUERY_ROWS);
        if model.tenant_scoped {
            match tenant {
                Some(t) => select = select.tenant_scope(ident("tenant_id")?, t),
                None => {
                    // Tenant-scoped model without a tenant: match nothing.
                    select = select.where_eq(ident("tenant_id")?, Bind::Null);
                }
            }
        }
        if model.soft_deletes {
            select = select.where_null(ident("deleted_at")?);
        }

        let compiled = select.build(&keel_query::POSTGRES)?;
        let rows = fetch_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        map_rows(rows, model)
    }

    fn upsert(
        &self,
        model: &ModelDef,
        record: &Record,
        conflict: &[String],
    ) -> Result<Record, AppError> {
        if conflict.is_empty() {
            return Err(AppError::validation("upsert needs conflict fields"));
        }
        let (columns, params) = record_to_columns_for(record, model)?;
        let conflict_columns: Vec<Ident> = conflict
            .iter()
            .map(|c| ident(c))
            .collect::<Result<_, _>>()?;
        let mut insert = Insert::into_table(ident(&model.table)?)
            .columns(columns)
            .row(params)
            .on_conflict(conflict_columns, ConflictPolicy::DoUpdate)
            // Identity is never overwritten by a merge: the surviving row
            // keeps its primary key (Laravel updateOrCreate semantics).
            .exclude_from_conflict_update(vec![ident("id")?]);
        if model.tenant_scoped {
            insert = insert.tenant_scope(
                ident("tenant_id")?,
                keel_foundation::TenantId::from_uuid(record_uuid(record, "tenant_id")?),
            );
        }
        let compiled = insert
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(
            &self.pool,
            &compiled,
            if model.tenant_scoped {
                Some(TenantId::from_uuid(record_uuid(record, "tenant_id")?))
            } else {
                None
            },
        )?;
        map_rows(rows, model)?
            .into_iter()
            .next()
            .ok_or_else(|| pg("upsert returned no row"))
    }

    fn aggregate(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        op: keel_models::AggregateOp,
    ) -> Result<Json, AppError> {
        let field_type = validate_aggregate(model, &op)?;
        let mut select = base_select(model, tenant, filters, false)?;
        select = match &op {
            keel_models::AggregateOp::Count => select.count(),
            keel_models::AggregateOp::Sum(f) => select.sum(ident(f)?),
            keel_models::AggregateOp::Avg(f) => select.avg(ident(f)?),
            keel_models::AggregateOp::Min(f) => select.min(ident(f)?),
            keel_models::AggregateOp::Max(f) => select.max(ident(f)?),
        };
        let compiled = select.build(&keel_query::POSTGRES)?;
        let rows = fetch_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| pg("aggregate returned no row"))?;
        decode_aggregate(&row, field_type)
    }

    fn exists(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
    ) -> Result<bool, AppError> {
        let select = base_select(model, tenant, filters, false)?.exists();
        let compiled = select.build(&keel_query::POSTGRES)?;
        let rows = fetch_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| pg("EXISTS returned no row"))?;
        row.try_get::<bool, _>(0).map_err(pg)
    }

    fn find_by(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        let select = base_select(model, tenant, filters, include_deleted)?.limit(1);
        let compiled = select.build(&keel_query::POSTGRES)?;
        let rows = fetch_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }

    fn find_for_update(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        include_deleted: bool,
    ) -> Result<Option<Record>, AppError> {
        // This compatibility trait method cannot keep a lock alive after
        // returning the record. The real row-lock contract is exposed by the
        // async transaction-bound model session above.
        let mut select =
            Select::from_table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(t) => select = select.tenant_scope(ident("tenant_id")?, t),
                None => select = select.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        if model.soft_deletes && !include_deleted {
            select = select.where_null(ident("deleted_at")?);
        }
        let compiled = select.build(&keel_query::POSTGRES)?;
        let rows = fetch_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }

    fn insert_or_ignore(
        &self,
        model: &ModelDef,
        record: &Record,
    ) -> Result<Option<Record>, AppError> {
        let (columns, params) = record_to_columns_for(record, model)?;
        let mut insert = Insert::into_table(ident(&model.table)?)
            .columns(columns)
            .row(params)
            // Target-less DO NOTHING: ignores ANY unique violation.
            .on_conflict(Vec::new(), ConflictPolicy::DoNothing);
        if model.tenant_scoped {
            insert = insert.tenant_scope(
                ident("tenant_id")?,
                keel_foundation::TenantId::from_uuid(record_uuid(record, "tenant_id")?),
            );
        }
        let compiled = insert
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(
            &self.pool,
            &compiled,
            if model.tenant_scoped {
                Some(TenantId::from_uuid(record_uuid(record, "tenant_id")?))
            } else {
                None
            },
        )?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }

    fn update_filtered(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        changes: &Record,
    ) -> Result<Vec<Record>, AppError> {
        require_write_filters("update_filtered", filters)?;
        if changes.is_empty() {
            // Nothing to write: return the matching rows (mirrors `update`).
            return Ok(self
                .list(model, tenant, filters, &ListOpts::default())?
                .items);
        }
        let mut update = Update::table(ident(&model.table)?);
        if model.tenant_scoped {
            match tenant {
                Some(t) => update = update.tenant_scope(ident("tenant_id")?, t),
                None => update = update.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        if model.soft_deletes {
            update = update.where_is_null(ident("deleted_at")?);
        }
        for filter in filters {
            let cond = filter_condition(Some(model), filter)?;
            update = match cond.operator {
                Operator::In => update.where_in(cond.column, cond.values),
                Operator::IsNull => update.where_is_null(cond.column),
                Operator::NotNull => update.where_not_null(cond.column),
                other => update.where_op(
                    cond.column,
                    other,
                    cond.values.into_iter().next().unwrap_or(Bind::Null),
                ),
            };
        }
        for (field, value) in changes {
            let bind = match model.field_named(field) {
                Some(f) => keel_models::json_to_bind(value, f)?,
                None => json_value_to_bind(value)?,
            };
            update = update.set(ident(field)?, bind);
        }
        let compiled = update
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        map_rows(rows, model)
    }

    fn delete_filtered(
        &self,
        model: &ModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
    ) -> Result<Vec<Record>, AppError> {
        require_write_filters("delete_filtered", filters)?;
        if model.soft_deletes {
            let mut changes = Record::new();
            changes.insert(
                "deleted_at".into(),
                Json::String(keel_models::now_rfc3339()),
            );
            return self.update_filtered(model, tenant, filters, &changes);
        }
        let mut delete = Delete::from_table(ident(&model.table)?);
        if model.tenant_scoped {
            match tenant {
                Some(t) => delete = delete.tenant_scope(ident("tenant_id")?, t),
                None => delete = delete.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        for filter in filters {
            let cond = filter_condition(Some(model), filter)?;
            delete = match cond.operator {
                Operator::In => delete.where_in(cond.column, cond.values),
                Operator::IsNull => delete.where_is_null(cond.column),
                Operator::NotNull => delete.where_not_null(cond.column),
                other => delete.where_op(
                    cond.column,
                    other,
                    cond.values.into_iter().next().unwrap_or(Bind::Null),
                ),
            };
        }
        let compiled = delete
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        map_rows(rows, model)
    }

    fn force_delete(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<bool, AppError> {
        // No deleted_at veil: purges live AND trashed rows alike.
        let mut delete =
            Delete::from_table(ident(&model.table)?).where_eq(ident("id")?, Bind::Uuid(id));
        if model.tenant_scoped {
            match tenant {
                Some(t) => delete = delete.tenant_scope(ident("tenant_id")?, t),
                None => delete = delete.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        let compiled = delete.build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(!rows.is_empty())
    }

    fn truncate(&self, model: &ModelDef, env: &str) -> Result<(), AppError> {
        let compiled = keel_query::Truncate::table(ident(&model.table)?)
            .build_gated(env, &keel_query::POSTGRES)?;
        let sql = compiled.sql;
        let params = compiled.params;
        let pool = self.pool.clone();
        block_on(async move {
            let query = bind_params(sqlx::query(&sql), &params);
            query.execute(&pool).await.map_err(pg)?;
            Ok(())
        })
    }

    fn increment(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
        field: &str,
        by: i64,
        extra: &Record,
    ) -> Result<Option<Record>, AppError> {
        validate_counter(model, field)?;
        let mut update = Update::table(ident(&model.table)?)
            .where_eq(ident("id")?, Bind::Uuid(id))
            // Atomic `SET field = field + by` — one statement with `extra`.
            .increment(ident(field)?, by);
        if model.tenant_scoped {
            match tenant {
                Some(t) => update = update.tenant_scope(ident("tenant_id")?, t),
                None => update = update.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        if model.soft_deletes {
            update = update.where_is_null(ident("deleted_at")?);
        }
        for (key, value) in extra {
            let bind = match model.field_named(key) {
                Some(f) => keel_models::json_to_bind(value, f)?,
                None => json_value_to_bind(value)?,
            };
            update = update.set(ident(key)?, bind);
        }
        let compiled = update
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }

    fn restore(
        &self,
        model: &ModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Result<Option<Record>, AppError> {
        // Hard-delete models have no trash to return to (and no deleted_at
        // column to clear).
        if !model.soft_deletes {
            return Ok(None);
        }
        let mut update = Update::table(ident(&model.table)?)
            .where_eq(ident("id")?, Bind::Uuid(id))
            // Only TRASHED rows qualify: a live row matches nothing, so the
            // write is naturally idempotent (mirrors in-memory `is_deleted`).
            .where_not_null(ident("deleted_at")?)
            .set(ident("deleted_at")?, Bind::Null);
        if model.tenant_scoped {
            match tenant {
                Some(t) => update = update.tenant_scope(ident("tenant_id")?, t),
                None => update = update.where_eq(ident("tenant_id")?, Bind::Null),
            }
        }
        let compiled = update
            .returning(all_columns(model)?)
            .build(&keel_query::POSTGRES)?;
        let rows = write_rows(&self.pool, &compiled, rls_tenant(model, tenant))?;
        Ok(map_rows(rows, model)?.into_iter().next())
    }
}

fn record_uuid(record: &Record, key: &str) -> Result<Uuid, AppError> {
    record
        .get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::validation(format!("record needs a uuid in {key:?}")))
}

/// RETURNING column list: the model's declared fields (framework timestamp
/// columns are returned only when the model declares them).
fn all_columns(model: &ModelDef) -> Result<Vec<Ident>, AppError> {
    let mut names: Vec<String> = model.fields.iter().map(|f| f.name.clone()).collect();
    names.sort();
    names.dedup();
    names.iter().map(|n| ident(n)).collect()
}
