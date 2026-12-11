//! One place where a `eghil_query::Value` becomes a `sqlx` bind.
//!
//! This function existed four times — `postgres/{modelstore,readmodel}.rs` and
//! `mysql/{modelstore,readmodel}.rs` each carried their own copy, plus a fifth
//! inline match in `mysql/explain.rs`. Four copies of a bind table is four
//! chances for one of them to forget a variant, and the compiler cannot catch
//! it because each copy is its own exhaustive match that *compiles* the moment
//! it lists the variants it knows.
//!
//! The Decimal case makes the cost concrete: adding `Value::Decimal` required
//! editing five separate matches, and the one in `explain.rs` was only found
//! because the type change broke the build. One table, one edit.
//!
//! This module is `pub(crate)` on purpose: it is an implementation detail of
//! the PostgreSQL adapter, not part of its surface.

use eghil_query::Value as Bind;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::Postgres;

/// Bind every parameter onto the query, in order.
///
/// # The Decimal arm is load-bearing
///
/// A decimal travels as its canonical literal **text**, and the placeholder
/// carries `CAST($n AS NUMERIC)` (see `eghil_query::Dialect::render_bind`), so
/// the server parses the exact value. Binding it as `f64` here would round a
/// money value before it ever reached the column — the bind and the cast are
/// two halves of one guarantee and neither works alone.
///
/// # Why every variant is spelled out
///
/// `sqlx` needs a concrete Rust type per bind; there is no `impl Encode` over
/// the whole `Value` enum. The match is therefore exhaustive on purpose: a new
/// `Value` variant must be a compile error here rather than a value silently
/// bound as its debug string.
pub(crate) fn bind_params<'q>(
    mut query: Query<'q, Postgres, PgArguments>,
    params: &'q [Bind],
) -> Query<'q, Postgres, PgArguments> {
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
            // Exact decimal: the literal text plus the placeholder's
            // `CAST(... AS NUMERIC)`. Never an f64.
            Bind::Decimal(d) => query.bind(d.as_str()),
        };
    }
    query
}

/// Bind one value onto a scalar query (the `EXPLAIN` / probe path).
///
/// Kept separate from [`bind_params`] because it borrows a single value rather
/// than a slice; the two share the same table so a new variant cannot be added
/// to one and forgotten in the other — both are in this file, next to each
/// other.
#[allow(dead_code)]
pub(crate) fn bind_one<'q>(
    query: Query<'q, Postgres, PgArguments>,
    value: &'q Bind,
) -> Query<'q, Postgres, PgArguments> {
    bind_params(query, std::slice::from_ref(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bind table covers every `Value` variant.
    ///
    /// This is a compile-time property expressed as a test: if a variant is
    /// added, `bind_params` stops compiling, and this test documents why that
    /// is deliberate rather than an annoyance.
    #[test]
    fn the_bind_table_is_exhaustive_by_construction() {
        // A decimal is carried as text, never as a float. The assertion that
        // matters is that `Value::decimal` and `Value::Float` are DIFFERENT
        // variants — a caller cannot reach the f64 arm by accident.
        let exact = Bind::decimal("0.10").expect("valid decimal");
        assert_eq!(exact, Bind::Decimal("0.10".to_string()));
        assert_ne!(exact, Bind::Float(0.10));
        assert_eq!(exact.type_name(), "decimal");
    }
}
