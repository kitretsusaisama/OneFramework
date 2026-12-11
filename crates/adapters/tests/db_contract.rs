//! The cross-engine contract suite (WP-8).
//!
//! # Why a second suite when `kf08_sql_adapter_conformance` exists
//!
//! `kf08` proves the **store** contract: 19 cases driven through
//! `eghil_models::conformance` against a real server. That is the right shape
//! for behaviour that only a server can decide (does the row come back, is the
//! unique index enforced, does RLS deny).
//!
//! It is the wrong shape for the things that are decided **before** a query is
//! sent. Whether `DISTINCT ON` is refused on MySQL, whether a decimal is cast
//! at the placeholder, whether a cross join carries an `ON`, whether the two
//! dialects produce the same bind ORDER — all of that is settled by the
//! compiler, and asserting it needs no server at all.
//!
//! Splitting it this way means:
//!
//! * the compiler half runs on **every** `cargo test`, in every environment,
//!   including this one (no Docker, no database);
//! * the server half stays env-gated and runs only where a server exists;
//! * a regression in either half points at a different subsystem, so the
//!   failure message already says where to look.
//!
//! # The contract, stated
//!
//! Every case below is one claim that must hold on BOTH engines. Where the
//! claim is "the engines differ", the difference itself is the contract and it
//! is asserted explicitly rather than tolerated.

use eghil_query::{
    ConflictPolicy, Delete, Direction, Ident, Insert, JsonPath, Operator, Select, Truncate, Update,
    Value, MYSQL, POSTGRES,
};

fn id(raw: &str) -> Ident {
    Ident::new(raw).expect("the identifier is valid")
}

fn v(text: &str) -> Value {
    Value::Text(text.to_string())
}

/// Both dialects under test, by name, so a failure names the engine.
fn engines() -> [(&'static str, &'static dyn eghil_query::Dialect); 2] {
    [("postgres", &POSTGRES), ("mysql", &MYSQL)]
}

// ---------------------------------------------------------------------------
// C1 — every compiled statement's binds match its placeholders
// ---------------------------------------------------------------------------

/// **C1.** For every statement shape, the number of placeholders equals the
/// number of bind values.
///
/// This is the single most consequential invariant in the layer: one extra
/// placeholder and the driver errors at execute time; one missing and the
/// parameters silently shift, binding a tenant id into a `status` column. A
/// shift is worse than an error because a query can still SUCCEED with the
/// wrong values.
#[test]
fn c1_every_statement_binds_exactly_its_placeholders() {
    let statements: Vec<(
        &str,
        Box<dyn Fn(&dyn eghil_query::Dialect) -> (String, usize)>,
    )> = vec![
        (
            "select_basic",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .select(vec![id("id")])
                    .where_eq(id("tenant_id"), v("t1"))
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_in",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .where_in(id("id"), vec![v("a"), v("b"), v("c")])
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_between_and_range",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .where_between(id("age"), 10i64, 20i64)
                    .where_not_between(id("score"), 1i64, 2i64)
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_exists_subquery",
            Box::new(|d| {
                let sub = Select::from_table(id("orders")).where_eq(id("status"), v("paid"));
                let q = Select::from_table(id("users"))
                    .where_eq(id("active"), true)
                    .where_exists(sub)
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_union",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .where_eq(id("status"), v("active"))
                    .union(Select::from_table(id("admins")).where_eq(id("status"), v("admin")))
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_derived_join",
            Box::new(|d| {
                let latest = Select::from_table(id("orders"))
                    .select(vec![id("customer_id")])
                    .where_eq(id("status"), v("paid"));
                let q = Select::from_table(id("customers"))
                    .join_sub(
                        latest,
                        id("recent"),
                        id("customers.id"),
                        id("recent.customer_id"),
                    )
                    .where_eq(id("active"), true)
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_cte",
            Box::new(|d| {
                let q = Select::from_table(id("recent"))
                    .with_cte("recent", |cte| {
                        cte.table(id("orders"))
                            .select(vec![id("user_id")])
                            .where_eq(id("status"), v("paid"))
                    })
                    .select(vec![id("user_id")])
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_json_contains",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .where_json_contains(
                        id("prefs"),
                        JsonPath::parse("alerts.email").unwrap(),
                        v("true"),
                    )
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_json_length",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .where_json_length(id("tags"), Operator::Gt, 3i64, None)
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_full_text",
            Box::new(|d| {
                let q = Select::from_table(id("posts"))
                    .where_full_text(vec![id("title"), id("body")], v("db"))
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "select_limit_offset",
            Box::new(|d| {
                let q = Select::from_table(id("users"))
                    .where_eq(id("active"), true)
                    .limit(25)
                    .offset(50)
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "insert_one",
            Box::new(|d| {
                let q = Insert::into_table(id("users"))
                    .columns(vec![id("id"), id("email")])
                    .row(vec![v("u1"), v("a@b.test")])
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "insert_multi_row",
            Box::new(|d| {
                let q = Insert::into_table(id("users"))
                    .columns(vec![id("id"), id("email")])
                    .row(vec![v("u1"), v("a@b.test")])
                    .row(vec![v("u2"), v("c@d.test")])
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "update_with_where",
            Box::new(|d| {
                let q = Update::table(id("users"))
                    .set(id("email"), v("new@b.test"))
                    .where_eq(id("id"), v("u1"))
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "update_increment",
            Box::new(|d| {
                let q = Update::table(id("counters"))
                    .increment(id("hits"), 1)
                    .where_eq(id("id"), v("c1"))
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "delete_with_where",
            Box::new(|d| {
                let q = Delete::from_table(id("users"))
                    .where_eq(id("id"), v("u1"))
                    .build(d)
                    .unwrap();
                (q.sql, q.params.len())
            }),
        ),
        (
            "truncate",
            Box::new(|d| {
                let q = Truncate::table(id("users")).build(d).unwrap();
                (q.sql, q.params.len())
            }),
        ),
    ];

    let mut checked = 0usize;
    for (engine, dialect) in engines() {
        for (name, build) in &statements {
            let (sql, params) = build(dialect);
            let placeholders = count_placeholders(&sql, engine);
            assert_eq!(
                placeholders, params,
                "{engine}/{name}: {placeholders} placeholders but {params} binds — a \
                 mismatch shifts every parameter after it, so a query can succeed with \
                 the wrong values:\n{sql}"
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 30,
        "the contract must cover both engines: {checked}"
    );
}

/// Count the placeholders in a rendered statement for `engine`.
fn count_placeholders(sql: &str, engine: &str) -> usize {
    if engine == "postgres" {
        // `$N`; count the distinct markers, not the digits.
        let mut count = 0;
        let mut chars = sql.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '$' && chars.peek().is_some_and(|c: &char| c.is_ascii_digit()) {
                count += 1;
                while chars.peek().is_some_and(|c: &char| c.is_ascii_digit()) {
                    chars.next();
                }
            }
        }
        count
    } else {
        sql.chars().filter(|c| *c == '?').count()
    }
}

// ---------------------------------------------------------------------------
// C2 — the two engines agree on the portable subset
// ---------------------------------------------------------------------------

/// **C2.** A statement using only portable constructs renders the SAME bind
/// ORDER on both engines, so the parameter vector is engine-independent.
///
/// This is what lets one application build a query once and run it on either
/// engine. Without it, a caller would have to reorder its binds per driver —
/// the exact leaky abstraction the whole builder exists to prevent.
#[test]
fn c2_the_bind_order_is_identical_across_engines() {
    let build = |d: &dyn eghil_query::Dialect| {
        Select::from_table(id("orders"))
            .select(vec![id("id")])
            .where_eq(id("tenant_id"), v("t1"))
            .where_in(id("status"), vec![v("paid"), v("shipped")])
            .where_between(id("total"), 10i64, 100i64)
            .limit(20)
            .build(d)
            .unwrap()
            .params
    };
    let pg = build(&POSTGRES);
    let my = build(&MYSQL);
    assert_eq!(
        pg, my,
        "the parameter VECTOR must be identical; only the placeholder syntax differs"
    );
    assert_eq!(pg.len(), 6, "tenant, 2 in-list, 2 between, 1 limit");
}

// ---------------------------------------------------------------------------
// C3 — a decimal is cast at the placeholder, never interpolated
// ---------------------------------------------------------------------------

/// **C3.** A decimal value is BOUND (as its exact literal) and the placeholder
/// carries the engine's cast; the literal never reaches the SQL text.
///
/// This is the money-safety contract. If the literal appeared in the SQL it
/// would be both an injection surface and a locale hazard; if it were bound
/// without the cast the server's implicit coercion would decide the type.
#[test]
fn c3_a_decimal_is_cast_at_the_placeholder_and_never_interpolated() {
    let value = Value::decimal("12345678901234.56").expect("valid decimal");
    assert_eq!(value, Value::Decimal("12345678901234.56".into()));
    assert_eq!(value.type_name(), "decimal");

    let cases = [
        (
            "postgres",
            &POSTGRES as &dyn eghil_query::Dialect,
            "CAST($1 AS NUMERIC)",
        ),
        (
            "mysql",
            &MYSQL as &dyn eghil_query::Dialect,
            "CAST(? AS DECIMAL)",
        ),
    ];
    for (engine, dialect, expected_cast) in cases {
        let q = Update::table(id("accounts"))
            .set(id("balance"), value.clone())
            .where_eq(id("id"), v("a1"))
            .build(dialect)
            .unwrap();
        assert!(
            q.sql.contains(expected_cast),
            "{engine}: the decimal placeholder must carry {expected_cast}:\n{}",
            q.sql
        );
        assert!(
            !q.sql.contains("12345678901234"),
            "{engine}: the decimal VALUE must be bound, not written into the SQL:\n{}",
            q.sql
        );
        assert_eq!(
            q.params[0], value,
            "{engine}: the exact value is preserved in the binds"
        );
    }
}

/// **C3b.** The decimal constructor refuses anything that is not a plain
/// decimal literal, so a malformed value cannot reach a driver that would
/// coerce it differently.
#[test]
fn c3b_the_decimal_constructor_refuses_non_literals() {
    for good in ["0", "0.10", "-1.5", "12345678901234.56"] {
        assert!(Value::decimal(good).is_ok(), "{good} must be accepted");
    }
    for bad in [
        "", "1e10", ".5", "1.2.3", "1,000.50", "+1", "NaN", " 1", "1 ", "abc",
    ] {
        assert!(
            Value::decimal(bad).is_err(),
            "{bad:?} must be refused, not coerced"
        );
    }
}

// ---------------------------------------------------------------------------
// C4 — capability refusals are explicit, not silent degradations
// ---------------------------------------------------------------------------

/// **C4.** A construct one engine cannot express is REFUSED with a reason, and
/// the other engine renders it.
///
/// Silent degradation is the failure this prevents: `DISTINCT ON` collapsed to
/// `DISTINCT` compiles, runs, returns rows — and silently returns a different
/// SET of rows than the caller asked for. An error is recoverable; wrong data
/// that looks right is not.
#[test]
fn c4_an_unexpressible_construct_is_refused_not_degraded() {
    let distinct_on = |d: &dyn eghil_query::Dialect| {
        Select::from_table(id("orders"))
            .select(vec![id("customer_id"), id("total")])
            .distinct_on(vec![id("customer_id")])
            .order_by(id("created_at"), Direction::Desc)
            .build(d)
    };

    let pg = distinct_on(&POSTGRES).expect("postgres expresses DISTINCT ON");
    assert!(pg.sql.contains("DISTINCT ON (customer_id)"));

    let err = distinct_on(&MYSQL).expect_err("mysql must refuse, not degrade");
    let message = err.public_message.to_lowercase();
    assert!(
        message.contains("distinct on"),
        "the refusal must name the construct: {message}"
    );
    assert!(
        message.contains("mysql"),
        "the refusal must name the engine: {message}"
    );
}

/// **C4b.** The same rule for `DELETE` without a WHERE: refused on both
/// engines unless the caller opts in, because an accidental unfiltered delete
/// is unrecoverable on either.
#[test]
fn c4b_an_unfiltered_delete_is_refused_on_both_engines() {
    for (engine, dialect) in engines() {
        let result = Delete::from_table(id("users")).build(dialect);
        assert!(
            result.is_err(),
            "{engine}: an unfiltered DELETE must be refused"
        );
    }
}

// ---------------------------------------------------------------------------
// C5 — identifier validation rejects injection shapes on both engines
// ---------------------------------------------------------------------------

/// **C5.** An identifier carrying SQL syntax is rejected at construction, on
/// both engines, before it can reach a statement.
///
/// The builder's identifiers are validated, so this is a regression guard on
/// `Ident::new` rather than on the renderer — but it is the contract that makes
/// every other case safe to state.
#[test]
fn c5_injection_shaped_identifiers_are_refused() {
    // The shapes that would break out of an identifier position. Written as
    // data, not as runnable SQL: what matters is that the CHARACTERS are
    // refused, not that the payload would execute.
    let hostile = [
        "users; DROP TABLE users",
        "users--",
        "users/*x*/",
        "id' OR 'x'='x",
        "id\" OR tautology",
        "a b",
        "a\tb",
        "users)",
        "(users",
    ];
    for candidate in hostile {
        assert!(
            Ident::new(candidate).is_err(),
            "{candidate:?} must be refused as an identifier"
        );
    }
    // A dotted qualified name is legal — but at most ONE qualifier. That cap
    // is deliberate (`Ident::validate`): `table.column` is the only
    // qualification the builder ever needs, and allowing `schema.table.column`
    // would let a caller reach outside the connection's own schema by naming
    // one. A deeper name is refused, which the assertion below pins.
    for good in ["users", "users.id", "a_b", "a1"] {
        assert!(Ident::new(good).is_ok(), "{good} must be accepted");
    }
    assert!(
        Ident::new("public.users.id").is_err(),
        "a two-qualifier name is refused so a caller cannot cross schemas"
    );
}

// ---------------------------------------------------------------------------
// C6 — conflicting upsert semantics are declared per engine
// ---------------------------------------------------------------------------

/// **C6.** An upsert renders each engine's own form, and a target-aware
/// upsert is refused where the engine cannot honour the target.
///
/// MySQL's `ON DUPLICATE KEY UPDATE` has no conflict target: it fires on ANY
/// unique violation. Rendering a targeted upsert as that would silently change
/// which constraint triggers the update — so the refusal is the contract.
#[test]
fn c6_upsert_semantics_follow_each_engine() {
    let insert = |d: &dyn eghil_query::Dialect| {
        Insert::into_table(id("users"))
            .columns(vec![id("id"), id("email")])
            .row(vec![v("u1"), v("a@b.test")])
            .on_conflict(vec![id("email")], ConflictPolicy::DoUpdate)
            .build(d)
    };

    let pg = insert(&POSTGRES).expect("postgres expresses a targeted upsert");
    assert!(
        pg.sql.contains("ON CONFLICT") && pg.sql.contains("DO UPDATE"),
        "postgres renders ON CONFLICT ... DO UPDATE:\n{}",
        pg.sql
    );

    // MySQL must refuse the TARGETED form, because it cannot honour the target.
    let my = insert(&MYSQL);
    assert!(
        my.is_err(),
        "mysql must refuse a conflict-target upsert rather than widen it to any unique key"
    );
}

// ---------------------------------------------------------------------------
// C7 — pagination is deterministic or refused
// ---------------------------------------------------------------------------

/// **C7.** A limit is a bind on both engines (not interpolated), and cursor
/// (keyset) pagination renders a row comparison rather than an OFFSET.
///
/// The keyset form is what makes pagination correct under concurrent inserts;
/// an OFFSET window shifts when a row is inserted ahead of it.
#[test]
fn c7_pagination_renders_binds_and_keyset_comparisons() {
    for (engine, dialect) in engines() {
        let q = Select::from_table(id("users"))
            .order_by(id("created_at"), Direction::Desc)
            .limit(20)
            .offset(40)
            .build(dialect)
            .unwrap();
        assert!(
            !q.sql.contains(" 20 ") && !q.sql.contains(" 40 "),
            "{engine}: limit/offset must be BOUND, not interpolated:\n{}",
            q.sql
        );
        assert_eq!(
            q.params.len(),
            2,
            "{engine}: limit and offset are two binds"
        );
    }

    let keyset = Select::from_table(id("users"))
        .where_row_cmp(
            vec![id("created_at"), id("id")],
            Operator::Gt,
            vec![
                Value::Timestamp(time::OffsetDateTime::UNIX_EPOCH),
                Value::Uuid(uuid::Uuid::nil()),
            ],
        )
        .build(&POSTGRES)
        .unwrap();
    assert!(
        keyset.sql.contains("(created_at, id) >"),
        "keyset pagination is a row comparison:\n{}",
        keyset.sql
    );
}

// ---------------------------------------------------------------------------
// C8 — the compiled statement records its dialect
// ---------------------------------------------------------------------------

/// **C8.** A compiled statement names the engine it was rendered for, so an
/// adapter can fail closed rather than send Postgres SQL to MySQL.
#[test]
fn c8_a_compiled_statement_records_its_dialect() {
    let pg = Select::from_table(id("users")).build(&POSTGRES).unwrap();
    let my = Select::from_table(id("users")).build(&MYSQL).unwrap();
    assert_eq!(pg.dialect, eghil_query::DialectId::Postgres);
    assert_eq!(my.dialect, eghil_query::DialectId::MySql);
    assert_ne!(pg.dialect, my.dialect);
}

// ---------------------------------------------------------------------------
// C9 — JSON paths are structural, not textual
// ---------------------------------------------------------------------------

/// **C9.** A JSON path is a validated value whose two renderings come from the
/// same segments, so "the same logical path" is true on both engines rather
/// than asserted.
#[test]
fn c9_a_json_path_renders_consistently_per_engine() {
    let path = JsonPath::parse("preferences.alerts[0].email").expect("valid path");
    assert_eq!(path.render_postgres_array(), "{preferences,alerts,0,email}");
    assert_eq!(path.render_mysql(), "$.preferences.alerts[0].email");

    // The SAME typed path is what both statements carry.
    let pg = Select::from_table(id("users"))
        .where_json_contains(id("prefs"), path.clone(), v("true"))
        .build(&POSTGRES)
        .unwrap();
    let my = Select::from_table(id("users"))
        .where_json_contains(id("prefs"), path, v("true"))
        .build(&MYSQL)
        .unwrap();
    assert!(pg.sql.contains("{preferences,alerts,0,email}"));
    assert!(my.sql.contains("$.preferences.alerts[0].email"));
}

/// **C9b.** A hostile JSON path is refused, because the path is the one part
/// of a JSON query that cannot be bound.
#[test]
fn c9b_a_hostile_json_path_is_refused() {
    for bad in [
        "",
        "a.b' OR '1'='1",
        "a; DROP TABLE t",
        "a b",
        "a--b",
        "a..b",
        "a[",
    ] {
        assert!(
            JsonPath::parse(bad).is_err(),
            "{bad:?} must be refused: the path reaches SQL as an operator argument"
        );
    }
}
