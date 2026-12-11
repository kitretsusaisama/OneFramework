//! Database integrity gates (P6.1.3, P6.1.4).
//!
//! `migration-pairs` verifies:
//! - A one-to-one mapping between database/migrations/*.sql and
//!   database/migrations-pairs/*.up.sql + *.down.sql.
//! - The irreversible-migration allowlist is valid in both directions.
//! - Migration filenames and filesystem entries are safe and unambiguous.
//!
//! `rls-sync` verifies:
//! - The RLS DDL in database/rls/*.sql equals the RLS DDL in the canonical
//!   database/migrations/20261112000001_rls_complete.sql migration.
//! - The explicit MNC-P6-1 forbidden tenant-unset predicate does not occur
//!   in either the source RLS files or the canonical migration.
//!
//! Both gates fail closed on missing files, malformed manifests, unexpected
//! filesystem entries, and incomplete or inconsistent evidence.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Deserialize;

const IRREVERSIBLE_MARKER: &str = "Declared irreversible";

const CANONICAL_RLS_MIGRATION: &str = "20261112000001_rls_complete.sql";

const TENANT_UNSET_PREDICATE: &str = "kelson_current_tenant() IS NULL";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PairsManifest {
    schema_version: u32,
    allowlist_irreversible: AllowlistIrreversible,
    // A manifest that only freeze-lists legacy irreversible migrations and
    // declares no reversible pairs is legitimate — the real manifest's own
    // header says every legacy single-file migration is frozen in the
    // allowlist. Without `default`, serde demands at least one `[[migration]]`
    // table and the whole manifest fails to parse before any check runs.
    #[serde(default)]
    migration: Vec<MigrationManifestEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MigrationManifestEntry {
    name: String,
    up: String,
    down: String,
    #[serde(default)]
    mysql_up: Option<String>,
    #[serde(default)]
    mysql_down: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowlistIrreversible {
    #[allow(dead_code)]
    #[serde(default)]
    owner: Option<String>,
    migrations: Vec<String>,
}

/// Read a directory containing flat SQL files.
///
/// This gate deliberately rejects nested directories, symlinks, and
/// non-regular filesystem entries rather than silently omitting them.
/// SQL extension matching is case-sensitive and must use `.sql`.
fn sql_files(dir: &Path, label: &str) -> Result<Vec<PathBuf>, String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("{label}: cannot read {}: {e}", dir.display()))?;

    let mut files = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|e| {
            format!(
                "{label}: cannot read directory entry in {}: {e}",
                dir.display()
            )
        })?;

        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("{label}: cannot inspect {}: {e}", path.display()))?;

        if file_type.is_symlink() {
            return Err(format!(
                "{label}: symlinks are not allowed: {}",
                path.display()
            ));
        }

        if file_type.is_dir() {
            return Err(format!(
                "{label}: nested directories are not allowed: {}",
                path.display()
            ));
        }

        if !file_type.is_file() {
            return Err(format!(
                "{label}: unsupported filesystem entry: {}",
                path.display()
            ));
        }

        let name = entry.file_name();
        let name = name.to_string_lossy();

        let looks_like_sql = name.to_ascii_lowercase().ends_with(".sql");

        if !looks_like_sql {
            continue;
        }

        if !name.ends_with(".sql") {
            return Err(format!(
                "{label}: SQL filenames must use the lowercase `.sql` extension: {}",
                path.display()
            ));
        }

        files.push(path);
    }

    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    Ok(files)
}

/// Read a regular, non-symlink UTF-8 file with contextual diagnostics.
fn read_utf8_file(path: &Path, label: &str) -> Result<String, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|e| format!("{label}: cannot inspect {}: {e}", path.display()))?;

    if !metadata.file_type().is_file() {
        return Err(format!(
            "{label}: expected a regular, non-symlink file: {}",
            path.display()
        ));
    }

    fs::read_to_string(path).map_err(|e| format!("{label}: cannot read {}: {e}", path.display()))
}

/// Validate a migration stem before using it to construct a path.
///
/// Restricting stems to portable ASCII identifiers prevents path traversal,
/// separator ambiguity, and platform-dependent filename behavior.
fn validate_stem(stem: &str, label: &str) -> Result<(), String> {
    let valid = !stem.is_empty()
        && stem
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');

    if !valid {
        return Err(format!(
            "{label}: invalid migration identifier `{stem}`; \
             expected only ASCII letters, digits, `_` or `-`"
        ));
    }

    Ok(())
}

fn migration_stem(path: &Path, label: &str) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{label}: filename is not valid UTF-8: {}", path.display()))?;

    let stem = name
        .strip_suffix(".sql")
        .ok_or_else(|| format!("{label}: expected a `.sql` filename: {name}"))?;

    validate_stem(stem, label)?;

    Ok(stem.to_owned())
}

fn pair_stem(path: &Path, label: &str) -> Result<(String, bool, bool), String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{label}: filename is not valid UTF-8: {}", path.display()))?;

    // Match the longer MySQL suffixes before the generic PostgreSQL suffixes.
    let (stem, is_up, is_mysql) = if let Some(stem) = name.strip_suffix(".mysql.up.sql") {
        (stem, true, true)
    } else if let Some(stem) = name.strip_suffix(".mysql.down.sql") {
        (stem, false, true)
    } else if let Some(stem) = name.strip_suffix(".up.sql") {
        (stem, true, false)
    } else if let Some(stem) = name.strip_suffix(".down.sql") {
        (stem, false, false)
    } else {
        return Err(format!(
            "{label}: unexpected SQL file `{name}`; \
             expected `.up.sql`, `.down.sql`, `.mysql.up.sql` or `.mysql.down.sql`"
        ));
    };

    validate_stem(stem, label)?;

    Ok((stem.to_owned(), is_up, is_mysql))
}

fn insert_unique(set: &mut BTreeSet<String>, stem: String, label: &str) -> Result<(), String> {
    if !set.insert(stem.clone()) {
        return Err(format!("{label}: duplicate migration identifier `{stem}`"));
    }

    Ok(())
}

/// Verify the forward migration inventory, reversible pairs, and
/// irreversible allowlist.
///
/// The returned tuple is:
/// `(number_of_forward_migrations, number_of_declared_irreversible_migrations)`.
pub fn check_migration_pairs(root: &Path) -> Result<(usize, usize), String> {
    let mig_dir = root.join("database/migrations");
    let pairs_dir = root.join("database/migrations-pairs");

    let migration_files = sql_files(&mig_dir, "MNC-P6-3 migrations")?;
    let pair_files = sql_files(&pairs_dir, "MNC-P6-3 migration pairs")?;

    if migration_files.is_empty() {
        return Err(format!(
            "MNC-P6-3: no forward SQL migrations found in {}",
            mig_dir.display()
        ));
    }

    let mut singles = BTreeSet::new();

    for path in &migration_files {
        let stem = migration_stem(path, "MNC-P6-3 forward migration")?;

        insert_unique(&mut singles, stem, "MNC-P6-3 forward migration inventory")?;

        // A filename-only inventory is insufficient: reject unreadable or
        // empty migration files rather than counting them as valid evidence.
        let body = read_utf8_file(path, "MNC-P6-3 forward migration")?;

        if body.trim().is_empty() {
            return Err(format!(
                "MNC-P6-3: empty forward migration: {}",
                path.display()
            ));
        }
    }

    let mut ups = BTreeSet::new();
    let mut downs = BTreeSet::new();
    let mut mysql_ups = BTreeSet::new();
    let mut mysql_downs = BTreeSet::new();
    let mut down_bodies = BTreeMap::new();

    for path in &pair_files {
        let (stem, is_up, is_mysql) = pair_stem(path, "MNC-P6-3 migration pair")?;

        let body = read_utf8_file(path, "MNC-P6-3 migration pair")?;

        if body.trim().is_empty() {
            return Err(format!(
                "MNC-P6-3: empty migration pair file: {}",
                path.display()
            ));
        }

        match (is_mysql, is_up) {
            (false, true) => insert_unique(&mut ups, stem, "MNC-P6-3 forward-pair inventory")?,
            (false, false) => {
                insert_unique(&mut downs, stem.clone(), "MNC-P6-3 rollback-pair inventory")?;
                down_bodies.insert(stem, body);
            }
            (true, true) => insert_unique(
                &mut mysql_ups,
                stem,
                "MNC-P6-3 MySQL forward-pair inventory",
            )?,
            (true, false) => insert_unique(
                &mut mysql_downs,
                stem,
                "MNC-P6-3 MySQL rollback-pair inventory",
            )?,
        }
    }

    if ups != downs {
        let missing_down: Vec<_> = ups.difference(&downs).cloned().collect();
        let orphan_down: Vec<_> = downs.difference(&ups).cloned().collect();
        return Err(format!(
            "MNC-P6-3: PostgreSQL pair mismatch: missing_down={missing_down:?}, orphan_down={orphan_down:?}"
        ));
    }
    if mysql_ups != mysql_downs {
        let missing_down: Vec<_> = mysql_ups.difference(&mysql_downs).cloned().collect();
        let orphan_down: Vec<_> = mysql_downs.difference(&mysql_ups).cloned().collect();
        return Err(format!(
            "MNC-P6-3: MySQL pair mismatch: missing_down={missing_down:?}, orphan_down={orphan_down:?}"
        ));
    }

    if singles != ups {
        let unpaired: Vec<_> = singles.difference(&ups).cloned().collect();
        let extra: Vec<_> = ups.difference(&singles).cloned().collect();
        return Err(format!(
            "MNC-P6-3: forward migration inventory mismatch: unpaired_migrations={unpaired:?}, extra_pairs={extra:?}"
        ));
    }

    let manifest_path = pairs_dir.join("manifest.toml");
    let manifest_raw = read_utf8_file(&manifest_path, "MNC-P6-3 irreversible allowlist")?;

    let manifest: PairsManifest = toml::from_str(&manifest_raw)
        .map_err(|e| format!("MNC-P6-3: invalid {}: {e}", manifest_path.display()))?;

    if manifest.schema_version != 1 {
        return Err(format!(
            "MNC-P6-3: unsupported manifest schema version {}; expected 1",
            manifest.schema_version
        ));
    }

    let mut allowlist = BTreeSet::new();

    for stem in manifest.allowlist_irreversible.migrations {
        validate_stem(&stem, "MNC-P6-3 irreversible allowlist")?;

        insert_unique(&mut allowlist, stem, "MNC-P6-3 irreversible allowlist")?;
    }

    // The runtime manifest is authoritative for both dialects. Legacy
    // irreversible migrations are SQLx-owned and therefore intentionally
    // have no MySQL pair; every reversible migration must have explicit
    // PostgreSQL and MySQL up/down files.
    let mut manifest_names = BTreeSet::new();
    let mut expected_mysql = BTreeSet::new();
    for entry in &manifest.migration {
        validate_stem(&entry.name, "MNC-P6-3 migration manifest")?;
        insert_unique(
            &mut manifest_names,
            entry.name.clone(),
            "MNC-P6-3 migration manifest",
        )?;
        if entry.up != format!("{}.up.sql", entry.name)
            || entry.down != format!("{}.down.sql", entry.name)
        {
            return Err(format!(
                "MNC-P6-3: migration {} has invalid PostgreSQL filenames",
                entry.name
            ));
        }
        match (&entry.mysql_up, &entry.mysql_down) {
            (Some(up), Some(down)) => {
                if up != &format!("{}.mysql.up.sql", entry.name)
                    || down != &format!("{}.mysql.down.sql", entry.name)
                {
                    return Err(format!(
                        "MNC-P6-3: migration {} has invalid MySQL filenames",
                        entry.name
                    ));
                }
                expected_mysql.insert(entry.name.clone());
            }
            (None, None) if allowlist.contains(&entry.name) => {}
            (None, None) => {
                return Err(format!(
                    "MNC-P6-3: reversible migration {} lacks explicit MySQL dialect files",
                    entry.name
                ))
            }
            _ => {
                return Err(format!(
                    "MNC-P6-3: migration {} must declare mysql_up and mysql_down together",
                    entry.name
                ))
            }
        }
    }
    if manifest_names != singles {
        let missing_manifest: Vec<_> = singles.difference(&manifest_names).cloned().collect();
        let extra_manifest: Vec<_> = manifest_names.difference(&singles).cloned().collect();
        return Err(format!(
            "MNC-P6-3: manifest/SQL inventory mismatch: missing_manifest={missing_manifest:?}, extra_manifest={extra_manifest:?}"
        ));
    }
    if mysql_ups != expected_mysql {
        let missing: Vec<_> = expected_mysql.difference(&mysql_ups).cloned().collect();
        let extra: Vec<_> = mysql_ups.difference(&expected_mysql).cloned().collect();
        return Err(format!(
            "MNC-P6-3: MySQL variant inventory mismatch: missing={missing:?}, extra={extra:?}"
        ));
    }

    // An allowlist entry must identify an actual rollback pair.
    let unknown_allowlist_entries: Vec<_> = allowlist.difference(&downs).cloned().collect();

    if !unknown_allowlist_entries.is_empty() {
        return Err(format!(
            "MNC-P6-3: irreversible allowlist contains unknown migrations: \
             {unknown_allowlist_entries:?}"
        ));
    }

    // Enforce the allowlist in both directions:
    // - A declared irreversible rollback must be allowlisted.
    // - An allowlisted rollback must actually declare irreversibility.
    for (stem, body) in &down_bodies {
        let has_marker = body.contains(IRREVERSIBLE_MARKER);
        let is_allowlisted = allowlist.contains(stem);

        match (has_marker, is_allowlisted) {
            (true, false) => {
                return Err(format!(
                    "MNC-P6-3: irreversible down-migration `{stem}` \
                     is missing from manifest.toml allowlist"
                ));
            }
            (false, true) => {
                return Err(format!(
                    "MNC-P6-3: allowlisted migration `{stem}` does not \
                     contain the `{IRREVERSIBLE_MARKER}` declaration"
                ));
            }
            _ => {}
        }
    }

    Ok((singles.len(), allowlist.len()))
}

/// Remove SQL comments without removing comment-like text inside quoted
/// strings, quoted identifiers, or PostgreSQL dollar-quoted bodies.
///
/// Nested block comments are supported. Unterminated comments or quoted
/// constructs are reported as malformed input.
fn strip_sql_comments(sql: &str) -> Result<String, String> {
    #[derive(Clone)]
    enum Quote {
        None,
        Single,
        Double,
        Dollar(Vec<u8>),
    }

    let bytes = sql.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());

    let mut quote = Quote::None;
    let mut block_depth = 0usize;
    let mut index = 0usize;

    while index < bytes.len() {
        if block_depth > 0 {
            if bytes[index..].starts_with(b"/*") {
                block_depth += 1;
                index += 2;
            } else if bytes[index..].starts_with(b"*/") {
                block_depth -= 1;
                index += 2;
                if block_depth == 0 {
                    output.push(b' ');
                }
            } else {
                if bytes[index] == b'\n' {
                    output.push(b'\n');
                }
                index += 1;
            }

            continue;
        }

        match quote.clone() {
            Quote::None => {
                if bytes[index..].starts_with(b"--") {
                    while index < bytes.len() && bytes[index] != b'\n' {
                        index += 1;
                    }

                    if index < bytes.len() {
                        output.push(b'\n');
                        index += 1;
                    }

                    continue;
                }

                if bytes[index..].starts_with(b"/*") {
                    block_depth = 1;
                    output.push(b' ');
                    index += 2;
                    continue;
                }

                if bytes[index] == b'\'' {
                    output.push(bytes[index]);
                    quote = Quote::Single;
                    index += 1;
                    continue;
                }

                if bytes[index] == b'"' {
                    output.push(bytes[index]);
                    quote = Quote::Double;
                    index += 1;
                    continue;
                }

                if let Some(delimiter) = dollar_quote_delimiter(bytes, index) {
                    output.extend_from_slice(delimiter);
                    quote = Quote::Dollar(delimiter.to_vec());
                    index += delimiter.len();
                    continue;
                }

                output.push(bytes[index]);
                index += 1;
            }

            Quote::Single => {
                output.push(bytes[index]);

                if bytes[index] == b'\\' && index + 1 < bytes.len() {
                    output.push(bytes[index + 1]);
                    index += 2;
                    continue;
                }

                if bytes[index] == b'\'' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'\'' {
                        output.push(bytes[index + 1]);
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Double => {
                output.push(bytes[index]);

                if bytes[index] == b'"' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'"' {
                        output.push(bytes[index + 1]);
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Dollar(delimiter) => {
                if bytes[index..].starts_with(&delimiter) {
                    output.extend_from_slice(&delimiter);
                    index += delimiter.len();
                    quote = Quote::None;
                } else {
                    output.push(bytes[index]);
                    index += 1;
                }
            }
        }
    }

    if block_depth != 0 {
        return Err("unterminated SQL block comment".to_string());
    }

    if !matches!(quote, Quote::None) {
        return Err("unterminated SQL quoted construct".to_string());
    }

    String::from_utf8(output)
        .map_err(|e| format!("SQL comment removal produced invalid UTF-8: {e}"))
}

/// Identify a PostgreSQL dollar-quote delimiter such as `$$` or `$body$`.
fn dollar_quote_delimiter(bytes: &[u8], start: usize) -> Option<&[u8]> {
    if bytes.get(start) != Some(&b'$') {
        return None;
    }

    let mut end = start + 1;

    if bytes.get(end) == Some(&b'$') {
        return Some(&bytes[start..=end]);
    }

    let first = *bytes.get(end)?;

    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }

    end += 1;

    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }

    if bytes.get(end) == Some(&b'$') {
        Some(&bytes[start..=end])
    } else {
        None
    }
}

/// Split comment-free SQL into statements at semicolons outside quoted
/// strings, identifiers, and dollar-quoted bodies.
fn split_sql_statements(sql: &str) -> Result<Vec<&str>, String> {
    #[derive(Clone)]
    enum Quote {
        None,
        Single,
        Double,
        Dollar(Vec<u8>),
    }

    let bytes = sql.as_bytes();
    let mut quote = Quote::None;
    let mut statements = Vec::new();
    let mut statement_start = 0usize;
    let mut index = 0usize;

    while index < bytes.len() {
        match quote.clone() {
            Quote::None => {
                if bytes[index] == b';' {
                    statements.push(&sql[statement_start..index]);
                    statement_start = index + 1;
                    index += 1;
                    continue;
                }

                if bytes[index] == b'\'' {
                    quote = Quote::Single;
                    index += 1;
                    continue;
                }

                if bytes[index] == b'"' {
                    quote = Quote::Double;
                    index += 1;
                    continue;
                }

                if let Some(delimiter) = dollar_quote_delimiter(bytes, index) {
                    quote = Quote::Dollar(delimiter.to_vec());
                    index += delimiter.len();
                    continue;
                }

                index += 1;
            }

            Quote::Single => {
                if bytes[index] == b'\\' && index + 1 < bytes.len() {
                    index += 2;
                } else if bytes[index] == b'\'' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'\'' {
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Double => {
                if bytes[index] == b'"' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'"' {
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Dollar(delimiter) => {
                if bytes[index..].starts_with(&delimiter) {
                    index += delimiter.len();
                    quote = Quote::None;
                } else {
                    index += 1;
                }
            }
        }
    }

    if !matches!(quote, Quote::None) {
        return Err("unterminated SQL quoted construct while splitting statements".to_string());
    }

    if statement_start < sql.len() {
        statements.push(&sql[statement_start..]);
    }

    Ok(statements)
}

/// Normalize SQL for comparison:
/// - Ignore whitespace differences outside quoted content.
/// - Compare unquoted SQL keywords and identifiers case-insensitively.
/// - Preserve string literals, quoted identifiers, and dollar-quoted bodies.
fn normalize_sql_statement(statement: &str) -> String {
    #[derive(Clone)]
    enum Quote {
        None,
        Single,
        Double,
        Dollar(Vec<u8>),
    }

    let bytes = statement.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());

    let mut quote = Quote::None;
    let mut pending_space = false;
    let mut index = 0usize;

    while index < bytes.len() {
        match quote.clone() {
            Quote::None => {
                if bytes[index].is_ascii_whitespace() {
                    pending_space = true;
                    index += 1;
                    continue;
                }

                if pending_space && !output.is_empty() {
                    let previous = *output.last().expect("output is not empty");
                    let current = bytes[index];

                    let punctuation_boundary = matches!(previous, b'(' | b')' | b',' | b'.')
                        || matches!(current, b'(' | b')' | b',' | b'.');

                    if !punctuation_boundary {
                        output.push(b' ');
                    }
                }

                pending_space = false;

                if bytes[index] == b'\'' {
                    output.push(bytes[index]);
                    quote = Quote::Single;
                    index += 1;
                    continue;
                }

                if bytes[index] == b'"' {
                    output.push(bytes[index]);
                    quote = Quote::Double;
                    index += 1;
                    continue;
                }

                if let Some(delimiter) = dollar_quote_delimiter(bytes, index) {
                    output.extend_from_slice(delimiter);
                    quote = Quote::Dollar(delimiter.to_vec());
                    index += delimiter.len();
                    continue;
                }

                output.push(bytes[index].to_ascii_uppercase());
                index += 1;
            }

            Quote::Single => {
                output.push(bytes[index]);

                if bytes[index] == b'\\' && index + 1 < bytes.len() {
                    output.push(bytes[index + 1]);
                    index += 2;
                } else if bytes[index] == b'\'' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'\'' {
                        output.push(bytes[index + 1]);
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Double => {
                output.push(bytes[index]);

                if bytes[index] == b'"' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'"' {
                        output.push(bytes[index + 1]);
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Dollar(delimiter) => {
                if bytes[index..].starts_with(&delimiter) {
                    output.extend_from_slice(&delimiter);
                    index += delimiter.len();
                    quote = Quote::None;
                } else {
                    output.push(bytes[index]);
                    index += 1;
                }
            }
        }
    }

    String::from_utf8(output).expect("normalization preserves valid UTF-8")
}

/// Mask string-literal content while retaining SQL code and quoted identifiers.
/// Used to avoid reporting a forbidden predicate merely because its text
/// appears inside a descriptive string literal.
fn mask_string_literals(sql: &str) -> String {
    #[derive(Clone)]
    enum Quote {
        None,
        Single,
        Dollar(Vec<u8>),
    }

    let bytes = sql.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut quote = Quote::None;
    let mut index = 0usize;

    while index < bytes.len() {
        match quote.clone() {
            Quote::None => {
                if bytes[index] == b'\'' {
                    output.push(b' ');
                    quote = Quote::Single;
                    index += 1;
                    continue;
                }

                if let Some(delimiter) = dollar_quote_delimiter(bytes, index) {
                    output.push(b' ');
                    quote = Quote::Dollar(delimiter.to_vec());
                    index += delimiter.len();
                    continue;
                }

                output.push(bytes[index]);
                index += 1;
            }

            Quote::Single => {
                if bytes[index] == b'\\' && index + 1 < bytes.len() {
                    index += 2;
                } else if bytes[index] == b'\'' {
                    if index + 1 < bytes.len() && bytes[index + 1] == b'\'' {
                        index += 2;
                    } else {
                        quote = Quote::None;
                        index += 1;
                    }
                } else {
                    index += 1;
                }
            }

            Quote::Dollar(delimiter) => {
                if bytes[index..].starts_with(&delimiter) {
                    index += delimiter.len();
                    quote = Quote::None;
                } else {
                    index += 1;
                }
            }
        }
    }

    String::from_utf8(output).expect("masking preserves valid UTF-8")
}

/// Detect the explicit forbidden tenant-unset predicate.
///
/// This is a targeted MNC-P6-1 scanner, not a general SQL authorization
/// verifier. It detects the direct `kelson_current_tenant() IS NULL`
/// predicate across whitespace and comments.
fn contains_unset_tenant_predicate(sql: &str) -> Result<bool, String> {
    let uncommented = strip_sql_comments(sql)?;
    let code = mask_string_literals(&uncommented);

    let compact: String = code
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();

    Ok(compact.contains("kelson_current_tenant()isnull")
        || compact.contains("\"kelson_current_tenant\"()isnull"))
}

fn check_unset_deny(path: &Path, body: &str) -> Result<(), String> {
    let contains_forbidden = contains_unset_tenant_predicate(body)
        .map_err(|e| format!("MNC-P6-1: cannot scan {}: {e}", path.display()))?;

    if contains_forbidden {
        return Err(format!(
            "MNC-P6-1 violation in {}: forbidden tenant-unset predicate `{TENANT_UNSET_PREDICATE}`",
            path.display()
        ));
    }

    Ok(())
}

/// Extract normalized RLS DDL statements from a SQL file.
///
/// Only ALTER TABLE and CREATE POLICY statements are part of this gate's
/// synchronization contract. Other SQL statements are intentionally outside
/// this comparison.
fn extract_rls_statements(path: &Path, body: &str) -> Result<Vec<String>, String> {
    let uncommented = strip_sql_comments(body)
        .map_err(|e| format!("cannot parse comments in {}: {e}", path.display()))?;

    let statements = split_sql_statements(&uncommented)
        .map_err(|e| format!("cannot split SQL in {}: {e}", path.display()))?;

    let mut result = Vec::new();

    for statement in statements {
        let normalized = normalize_sql_statement(statement);

        if normalized.starts_with("ALTER TABLE ") || normalized.starts_with("CREATE POLICY ") {
            result.push(normalized);
        }
    }

    Ok(result)
}

fn statement_counts(statements: Vec<String>) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();

    for statement in statements {
        *counts.entry(statement).or_insert(0) += 1;
    }

    counts
}

fn multiset_difference(
    left: &BTreeMap<String, usize>,
    right: &BTreeMap<String, usize>,
) -> Vec<String> {
    let mut result = Vec::new();

    for (statement, left_count) in left {
        let right_count = right.get(statement).copied().unwrap_or(0);
        let difference = left_count.saturating_sub(right_count);

        for _ in 0..difference {
            result.push(statement.clone());
        }
    }

    result
}

/// Verify that the RLS source files and the canonical migration contain
/// exactly the same ALTER TABLE and CREATE POLICY statements.
///
/// The comparison is bidirectional and multiplicity-aware. A statement
/// missing from either side, or duplicated on only one side, fails the gate.
pub fn check_rls_sync(root: &Path) -> Result<usize, String> {
    let rls_dir = root.join("database/rls");
    let migration_path = root
        .join("database/migrations")
        .join(CANONICAL_RLS_MIGRATION);

    let files = sql_files(&rls_dir, "MNC-P6-1 RLS source")?;

    if files.is_empty() {
        return Err(format!(
            "MNC-P6-1: no RLS SQL source files found in {}",
            rls_dir.display()
        ));
    }

    let mut source_statements = Vec::new();

    for path in &files {
        let body = read_utf8_file(path, "MNC-P6-1 RLS source")?;

        check_unset_deny(path, &body)?;

        let mut statements = extract_rls_statements(path, &body)?;
        source_statements.append(&mut statements);
    }

    let migration_body = read_utf8_file(&migration_path, "MNC-P6-1 canonical RLS migration")?;

    // The canonical migration is subject to the same tenant-unset scanner.
    check_unset_deny(&migration_path, &migration_body)?;

    let canonical_statements = extract_rls_statements(&migration_path, &migration_body)?;

    if source_statements.is_empty() {
        return Err(format!(
            "MNC-P6-1: no ALTER TABLE or CREATE POLICY statements found in {}",
            rls_dir.display()
        ));
    }

    if canonical_statements.is_empty() {
        return Err(format!(
            "MNC-P6-1: canonical migration contains no ALTER TABLE or CREATE POLICY statements: {}",
            migration_path.display()
        ));
    }

    let source_counts = statement_counts(source_statements);
    let canonical_counts = statement_counts(canonical_statements);

    let missing_from_migration = multiset_difference(&source_counts, &canonical_counts);

    let missing_from_sources = multiset_difference(&canonical_counts, &source_counts);

    if !missing_from_migration.is_empty() || !missing_from_sources.is_empty() {
        return Err(format!(
            "MNC-P6-1 RLS synchronization mismatch: \
             source_only={missing_from_migration:#?}, \
             migration_only={missing_from_sources:#?}"
        ));
    }

    Ok(files.len())
}

pub fn run_migration_pairs(root: &Path) -> ExitCode {
    match check_migration_pairs(root) {
        Ok((pairs, irreversible)) => {
            println!(
                "migration-pairs: OK ({pairs} pairs verified, \
                 {irreversible} declared irreversibles)"
            );

            ExitCode::SUCCESS
        }

        Err(error) => {
            eprintln!("migration-pairs: FAILED: {error}");
            ExitCode::FAILURE
        }
    }
}

pub fn run_rls_sync(root: &Path) -> ExitCode {
    match check_rls_sync(root) {
        Ok(files) => {
            println!("rls-sync: OK ({files} canonical RLS policy files synced)");

            ExitCode::SUCCESS
        }

        Err(error) => {
            eprintln!("rls-sync: FAILED: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new() -> Self {
            loop {
                let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);

                let path = std::env::temp_dir()
                    .join(format!("kelson-db-gates-{}-{id}", std::process::id()));

                match fs::create_dir_all(&path) {
                    Ok(()) => return Self { path },
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        continue;
                    }
                    Err(error) => {
                        panic!(
                            "could not create temporary test directory {}: {error}",
                            path.display()
                        );
                    }
                }
            }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn put(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);

        fs::create_dir_all(path.parent().expect("fixture path has parent"))
            .expect("create fixture directory");

        fs::write(&path, contents).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    }

    fn migration_fixture() -> TempRoot {
        let temp = TempRoot::new();

        put(
            temp.path(),
            "database/migrations/20261112000001_init.sql",
            "CREATE TABLE example (id BIGINT PRIMARY KEY);\n",
        );

        put(
            temp.path(),
            "database/migrations-pairs/20261112000001_init.up.sql",
            "CREATE TABLE example (id BIGINT PRIMARY KEY);\n",
        );

        put(
            temp.path(),
            "database/migrations-pairs/20261112000001_init.down.sql",
            "-- Declared irreversible: retained for audit history\n",
        );

        // The MySQL dialect files are required of every `[[migration]]` entry
        // that is not allowlisted. Two of the tests below rewrite the allowlist
        // to be empty, so the files have to exist for the entry to stay legal
        // and the tests to reach the branch they actually assert on.
        put(
            temp.path(),
            "database/migrations-pairs/20261112000001_init.mysql.up.sql",
            "CREATE TABLE example (id BIGINT PRIMARY KEY);\n",
        );

        put(
            temp.path(),
            "database/migrations-pairs/20261112000001_init.mysql.down.sql",
            "-- Declared irreversible: retained for audit history\n",
        );

        // The manifest is authoritative for the forward inventory: the checker
        // compares `[[migration]]` names against the SQL files on disk and the
        // allowlist against the declared rollbacks. A fixture carrying only the
        // allowlist failed that comparison before any of the allowlist tests
        // ran, which is why four of them reported the same mismatch.
        put(
            temp.path(),
            "database/migrations-pairs/manifest.toml",
            "schema_version = 1\n\
             [allowlist_irreversible]\n\
             migrations = [\"20261112000001_init\"]\n\
             \n\
             [[migration]]\n\
             name = \"20261112000001_init\"\n\
             up = \"20261112000001_init.up.sql\"\n\
             down = \"20261112000001_init.down.sql\"\n\
             mysql_up = \"20261112000001_init.mysql.up.sql\"\n\
             mysql_down = \"20261112000001_init.mysql.down.sql\"\n",
        );

        temp
    }

    fn rls_fixture() -> TempRoot {
        let temp = TempRoot::new();

        let source = r#"
            ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;

            CREATE POLICY orders_tenant_policy
            ON public.orders
            USING (tenant_id = kelson_current_tenant());
        "#;

        put(temp.path(), "database/rls/orders.sql", source);

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            source,
        );

        temp
    }

    #[test]
    fn workspace_migration_pairs_and_rls_sync_pass() {
        // root_dir() is the single authoritative workspace-root resolver.
        // Do not climb two parents from CARGO_MANIFEST_DIR: that resolves
        // to the repository's parent when xtask is a workspace member.
        let root = crate::root_dir();

        let (pairs, irreversible) =
            check_migration_pairs(root).expect("workspace migration pairs must pass");

        assert!(
            pairs >= 24,
            "expected at least 24 migration pairs, found {pairs}"
        );

        assert!(
            irreversible <= pairs,
            "irreversible migration count cannot exceed pair count"
        );

        let rls_files = check_rls_sync(root).expect("workspace RLS synchronization must pass");

        assert!(
            rls_files >= 3,
            "expected at least 3 RLS source files, found {rls_files}"
        );
    }

    #[test]
    fn migration_pairs_accept_a_valid_irreversible_allowlist() {
        let temp = migration_fixture();

        let result = check_migration_pairs(temp.path()).expect("valid pair inventory should pass");

        assert_eq!(result, (1, 1));
    }

    #[test]
    fn migration_pairs_reject_missing_down_file() {
        let temp = migration_fixture();

        fs::remove_file(
            temp.path()
                .join("database/migrations-pairs/20261112000001_init.down.sql"),
        )
        .expect("remove rollback fixture");

        let error = check_migration_pairs(temp.path()).expect_err("missing rollback must fail");

        assert!(error.contains("missing_down"));
    }

    #[test]
    fn migration_pairs_reject_unallowlisted_irreversible_migration() {
        let temp = migration_fixture();

        // The forward inventory must stay declared; only the allowlist is being
        // emptied, so this asserts the "irreversible rollback not allowlisted"
        // branch rather than the earlier "manifest/SQL mismatch" one.
        put(
            temp.path(),
            "database/migrations-pairs/manifest.toml",
            "schema_version = 1\n\
             [allowlist_irreversible]\nmigrations = []\n\
             \n\
             [[migration]]\n\
             name = \"20261112000001_init\"\n\
             up = \"20261112000001_init.up.sql\"\n\
             down = \"20261112000001_init.down.sql\"\n\
             mysql_up = \"20261112000001_init.mysql.up.sql\"\n\
             mysql_down = \"20261112000001_init.mysql.down.sql\"\n",
        );

        let error = check_migration_pairs(temp.path())
            .expect_err("unallowlisted irreversible migration must fail");

        assert!(error.contains("missing from manifest.toml allowlist"));
    }

    #[test]
    fn migration_pairs_reject_allowlisted_migration_without_marker() {
        let temp = migration_fixture();

        put(
            temp.path(),
            "database/migrations-pairs/20261112000001_init.down.sql",
            "DROP TABLE example;\n",
        );

        let error = check_migration_pairs(temp.path())
            .expect_err("stale irreversible declaration must fail");

        assert!(error.contains("does not contain"));
    }

    #[test]
    fn migration_pairs_reject_unknown_allowlist_entries() {
        let temp = migration_fixture();

        // Same shape as the sibling: keep the forward inventory declared and
        // put the unknown name in the allowlist, which is the state this test
        // is about.
        put(
            temp.path(),
            "database/migrations-pairs/manifest.toml",
            "schema_version = 1\n\
             [allowlist_irreversible]\nmigrations = [\"missing_migration\"]\n\
             \n\
             [[migration]]\n\
             name = \"20261112000001_init\"\n\
             up = \"20261112000001_init.up.sql\"\n\
             down = \"20261112000001_init.down.sql\"\n\
             mysql_up = \"20261112000001_init.mysql.up.sql\"\n\
             mysql_down = \"20261112000001_init.mysql.down.sql\"\n",
        );

        let error =
            check_migration_pairs(temp.path()).expect_err("unknown irreversible entry must fail");

        assert!(error.contains("unknown migrations"));
    }

    #[test]
    fn migration_pairs_reject_duplicate_allowlist_entries() {
        let temp = migration_fixture();

        put(
            temp.path(),
            "database/migrations-pairs/manifest.toml",
            concat!(
                "schema_version = 1\n",
                "[allowlist_irreversible]\n",
                "migrations = [",
                "\"20261112000001_init\", ",
                "\"20261112000001_init\"]\n"
            ),
        );

        let error =
            check_migration_pairs(temp.path()).expect_err("duplicate allowlist entries must fail");

        assert!(error.contains("duplicate migration identifier"));
    }

    #[test]
    fn migration_pairs_reject_unsupported_manifest_schema() {
        let temp = migration_fixture();

        put(
            temp.path(),
            "database/migrations-pairs/manifest.toml",
            "schema_version = 99\n\
             [allowlist_irreversible]\n\
             migrations = [\"20261112000001_init\"]\n",
        );

        let error =
            check_migration_pairs(temp.path()).expect_err("unsupported schema version must fail");

        assert!(error.contains("unsupported manifest schema version"));
    }

    #[test]
    fn rls_sync_accepts_multiline_statements_and_ignores_comments() {
        let temp = rls_fixture();

        let source = r#"
            -- This comment must not be interpreted as a policy predicate:
            -- kelson_current_tenant() IS NULL

            alter
              table public.orders
              enable row level security;

            create policy orders_tenant_policy
            on public.orders
            using (
                tenant_id = kelson_current_tenant()
            );
        "#;

        let canonical = r#"
            ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;

            CREATE POLICY orders_tenant_policy ON public.orders
            USING (tenant_id = kelson_current_tenant());
        "#;

        put(temp.path(), "database/rls/orders.sql", source);

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            canonical,
        );

        assert_eq!(
            check_rls_sync(temp.path()).expect("normalized RLS should match"),
            1
        );
    }

    #[test]
    fn rls_sync_rejects_statements_missing_from_canonical_migration() {
        let temp = rls_fixture();

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            "ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;\n",
        );

        let error = check_rls_sync(temp.path()).expect_err("source-only policy must fail");

        assert!(error.contains("source_only"));
    }

    #[test]
    fn rls_sync_rejects_statements_missing_from_source_files() {
        let temp = rls_fixture();

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            r#"
                ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;

                CREATE POLICY orders_tenant_policy
                ON public.orders
                USING (tenant_id = kelson_current_tenant());

                CREATE POLICY orders_admin_policy
                ON public.orders
                USING (is_admin = TRUE);
            "#,
        );

        let error = check_rls_sync(temp.path()).expect_err("migration-only policy must fail");

        assert!(error.contains("migration_only"));
    }

    #[test]
    fn rls_sync_rejects_duplicate_policy_statements() {
        let temp = rls_fixture();

        let duplicated = r#"
            ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;

            CREATE POLICY orders_tenant_policy
            ON public.orders
            USING (tenant_id = kelson_current_tenant());

            CREATE POLICY orders_tenant_policy
            ON public.orders
            USING (tenant_id = kelson_current_tenant());
        "#;

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            duplicated,
        );

        let error = check_rls_sync(temp.path()).expect_err("duplicate canonical policy must fail");

        assert!(error.contains("migration_only"));
    }

    #[test]
    fn rls_sync_rejects_tenant_unset_predicate_with_comments_and_spacing() {
        let temp = rls_fixture();

        put(
            temp.path(),
            "database/rls/orders.sql",
            r#"
                CREATE POLICY orders_tenant_policy
                ON public.orders
                USING (
                    kelson_current_tenant()
                    /* an attacker must not bypass this check */
                    IS
                    /* split tokens must still be detected */
                    NULL
                );
            "#,
        );

        let error = check_rls_sync(temp.path()).expect_err("tenant-unset predicate must fail");

        assert!(error.contains("MNC-P6-1"));
        assert!(error.contains("tenant-unset predicate"));
    }

    #[test]
    fn rls_sync_scans_the_canonical_migration_too() {
        let temp = rls_fixture();

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            r#"
                ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;

                CREATE POLICY orders_tenant_policy
                ON public.orders
                USING (
                    tenant_id = kelson_current_tenant()
                    OR kelson_current_tenant() IS NULL
                );
            "#,
        );

        let error =
            check_rls_sync(temp.path()).expect_err("canonical migration must also be scanned");

        assert!(error.contains("MNC-P6-1"));
    }

    #[test]
    fn rls_sync_does_not_flag_forbidden_text_inside_a_string_literal() {
        let temp = rls_fixture();

        put(
            temp.path(),
            "database/rls/orders.sql",
            r#"
                -- The literal text below is documentation, not executable SQL.
                CREATE POLICY orders_tenant_policy
                ON public.orders
                USING (
                    tenant_id = kelson_current_tenant()
                    AND 'kelson_current_tenant() IS NULL' <> ''
                );

                ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;
            "#,
        );

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            r#"
                ALTER TABLE public.orders ENABLE ROW LEVEL SECURITY;

                CREATE POLICY orders_tenant_policy
                ON public.orders
                USING (
                    tenant_id = kelson_current_tenant()
                    AND 'kelson_current_tenant() IS NULL' <> ''
                );
            "#,
        );

        check_rls_sync(temp.path())
            .expect("predicate text inside a string literal is not executable");
    }

    #[test]
    fn rls_sync_rejects_empty_source_directory() {
        let temp = TempRoot::new();

        fs::create_dir_all(temp.path().join("database/rls")).expect("create empty RLS directory");

        let error = check_rls_sync(temp.path()).expect_err("empty RLS source directory must fail");

        assert!(error.contains("no RLS SQL source files"));
    }

    #[test]
    fn rls_sync_rejects_empty_canonical_migration() {
        let temp = rls_fixture();

        put(
            temp.path(),
            "database/migrations/20261112000001_rls_complete.sql",
            "-- no executable RLS statements\n",
        );

        let error = check_rls_sync(temp.path()).expect_err("empty canonical migration must fail");

        assert!(error.contains("no ALTER TABLE or CREATE POLICY"));
    }

    #[test]
    fn sql_comment_stripping_preserves_comment_markers_inside_strings() {
        let sql = r#"
            SELECT '-- not a comment';
            SELECT '/* not a block comment */';
            -- actual comment
            SELECT 1;
        "#;

        let stripped = strip_sql_comments(sql).expect("valid SQL comments");

        assert!(stripped.contains("'-- not a comment'"));
        assert!(stripped.contains("'/* not a block comment */'"));
        assert!(!stripped.contains("actual comment"));
    }

    #[test]
    fn sql_statement_splitter_preserves_semicolons_inside_strings() {
        let sql = "SELECT 'one;two'; SELECT 3;";

        let stripped = strip_sql_comments(sql).expect("valid SQL");
        let statements = split_sql_statements(&stripped).expect("valid statement sequence");

        assert_eq!(statements.len(), 2);
    }
}
