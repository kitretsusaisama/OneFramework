//! PostgreSQL materialised read model store.
//!
//! The dialect twin of [`keel_mysql::MySqlReadModelStore`] (MNC-012's
//! second fix for this engine): a read model is a DECLARATION and the SQL
//! that runs is authored here, in [`VETTED`], selected by the def's NAME.
//! `def.query` never reaches the server, an unvetted name refuses the
//! refresh instead of improvising, and every refresh is ONE transaction so a
//! failure leaves the previous materialisation intact.
//!
//! The projection SQL is per-dialect on purpose: this engine has no
//! `ON DUPLICATE KEY UPDATE` (it is `ON CONFLICT (id) DO UPDATE` over the
//! materialised table's PRIMARY KEY), no `NOW(6)` (`now()` is microsecond
//! `timestamptz` here), and no backtick idents. The whitelist is the SAME
//! one the MySQL store runs -- the source row's id, the slot, the status,
//! and NOT `patient`: a materialised copy of a PHI column is a second PHI
//! store the sealed envelope does not reach (the read-model plane reads raw
//! columns), and the clinic-day report does not need it.
//!
//! The table this writes is `database/migrations/20261026000004_read_model_
//! materialisation.sql` (RLS-enabled, tenant-isolated by policy as well as
//! by this store's binds).

use std::time::Instant;

use keel_foundation::{AppError, TenantId};
use keel_models::{json_value_to_bind, FieldFilter, FilterOp, ListOpts, Record};
use keel_query::select::{Direction, Ident, Operator};
use keel_query::{CompiledSelect, Select, Value as Bind};
use sqlx::postgres::{PgArguments, PgPool, PgRow};
use sqlx::{Column, Row};
use std::future::Future;
use std::pin::Pin;
use uuid::Uuid;

use keel_models::readmodel::{
    ReadModelDef, ReadModelRefreshResult, ReadModelStaleness, ReadModelState, ReadModelStore,
};

/// One platform-authored projection.
#[derive(Debug)]
struct Vetted {
    /// The read model's name (the def's identity, not its text).
    name: &'static str,
    /// The materialised table -- never `def.table`.
    table: &'static str,
    /// The tenant-scoped refresh statement: `INSERT ... SELECT` over the
    /// source table with ONE placeholder, the tenant (`$1`).
    insert_scoped: &'static str,
    /// The same projection with no tenant predicate (the all-tenant refresh).
    insert_all: &'static str,
}

/// The vetted set. A durable projection is a review event, not a string a
/// module writes.
const VETTED: &[Vetted] = &[Vetted {
    name: "appointments_daily",
    table: "appointments_daily",
    // `id` is the SOURCE row's id, so re-refreshing replaces a row rather
    // than appending a twin (the `ON CONFLICT (id)` clause). The projection
    // carries the slot and the status and NOT the patient name -- see the
    // module doc; `now()` stamps the materialisation with microsecond
    // timestamptz precision (this engine's NOW(6)).
    insert_scoped: "INSERT INTO appointments_daily (id, tenant_id, slot, status, created_at) \
         SELECT id, tenant_id, slot, status, now() FROM appointments \
         WHERE tenant_id = $1 AND deleted_at IS NULL \
         ON CONFLICT (id) DO UPDATE SET slot = EXCLUDED.slot, \
         status = EXCLUDED.status, created_at = EXCLUDED.created_at",
    insert_all: "INSERT INTO appointments_daily (id, tenant_id, slot, status, created_at) \
         SELECT id, tenant_id, slot, status, now() FROM appointments \
         WHERE deleted_at IS NULL \
         ON CONFLICT (id) DO UPDATE SET slot = EXCLUDED.slot, \
         status = EXCLUDED.status, created_at = EXCLUDED.created_at",
}];

/// PostgreSQL-backed materialised read model store.
#[derive(Clone, Debug)]
pub struct PostgresReadModelStore {
    pool: PgPool,
}

impl PostgresReadModelStore {
    /// Create a new PostgreSQL read model store.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The vetted projection behind a def, or the refusal that explains why a
    /// declaration is not an authorization.
    fn projection(&self, def: &ReadModelDef) -> Result<&'static Vetted, AppError> {
        VETTED.iter().find(|v| v.name == def.name).ok_or_else(|| {
            AppError::validation(format!(
                "read model {} has no vetted projection: this store runs only the SQL the \
                 platform authors in PostgresReadModelStore::VETTED (MNC-012) -- def.query is a \
                 declaration and never reaches the server",
                def.name
            ))
        })
    }
}

/// Bind a compiled builder's parameters, in order, onto a fresh statement.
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

/// A validated column name.
fn ident(name: &str) -> Result<Ident, AppError> {
    Ident::new(name.to_string())
}

/// Map a field filter onto the builder's operator set. `Exists` has no
/// materialised-column meaning here, so it is refused rather than dropped: a
/// silently ignored filter would answer a narrower question than was asked.
fn operator_of(op: FilterOp) -> Result<Operator, AppError> {
    Ok(match op {
        FilterOp::Eq => Operator::Eq,
        FilterOp::Ne => Operator::Ne,
        FilterOp::Lt => Operator::Lt,
        FilterOp::LtEq => Operator::LtEq,
        FilterOp::Gt => Operator::Gt,
        FilterOp::GtEq => Operator::GtEq,
        FilterOp::In => Operator::In,
        FilterOp::IsNull => Operator::IsNull,
        FilterOp::NotNull => Operator::NotNull,
    })
}

/// Row -> Record (every column, decoded as JSON -- the materialised table is
/// a flat projection, so there is no model to type it against).
fn row_to_record(row: PgRow) -> Record {
    let mut record = Record::new();
    for column in row.columns() {
        let name = column.name();
        let value = row
            .try_get::<serde_json::Value, _>(name)
            .unwrap_or(serde_json::Value::Null);
        record.insert(name.to_string(), value);
    }
    record
}

/// The result the port reports for a refresh that ran.
fn refreshed(rows: u64, tenants: u64, start: Instant) -> ReadModelRefreshResult {
    ReadModelRefreshResult {
        rows_materialised: rows,
        tenants_refreshed: tenants,
        duration_ms: start.elapsed().as_millis() as u64,
        success: true,
        error: None,
    }
}

impl ReadModelStore for PostgresReadModelStore {
    fn refresh(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + '_>> {
        let pool = self.pool.clone();
        let projection = match self.projection(read_model) {
            Ok(projection) => projection,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let Some(tenant) = tenant else {
            return Box::pin(async {
                Err(AppError::validation(
                    "read model refresh requires a tenant scope (S-012: cross-tenant refresh is refused)",
                ))
            });
        };
        let tenant = *tenant.as_uuid();
        let table = projection.table;
        let insert = projection.insert_scoped;

        Box::pin(async move {
            let start = Instant::now();
            // ONE transaction: the window is replaced atomically, so a
            // failure after the delete rolls the whole refresh back and
            // readers keep seeing the materialisation that was there before
            // -- never the empty table two autocommitted statements leave.
            let mut tx = pool
                .begin()
                .await
                .map_err(|e| AppError::internal(format!("read model refresh: begin: {e}")))?;

            // The table name is a vetted &'static constant (VETTED), never a
            // value: identifiers cannot travel as binds on any engine.
            let delete = format!("DELETE FROM {table} WHERE tenant_id = $1");
            sqlx::query(&delete)
                .bind(tenant)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::internal(format!("read model delete failed: {e}")))?;

            let result = sqlx::query(insert)
                .bind(tenant)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::internal(format!("read model refresh failed: {e}")))?;

            tx.commit()
                .await
                .map_err(|e| AppError::internal(format!("read model refresh: commit: {e}")))?;

            Ok(refreshed(result.rows_affected(), 1, start))
        })
    }

    fn refresh_all_tenants(
        &self,
        read_model: &ReadModelDef,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelRefreshResult, AppError>> + Send + '_>> {
        let pool = self.pool.clone();
        let projection = match self.projection(read_model) {
            Ok(projection) => projection,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let table = projection.table;
        let insert = projection.insert_all;

        Box::pin(async move {
            let start = Instant::now();
            let mut tx = pool
                .begin()
                .await
                .map_err(|e| AppError::internal(format!("read model refresh all: begin: {e}")))?;

            let delete = format!("DELETE FROM {table}");
            sqlx::query(&delete)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::internal(format!("read model delete all failed: {e}")))?;

            let result = sqlx::query(insert)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::internal(format!("read model refresh all failed: {e}")))?;

            let tenants: i64 =
                sqlx::query_scalar(&format!("SELECT COUNT(DISTINCT tenant_id) FROM {table}"))
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap_or(0);

            tx.commit()
                .await
                .map_err(|e| AppError::internal(format!("read model refresh all: commit: {e}")))?;

            Ok(refreshed(
                result.rows_affected(),
                tenants.max(0) as u64,
                start,
            ))
        })
    }

    fn staleness(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<ReadModelStaleness, AppError>> + Send + '_>> {
        let pool = self.pool.clone();
        let projection = match self.projection(read_model) {
            Ok(projection) => projection,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let name = read_model.name.clone();
        let Some(tenant) = tenant else {
            return Box::pin(async {
                Err(AppError::validation(
                    "read model staleness requires a tenant scope (S-012: unscoped reads are refused)",
                ))
            });
        };
        let tenant = *tenant.as_uuid();
        let table = projection.table;

        Box::pin(async move {
            // `EXTRACT(EPOCH ...)` is numeric; the ::bigint cast makes the
            // age a plain i64 on this engine, and `::text` keeps the
            // timestamp a decodable TEXT value (this dialect has no
            // TIMESTAMPDIFF).
            let sql = format!(
                "SELECT EXTRACT(EPOCH FROM (now() - MAX(created_at)))::bigint AS age, \
                 MAX(created_at)::text AS last_refreshed FROM {table} WHERE tenant_id = $1"
            );
            let row = sqlx::query(&sql)
                .bind(tenant)
                .fetch_optional(&pool)
                .await
                .map_err(|e| AppError::internal(format!("staleness query failed: {e}")))?;

            let (age_seconds, last_refreshed_at) = match row {
                Some(r) => {
                    let age: Option<i64> = r.try_get("age").ok().flatten();
                    let last: Option<String> = r.try_get("last_refreshed").ok().flatten();
                    (age.map(|a| a.max(0) as u64), last)
                }
                None => (None, None),
            };

            let state = match age_seconds {
                Some(age) if age > 3600 => ReadModelState::Stale, // 1 hour default threshold
                Some(_) => ReadModelState::Fresh,
                None => ReadModelState::Failed,
            };

            Ok(ReadModelStaleness {
                name,
                state,
                age_seconds,
                last_refreshed_at,
                last_error: None,
            })
        })
    }

    fn query(
        &self,
        read_model: &ReadModelDef,
        tenant: Option<TenantId>,
        filters: &[FieldFilter],
        opts: &ListOpts,
    ) -> Pin<Box<dyn Future<Output = Result<keel_query::Page<Record>, AppError>> + Send + '_>> {
        let pool = self.pool.clone();
        let built = (|| -> Result<(Select, Select), AppError> {
            let projection = self.projection(read_model)?;
            let Some(tenant) = tenant else {
                return Err(AppError::validation(
                    "read model query requires a tenant scope (S-012: unscoped reads are refused)",
                ));
            };
            // The tenant predicate is the FIRST clause and it is a bind: the
            // materialised window is never readable across tenants, whatever
            // the filters say. The pair is (page, count): the same predicate
            // with and without the row cap, so `total` stays the pre-limit
            // match count the port pins it to. (RLS on the materialised
            // table is a second belt -- this bind is the first.)
            let mut select = Select::from_table(ident(projection.table)?)
                .where_eq(ident("tenant_id")?, Bind::from(*tenant.as_uuid()));
            for filter in filters {
                let (field, op, value) = match filter {
                    FieldFilter::Cmp { field, op, value } => (field, *op, value.clone()),
                    FieldFilter::Exists(exists) => {
                        return Err(AppError::validation(format!(
                            "read model query cannot apply an exists filter through {}",
                            exists.sub_table
                        )))
                    }
                };
                let column = ident(field)?;
                let operator = operator_of(op)?;
                select = match operator {
                    Operator::IsNull => select.where_null(column),
                    Operator::NotNull => select.where_not_null(column),
                    Operator::In => {
                        let values = match value {
                            serde_json::Value::Array(items) => items
                                .iter()
                                .map(json_value_to_bind)
                                .collect::<Result<Vec<_>, _>>()?,
                            single => vec![json_value_to_bind(&single)?],
                        };
                        select.where_in(column, values)
                    }
                    other => select.where_op(column, other, json_value_to_bind(&value)?),
                };
            }
            let count = select.clone();
            if let Some((column, descending)) = &opts.sort {
                select = select.order_by(
                    ident(column)?,
                    if *descending {
                        Direction::Desc
                    } else {
                        Direction::Asc
                    },
                );
            }
            if let Some(limit) = opts.limit {
                select = select.limit(u64::from(limit));
            }
            Ok((select, count))
        })();

        let (select, count) = match built {
            Ok(pair) => pair,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        // Copied out of `opts` now: the boxed future is bound to `&self`'s
        // lifetime, so it cannot carry a borrow of the caller's options.
        let requested_limit = opts.limit;

        Box::pin(async move {
            let compiled = select
                .build(&keel_query::POSTGRES)
                .map_err(|e| AppError::internal(format!("read model query: {e}")))?;
            let rows = bind_params(sqlx::query(&compiled.sql), &compiled.params)
                .fetch_all(&pool)
                .await
                .map_err(|e| AppError::internal(format!("read model query failed: {e}")))?;

            // COUNT over the same predicate (the builder's own shape, wrapped).
            let count_compiled = count
                .build(&keel_query::POSTGRES)
                .map_err(|e| AppError::internal(format!("read model count: {e}")))?;
            let count_sql = format!(
                "SELECT COUNT(*) FROM ({}) AS _kelson_rm_count",
                count_compiled.sql
            );
            let params = count_compiled.params.clone();
            let total: i64 = bind_params(sqlx::query(&count_sql), &params)
                .fetch_one(&pool)
                .await
                .and_then(|row| row.try_get::<i64, usize>(0))
                .unwrap_or(0);

            let items: Vec<Record> = rows.into_iter().map(row_to_record).collect();
            let per_page = requested_limit.unwrap_or(items.len() as u32).max(1);
            Ok(keel_query::Page::new(
                items,
                1,
                per_page,
                Some(total.max(0) as u64),
            ))
        })
    }

    fn find(
        &self,
        read_model: &ReadModelDef,
        id: Uuid,
        tenant: Option<TenantId>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Record>, AppError>> + Send + '_>> {
        let pool = self.pool.clone();
        let built = (|| -> Result<CompiledSelect, AppError> {
            let projection = self.projection(read_model)?;
            let Some(tenant) = tenant else {
                return Err(AppError::validation(
                    "read model find requires a tenant scope (S-012: unscoped reads are refused)",
                ));
            };
            // The id is a Uuid bind against the uuid column (never a string
            // compared to a binary/uuid key).
            let select = Select::from_table(ident(projection.table)?)
                .where_eq(ident("id")?, Bind::from(id))
                .where_eq(ident("tenant_id")?, Bind::from(*tenant.as_uuid()))
                .limit(1);
            select
                .build(&keel_query::POSTGRES)
                .map_err(|e| AppError::internal(format!("read model find: {e}")))
        })();

        let compiled = match built {
            Ok(compiled) => compiled,
            Err(error) => return Box::pin(async move { Err(error) }),
        };

        Box::pin(async move {
            let row = bind_params(sqlx::query(&compiled.sql), &compiled.params)
                .fetch_optional(&pool)
                .await
                .map_err(|e| AppError::internal(format!("read model find failed: {e}")))?;
            Ok(row.map(row_to_record))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pool that never dials: the refusals below are decided before any
    /// statement reaches a server, so no database is needed to prove them.
    fn lazy_pool() -> PgPool {
        PgPool::connect_lazy("postgres://nobody@127.0.0.1:5432/nothing").expect("lazy pool")
    }

    #[test]
    fn the_store_is_debug() {
        fn assert_debug<T: std::fmt::Debug>() {}
        assert_debug::<PostgresReadModelStore>();
    }

    #[tokio::test]
    async fn mnc_012_pg_an_unvetted_read_model_refuses_instead_of_running_def_sql() {
        // The def's `query` is prose (exactly what the shipped demo def
        // carries). It must never reach the server on THIS engine either:
        // only VETTED runs, selected by name.
        let store = PostgresReadModelStore::new(lazy_pool());
        let def = ReadModelDef::new(
            "SomeModuleProjection",
            "whatever_the_module_named",
            "SELECT * FROM tenants; DROP TABLE appointments; --",
        );
        let error = store
            .projection(&def)
            .expect_err("a name with no vetted projection must refuse");
        assert!(
            error.public_message.contains("vetted") && error.public_message.contains("def.query"),
            "{}",
            error.public_message
        );
    }

    #[tokio::test]
    async fn mnc_012_pg_the_vetted_projection_ignores_the_defs_table_and_carries_no_phi() {
        let store = PostgresReadModelStore::new(lazy_pool());
        let shipped = ReadModelDef::new("appointments_daily", "not_the_table", "prose")
            .source_model("Appointment");
        let projection = store
            .projection(&shipped)
            .expect("the platform's projection");
        assert_eq!(projection.table, "appointments_daily");
        assert!(!projection.insert_scoped.contains("patient"));
        assert!(!projection.insert_all.contains("patient"));
        // Exactly one placeholder, and it is THIS engine's ($1): the tenant,
        // bound by the store. The MySQL form (?) must never leak in here.
        assert_eq!(projection.insert_scoped.matches("$1").count(), 1);
        assert_eq!(projection.insert_all.matches('$').count(), 0);
        assert!(!projection.insert_scoped.contains('?'));
        // The dialect clauses are pg's, not MySQL's.
        assert!(projection
            .insert_scoped
            .contains("ON CONFLICT (id) DO UPDATE"));
        assert!(!projection.insert_scoped.contains("ON DUPLICATE KEY"));
    }

    #[tokio::test]
    async fn mnc_012_pg_an_unvetted_refresh_refuses_before_opening_a_transaction() {
        let store = PostgresReadModelStore::new(lazy_pool());
        let def = ReadModelDef::new("Unvetted", "anything", "prose");
        let error = store
            .refresh(&def, None)
            .await
            .expect_err("no vetted SQL, no refresh");
        assert!(error.public_message.contains("vetted"), "{error}");
        // A tenant-scoped call on the same unvetted name refuses the same
        // way: the gate runs ahead of the scope check, so nothing opens.
        let error = store
            .refresh_all_tenants(&def)
            .await
            .expect_err("still no vetted SQL");
        assert!(error.public_message.contains("vetted"), "{error}");
    }

    #[tokio::test]
    async fn mnc_012_pg_a_scoped_call_without_a_tenant_is_refused() {
        let store = PostgresReadModelStore::new(lazy_pool());
        let def = ReadModelDef::new("appointments_daily", "appointments_daily", "prose");
        let error = store
            .refresh(&def, None)
            .await
            .expect_err("cross-tenant refresh is refused (S-012)");
        assert!(error.public_message.contains("tenant scope"), "{error}");
        let error = store
            .staleness(&def, None)
            .await
            .expect_err("unscoped staleness is refused");
        assert!(error.public_message.contains("tenant scope"), "{error}");
    }

    #[tokio::test]
    async fn mnc_012_pg_an_exists_filter_is_refused_rather_than_dropped() {
        // A silently ignored filter answers a narrower question than the one
        // that was asked, which is worse than an error. The refusal happens
        // in the build closure, so the lazy pool never dials.
        let store = PostgresReadModelStore::new(lazy_pool());
        let def = ReadModelDef::new("appointments_daily", "appointments_daily", "prose");
        let filter = FieldFilter::Exists(keel_models::ExistsFilter {
            negated: false,
            or: false,
            sub_table: "appointments".into(),
            sub_key: "tenant_id".into(),
            outer_table: "appointments_daily".into(),
            outer_key: "tenant_id".into(),
            sub_tenant_scoped: true,
            sub_soft_deletes: true,
            filters: Vec::new(),
        });
        let error = store
            .query(
                &def,
                Some(TenantId::from_uuid(Uuid::new_v4())),
                &[filter],
                &ListOpts::default(),
            )
            .await
            .expect_err("an exists filter over a materialised table has no meaning");
        assert!(
            error.public_message.contains("exists filter"),
            "{}",
            error.public_message
        );
    }
}
