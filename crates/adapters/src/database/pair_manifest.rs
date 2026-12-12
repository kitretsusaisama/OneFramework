//! Manifest-authoritative resolver for rollback-capable migration pairs.
//!
//! A logical migration is represented exactly once in `manifest.toml`. The
//! PostgreSQL files are `up`/`down`; MySQL uses `mysql_up`/`mysql_down` when
//! provided and otherwise the explicitly shared `up`/`down` pair. Dialect
//! variants are never discovered as independent migrations.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use eghil_foundation::AppError;
use sha2::{Digest, Sha256};

pub const PAIRS_DIR: &str = "database/migrations-pairs";
const MANIFEST: &str = "manifest.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationDialect {
    /// Constructed only by the PostgreSQL backend; a MySQL-only build compiles
    /// the variant without a constructor, which is a feature-graph artifact.
    #[cfg_attr(not(feature = "postgres"), allow(dead_code))]
    Postgres,
    MySql,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPair {
    pub migration: String,
    pub up_sql: String,
    pub down_sql: String,
    /// SHA-256 over a domain-separated, length-prefixed selected up/down pair.
    pub checksum_sha256: String,
}

fn persistence(message: impl Into<String>) -> AppError {
    AppError::persistence(message)
}

fn manifest_error(path: &Path, message: impl std::fmt::Display) -> AppError {
    persistence(format!("migration manifest {}: {message}", path.display()))
}

fn field<'a>(value: &'a toml::Value, key: &str) -> Result<&'a str, AppError> {
    value.get(key).and_then(toml::Value::as_str).ok_or_else(|| {
        persistence(format!(
            "migration manifest: field {key:?} must be a string"
        ))
    })
}

fn validate_base(base: &str) -> Result<(), AppError> {
    let Some((timestamp, name)) = base.split_once('_') else {
        return Err(persistence(format!(
            "migration manifest: invalid migration name {base:?}; expected <numeric_timestamp>_<name>"
        )));
    };
    if timestamp.is_empty()
        || !timestamp.bytes().all(|byte| byte.is_ascii_digit())
        || name.is_empty()
        || base.len() > 180
    {
        return Err(persistence(format!(
            "migration manifest: invalid migration name {base:?}"
        )));
    }
    Ok(())
}

/// Only a plain filename inside the migration directory is accepted. This
/// prevents traversal, absolute paths and symlink-like manifest indirection.
fn checked_filename(raw: &str) -> Result<&str, AppError> {
    let path = Path::new(raw);
    if raw.is_empty()
        || path.components().count() != 1
        || path.file_name().and_then(|name| name.to_str()) != Some(raw)
        || raw == "."
        || raw == ".."
    {
        return Err(persistence(format!(
            "migration manifest: file reference {raw:?} must be a plain filename"
        )));
    }
    Ok(raw)
}

fn read_file(dir: &Path, filename: &str, migration: &str) -> Result<String, AppError> {
    let filename = checked_filename(filename)?;
    let path = dir.join(filename);
    if path.is_symlink() {
        return Err(persistence(format!(
            "migration {migration}: symlink migration files are refused ({filename})"
        )));
    }
    std::fs::read_to_string(&path).map_err(|error| {
        persistence(format!(
            "migration {migration}: cannot read selected file {}: {error}",
            path.display()
        ))
    })
}

fn pair_checksum(up: &str, down: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"EGHIL-MIGRATION-PAIR-SHA256-V1\0");
    digest.update((up.len() as u64).to_be_bytes());
    digest.update(up.as_bytes());
    digest.update((down.len() as u64).to_be_bytes());
    digest.update(down.as_bytes());
    let bytes = digest.finalize();
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

/// Resolve and validate every migration pair for one database dialect.
/// Unknown/unreferenced pair files, duplicate logical names, missing variants,
/// path traversal and malformed entries all fail before any DDL is executed.
pub fn scan(root: &Path, dialect: MigrationDialect) -> Result<Vec<ResolvedPair>, AppError> {
    let dir = root.join(PAIRS_DIR);
    let dir_metadata = match std::fs::symlink_metadata(&dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(persistence(format!(
                "cannot inspect migration pairs path {}: {error}",
                dir.display()
            )))
        }
    };
    if dir_metadata.file_type().is_symlink() {
        return Err(persistence(format!(
            "migration pairs directory symlinks are refused: {}",
            dir.display()
        )));
    }
    if !dir_metadata.is_dir() {
        return Err(persistence(format!(
            "migration pairs path is not a directory: {}",
            dir.display()
        )));
    }

    let manifest_path = dir.join(MANIFEST);
    if manifest_path.is_symlink() {
        return Err(manifest_error(
            &manifest_path,
            "manifest symlinks are refused",
        ));
    }
    if !manifest_path.is_file() {
        return Err(persistence(format!(
            "migration pairs exist but authoritative manifest is missing: {}",
            manifest_path.display()
        )));
    }
    let manifest_text = std::fs::read_to_string(&manifest_path)
        .map_err(|error| manifest_error(&manifest_path, error))?;
    let manifest: toml::Value =
        toml::from_str(&manifest_text).map_err(|error| manifest_error(&manifest_path, error))?;
    let root_table = manifest
        .as_table()
        .ok_or_else(|| manifest_error(&manifest_path, "manifest root must be a table"))?;
    for key in root_table.keys() {
        if !matches!(
            key.as_str(),
            "schema_version" | "migration" | "allowlist_irreversible"
        ) {
            return Err(manifest_error(
                &manifest_path,
                format!("unknown top-level field {key:?}"),
            ));
        }
    }
    if manifest
        .get("schema_version")
        .and_then(toml::Value::as_integer)
        != Some(1)
    {
        return Err(manifest_error(
            &manifest_path,
            "unsupported schema_version (expected 1)",
        ));
    }
    let entries = manifest
        .get("migration")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| {
            manifest_error(&manifest_path, "expected one or more [[migration]] entries")
        })?;
    if entries.is_empty() {
        return Err(manifest_error(
            &manifest_path,
            "migration manifest must not be empty",
        ));
    }

    let allowlist = manifest
        .get("allowlist_irreversible")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| manifest_error(&manifest_path, "expected [allowlist_irreversible] table"))?;
    for key in allowlist.keys() {
        if !matches!(key.as_str(), "owner" | "migrations") {
            return Err(manifest_error(
                &manifest_path,
                format!("unknown allowlist field {key:?}"),
            ));
        }
    }
    if allowlist
        .get("owner")
        .and_then(toml::Value::as_str)
        .is_none_or(str::is_empty)
    {
        return Err(manifest_error(
            &manifest_path,
            "allowlist owner must be a non-empty string",
        ));
    }
    let allowlist_entries = allowlist
        .get("migrations")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| manifest_error(&manifest_path, "allowlist migrations must be an array"))?;
    let mut irreversible_names = BTreeSet::new();
    for value in allowlist_entries {
        let name = value.as_str().ok_or_else(|| {
            manifest_error(
                &manifest_path,
                "each irreversible migration identifier must be a string",
            )
        })?;
        validate_base(name).map_err(|error| manifest_error(&manifest_path, error))?;
        if !irreversible_names.insert(name.to_string()) {
            return Err(manifest_error(
                &manifest_path,
                format!("duplicate irreversible migration {name:?}"),
            ));
        }
    }

    let mut logical_names = BTreeSet::new();
    let mut logical_versions = BTreeSet::new();
    let mut referenced_files = BTreeSet::new();
    let mut resolved = BTreeMap::new();

    for entry in entries {
        let table = entry.as_table().ok_or_else(|| {
            manifest_error(&manifest_path, "each [[migration]] entry must be a table")
        })?;
        for key in table.keys() {
            if !matches!(
                key.as_str(),
                "name" | "up" | "down" | "mysql_up" | "mysql_down"
            ) {
                return Err(manifest_error(
                    &manifest_path,
                    format!("unknown field {key:?} in migration entry"),
                ));
            }
        }
        let name = field(entry, "name")?;
        validate_base(name)?;
        let version = name
            .split_once('_')
            .and_then(|(timestamp, _)| timestamp.parse::<i64>().ok())
            .ok_or_else(|| {
                manifest_error(
                    &manifest_path,
                    format!("migration {name}: timestamp must fit SQLx i64 version"),
                )
            })?;
        if !logical_versions.insert(version) {
            return Err(manifest_error(
                &manifest_path,
                format!("duplicate numeric migration version {version}"),
            ));
        }
        if !logical_names.insert(name.to_string()) {
            return Err(manifest_error(
                &manifest_path,
                format!("duplicate logical migration {name:?}"),
            ));
        }

        let pg_up_name = checked_filename(field(entry, "up")?)?;
        let pg_down_name = checked_filename(field(entry, "down")?)?;
        let mysql_up = match entry.get("mysql_up") {
            Some(value) => Some(value.as_str().ok_or_else(|| {
                manifest_error(
                    &manifest_path,
                    format!("migration {name}: mysql_up must be a string"),
                )
            })?),
            None => None,
        };
        let mysql_down = match entry.get("mysql_down") {
            Some(value) => Some(value.as_str().ok_or_else(|| {
                manifest_error(
                    &manifest_path,
                    format!("migration {name}: mysql_down must be a string"),
                )
            })?),
            None => None,
        };
        if mysql_up.is_some() != mysql_down.is_some() {
            return Err(manifest_error(
                &manifest_path,
                format!("migration {name}: mysql_up and mysql_down must be supplied together"),
            ));
        }
        let irreversible = irreversible_names.contains(name);
        if !irreversible && mysql_up.is_none() {
            return Err(manifest_error(
                &manifest_path,
                format!(
                    "reversible migration {name} must declare explicit mysql_up/mysql_down files"
                ),
            ));
        }

        let (up_name, down_name) = match dialect {
            MigrationDialect::Postgres => (pg_up_name, pg_down_name),
            MigrationDialect::MySql => match (mysql_up, mysql_down) {
                (Some(up), Some(down)) => (checked_filename(up)?, checked_filename(down)?),
                (None, None) if irreversible => (pg_up_name, pg_down_name),
                (None, None) => {
                    unreachable!("reversible migration requires an explicit MySQL pair")
                }
                _ => unreachable!("paired option checked above"),
            },
        };

        // The logical name is the ledger identity, independent of a dialect
        // suffix on the physical file name.
        let expected_up = if dialect == MigrationDialect::MySql && mysql_up.is_some() {
            format!("{name}.mysql.up.sql")
        } else {
            format!("{name}.up.sql")
        };
        let expected_down = if dialect == MigrationDialect::MySql && mysql_down.is_some() {
            format!("{name}.mysql.down.sql")
        } else {
            format!("{name}.down.sql")
        };
        if up_name != expected_up || down_name != expected_down {
            return Err(manifest_error(
                &manifest_path,
                format!(
                    "migration {name}: filenames must be {expected_up:?} and {expected_down:?}"
                ),
            ));
        }

        // Track both physical variants, not just the selected dialect, so an
        // unused engine-specific file cannot quietly escape validation.
        referenced_files.insert(pg_up_name.to_string());
        referenced_files.insert(pg_down_name.to_string());
        if let Some(file) = mysql_up {
            referenced_files.insert(checked_filename(file)?.to_string());
        }
        if let Some(file) = mysql_down {
            referenced_files.insert(checked_filename(file)?.to_string());
        }

        // Legacy one-way migrations remain owned by SQLx's single-file
        // migrator. Their pair-shaped files exist only to maintain the
        // repository inventory and are explicitly marked irreversible.
        // Applying these here as well would execute the same DDL twice.
        // Validate every declared dialect variant even when this process is
        // booting only one engine. A PostgreSQL deployment must not bless a
        // release bundle whose MySQL half is missing, empty or unreadable.
        let pg_up_sql = read_file(&dir, pg_up_name, name)?;
        let pg_down_sql = read_file(&dir, pg_down_name, name)?;
        if pg_up_sql.trim().is_empty() || pg_down_sql.trim().is_empty() {
            return Err(persistence(format!(
                "migration {name}: empty PostgreSQL up/down SQL is refused"
            )));
        }
        if let (Some(mysql_up), Some(mysql_down)) = (mysql_up, mysql_down) {
            let mysql_up_sql = read_file(&dir, mysql_up, name)?;
            let mysql_down_sql = read_file(&dir, mysql_down, name)?;
            if mysql_up_sql.trim().is_empty() || mysql_down_sql.trim().is_empty() {
                return Err(persistence(format!(
                    "migration {name}: empty MySQL up/down SQL is refused"
                )));
            }
        }
        let (up_sql, down_sql) = match dialect {
            MigrationDialect::Postgres => (pg_up_sql, pg_down_sql),
            MigrationDialect::MySql if mysql_up.is_some() => (
                read_file(&dir, mysql_up.expect("paired MySQL up was validated"), name)?,
                read_file(
                    &dir,
                    mysql_down.expect("paired MySQL down was validated"),
                    name,
                )?,
            ),
            MigrationDialect::MySql => (pg_up_sql, pg_down_sql), // allowlisted legacy SQLx inventory only
        };
        let declares_irreversible = down_sql.contains("Declared irreversible");
        if irreversible {
            if mysql_up.is_some() || mysql_down.is_some() {
                return Err(manifest_error(
                    &manifest_path,
                    format!("legacy irreversible migration {name} must not declare dialect pair variants"),
                ));
            }
            if !declares_irreversible {
                return Err(manifest_error(
                    &manifest_path,
                    format!("allowlisted migration {name} lacks the Declared irreversible marker"),
                ));
            }
            continue;
        }
        if declares_irreversible {
            return Err(manifest_error(
                &manifest_path,
                format!(
                    "migration {name} declares irreversibility but is absent from the allowlist"
                ),
            ));
        }
        resolved.insert(
            name.to_string(),
            ResolvedPair {
                migration: name.to_string(),
                checksum_sha256: pair_checksum(&up_sql, &down_sql),
                up_sql,
                down_sql,
            },
        );
    }

    let missing_allowlist_entries: Vec<_> = irreversible_names
        .difference(&logical_names)
        .cloned()
        .collect();
    if !missing_allowlist_entries.is_empty() {
        return Err(manifest_error(
            &manifest_path,
            format!("irreversible allowlist references missing manifest migrations: {missing_allowlist_entries:?}"),
        ));
    }

    // Every pair file must be represented in the manifest. This catches
    // accidental deployment of a new file that no engine will apply.
    let entries = std::fs::read_dir(&dir)
        .map_err(|error| persistence(format!("cannot list {}: {error}", dir.display())))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| persistence(format!("cannot list migration file: {error}")))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| {
            persistence(format!(
                "cannot inspect migration directory entry {}: {error}",
                path.display()
            ))
        })?;
        if file_type.is_symlink() || file_type.is_dir() {
            return Err(persistence(format!(
                "migration directory contains unsupported symlink/directory entry: {}",
                path.display()
            )));
        }
        if !file_type.is_file() || path.file_name().and_then(|name| name.to_str()) == Some(MANIFEST)
        {
            continue;
        }
        let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
            return Err(persistence(
                "migration directory contains a non-UTF8 filename",
            ));
        };
        if !referenced_files.contains(filename) {
            return Err(persistence(format!(
                "migration directory file {filename:?} is not referenced by {MANIFEST}"
            )));
        }
    }

    Ok(resolved.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "eghil-pair-manifest-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(path.join(PAIRS_DIR)).unwrap();
        path
    }

    fn write(path: &Path, name: &str, contents: &str) {
        std::fs::write(path.join(PAIRS_DIR).join(name), contents).unwrap();
    }

    fn manifest() -> &'static str {
        r#"schema_version = 1
[allowlist_irreversible]
owner = "tests"
migrations = []
[[migration]]
name = "20261122000001_example"
up = "20261122000001_example.up.sql"
down = "20261122000001_example.down.sql"
mysql_up = "20261122000001_example.mysql.up.sql"
mysql_down = "20261122000001_example.mysql.down.sql"
"#
    }

    #[test]
    fn selects_exact_dialect_pair_under_one_ledger_identity() {
        let root = temp_root("dialect");
        write(&root, "manifest.toml", manifest());
        write(&root, "20261122000001_example.up.sql", "SELECT 'pg-up';");
        write(
            &root,
            "20261122000001_example.down.sql",
            "SELECT 'pg-down';",
        );
        write(
            &root,
            "20261122000001_example.mysql.up.sql",
            "SELECT 'mysql-up';",
        );
        write(
            &root,
            "20261122000001_example.mysql.down.sql",
            "SELECT 'mysql-down';",
        );

        let pg = scan(&root, MigrationDialect::Postgres).unwrap();
        let my = scan(&root, MigrationDialect::MySql).unwrap();
        assert_eq!(pg.len(), 1);
        assert_eq!(my.len(), 1);
        assert_eq!(pg[0].migration, my[0].migration);
        assert!(pg[0].up_sql.contains("pg-up"));
        assert!(my[0].up_sql.contains("mysql-up"));
        assert_ne!(pg[0].checksum_sha256, my[0].checksum_sha256);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_unknown_top_level_manifest_fields() {
        let root = temp_root("unknown-top-level");
        write(
            &root,
            "manifest.toml",
            r#"schema_version = 1
unexpected = "ignored-before"
[allowlist_irreversible]
owner = "tests"
migrations = []
[[migration]]
name = "20261122000001_example"
up = "20261122000001_example.up.sql"
down = "20261122000001_example.down.sql"
mysql_up = "20261122000001_example.mysql.up.sql"
mysql_down = "20261122000001_example.mysql.down.sql"
"#,
        );
        write(&root, "20261122000001_example.up.sql", "SELECT 'pg-up';");
        write(
            &root,
            "20261122000001_example.down.sql",
            "SELECT 'pg-down';",
        );
        write(
            &root,
            "20261122000001_example.mysql.up.sql",
            "SELECT 'my-up';",
        );
        write(
            &root,
            "20261122000001_example.mysql.down.sql",
            "SELECT 'my-down';",
        );
        assert!(scan(&root, MigrationDialect::Postgres).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_any_unmanifested_directory_file() {
        let root = temp_root("unmanifested-file");
        write(&root, "manifest.toml", manifest());
        write(&root, "20261122000001_example.up.sql", "SELECT 'pg-up';");
        write(
            &root,
            "20261122000001_example.down.sql",
            "SELECT 'pg-down';",
        );
        write(
            &root,
            "20261122000001_example.mysql.up.sql",
            "SELECT 'my-up';",
        );
        write(
            &root,
            "20261122000001_example.mysql.down.sql",
            "SELECT 'my-down';",
        );
        write(&root, "migration-copy.sql", "SELECT 1;");
        assert!(scan(&root, MigrationDialect::Postgres).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn excludes_manifest_allowlisted_legacy_migrations_from_pair_execution() {
        let root = temp_root("legacy-allowlist");
        write(
            &root,
            "manifest.toml",
            r#"schema_version = 1
[allowlist_irreversible]
owner = "data-platform"
migrations = ["20260819000001_legacy"]
[[migration]]
name = "20260819000001_legacy"
up = "20260819000001_legacy.up.sql"
down = "20260819000001_legacy.down.sql"
[[migration]]
name = "20261122000001_active"
up = "20261122000001_active.up.sql"
down = "20261122000001_active.down.sql"
mysql_up = "20261122000001_active.mysql.up.sql"
mysql_down = "20261122000001_active.mysql.down.sql"
"#,
        );
        write(
            &root,
            "20260819000001_legacy.up.sql",
            "CREATE TABLE legacy (id int);",
        );
        write(
            &root,
            "20260819000001_legacy.down.sql",
            "-- Declared irreversible legacy migration pair
SELECT 1;",
        );
        write(&root, "20261122000001_active.up.sql", "SELECT 'pg-up';");
        write(&root, "20261122000001_active.down.sql", "SELECT 'pg-down';");
        write(
            &root,
            "20261122000001_active.mysql.up.sql",
            "SELECT 'mysql-up';",
        );
        write(
            &root,
            "20261122000001_active.mysql.down.sql",
            "SELECT 'mysql-down';",
        );

        let pg = scan(&root, MigrationDialect::Postgres).unwrap();
        let mysql = scan(&root, MigrationDialect::MySql).unwrap();
        assert_eq!(pg.len(), 1);
        assert_eq!(mysql.len(), 1);
        assert_eq!(pg[0].migration, "20261122000001_active");
        assert_eq!(mysql[0].migration, "20261122000001_active");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_unreferenced_and_incomplete_dialect_files() {
        let root = temp_root("unreferenced");
        write(&root, "manifest.toml", manifest());
        write(&root, "20261122000001_example.up.sql", "SELECT 1;");
        write(&root, "20261122000001_example.down.sql", "SELECT 1;");
        write(&root, "20261122000001_example.mysql.up.sql", "SELECT 1;");
        write(&root, "20261122000001_example.mysql.down.sql", "SELECT 1;");
        write(&root, "20261122000002_orphan.up.sql", "SELECT 2;");
        // `Display` is the redacted public envelope ("a database error
        // occurred"); the operator detail lives in `internal`. Asserting on
        // `to_string()` proved only that *some* error occurred.
        let error = scan(&root, MigrationDialect::Postgres).unwrap_err();
        assert!(
            error
                .internal
                .as_deref()
                .unwrap_or_default()
                .contains("not referenced"),
            "expected an unreferenced-file refusal, got {:?}",
            error.internal
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_empty_manifest_and_invalid_optional_field_types() {
        let root = temp_root("empty");
        write(&root, "manifest.toml", "schema_version = 1\n");
        assert!(scan(&root, MigrationDialect::Postgres).is_err());
        write(
            &root,
            "manifest.toml",
            "schema_version = 1\n[[migration]]\nname = \"20261122000001_example\"\nup = \"20261122000001_example.up.sql\"\ndown = \"20261122000001_example.down.sql\"\nmysql_up = 42\nmysql_down = \"20261122000001_example.mysql.down.sql\"\n",
        );
        write(&root, "20261122000001_example.up.sql", "SELECT 1;");
        write(&root, "20261122000001_example.down.sql", "SELECT 1;");
        write(&root, "20261122000001_example.mysql.down.sql", "SELECT 1;");
        assert!(scan(&root, MigrationDialect::MySql).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn refuses_manifest_symlink() {
        use std::os::unix::fs::symlink;
        let root = temp_root("manifest-link");
        let external = root.join("outside-manifest.toml");
        std::fs::write(&external, manifest()).unwrap();
        symlink(&external, root.join(PAIRS_DIR).join("manifest.toml")).unwrap();
        assert!(scan(&root, MigrationDialect::Postgres).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_path_traversal() {
        let root = temp_root("traversal");
        write(
            &root,
            "manifest.toml",
            "schema_version = 1\n[[migration]]\nname = \"20261122000001_example\"\nup = \"../evil.up.sql\"\ndown = \"20261122000001_example.down.sql\"\n",
        );
        assert!(scan(&root, MigrationDialect::Postgres).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
