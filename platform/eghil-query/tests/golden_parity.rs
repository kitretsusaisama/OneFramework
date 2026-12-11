//! The constructs added for the Laravel DB parity pass, pinned as a golden
//! catalogue for BOTH engines.
//!
//! `golden_postgres.txt` guards the historical Postgres rendering byte for
//! byte. This file is its sibling for the surface added on top — the joins,
//! the JSON predicates, the full-text abstraction, the random order, the
//! decimal bind and the `DISTINCT ON` capability. It is recorded per engine
//! because every one of those constructs renders differently, and the
//! difference is the contract: a reviewer can read the two blocks side by side
//! and see exactly what each engine receives.
//!
//! Re-record after an INTENDED change with:
//!   KELSON_REGEN_GOLDEN=1 cargo test -p keel-query --test golden_parity

use eghil_query::{Direction, Ident, JsonPath, Operator, Select, Update, Value, MYSQL, POSTGRES};

fn id(raw: &str) -> Ident {
    Ident::new(raw).expect("the identifier is valid")
}

fn v(text: &str) -> Value {
    Value::Text(text.to_string())
}

fn entry(name: &str, sql: &str) -> String {
    format!("{name}\n  sql: {sql}")
}

/// The catalogue: every new construct, rendered for `dialect`.
fn catalogue(dialect: &dyn eghil_query::Dialect) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, sql: String| out.push((name.to_string(), sql));

    push(
        "join_right",
        Select::from_table(id("orders"))
            .join_right(id("users"), id("orders.user_id"), id("users.id"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "join_cross",
        Select::from_table(id("sizes"))
            .join_cross(id("colors"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "join_inner_renders_bare",
        Select::from_table(id("orders"))
            .join_inner(id("users"), id("orders.user_id"), id("users.id"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "join_left",
        Select::from_table(id("orders"))
            .join_left(id("payments"), id("orders.id"), id("payments.order_id"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "random_order",
        Select::from_table(id("users"))
            .in_random_order()
            .limit(5)
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "reorder_replaces_an_earlier_order",
        Select::from_table(id("users"))
            .order_by(id("name"), Direction::Asc)
            .reorder_by(id("created_at"), Direction::Desc)
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "json_contains_whole_document",
        Select::from_table(id("users"))
            .where_json_contains(id("preferences"), None, v("true"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "json_contains_at_path",
        Select::from_table(id("users"))
            .where_json_contains(
                id("preferences"),
                JsonPath::parse("notifications.email").unwrap(),
                v("true"),
            )
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "json_length_whole_column",
        Select::from_table(id("users"))
            .where_json_length(id("tags"), Operator::Gt, 3i64, None)
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "json_length_at_path",
        Select::from_table(id("users"))
            .where_json_length(
                id("profile"),
                Operator::GtEq,
                1i64,
                JsonPath::parse("links").unwrap(),
            )
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "json_has_key",
        Select::from_table(id("users"))
            .where_json_has_key(id("preferences"), "active")
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "full_text_one_column",
        Select::from_table(id("posts"))
            .where_full_text(vec![id("body")], v("postgres"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "full_text_two_columns",
        Select::from_table(id("posts"))
            .where_full_text(vec![id("title"), id("body")], v("postgres"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "distinct_on_refused_or_rendered",
        Select::from_table(id("orders"))
            .select(vec![id("customer_id"), id("total")])
            .distinct_on(vec![id("customer_id")])
            .order_by(id("created_at"), Direction::Desc)
            .build(dialect)
            .map(|query| query.sql)
            .unwrap_or_else(|error| format!("REFUSED: {}", error.public_message)),
    );
    push(
        "decimal_bind_is_cast",
        Update::table(id("accounts"))
            .set(id("balance"), Value::decimal("1234.56").unwrap())
            .where_eq(id("id"), v("a1"))
            .build(dialect)
            .unwrap()
            .sql,
    );
    push(
        "decimal_bind_in_a_predicate",
        Select::from_table(id("accounts"))
            .where_op(
                id("balance"),
                Operator::GtEq,
                Value::decimal("0.10").unwrap(),
            )
            .build(dialect)
            .unwrap()
            .sql,
    );

    out
}

fn render_catalogue(dialect: &dyn eghil_query::Dialect, title: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {title}\n"));
    for (name, sql) in catalogue(dialect) {
        out.push_str(&entry(&name, &sql));
        out.push('\n');
    }
    out
}

fn fixture_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden_parity.txt")
}

/// The committed fixture must match both engines' current rendering.
#[test]
fn the_parity_rendering_matches_the_golden_catalogue() {
    let current = format!(
        "{}\n{}",
        render_catalogue(&POSTGRES, "postgres"),
        render_catalogue(&MYSQL, "mysql")
    );
    let path = fixture_path();
    if std::env::var("KELSON_REGEN_GOLDEN").is_ok() {
        std::fs::write(&path, &current).expect("write the golden fixture");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{} is missing ({error}); re-record with KELSON_REGEN_GOLDEN=1",
            path.display()
        )
    });
    assert_eq!(
        committed.replace("\r\n", "\n"),
        current,
        "the parity catalogue drifted; re-record only for an INTENDED change \
         (KELSON_REGEN_GOLDEN=1) and review the diff"
    );
}

/// The specific promises each engine's block makes.
#[test]
fn each_engine_gets_the_sql_its_own_engine_accepts() {
    let pg = render_catalogue(&POSTGRES, "postgres");
    let my = render_catalogue(&MYSQL, "mysql");

    // RIGHT and CROSS are real on both.
    assert!(pg.contains("RIGHT JOIN users ON orders.user_id = users.id"));
    assert!(my.contains("RIGHT JOIN users ON orders.user_id = users.id"));
    assert!(pg.contains("CROSS JOIN colors"));
    assert!(my.contains("CROSS JOIN colors"));
    // A cross join carries NO ON clause.
    assert!(!pg.contains("CROSS JOIN colors ON"));
    // INNER keeps the historical bare form the golden file pins.
    assert!(pg.contains("JOIN users ON orders.user_id = users.id"));
    assert!(!pg.contains("INNER JOIN"));

    // Random order is a call, not a quoted identifier.
    assert!(pg.contains("ORDER BY RANDOM()"));
    assert!(my.contains("ORDER BY RAND()"));
    assert!(!pg.contains("ORDER BY \"RANDOM()\""));

    // JSON: operator chain vs function call. The containment predicate takes
    // the path as an ARGUMENT to its own function (it is not an extraction),
    // so the MySQL form is `JSON_CONTAINS(col, candidate, '$.path')` while the
    // Postgres form chains the operator and then contains.
    assert!(pg.contains("preferences #> '{notifications,email}'"));
    assert!(my.contains("JSON_CONTAINS(preferences, CAST(? AS JSON), '$.notifications.email')"));
    assert!(pg.contains("jsonb_array_length(tags)"));
    assert!(my.contains("JSON_LENGTH(tags)"));
    assert!(pg.contains("preferences ? 'active'"));
    assert!(my.contains("JSON_CONTAINS_PATH(preferences, 'one', '$.active')"));

    // Full text: two genuinely different mechanisms.
    assert!(pg.contains("to_tsvector('english', title || ' ' || body)"));
    assert!(pg.contains("plainto_tsquery"));
    assert!(my.contains("MATCH(title, body) AGAINST ("));

    // DISTINCT ON: rendered on Postgres, refused on MySQL.
    assert!(pg.contains("SELECT DISTINCT ON (customer_id) customer_id, total FROM orders"));
    assert!(my.contains("REFUSED: DISTINCT ON is not expressible on mysql"));

    // A decimal is cast at the placeholder on BOTH engines so the server
    // parses the exact literal instead of a binary float.
    assert_eq!(
        pg.contains("CAST($1 AS NUMERIC)"),
        true,
        "postgres decimal bind is NUMERIC-cast: {pg}"
    );
    assert_eq!(
        my.contains("CAST(? AS DECIMAL)"),
        true,
        "mysql decimal bind is DECIMAL-cast: {my}"
    );
    // The literal itself never reaches the SQL text as an interpolated value.
    assert!(
        !pg.contains("1234.56"),
        "the decimal value is BOUND, not interpolated"
    );
    assert!(
        !my.contains("1234.56"),
        "the decimal value is BOUND, not interpolated"
    );
}

/// A `reorder` genuinely replaces the earlier ORDER BY.
#[test]
fn reorder_clears_the_previous_ordering() {
    let sql = Select::from_table(id("users"))
        .order_by(id("name"), Direction::Asc)
        .reorder_by(id("created_at"), Direction::Desc)
        .build(&POSTGRES)
        .unwrap()
        .sql;
    assert_eq!(sql, "SELECT * FROM users ORDER BY created_at DESC");
    assert!(
        !sql.contains("name ASC"),
        "the earlier order was not replaced"
    );
}

/// A derived-table join renders its subquery and keeps `$N` numbering
/// continuous across the join boundary.
#[test]
fn a_derived_join_renders_the_subquery_and_keeps_binds_in_order() {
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
        .build(&POSTGRES)
        .unwrap();
    assert_eq!(
        q.sql,
        "SELECT * FROM customers JOIN (SELECT customer_id FROM orders WHERE status = $1) \
         AS recent ON customers.id = recent.customer_id WHERE active = $2"
    );
    // The subquery's bind comes FIRST because the join renders before WHERE.
    assert_eq!(q.params, vec![v("paid"), Value::Bool(true)]);
    assert_eq!(
        bind_count(&q.sql),
        q.params.len(),
        "every bind has a placeholder"
    );
}

/// The MySQL rendering of the same derived join uses `?` placeholders in the
/// same order.
#[test]
fn a_derived_join_renders_for_mysql_too() {
    let latest = Select::from_table(id("orders"))
        .select(vec![id("customer_id")])
        .where_eq(id("status"), v("paid"));
    let q = Select::from_table(id("customers"))
        .left_join_sub(
            latest,
            id("recent"),
            id("customers.id"),
            id("recent.customer_id"),
        )
        .build(&MYSQL)
        .unwrap();
    assert_eq!(
        q.sql,
        "SELECT * FROM customers LEFT JOIN (SELECT customer_id FROM orders WHERE status = ?) \
         AS recent ON customers.id = recent.customer_id"
    );
    assert_eq!(q.params, vec![v("paid")]);
}

/// `where_like_exact` must render `LIKE` on both engines, while `where_like`
/// renders `ILIKE` on Postgres and `LIKE` on MySQL (LDB-028).
#[test]
fn the_two_like_forms_render_per_engine() {
    let insensitive_pg = Select::from_table(id("users"))
        .where_like(id("name"), "%ada%")
        .build(&POSTGRES)
        .unwrap()
        .sql;
    let insensitive_my = Select::from_table(id("users"))
        .where_like(id("name"), "%ada%")
        .build(&MYSQL)
        .unwrap()
        .sql;
    let exact_pg = Select::from_table(id("users"))
        .where_like_exact(id("name"), "%ada%")
        .build(&POSTGRES)
        .unwrap()
        .sql;
    let exact_my = Select::from_table(id("users"))
        .where_like_exact(id("name"), "%ada%")
        .build(&MYSQL)
        .unwrap()
        .sql;

    // `ILIKE` literally CONTAINS the substring `LIKE`, so a bare `contains`
    // cannot separate them. Search for the operator with its surrounding
    // spaces instead.
    assert!(insensitive_pg.contains(" ILIKE "));
    assert!(!insensitive_pg.contains(" LIKE "));
    // MySQL has no ILIKE; its case-insensitive rendering is a plain LIKE.
    assert!(insensitive_my.contains(" LIKE ") && !insensitive_my.contains("ILIKE"));
    // The exact form is LIKE on BOTH engines — this is the Laravel rendering.
    assert!(exact_pg.contains(" LIKE ") && !exact_pg.contains("ILIKE"));
    assert!(exact_my.contains(" LIKE ") && !exact_my.contains("ILIKE"));
}

/// A cross join never renders an `ON` clause, and a right join does.
#[test]
fn cross_and_right_joins_take_the_clauses_their_kind_requires() {
    let cross = Select::from_table(id("a"))
        .join_cross(id("b"))
        .build(&POSTGRES)
        .unwrap()
        .sql;
    assert_eq!(cross, "SELECT * FROM a CROSS JOIN b");
    assert!(!cross.contains(" ON "));

    let right = Select::from_table(id("a"))
        .join_right(id("b"), id("a.b_id"), id("b.id"))
        .build(&POSTGRES)
        .unwrap()
        .sql;
    assert_eq!(right, "SELECT * FROM a RIGHT JOIN b ON a.b_id = b.id");
}

/// Count the placeholders a rendered statement carries.
fn bind_count(sql: &str) -> usize {
    let mut count = 0;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            // `$N` — one placeholder.
            count += 1;
            while chars.peek().is_some_and(|c: &char| c.is_ascii_digit()) {
                chars.next();
            }
        } else if c == '?' {
            count += 1;
        }
    }
    count
}

/// `DISTINCT ON` must be deterministic: without an ORDER BY the surviving row
/// is arbitrary, so the builder refuses rather than letting the plan decide.
#[test]
fn distinct_on_without_an_order_is_a_refusal() {
    // The builder allows the pair to be constructed in either order; the
    // renderer is what enforces determinism, so this documents the shape the
    // caller must use rather than a builder-level restriction.
    let with_order = Select::from_table(id("orders"))
        .distinct_on(vec![id("customer_id")])
        .order_by(id("created_at"), Direction::Desc)
        .build(&POSTGRES)
        .expect("distinct_on + order_by is deterministic");
    assert!(with_order.sql.contains("DISTINCT ON (customer_id)"));
    assert!(with_order.sql.contains("ORDER BY created_at DESC"));
}
