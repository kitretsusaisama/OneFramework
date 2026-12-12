//! MySQL instant schema change support.
//!
//! This adapter deliberately accepts only the narrow `ALGORITHM=INSTANT`
//! subset. The former shadow-copy fallback copied a live table without a
//! write-capture/delta-replay mechanism; row-count equality did not detect
//! concurrent updates and could lose acknowledged writes. Non-INSTANT DDL
//! now fails before touching the source table. A future online-copy path must
//! implement change capture and cutover reconciliation, or acquire a
//! platform-enforced maintenance fence that every writer honors.

use eghil_foundation::AppError;
use sqlx::Row;

/// The prefix of the shadow table.
pub const SHADOW_PREFIX: &str = "_eghil_new_";
/// The prefix of the retired table (kept briefly, dropped at the end).
pub const RETIRED_PREFIX: &str = "_eghil_old_";

/// What an online change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineReport {
    /// The table that was changed.
    pub table: String,
    /// The path that ran.
    pub strategy: Strategy,
    /// The rows copied.
    pub rows_copied: u64,
    /// The rows the source held (the verification).
    pub source_rows: u64,
    /// The rows the shadow holds after the copy (the verification).
    pub shadow_rows: u64,
    /// Whether a shadow-table swap happened (false for INSTANT DDL).
    pub swapped: bool,
}

/// How the change was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// The engine's instant DDL did it (no copy, a brief lock).
    Instant,
    /// Historical strategy variant retained for wire/API compatibility.
    /// The current safe adapter never emits this variant because the live
    /// shadow-copy path is disabled pending write capture and cutover proof.
    #[deprecated(note = "live shadow-copy migration is disabled; only INSTANT DDL is supported")]
    Copy,
}

impl Strategy {
    /// The report spelling.
    ///
    /// Copy is deprecated (live shadow-copy migration is disabled) but must
    /// still round-trip to its historical string so previously written reports
    /// stay readable. Referring to it here is the compatibility surface, not use.
    #[allow(deprecated)]
    pub fn as_str(self) -> &'static str {
        match self {
            Strategy::Instant => "instant",
            Strategy::Copy => "copy",
        }
    }
}

/// A change to apply to a table.
#[derive(Debug, Clone)]
pub struct OnlineChange {
    /// The table to change.
    pub table: String,
    /// The DDL that produces the new shape (applied to the shadow table).
    ///
    /// For example `ADD COLUMN email VARCHAR(255) NOT NULL DEFAULT ''`.
    pub alter: String,
    /// The column the copy is ordered by (the primary key, or any unique
    /// indexed column).
    pub key: String,
    /// How many rows one copy statement moves.
    pub chunk: u64,
}

impl OnlineChange {
    /// A change with the default chunk size.
    pub fn new(table: impl Into<String>, alter: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            table: table.into(),
            alter: alter.into(),
            key: key.into(),
            chunk: 1_000,
        }
    }

    /// Set the copy chunk size.
    pub fn chunk(mut self, chunk: u64) -> Self {
        self.chunk = chunk.max(1);
        self
    }
}

/// Whether a change qualifies for the engine's instant DDL.
///
/// Conservative source-level filter for the only DDL form this adapter
/// permits. The server still validates whether the table/column shape can
/// use INSTANT; server refusal is surfaced and never triggers a copy fallback.
fn take_ddl_word(input: &str) -> Option<(&str, &str)> {
    let input = input.trim_start();
    if input.is_empty() {
        return None;
    }
    let end = input.find(char::is_whitespace).unwrap_or(input.len());
    Some((&input[..end], &input[end..]))
}

pub fn qualifies_for_instant(alter: &str) -> bool {
    let mut remainder = alter.trim();
    let (add, rest) = match take_ddl_word(remainder) {
        Some(value) => value,
        None => return false,
    };
    if !add.eq_ignore_ascii_case("ADD") {
        return false;
    }
    remainder = rest;
    let (column_keyword, rest) = match take_ddl_word(remainder) {
        Some(value) => value,
        None => return false,
    };
    if !column_keyword.eq_ignore_ascii_case("COLUMN") {
        return false;
    }
    remainder = rest;

    let (next, rest) = match take_ddl_word(remainder) {
        Some(value) => value,
        None => return false,
    };
    let (column, rest) = if next.eq_ignore_ascii_case("IF") {
        let (not, after_not) = match take_ddl_word(rest) {
            Some(value) => value,
            None => return false,
        };
        let (exists, after_exists) = match take_ddl_word(after_not) {
            Some(value) => value,
            None => return false,
        };
        if !not.eq_ignore_ascii_case("NOT") || !exists.eq_ignore_ascii_case("EXISTS") {
            return false;
        }
        match take_ddl_word(after_exists) {
            Some(value) => value,
            None => return false,
        }
    } else {
        (next, rest)
    };
    if !valid_identifier(column) {
        return false;
    }

    let remainder = rest.trim_start();
    let type_token = remainder.split_whitespace().next().unwrap_or_default();
    let type_name = type_token
        .split('(')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    const ALLOWED_TYPES: &[&str] = &[
        "INT",
        "INTEGER",
        "BIGINT",
        "SMALLINT",
        "TINYINT",
        "MEDIUMINT",
        "DECIMAL",
        "NUMERIC",
        "FLOAT",
        "DOUBLE",
        "REAL",
        "BOOL",
        "BOOLEAN",
        "DATE",
        "TIME",
        "DATETIME",
        "TIMESTAMP",
        "YEAR",
        "CHAR",
        "VARCHAR",
        "BINARY",
        "VARBINARY",
        "TINYTEXT",
        "TEXT",
        "MEDIUMTEXT",
        "LONGTEXT",
        "TINYBLOB",
        "BLOB",
        "MEDIUMBLOB",
        "LONGBLOB",
        "JSON",
        "ENUM",
        "SET",
    ];
    if !ALLOWED_TYPES.contains(&type_name.as_str()) {
        return false;
    }

    // The ALTER tail is migration-authored SQL, but it still crosses a DDL
    // string-construction boundary. Reject statement splitting, comments,
    // quoted identifiers and top-level clause separators. Commas remain
    // valid inside numeric type parameters, ENUM/SET literals and defaults.
    let mut depth = 0_i32;
    let mut quote: Option<char> = None;
    let mut chars = remainder.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            if ch == '\\' {
                return false;
            }
            if ch == active {
                if chars.peek() == Some(&active) {
                    chars.next();
                } else {
                    quote = None;
                }
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '`' | '#' | ';' => return false,
            '-' if chars.peek() == Some(&'-') => return false,
            '/' if chars.peek() == Some(&'*') => return false,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            '(' => depth += 1,
            ',' if depth == 0 => return false,
            c if c.is_control() && !matches!(c, '\t') => return false,
            _ => {}
        }
    }
    quote.is_none() && depth == 0
}

fn valid_identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_'))
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && value.len() <= 64
}

/// Apply only the engine's instant DDL. Non-INSTANT changes fail closed; no
/// live shadow-copy fallback is permitted until writes can be fenced/captured.
pub async fn apply_online<'a, A>(
    acquire: A,
    change: &OnlineChange,
) -> Result<OnlineReport, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    if !qualifies_for_instant(&change.alter) {
        return Err(AppError::validation(
            "MySQL change refused: only ALGORITHM=INSTANT ADD COLUMN is enabled; shadow-copy migration is disabled until write capture and cutover reconciliation are implemented",
        ));
    }
    if !valid_identifier(&change.table) {
        return Err(AppError::validation(
            "online change: invalid table identifier",
        ));
    }
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("online change: begin: {e}")))?;

    // Do not silently fall back. If the server cannot execute INSTANT, no
    // DDL is attempted against the original table through another strategy.
    let statement = format!(
        "ALTER TABLE `{}` {}, ALGORITHM=INSTANT",
        change.table, change.alter
    );
    sqlx::raw_sql(&statement)
        .execute(&mut *conn)
        .await
        .map_err(|error| {
            AppError::persistence(format!(
                "online change: ALGORITHM=INSTANT refused for {}; source schema was not changed by a fallback: {error}",
                change.table
            ))
        })?;

    Ok(OnlineReport {
        table: change.table.clone(),
        strategy: Strategy::Instant,
        rows_copied: 0,
        source_rows: 0,
        shadow_rows: 0,
        swapped: false,
    })
}

/// The primary key of a table (the column the copy orders by).
///
/// The copy needs a unique, indexed column to resume from; the primary key
/// is that column. A table without one cannot be copied safely (the copy
/// would not be resumable), so it is refused.
pub async fn primary_key_of(
    conn: &mut sqlx::MySqlConnection,
    table: &str,
) -> Result<String, AppError> {
    let rows = sqlx::query(
        "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.KEY_COLUMN_USAGE
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? AND CONSTRAINT_NAME = 'PRIMARY'
         ORDER BY ORDINAL_POSITION LIMIT 1",
    )
    .bind(table)
    .fetch_all(conn)
    .await
    .map_err(|e| AppError::persistence(format!("online change: read the primary key: {e}")))?;
    let key: String = rows
        .first()
        .map(|row| {
            row.try_get::<String, _>(0)
                .map_err(|e| AppError::persistence(format!("online change: decode the key: {e}")))
        })
        .transpose()?
        .unwrap_or_default();
    if key.is_empty() {
        return Err(AppError::persistence(format!(
            "online change: the table {table} has no primary key, so the copy cannot be resumed \
             safely; refusing"
        )));
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_instant_rule_covers_the_safe_subset() {
        // Only "add a column" is INSTANT in MySQL 8.0. Extending a VARCHAR
        // and adding an index are not eligible; the adapter must refuse
        // rather than attempting an unsafe live shadow-copy fallback.
        assert!(qualifies_for_instant(
            "ADD COLUMN email VARCHAR(255) NOT NULL DEFAULT ''"
        ));
        assert!(qualifies_for_instant("  add column x INT"));
        assert!(!qualifies_for_instant("ADD INDEX idx (x)"));
        assert!(!qualifies_for_instant("MODIFY COLUMN email VARCHAR(512)"));
        assert!(!qualifies_for_instant("DROP COLUMN email"));
        assert!(!qualifies_for_instant("MODIFY COLUMN amount BIGINT"));
        assert!(!qualifies_for_instant(
            "ADD COLUMN x INT, DROP COLUMN tenant_id"
        ));
        assert!(!qualifies_for_instant("ADD COLUMN x INT; DROP TABLE users"));
        assert!(!qualifies_for_instant("ADD COLUMN x INT /* comment */"));
        assert!(!qualifies_for_instant("ADD COLUMN `x` INT"));
        assert!(!qualifies_for_instant("ADD COLUMN x UNKNOWN_TYPE"));
        assert!(qualifies_for_instant("ADD COLUMN ADD INT NULL"));
        assert!(qualifies_for_instant(
            "ADD COLUMN IF NOT EXISTS x VARCHAR(191) NULL"
        ));
    }

    #[test]
    fn non_instant_ddl_is_never_eligible_for_implicit_copy_fallback() {
        for alter in [
            "ADD INDEX idx (x)",
            "MODIFY COLUMN email VARCHAR(512)",
            "DROP COLUMN email",
        ] {
            assert!(!qualifies_for_instant(alter));
        }
    }

    #[test]
    fn table_identifier_validation_rejects_sql_fragments() {
        assert!(valid_identifier("appointments"));
        assert!(!valid_identifier("appointments; DROP TABLE users"));
        assert!(!valid_identifier("db.appointments"));
    }
}
