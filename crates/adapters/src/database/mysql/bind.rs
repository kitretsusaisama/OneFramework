//! One place where a `eghil_query::Value` becomes a `sqlx` bind (MySQL).
//!
//! The twin of [`crate::database::postgres::bind`]. It is a separate function
//! rather than a generic one because `sqlx`'s `Query<DB, Arguments>` and
//! `Encode` are per-backend types: the only way to write one body for both is
//! a trait with two impls that each spell the same match out again — more
//! machinery for less clarity than the duplication it replaces.
//!
//! What the duplication DOES need to buy is locality: the two files sit beside
//! each other, so a new `Value` variant changes both in one sitting. Before
//! this, the MySQL table was in two files and the PostgreSQL table in two more,
//! and `explain.rs` held a fifth inline copy.

use eghil_query::Value as Bind;
use sqlx::mysql::{MySqlArguments, MySqlPool};
use sqlx::query::Query;
use sqlx::MySql;

/// Bind every parameter onto the query, in order.
///
/// # The Decimal arm is load-bearing
///
/// A decimal travels as its canonical literal **text**, and the placeholder
/// carries `CAST(? AS DECIMAL)` (see `eghil_query::Dialect::render_bind`), so
/// MySQL parses the exact value. Binding it as `f64` would round a money value
/// before it reached the column.
pub(crate) fn bind_params<'q>(
    mut query: Query<'q, MySql, MySqlArguments>,
    params: &'q [Bind],
) -> Query<'q, MySql, MySqlArguments> {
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
            Bind::Decimal(d) => query.bind(d.as_str()),
        };
    }
    query
}

/// Run one statement with its binds and return the rows.
///
/// The single entry point the read side uses, so the bind table above is the
/// only place a value is converted. `EXPLAIN ANALYZE` and the read-model
/// queries both route through it.
#[cfg_attr(not(all(feature = "postgres", test)), allow(dead_code))]
pub(crate) async fn fetch_all(
    pool: &MySqlPool,
    sql: &str,
    params: &[Bind],
) -> Result<Vec<sqlx::mysql::MySqlRow>, sqlx::Error> {
    use sqlx::Executor;
    let query = bind_params(sqlx::query(sql), params);
    pool.fetch_all(query).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bind_table_separates_an_exact_decimal_from_a_float() {
        let exact = Bind::decimal("0.10").expect("valid decimal");
        assert_eq!(exact, Bind::Decimal("0.10".to_string()));
        assert_ne!(exact, Bind::Float(0.10));
        assert_eq!(exact.type_name(), "decimal");
    }
}
