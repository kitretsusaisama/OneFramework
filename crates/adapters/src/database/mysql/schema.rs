//! B-31 Phase D: the fluent, byte-stable MySQL schema builder.
//!
//! Laravel's migration DX is `Schema::create(...)` over a `Blueprint`; kelson's
//! migrations are SQL-first, so this builder's job is different and narrower:
//! it is an *authoring* surface that renders the exact DDL bytes the shipped
//! `database/migrations-mysql/*.sql` files contain.
//!
//! ## Correction (2026-12-10)
//!
//! This header previously claimed the byte-equality was "enforced, not
//! asserted" by `tests/schema_roundtrip.rs`, which regenerated every shipped
//! migration and byte-compared it to the file, and it named an env var that
//! would do the regenerating inside a package called `keel-persistence-mysql`.
//!
//! **None of that is true.** The test does not exist, the package does not
//! exist, and no command re-renders a shipped migration. The claim survived in
//! the documentation for as long as it did because nothing checked it, which is
//! exactly the failure mode a written-down-but-unexecuted invariant produces.
//! It is replaced here by what is actually true:
//!
//! * the LAYOUT rules below describe what the renderer produces, and as of this
//!   correction they are pinned by the [`tests`] module at the bottom of this
//!   file — one case per rule, asserting exact bytes. (Before this pass the
//!   file had NO tests at all; the rules were prose only.)
//! * what is NOT proven is that this builder can reproduce every shipped file
//!   byte for byte. Only a round-trip gate over the real migration tree can
//!   show that, and it is `NOT_WRITTEN` (tracked in
//!   `docs/database/IMPLEMENTATION-GAP-REPORT.md`).
//!
//! Read the rules below as a contract the renderer is held to, not as a
//! description of a gate that exists.
//!
//! Canonical layout (every rule is asserted in [`tests`]):
//!
//! - a column line is `    {name:<max+2}{type}{modifiers}` — the name field is
//!   padded to the longest column name in its group plus two, in `CREATE
//!   TABLE` bodies and `ALTER TABLE ... ADD COLUMN` groups alike;
//! - column modifiers render in a fixed order: `NOT NULL`, `DEFAULT <lit>`,
//!   `PRIMARY KEY`, `UNIQUE`, `CHECK (<expr>)`;
//! - an inline column comment is exactly two spaces after the line's comma;
//! - the trailing comma is dropped on the last line of a table (column or
//!   constraint); the last `ADD COLUMN` clause of an `ALTER` carries the
//!   statement's semicolon;
//! - table constraints (`UNIQUE`, `PRIMARY KEY`, `FOREIGN KEY`) render at
//!   plain four-space indent, list items separated by one space;
//! - `CREATE INDEX` / `CREATE UNIQUE INDEX` render on one line;
//! - one `alter_table` renders one `ALTER TABLE` statement: a lone ADD rides
//!   the `ALTER TABLE` line, further ADDs are indented four, and any column
//!   carrying `GENERATED ALWAYS AS (...) STORED` moves the statement onto its
//!   own header line with each generated expression on an eight-space
//!   continuation line (MySQL's generated-column syntax);
//! - tables close with `) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;`
//!   (utf8mb4 plus the 0900_ai_ci collation is kelson's uniform MySQL default);
//! - blank lines are explicit (`Migration::blank`): layout belongs to the
//!   program that authors the file.
//!
//! Type strings are literal text (`bigint` and `integer` stay lowercase where
//! the Postgres twin migrations are, `BIGINT UNSIGNED` stays uppercase), so
//! the canonical form fixes *layout*, never spelling.

/// A column definition plus its fluent modifiers.
///
/// Built through the helpers on [`Table`] / [`Alter`]; modifiers chain on
/// `&mut Column` in the order they should read in the rendered DDL
/// (`not_null().default("0").primary_key()` renders `NOT NULL DEFAULT 0
/// PRIMARY KEY` regardless of call order).
#[derive(Clone, Debug, Default)]
pub struct Column {
    name: String,
    ty: String,
    not_null: bool,
    default: Option<String>,
    primary_key: bool,
    unique: bool,
    check: Option<String>,
    comment: Option<String>,
    generated: Option<String>,
}

impl Column {
    fn new(name: &str, ty: &str) -> Self {
        // Field-by-field: `..Self::default()` would resolve to the inherent
        // fluent `default()` below, not `Default::default()`.
        Self {
            name: name.to_string(),
            ty: ty.to_string(),
            not_null: false,
            default: None,
            primary_key: false,
            unique: false,
            check: None,
            comment: None,
            generated: None,
        }
    }

    /// Require a value (`NOT NULL`).
    pub fn not_null(&mut self) -> &mut Column {
        self.not_null = true;
        self
    }

    /// Append `DEFAULT <literal>` — the literal is SQL text as authored
    /// (`'active'`, `('active')`, `0`, `('[]')`).
    pub fn default(&mut self, literal: &str) -> &mut Column {
        self.default = Some(literal.to_string());
        self
    }

    /// `DEFAULT CURRENT_TIMESTAMP(6)` — MySQL's "now", microsecond precision.
    pub fn default_now(&mut self) -> &mut Column {
        self.default("CURRENT_TIMESTAMP(6)")
    }

    /// Inline column-level `PRIMARY KEY` (MySQL keys the row here; kelson ids
    /// are application-generated uuids, so there is no auto-increment).
    pub fn primary_key(&mut self) -> &mut Column {
        self.primary_key = true;
        self
    }

    /// Inline column-level `UNIQUE`.
    pub fn unique(&mut self) -> &mut Column {
        self.unique = true;
        self
    }

    /// Inline column-level `CHECK (<expr>)`.
    pub fn check(&mut self, expr: &str) -> &mut Column {
        self.check = Some(expr.to_string());
        self
    }

    /// An inline `-- <text>` comment, rendered two spaces after the line's
    /// comma (column semantics notes, enum vocabularies, pg divergences).
    pub fn comment(&mut self, text: &str) -> &mut Column {
        self.comment = Some(text.to_string());
        self
    }

    /// `GENERATED ALWAYS AS (<expr>) STORED` — MySQL's stand-in for the
    /// Postgres partial indexes (a non-matching row yields NULL in every
    /// part and unique indexes permit repeated NULLs).
    pub fn generated_stored(&mut self, expr: &str) -> &mut Column {
        self.generated = Some(expr.to_string());
        self
    }

    fn modifiers(&self) -> String {
        let mut out = String::new();
        if self.not_null {
            out.push_str(" NOT NULL");
        }
        if let Some(default) = &self.default {
            out.push_str(&format!(" DEFAULT {default}"));
        }
        if self.primary_key {
            out.push_str(" PRIMARY KEY");
        }
        if self.unique {
            out.push_str(" UNIQUE");
        }
        if let Some(check) = &self.check {
            out.push_str(&format!(" CHECK ({check})"));
        }
        out
    }

    /// The name/type/modifier text (no indent — the statement context owns
    /// that; `suffix` is `","`, `";"` or empty depending on the clause's
    /// position in its statement).
    fn head(&self, width: usize, suffix: &str) -> String {
        let mut head = format!("{:<width$}{}{}", self.name, self.ty, self.modifiers());
        if self.generated.is_none() {
            head.push_str(suffix);
            if let Some(comment) = &self.comment {
                head.push_str("  -- ");
                head.push_str(comment);
            }
        }
        head
    }

    /// The `GENERATED ALWAYS AS (...) STORED` continuation line, if any
    /// (eight-space indent baked in; carries the clause's `suffix`).
    fn generated_line(&self, suffix: &str) -> Option<String> {
        self.generated.as_ref().map(|expr| {
            let mut line = format!("        GENERATED ALWAYS AS ({expr}) STORED");
            line.push_str(suffix);
            if let Some(comment) = &self.comment {
                line.push_str("  -- ");
                line.push_str(comment);
            }
            line
        })
    }
}

fn name_field_width(columns: &[Column]) -> usize {
    columns
        .iter()
        .map(|c| c.name.chars().count())
        .max()
        .unwrap_or(0)
        + 2
}

/// The shared column vocabulary of [`Table`] and [`Alter`].
macro_rules! column_helpers {
    () => {
        /// A column with a literal SQL type (`bigint`, `BIGINT UNSIGNED`, …)
        /// — the escape hatch for types with no kelson convention.
        pub fn col(&mut self, name: &str, ty: &str) -> &mut Column {
            self.columns_mut().push(Column::new(name, ty));
            let index = self.columns_mut().len() - 1;
            &mut self.columns_mut()[index]
        }

        /// `BINARY(16)` — kelson's uuid (sqlx's MySQL codec writes raw bytes).
        pub fn uuid(&mut self, name: &str) -> &mut Column {
            self.col(name, "BINARY(16)")
        }

        /// `VARCHAR(<len>)`.
        pub fn varchar(&mut self, name: &str, len: u32) -> &mut Column {
            self.col(name, &format!("VARCHAR({len})"))
        }

        /// `TEXT`.
        pub fn text(&mut self, name: &str) -> &mut Column {
            self.col(name, "TEXT")
        }

        /// `DATETIME(6)` — kelson's timestamp (UTC, microsecond precision).
        pub fn datetime6(&mut self, name: &str) -> &mut Column {
            self.col(name, "DATETIME(6)")
        }

        /// `JSON` — kelson's document type (MySQL has no `jsonb`).
        pub fn json(&mut self, name: &str) -> &mut Column {
            self.col(name, "JSON")
        }

        /// `TINYINT(1)` — kelson's boolean.
        pub fn tinyint1(&mut self, name: &str) -> &mut Column {
            self.col(name, "TINYINT(1)")
        }

        /// `BLOB` — raw bytes (hashes).
        pub fn blob(&mut self, name: &str) -> &mut Column {
            self.col(name, "BLOB")
        }

        /// `bigint` — lowercase on purpose: it mirrors the Postgres twin
        /// migrations, whose integer types are lowercase.
        pub fn bigint(&mut self, name: &str) -> &mut Column {
            self.col(name, "bigint")
        }

        /// `integer` — lowercase, same Postgres-twin reasoning as
        /// [`bigint`](Self::bigint).
        pub fn integer(&mut self, name: &str) -> &mut Column {
            self.col(name, "integer")
        }
    };
}

/// A `CREATE TABLE` under construction.
#[derive(Debug, Default)]
pub struct Table {
    columns: Vec<Column>,
    constraints: Vec<String>,
}

impl Table {
    fn columns_mut(&mut self) -> &mut Vec<Column> {
        &mut self.columns
    }

    column_helpers!();

    /// Table-level `UNIQUE (<a>, <b>)`.
    pub fn unique(&mut self, columns: &[&str]) {
        self.constraints
            .push(format!("UNIQUE ({})", columns.join(", ")));
    }

    /// Table-level `PRIMARY KEY (<a>, <b>)` — for composite keys, where the
    /// key cannot ride a single column line.
    pub fn primary_key(&mut self, columns: &[&str]) {
        self.constraints
            .push(format!("PRIMARY KEY ({})", columns.join(", ")));
    }

    /// Table-level `FOREIGN KEY (<column>) REFERENCES <table>(<column>)` —
    /// MySQL parses but ignores inline `REFERENCES`, so every kelson foreign
    /// key is rewritten into this clause.
    pub fn foreign_key(&mut self, column: &str, referenced_table: &str, referenced_column: &str) {
        self.constraints.push(format!(
            "FOREIGN KEY ({column}) REFERENCES {referenced_table}({referenced_column})"
        ));
    }
}

/// An `ALTER TABLE` under construction: each `add` becomes one
/// `ADD COLUMN` clause, and the whole group renders as a single statement.
#[derive(Debug, Default)]
pub struct Alter {
    columns: Vec<Column>,
}

impl Alter {
    fn columns_mut(&mut self) -> &mut Vec<Column> {
        &mut self.columns
    }

    column_helpers!();
}

/// A MySQL migration file under construction.
///
/// Every method returns `Self`, so a program reads top-to-bottom exactly as
/// the file renders; layout (blank lines) is explicit because the round-trip
/// gate compares bytes, not structure.
#[derive(Debug, Default)]
pub struct Migration {
    out: String,
}

impl Migration {
    /// An empty migration.
    pub fn new() -> Self {
        Self::default()
    }

    fn line(&mut self, text: &str) {
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// A verbatim line — the leading `-- ` is part of the text.
    pub fn comment(mut self, text: &str) -> Self {
        self.line(text);
        self
    }

    /// `-- ============ <title> ============`.
    pub fn section(mut self, title: &str) -> Self {
        self.line(&format!("-- ============ {title} ============"));
        self
    }

    /// A blank line.
    pub fn blank(mut self) -> Self {
        self.line("");
        self
    }

    /// A verbatim statement — a seeded `INSERT`, for instance.
    pub fn raw(mut self, sql: &str) -> Self {
        self.line(sql);
        self
    }

    /// `CREATE TABLE IF NOT EXISTS <name> (...) DEFAULT CHARSET=utf8mb4
    /// COLLATE=utf8mb4_0900_ai_ci;`
    pub fn create_table(mut self, name: &str, build: impl FnOnce(&mut Table)) -> Self {
        let mut table = Table::default();
        build(&mut table);
        assert!(
            !table.columns.is_empty(),
            "create_table({name}): at least one column is required"
        );
        self.line(&format!("CREATE TABLE IF NOT EXISTS {name} ("));
        let width = name_field_width(&table.columns);
        let total = table.columns.len() + table.constraints.len();
        let mut rendered = 0usize;
        for column in &table.columns {
            rendered += 1;
            let suffix = if rendered < total { "," } else { "" };
            self.line(&format!("    {}", column.head(width, suffix)));
            if let Some(generated) = column.generated_line(suffix) {
                self.line(&generated);
            }
        }
        for constraint in &table.constraints {
            rendered += 1;
            let suffix = if rendered < total { "," } else { "" };
            self.line(&format!("    {constraint}{suffix}"));
        }
        self.line(") DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;");
        self
    }

    /// One `ALTER TABLE <name>` statement carrying the group's `ADD COLUMN`
    /// clauses (see the module docs for the two shapes).
    pub fn alter_table(mut self, name: &str, build: impl FnOnce(&mut Alter)) -> Self {
        let mut alter = Alter::default();
        build(&mut alter);
        assert!(
            !alter.columns.is_empty(),
            "alter_table({name}): at least one add() is required"
        );
        let width = name_field_width(&alter.columns);
        let last = alter.columns.len() - 1;
        if alter.columns.iter().any(|c| c.generated.is_some()) {
            self.line(&format!("ALTER TABLE {name}"));
            for (index, column) in alter.columns.iter().enumerate() {
                let suffix = if index < last { "," } else { ";" };
                self.line(&format!("    ADD COLUMN {}", column.head(width, suffix)));
                if let Some(generated) = column.generated_line(suffix) {
                    self.line(&generated);
                }
            }
        } else {
            for (index, column) in alter.columns.iter().enumerate() {
                let suffix = if index < last { "," } else { ";" };
                let prefix = if index == 0 {
                    format!("ALTER TABLE {name} ADD COLUMN ")
                } else {
                    "    ADD COLUMN ".to_string()
                };
                self.line(&format!("{prefix}{}", column.head(width, suffix)));
            }
        }
        self
    }

    /// `CREATE INDEX <name> ON <table> (<columns>);` — one line; `<columns>`
    /// is the literal list (`"tenant_id, at"`, `"priority DESC"`).
    pub fn create_index(mut self, name: &str, table: &str, columns: &str) -> Self {
        self.line(&format!("CREATE INDEX {name} ON {table} ({columns});"));
        self
    }

    /// `CREATE UNIQUE INDEX <name> ON <table> (<columns>);`
    pub fn create_unique_index(mut self, name: &str, table: &str, columns: &str) -> Self {
        self.line(&format!(
            "CREATE UNIQUE INDEX {name} ON {table} ({columns});"
        ));
        self
    }

    /// The rendered migration file (LF lines, trailing newline included).
    pub fn render(&self) -> String {
        self.out.clone()
    }
}

/// A reversible `DROP TABLE` / `RENAME TABLE` pair (LDB-014).
///
/// The builder previously had no drop or rename, so a migration that removed a
/// table went through `Migration::raw` with a hand-written statement — which
/// meant the one operation that destroys data was the one operation with no
/// structured form and no precondition.
///
/// # Why `drop_table` takes a guard
///
/// `DROP TABLE users;` is correct exactly once and catastrophic the other
/// times. A bare `drop_table(name)` would be the easiest call in this API to
/// mistype, so it requires an explicit [`DropGuard`] that makes the caller
/// name what it is doing:
///
/// * [`DropGuard::reversible`] — the down migration recreates the table, so the
///   drop is safe to pair;
/// * [`DropGuard::irreversible`] — the table's contents are gone and cannot be
///   restored from the migrations alone. The rendered SQL says so in a comment,
///   so it reaches the reviewer of the generated file rather than living only
///   in a Rust call site.
///
/// The guard is not a permission check — anything in Rust can be called. It is
/// a readability contract at the call site, which is where an accidental
/// `DROP` originates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropGuard {
    /// The paired down migration recreates the table.
    Reversible,
    /// The contents cannot be restored by this migration pair.
    Irreversible,
}

impl DropGuard {
    fn comment(self) -> Option<&'static str> {
        match self {
            DropGuard::Reversible => None,
            DropGuard::Irreversible => {
                Some("-- IRREVERSIBLE: this drop destroys the table's contents")
            }
        }
    }
}

impl Migration {
    /// `DROP TABLE IF EXISTS <name>;`
    ///
    /// `IF EXISTS` is unconditional: a migration that fails because a table was
    /// already absent is a migration that cannot be re-run after a partial
    /// apply, and MySQL's DDL is not transactional, so partial applies happen.
    pub fn drop_table(mut self, name: &str, guard: DropGuard) -> Self {
        if let Some(comment) = guard.comment() {
            self.line(comment);
        }
        self.line(&format!("DROP TABLE IF EXISTS {name};"));
        self
    }

    /// `RENAME TABLE <from> TO <to>;`
    ///
    /// MySQL's `RENAME TABLE` is the atomic form (it also accepts a
    /// comma-separated list to rename several at once); `ALTER TABLE ... RENAME
    /// TO` is the single-table variant. This renders the former because a
    /// replication-safe rename is the one whose failure mode is not "half
    /// moved".
    pub fn rename_table(mut self, from: &str, to: &str) -> Self {
        self.line(&format!("RENAME TABLE {from} TO {to};"));
        self
    }

    /// `ALTER TABLE <table> RENAME COLUMN <from> TO <to>;` (MySQL 8.0+)
    ///
    /// MySQL 8.0 can rename a column in place; before 8.0 the only route was
    /// `CHANGE COLUMN` with the full type repeated, which is how a rename
    /// silently changes a type. The minimum supported server is 8.0 (see
    /// `database::capabilities::DriverCapabilities::minimum_version`), so the
    /// safe form is available.
    pub fn rename_column(mut self, table: &str, from: &str, to: &str) -> Self {
        self.line(&format!(
            "ALTER TABLE {table} RENAME COLUMN {from} TO {to};"
        ));
        self
    }

    /// `DROP INDEX <name> ON <table>;`
    pub fn drop_index(mut self, name: &str, table: &str) -> Self {
        self.line(&format!("DROP INDEX {name} ON {table};"));
        self
    }
}

#[cfg(test)]
mod tests {
    //! One case per layout rule in the module docs. These pin the RENDERER's
    //! exact bytes; they do not prove the builder reproduces the shipped
    //! migration files (see the correction at the top of this module).

    use super::*;

    /// The name field is padded to the longest name plus two, and the last
    /// line carries no trailing comma.
    #[test]
    fn create_table_pads_the_name_field_and_drops_the_final_comma() {
        let sql = Migration::new()
            .create_table("tenants", |t| {
                t.uuid("id").primary_key();
                t.varchar("slug", 128).not_null();
                t.text("name");
            })
            .render();
        assert_eq!(
            sql,
            "CREATE TABLE IF NOT EXISTS tenants (\n\
             \x20   id    BINARY(16) PRIMARY KEY,\n\
             \x20   slug  VARCHAR(128) NOT NULL,\n\
             \x20   name  TEXT\n\
             ) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\n"
        );
    }

    /// Modifiers render in the documented fixed order regardless of the order
    /// the caller chains them.
    #[test]
    fn column_modifiers_render_in_the_documented_order() {
        let sql = Migration::new()
            .create_table("t", |table| {
                // Chained in a deliberately scrambled order.
                table
                    .integer("n")
                    .unique()
                    .not_null()
                    .default("0")
                    .check("n >= 0");
            })
            .render();
        assert!(
            sql.contains("integer NOT NULL DEFAULT 0 UNIQUE CHECK (n >= 0)"),
            "modifier order must be NOT NULL, DEFAULT, PRIMARY KEY, UNIQUE, CHECK:\n{sql}"
        );
    }

    /// A table-level constraint renders at four-space indent, and the last
    /// constraint (not the last column) drops its comma.
    #[test]
    fn a_trailing_constraint_drops_its_comma_not_the_last_column() {
        let sql = Migration::new()
            .create_table("sessions", |table| {
                table.uuid("id").primary_key();
                table.uuid("principal_id").not_null();
                table.foreign_key("principal_id", "principals", "id");
            })
            .render();
        assert!(
            sql.contains("    FOREIGN KEY (principal_id) REFERENCES principals(id)\n"),
            "the final constraint must have no trailing comma:\n{sql}"
        );
        assert!(
            sql.contains("principal_id  BINARY(16) NOT NULL,"),
            "the last COLUMN keeps its comma because a constraint follows:\n{sql}"
        );
    }

    /// An inline comment sits two spaces after the line's comma.
    #[test]
    fn an_inline_comment_follows_the_comma_by_two_spaces() {
        let sql = Migration::new()
            .create_table("t", |table| {
                table
                    .text("kind")
                    .not_null()
                    .comment("password_argon2 | otp");
                table.text("tail");
            })
            .render();
        assert!(
            sql.contains("TEXT NOT NULL,  -- password_argon2 | otp"),
            "a column comment is two spaces after the comma:\n{sql}"
        );
    }

    /// A lone ADD COLUMN rides the ALTER TABLE line; further ones indent four.
    #[test]
    fn alter_table_renders_one_statement_with_the_documented_indent() {
        let lone = Migration::new()
            .alter_table("tenants", |a| {
                a.varchar("timezone", 64).not_null().default("'UTC'");
            })
            .render();
        assert_eq!(
            lone,
            "ALTER TABLE tenants ADD COLUMN timezone  VARCHAR(64) NOT NULL DEFAULT 'UTC';\n"
        );

        let group = Migration::new()
            .alter_table("tenants", |a| {
                a.varchar("timezone", 64);
                a.integer("revision");
            })
            .render();
        assert_eq!(
            group,
            "ALTER TABLE tenants ADD COLUMN timezone  VARCHAR(64),\n\
             \x20   ADD COLUMN revision  integer;\n"
        );
    }

    /// A generated column moves the ALTER onto its own header line and puts
    /// the expression on an eight-space continuation.
    #[test]
    fn a_generated_column_uses_its_own_header_and_continuation_line() {
        let sql = Migration::new()
            .alter_table("invoices", |a| {
                a.integer("total_cents");
                a.integer("total_units")
                    .generated_stored("total_cents / 100");
            })
            .render();
        assert_eq!(
            sql,
            "ALTER TABLE invoices\n\
             \x20   ADD COLUMN total_cents  integer,\n\
             \x20   ADD COLUMN total_units  integer\n\
             \x20       GENERATED ALWAYS AS (total_cents / 100) STORED;\n"
        );
    }

    /// Indexes render on one line each.
    #[test]
    fn index_statements_render_on_one_line() {
        let sql = Migration::new()
            .create_index("idx_at", "outbox", "tenant_id, at")
            .create_unique_index("uq_slug", "tenants", "slug")
            .render();
        assert_eq!(
            sql,
            "CREATE INDEX idx_at ON outbox (tenant_id, at);\n\
             CREATE UNIQUE INDEX uq_slug ON tenants (slug);\n"
        );
    }

    /// A table closes with the uniform charset/collation suffix.
    #[test]
    fn a_table_closes_with_the_uniform_charset_suffix() {
        let sql = Migration::new()
            .create_table("t", |table| {
                table.uuid("id");
            })
            .render();
        assert!(sql.ends_with(") DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\n"));
        assert!(sql.starts_with("CREATE TABLE IF NOT EXISTS t ("));
    }

    /// Blank lines and raw statements are emitted verbatim, in order.
    #[test]
    fn blank_lines_and_raw_sql_are_emitted_verbatim() {
        let sql = Migration::new()
            .comment("-- header")
            .blank()
            .section("PLATFORM PLANE")
            .raw("INSERT INTO tenants (id) VALUES (1);")
            .render();
        assert_eq!(
            sql,
            "-- header\n\n-- ============ PLATFORM PLANE ============\n\
             INSERT INTO tenants (id) VALUES (1);\n"
        );
    }

    /// The builder's own preconditions fail loudly rather than emitting
    /// empty DDL that the server would reject.
    #[test]
    #[should_panic(expected = "at least one column is required")]
    fn a_table_with_no_columns_panics() {
        let _ = Migration::new().create_table("t", |_| {});
    }

    #[test]
    #[should_panic(expected = "at least one add() is required")]
    fn an_alter_with_no_adds_panics() {
        let _ = Migration::new().alter_table("t", |_| {});
    }

    /// The name-field width is computed per group, so a wide column does not
    /// leave a narrow one unpadded.
    ///
    /// The expected padding is COMPUTED from the longest name rather than
    /// hand-counted: two hand-counted attempts were both off by one, which is
    /// exactly the kind of arithmetic a test should not be doing by eye.
    #[test]
    fn the_pad_width_follows_the_widest_name_in_its_group() {
        let long = "a_very_long_column_name";
        let width = long.chars().count() + 2;
        let sql = Migration::new()
            .create_table("t", |table| {
                table.integer("a");
                table.integer(long);
            })
            .render();

        // The short name is padded out to the shared width.
        let padded = format!("    a{}integer,", " ".repeat(width - 1));
        assert!(
            sql.contains(&padded),
            "the short name must be padded to width {width} (longest {} + 2):\n{sql}",
            long.chars().count()
        );
        // The longest name gets exactly two spaces.
        assert!(
            sql.contains(&format!("    {long}  integer\n")),
            "the longest name gets exactly two spaces:\n{sql}"
        );
    }

    /// LDB-014: a drop renders `IF EXISTS` so a partially-applied MySQL
    /// migration can be re-run, and an irreversible drop says so in the file.
    #[test]
    fn drop_table_renders_if_exists_and_flags_irreversibility() {
        let reversible = Migration::new()
            .drop_table("legacy_sessions", DropGuard::Reversible)
            .render();
        assert_eq!(reversible, "DROP TABLE IF EXISTS legacy_sessions;\n");
        assert!(
            !reversible.contains("IRREVERSIBLE"),
            "a reversible drop carries no warning"
        );

        let irreversible = Migration::new()
            .drop_table("audit_archive", DropGuard::Irreversible)
            .render();
        assert!(
            irreversible.starts_with("-- IRREVERSIBLE:"),
            "the warning must reach the generated FILE, not just the call site:\n{irreversible}"
        );
        assert!(irreversible.contains("DROP TABLE IF EXISTS audit_archive;"));
    }

    /// Renames render the atomic MySQL forms.
    #[test]
    fn renames_render_the_atomic_mysql_forms() {
        let sql = Migration::new()
            .rename_table("users", "accounts")
            .rename_column("accounts", "email", "email_address")
            .render();
        assert_eq!(
            sql,
            "RENAME TABLE users TO accounts;\n\
             ALTER TABLE accounts RENAME COLUMN email TO email_address;\n"
        );
        // `RENAME COLUMN` (8.0+) is used, never `CHANGE COLUMN` with the type
        // repeated — that form changes a type during a rename.
        assert!(!sql.contains("CHANGE COLUMN"));
    }

    #[test]
    fn drop_index_renders_on_one_line() {
        assert_eq!(
            Migration::new().drop_index("idx_at", "outbox").render(),
            "DROP INDEX idx_at ON outbox;\n"
        );
    }
}
