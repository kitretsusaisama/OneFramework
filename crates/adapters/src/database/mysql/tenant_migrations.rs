//! Dedicated MySQL tenant-schema migration shipment (KF10.05).
//!
//! This runner intentionally does not call the workspace/control-plane
//! migrator. A tenant database receives only the SQL files named in
//! `database/tenant-migrations-mysql/manifest.toml`. Unknown files, stale
//! checksums, legacy global migration ledgers and ambiguous DDL attempts all
//! fail closed. MySQL DDL auto-commits, so a started/failed migration is never
//! retried automatically.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use keel_foundation::{AppError, TenantId};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Connection as _, MySqlConnection, MySqlPool};

const MANIFEST_FILE: &str = "manifest.toml";
const MAX_MIGRATION_BYTES: u64 = 1_048_576;
const MAX_MANIFEST_BYTES: u64 = 65_536;
const MAX_MIGRATION_COUNT: usize = 64;
const MAX_SHIPMENT_BYTES: u64 = 16 * 1_048_576;
const ALLOWED_TENANT_TABLES: &[&str] = &[
    "tenants",
    "delta_streams",
    "delta_stones",
    "audit_records",
    "platform_outbox",
    "appointments",
    "appointments_daily",
    "consents",
    "orders",
    "order_lines",
    "invoices",
    "idempotency_keys",
    "kelson_tenant_migration_ledger",
    "kelson_tenant_migration_attempts",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shipment {
    schema_version: u32,
    profile: String,
    #[serde(rename = "migration")]
    migrations: Vec<Migration>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    version: u64,
    name: String,
    file: String,
    sha256: String,
    /// Owning module for a per-module migration (L16 A16). The checked-in tenant
    /// shipment omits it (`#[serde(default)]` → empty); the loader stamps every
    /// entry so the ledger's composite key `(module, version)` is populated.
    #[serde(default)]
    module: String,
}

struct ValidatedShipment {
    profile: String,
    migrations: Vec<(Migration, String)>,
    digest: String,
}

/// The sentinel module for the checked-in tenant data-plane shipment. Module
/// migrations use their `[module] name`; this one owns the shared core tables.
const CORE_MODULE: &str = "";

fn expected_schema(tenant_id: TenantId) -> Result<String, AppError> {
    if tenant_id.is_system() {
        return Err(AppError::denied(
            "system tenant has no tenant application schema",
        ));
    }
    let hex = tenant_id.to_string().replace('-', "").to_ascii_lowercase();
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(AppError::validation("tenant ID is not a canonical UUID"));
    }
    Ok(format!("kelson_t_{hex}"))
}

fn validate_shipment(root: &Path) -> Result<ValidatedShipment, AppError> {
    let canonical_root = std::fs::canonicalize(root).map_err(|error| {
        AppError::validation(format!("tenant migration root cannot be resolved: {error}"))
    })?;
    if !canonical_root.is_dir() {
        return Err(AppError::validation(
            "tenant migration root must be a directory",
        ));
    }
    let manifest_path = canonical_root.join(MANIFEST_FILE);
    let canonical_manifest = std::fs::canonicalize(&manifest_path).map_err(|error| {
        AppError::validation(format!(
            "tenant migration manifest cannot be resolved: {error}"
        ))
    })?;
    if !canonical_manifest.starts_with(&canonical_root) || !canonical_manifest.is_file() {
        return Err(AppError::denied(
            "tenant migration manifest escaped its configured root",
        ));
    }
    let manifest_metadata = std::fs::metadata(&canonical_manifest).map_err(|error| {
        AppError::persistence(format!(
            "tenant migration manifest metadata failed: {error}"
        ))
    })?;
    if manifest_metadata.len() == 0 || manifest_metadata.len() > MAX_MANIFEST_BYTES {
        return Err(AppError::validation(
            "tenant migration manifest must be between 1 byte and 64 KiB",
        ));
    }
    let manifest_text = std::fs::read_to_string(&canonical_manifest).map_err(|error| {
        AppError::persistence(format!("tenant migration manifest read failed: {error}"))
    })?;
    let shipment: Shipment = toml::from_str(&manifest_text).map_err(|error| {
        AppError::validation(format!("tenant migration manifest is invalid: {error}"))
    })?;
    if shipment.schema_version != 1
        || shipment.profile != "kelson-tenant-data-plane-v2"
        || shipment.migrations.is_empty()
        || shipment.migrations.len() > MAX_MIGRATION_COUNT
    {
        return Err(AppError::validation(
            "unsupported or empty tenant schema migration profile",
        ));
    }

    let mut seen_versions = BTreeSet::new();
    let mut seen_names = BTreeSet::new();
    let mut seen_files = BTreeSet::new();
    let mut validated = Vec::with_capacity(shipment.migrations.len());
    let mut previous_version = 0_u64;
    let mut total_sql_bytes = 0_u64;
    let mut digest = Sha256::new();
    digest.update(b"kelson-tenant-mysql-schema-shipment:v1\0");
    digest.update(shipment.schema_version.to_be_bytes());
    digest.update(shipment.profile.as_bytes());

    // The checked-in shipment is the core: its entries belong to CORE_MODULE.
    // The loader stamps module entries after this call.
    for mut migration in shipment.migrations {
        migration.module = CORE_MODULE.to_string();
        if migration.version == 0
            || migration.version <= previous_version
            || !seen_versions.insert(migration.version)
            || migration.name.is_empty()
            || migration.name.len() > 96
            || !migration.name.is_ascii()
            || !migration
                .name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || !seen_names.insert(migration.name.clone())
            || migration.file.is_empty()
            || migration.file.len() > 128
            || !migration.file.is_ascii()
            || !migration.file.ends_with(".sql")
            || !migration
                .file
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            || !seen_files.insert(migration.file.clone())
            || migration.sha256.len() != 64
            || !migration
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || migration
                .sha256
                .bytes()
                .any(|byte| byte.is_ascii_uppercase())
        {
            return Err(AppError::validation(
                "tenant migration manifest contains an invalid or duplicate entry",
            ));
        }
        previous_version = migration.version;

        let candidate = canonical_root.join(&migration.file);
        let canonical_file = std::fs::canonicalize(&candidate).map_err(|error| {
            AppError::validation(format!(
                "tenant migration file {} cannot be resolved: {error}",
                migration.file
            ))
        })?;
        if !canonical_file.starts_with(&canonical_root) || !canonical_file.is_file() {
            return Err(AppError::denied(
                "tenant migration file escaped its configured root",
            ));
        }
        let metadata = std::fs::metadata(&canonical_file).map_err(|error| {
            AppError::persistence(format!("tenant migration metadata failed: {error}"))
        })?;
        if metadata.len() == 0 || metadata.len() > MAX_MIGRATION_BYTES {
            return Err(AppError::validation(
                "tenant migration SQL must be between 1 byte and 1 MiB",
            ));
        }
        total_sql_bytes = total_sql_bytes.saturating_add(metadata.len());
        if total_sql_bytes > MAX_SHIPMENT_BYTES {
            return Err(AppError::validation(
                "tenant migration shipment exceeds the 16 MiB total SQL limit",
            ));
        }
        let sql = std::fs::read_to_string(&canonical_file).map_err(|error| {
            AppError::persistence(format!("tenant migration SQL read failed: {error}"))
        })?;
        if sql.trim().is_empty() {
            return Err(AppError::validation("tenant migration SQL cannot be blank"));
        }
        let upper_sql = sql.to_ascii_uppercase();
        for forbidden in [
            "GRANT ",
            "REVOKE ",
            "CREATE USER",
            "ALTER USER",
            "DROP USER",
            "CREATE DATABASE",
            "DROP DATABASE",
            "USE ",
            "SET GLOBAL",
            "SET PERSIST",
        ] {
            if upper_sql.contains(forbidden) {
                return Err(AppError::denied(format!("tenant-only migration contains forbidden server/account operation: {forbidden}")));
            }
        }
        let checksum = format!("{:x}", Sha256::digest(sql.as_bytes()));
        if checksum != migration.sha256 {
            return Err(AppError::denied(format!(
                "tenant migration checksum mismatch for {}",
                migration.file
            )));
        }
        digest.update(migration.version.to_be_bytes());
        digest.update(migration.name.as_bytes());
        digest.update(migration.file.as_bytes());
        digest.update(checksum.as_bytes());
        digest.update(migration.module.as_bytes());
        validated.push((migration, sql));
    }

    // SQL files are a closed set. An operator cannot add an unreviewed file
    // and have it silently applied by a wildcard scan.
    for entry in std::fs::read_dir(&canonical_root).map_err(|error| {
        AppError::persistence(format!("tenant migration root scan failed: {error}"))
    })? {
        let entry = entry.map_err(|error| {
            AppError::persistence(format!("tenant migration root entry failed: {error}"))
        })?;
        let file_type = entry.file_type().map_err(|error| {
            AppError::persistence(format!("tenant migration entry type failed: {error}"))
        })?;
        if file_type.is_symlink() || file_type.is_dir() {
            return Err(AppError::denied(
                "tenant migration root cannot contain symlinks or subdirectories",
            ));
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".sql") && !seen_files.contains(&name) {
            return Err(AppError::denied(format!(
                "unlisted tenant migration SQL file: {name}"
            )));
        }
        if name != MANIFEST_FILE && !name.ends_with(".sql") && name != "README.md" {
            return Err(AppError::denied(format!(
                "unrecognized tenant migration shipment file: {name}"
            )));
        }
    }

    Ok(ValidatedShipment {
        profile: shipment.profile,
        migrations: validated,
        digest: format!("{:x}", digest.finalize()),
    })
}

async fn verify_database_identity(
    conn: &mut MySqlConnection,
    tenant_id: TenantId,
) -> Result<String, AppError> {
    let actual: Option<String> = sqlx::query_scalar("SELECT DATABASE()")
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| AppError::persistence("cannot inspect tenant migration database identity"))?;
    let expected = expected_schema(tenant_id)?;
    if actual.as_deref() != Some(expected.as_str()) {
        return Err(AppError::denied(
            "tenant migration connection selected an unexpected schema",
        ));
    }
    Ok(expected)
}

async fn reject_legacy_global_ledger(conn: &mut MySqlConnection) -> Result<(), AppError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables \
         WHERE table_schema = DATABASE() AND table_name IN ('keel_migrations', 'keel_migration_checksums')",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("cannot inspect tenant schema for legacy global migration ledger"))?;
    if count != 0 {
        return Err(AppError::conflict(
            "tenant schema contains the legacy workspace migration ledger; operator reconciliation is required before isolated migration",
        ));
    }
    Ok(())
}

async fn reject_unknown_relations(conn: &mut MySqlConnection) -> Result<(), AppError> {
    let relations: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name, table_type FROM information_schema.tables \
         WHERE table_schema = DATABASE() ORDER BY table_name",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("cannot inspect tenant schema relation inventory"))?;
    for (name, kind) in relations {
        if kind != "BASE TABLE" || !ALLOWED_TENANT_TABLES.contains(&name.as_str()) {
            return Err(AppError::conflict(format!(
                "tenant schema contains relation outside the approved tenant data-plane allowlist: {name} ({kind})"
            )));
        }
    }
    let trigger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.triggers WHERE trigger_schema = DATABASE()",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("cannot inspect tenant schema triggers"))?;
    let routine_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.routines WHERE routine_schema = DATABASE()",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("cannot inspect tenant schema routines"))?;
    let event_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.events WHERE event_schema = DATABASE()",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("cannot inspect tenant schema events"))?;
    if trigger_count != 0 || routine_count != 0 || event_count != 0 {
        return Err(AppError::conflict(
            "tenant schema contains triggers, routines or scheduled events outside the approved tenant data-plane profile",
        ));
    }
    Ok(())
}

async fn ensure_ledger(conn: &mut MySqlConnection) -> Result<(), AppError> {
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS kelson_tenant_migration_ledger (\
             module VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL DEFAULT '',\
             version BIGINT UNSIGNED NOT NULL,\
             name VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             checksum_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             applied_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),\
             PRIMARY KEY (module, version)\
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\
         CREATE TABLE IF NOT EXISTS kelson_tenant_migration_attempts (\
             module VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL DEFAULT '',\
             version BIGINT UNSIGNED NOT NULL,\
             name VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             checksum_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             state VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             failure_code VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,\
             started_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),\
             updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),\
             PRIMARY KEY (module, version),\
             CONSTRAINT ck_tenant_migration_attempt_state CHECK (state IN ('started','failed','completed'))\
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;",
    )
    .execute(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("failed to create tenant migration ledger"))?;
    // Upgrade a pre-(module, version) ledger in place. Existing rows predate
    // per-module migrations, so they belong to the core shipment (`''`). MySQL
    // 8 makes this a metadata-only change; the backfill is one UPDATE.
    for table in ["kelson_tenant_migration_ledger", "kelson_tenant_migration_attempts"] {
        let has_module: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM information_schema.columns \
             WHERE table_schema = DATABASE() AND table_name = ? AND column_name = 'module'",
        )
        .bind(table)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| AppError::persistence("failed to inspect tenant migration ledger schema"))?;
        if has_module.is_none() {
            let alter = format!(
                "ALTER TABLE {table} DROP PRIMARY KEY, \
                 ADD COLUMN module VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL DEFAULT '' FIRST, \
                 ADD PRIMARY KEY (module, version)"
            );
            sqlx::raw_sql(&alter)
                .execute(&mut *conn)
                .await
                .map_err(|_| AppError::persistence(format!(
                    "failed to upgrade {table} to per-module keying; operator reconciliation is required"
                )))?;
        }
    }
    Ok(())
}

async fn validate_existing_ledger(
    conn: &mut MySqlConnection,
    shipment: &ValidatedShipment,
) -> Result<BTreeMap<(String, u64), String>, AppError> {
    let manifest: BTreeMap<(String, u64), (String, String)> = shipment
        .migrations
        .iter()
        .map(|(entry, sql)| {
            let checksum = format!("{:x}", Sha256::digest(sql.as_bytes()));
            (
                (entry.module.clone(), entry.version),
                (entry.name.clone(), checksum),
            )
        })
        .collect();
    let ledger: Vec<(String, u64, String, String)> = sqlx::query_as(
        "SELECT module, version, name, checksum_sha256 FROM kelson_tenant_migration_ledger ORDER BY module, version",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("failed to read tenant migration ledger"))?;
    let attempts: Vec<(String, u64, String, String, String)> = sqlx::query_as(
        "SELECT module, version, name, checksum_sha256, state FROM kelson_tenant_migration_attempts ORDER BY module, version",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("failed to read tenant migration attempts"))?;

    let mut applied = BTreeMap::new();
    for (module, version, name, checksum) in ledger {
        let key = (module, version);
        let Some((expected_name, expected_checksum)) = manifest.get(&key) else {
            return Err(AppError::conflict(
                "tenant migration ledger contains a (module, version) absent from the approved manifest",
            ));
        };
        if name.as_str() != expected_name.as_str()
            || checksum.as_str() != expected_checksum.as_str()
        {
            return Err(AppError::conflict(
                "tenant migration ledger name/checksum differs from the approved manifest",
            ));
        }
        applied.insert(key, checksum);
    }
    let mut attempted = BTreeSet::new();
    for (module, version, name, checksum, state) in attempts {
        let key = (module, version);
        let Some((expected_name, expected_checksum)) = manifest.get(&key) else {
            return Err(AppError::conflict(
                "tenant migration attempt contains a (module, version) absent from the approved manifest",
            ));
        };
        if name.as_str() != expected_name.as_str()
            || checksum.as_str() != expected_checksum.as_str()
        {
            return Err(AppError::conflict(
                "tenant migration attempt differs from the approved manifest",
            ));
        }
        if state != "completed" || applied.get(&key) != Some(&checksum) {
            return Err(AppError::conflict(
                "tenant schema has an ambiguous or inconsistent migration attempt; manual reconciliation is required",
            ));
        }
        attempted.insert(key);
    }
    if attempted.len() != applied.len() {
        return Err(AppError::conflict(
            "tenant migration ledger row has no matching completed attempt receipt",
        ));
    }
    if applied.len() != ledger_len_for_manifest_prefix(&applied, &shipment.migrations) {
        return Err(AppError::persistence(
            "tenant migration ledger prefix is inconsistent",
        ));
    }
    Ok(applied)
}

/// Count manifest entries that are an applied prefix *per module*: a module's
/// applied set must be its own contiguous `version` prefix, independent of every
/// other module's progress. This is what makes adding a module safe — its new
/// prefix starts empty and never renumbers an applied entry in another module.
fn ledger_len_for_manifest_prefix(
    applied: &BTreeMap<(String, u64), String>,
    migrations: &[(Migration, String)],
) -> usize {
    let mut next_per_module: BTreeMap<&str, u64> = BTreeMap::new();
    let mut count = 0usize;
    for (entry, _) in migrations {
        let next = next_per_module
            .entry(entry.module.as_str())
            .or_insert(entry.version);
        if *next != entry.version {
            // Out-of-order or duplicate within a module: the manifest itself is
            // invalid; validate_shipment rejects this before I/O, so treat it as
            // a prefix break rather than counting it.
            break;
        }
        if applied.contains_key(&(entry.module.clone(), entry.version)) {
            count += 1;
            *next += 1;
        } else {
            // A gap terminates this module's prefix; later entries in the same
            // module are then not part of the prefix.
            *next = u64::MAX;
        }
    }
    count
}

async fn apply_shipment(
    conn: &mut MySqlConnection,
    shipment: &ValidatedShipment,
) -> Result<(), AppError> {
    ensure_ledger(conn).await?;
    let applied = validate_existing_ledger(conn, shipment).await?;
    for (entry, sql) in &shipment.migrations {
        if applied.contains_key(&(entry.module.clone(), entry.version)) {
            continue;
        }
        sqlx::query(
            "INSERT INTO kelson_tenant_migration_attempts \
             (module, version, name, checksum_sha256, state, failure_code) VALUES (?, ?, ?, ?, 'started', NULL)",
        )
        .bind(&entry.module)
        .bind(entry.version)
        .bind(&entry.name)
        .bind(&entry.sha256)
        .execute(&mut *conn)
        .await
        .map_err(|_| AppError::persistence("failed to record tenant migration attempt before DDL"))?;

        if let Err(error) = sqlx::raw_sql(sql).execute(&mut *conn).await {
            tracing::error!(migration = %entry.name, error = %error, "tenant MySQL migration failed; DDL may have partially committed");
            let _ = sqlx::query(
                "UPDATE kelson_tenant_migration_attempts SET state = 'failed', failure_code = 'ddl_failed', updated_at = UTC_TIMESTAMP(6) WHERE module = ? AND version = ? AND state = 'started'",
            )
            .bind(&entry.module)
            .bind(entry.version)
            .execute(&mut *conn)
            .await;
            return Err(AppError::persistence(format!(
                "tenant migration {} failed; MySQL DDL may have partially committed and requires operator reconciliation",
                entry.name
            )));
        }
        if let Err(error) = reject_unknown_relations(conn).await {
            tracing::error!(migration = %entry.name, error = %error, "tenant migration created an object outside the approved relation profile");
            let _ = sqlx::query(
                "UPDATE kelson_tenant_migration_attempts SET state = 'failed', failure_code = 'unexpected_schema_object', updated_at = UTC_TIMESTAMP(6) WHERE module = ? AND version = ? AND state = 'started'",
            )
            .bind(&entry.module)
            .bind(entry.version)
            .execute(&mut *conn)
            .await;
            return Err(AppError::conflict(
                "tenant migration created schema objects outside the approved tenant data-plane profile; operator reconciliation is required",
            ));
        }

        let mut tx = conn.begin().await.map_err(|_| {
            AppError::persistence("failed to begin tenant migration ledger completion")
        })?;
        sqlx::query(
            "INSERT INTO kelson_tenant_migration_ledger (module, version, name, checksum_sha256, applied_at) VALUES (?, ?, ?, ?, UTC_TIMESTAMP(6))",
        )
        .bind(&entry.module)
        .bind(entry.version)
        .bind(&entry.name)
        .bind(&entry.sha256)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to record completed tenant migration"))?;
        let changed = sqlx::query(
            "UPDATE kelson_tenant_migration_attempts SET state = 'completed', failure_code = NULL, updated_at = UTC_TIMESTAMP(6) WHERE module = ? AND version = ? AND state = 'started' AND checksum_sha256 = ?",
        )
        .bind(&entry.module)
        .bind(entry.version)
        .bind(&entry.sha256)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to complete tenant migration attempt"))?;
        if changed.rows_affected() != 1 {
            return Err(AppError::conflict(
                "tenant migration attempt changed while DDL was running",
            ));
        }
        tx.commit()
            .await
            .map_err(|_| AppError::persistence("failed to commit tenant migration ledger entry"))?;
    }
    Ok(())
}

async fn verify_current_on_connection(
    conn: &mut MySqlConnection,
    shipment: &ValidatedShipment,
) -> Result<(), AppError> {
    reject_unknown_relations(conn).await?;
    let applied = validate_existing_ledger(conn, shipment).await?;
    if applied.len() != shipment.migrations.len() {
        return Err(AppError::conflict(
            "tenant schema is not at the current approved migration profile",
        ));
    }
    Ok(())
}

/// Apply the explicitly shipped tenant-only SQL files and return the shipment
/// digest recorded centrally. Never applies `database/migrations-mysql` or
/// `database/migrations-pairs`.
pub async fn run_migrations(
    pool: &MySqlPool,
    root: &Path,
    tenant_id: TenantId,
) -> Result<String, AppError> {
    run_migrations_with_modules(pool, root, tenant_id, &[]).await
}

/// [`run_migrations`] with per-module migrations merged in (L16 A16). An empty
/// `modules` slice reproduces the base behaviour exactly.
pub async fn run_migrations_with_modules(
    pool: &MySqlPool,
    root: &Path,
    tenant_id: TenantId,
    modules: &[(String, PathBuf)],
) -> Result<String, AppError> {
    let shipment = load_shipment_with_modules(root, modules)?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|_| AppError::persistence("failed to acquire tenant DDL connection"))?;
    let schema = verify_database_identity(&mut conn, tenant_id).await?;
    reject_legacy_global_ledger(&mut conn).await?;
    reject_unknown_relations(&mut conn).await?;
    let schema_hash = format!("{:x}", Sha256::digest(schema.as_bytes()));
    let lock_suffix = &schema_hash[..32];
    let lock_name = format!("kelson.tenant.migration:{lock_suffix}");
    let acquired: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK(?, 30)")
        .bind(&lock_name)
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| AppError::persistence("failed to acquire tenant schema migration lock"))?;
    if acquired != Some(1) {
        return Err(AppError::conflict(
            "tenant schema migration lock was not acquired",
        ));
    }

    let result = async {
        reject_legacy_global_ledger(&mut conn).await?;
        apply_shipment(&mut conn, &shipment).await?;
        verify_current_on_connection(&mut conn, &shipment).await?;
        Ok::<(), AppError>(())
    }
    .await;
    let released: Result<Option<i64>, sqlx::Error> = sqlx::query_scalar("SELECT RELEASE_LOCK(?)")
        .bind(&lock_name)
        .fetch_one(&mut *conn)
        .await;
    match (result, released) {
        (Err(error), _) => Err(error),
        (Ok(()), Ok(Some(1))) => Ok(shipment.digest),
        (Ok(()), Ok(value)) => Err(AppError::persistence(format!(
            "tenant schema migration lock release returned {value:?}"
        ))),
        (Ok(()), Err(_)) => Err(AppError::persistence(
            "tenant schema migration lock release failed",
        )),
    }
}

/// Verify a ready tenant schema without applying migrations.
pub async fn assert_current(
    pool: &MySqlPool,
    root: &Path,
    tenant_id: TenantId,
) -> Result<String, AppError> {
    assert_current_with_modules(pool, root, tenant_id, &[]).await
}

/// [`assert_current`] with per-module migrations merged in.
pub async fn assert_current_with_modules(
    pool: &MySqlPool,
    root: &Path,
    tenant_id: TenantId,
    modules: &[(String, PathBuf)],
) -> Result<String, AppError> {
    let shipment = load_shipment_with_modules(root, modules)?;
    let mut conn = pool.acquire().await.map_err(|_| {
        AppError::persistence("failed to acquire tenant schema verification connection")
    })?;
    verify_database_identity(&mut conn, tenant_id).await?;
    reject_legacy_global_ledger(&mut conn).await?;
    reject_unknown_relations(&mut conn).await?;
    verify_current_on_connection(&mut conn, &shipment).await?;
    Ok(shipment.digest)
}

/// Resolve the exact path used by the host composition.
pub fn workspace_shipment_root(workspace_root: &Path) -> PathBuf {
    workspace_root
        .join("database")
        .join("tenant-migrations-mysql")
}

/// Merge the tenant's active modules' migrations into the base shipment (L16
/// A16, runtime merge).
///
/// `base` is the checked-in shipment (its entries belong to [`CORE_MODULE`]).
/// Each `(module, dir)` is an active module's directory; every file it names in
/// `[module_migrations]` of `module.toml` is read from that directory and
/// validated with the SAME closed-set, checksum, forbidden-operation and
/// allowlist rules as the base — a module dir does not get a weaker path.
///
/// Entries are keyed `(module, version)` in the ledger, so two modules may both
/// declare a version `1`, and adding or removing a module never renumbers an
/// applied entry. The merged shipment is ordered by `(module, version)` for
/// deterministic DDL.
fn load_shipment_with_modules(
    base_root: &Path,
    modules: &[(String, PathBuf)],
) -> Result<ValidatedShipment, AppError> {
    let mut merged = validate_shipment(base_root)?;
    let mut seen: BTreeSet<(String, u64)> = merged
        .migrations
        .iter()
        .map(|(entry, _)| (entry.module.clone(), entry.version))
        .collect();

    let mut digests: Vec<(String, String)> =
        vec![(CORE_MODULE.to_string(), merged.digest.clone())];

    for (module, dir) in modules {
        validate_module_name(module)?;
        let (entries, digest) = validate_module_dir(module, dir)?;
        for (mut entry, sql) in entries {
            entry.module = module.clone();
            if !seen.insert((entry.module.clone(), entry.version)) {
                return Err(AppError::conflict(format!(
                    "module {module} migration version {} collides with an existing entry",
                    entry.version
                )));
            }
            merged.migrations.push((entry, sql));
        }
        digests.push((module.clone(), digest));
    }

    // Stable, inspectable order: base core first, then modules by name, versions
    // ascending within each. The ledger already tolerates any interleave (keys
    // are per module), but deterministic DDL is easier to reason about.
    merged.migrations.sort_by(|(a, _), (b, _)| {
        a.module.cmp(&b.module).then(a.version.cmp(&b.version))
    });

    // The composite digest binds the base plus every module's own shipment
    // digest, so a change in any module moves the overall profile hash.
    let mut combined = Sha256::new();
    combined.update(b"kelson-tenant-mysql-schema-shipment:v2\0");
    for (module, digest) in &digests {
        combined.update(module.as_bytes());
        combined.update(b":");
        combined.update(digest.as_bytes());
        combined.update(b"\0");
    }
    merged.digest = format!("{:x}", combined.finalize());
    Ok(merged)
}

/// A module name is the `[module] name` from `module.toml`: non-empty ASCII,
/// bounded, and safe as a ledger key. `""` is reserved for the core shipment.
fn validate_module_name(module: &str) -> Result<(), AppError> {
    if module.is_empty()
        || module.len() > 96
        || !module.is_ascii()
        || !module
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(AppError::validation(
            "module migration owner must be a non-empty ASCII name of 1..=96 [A-Za-z0-9_-]",
        ));
    }
    Ok(())
}

/// Read and validate one module's migration set from `module.toml`.
fn validate_module_dir(
    module: &str,
    dir: &Path,
) -> Result<(Vec<(Migration, String)>, String), AppError> {
    let canonical = std::fs::canonicalize(dir).map_err(|error| {
        AppError::validation(format!("module {module} dir cannot be resolved: {error}"))
    })?;
    if !canonical.is_dir() {
        return Err(AppError::validation(format!(
            "module {module} migration root must be a directory"
        )));
    }
    let manifest_path = canonical.join("module.toml");
    let text = std::fs::read_to_string(&manifest_path).map_err(|error| {
        AppError::validation(format!(
            "module {module} module.toml cannot be read: {error}"
        ))
    })?;
    if text.len() > MAX_MANIFEST_BYTES as usize {
        return Err(AppError::validation(format!(
            "module {module} module.toml exceeds the manifest size limit"
        )));
    }
    let parsed: ModuleToml = toml::from_str(&text).map_err(|error| {
        AppError::validation(format!("module {module} module.toml is invalid: {error}"))
    })?;
    if parsed.module.name != module {
        return Err(AppError::validation(format!(
            "module {module} directory declares a different [module] name"
        )));
    }
    let entries = parsed.module_migrations.unwrap_or_default();
    if entries.len() > MAX_MIGRATION_COUNT {
        return Err(AppError::validation(format!(
            "module {module} declares more than {MAX_MIGRATION_COUNT} migrations"
        )));
    }

    let mut seen_versions = BTreeSet::new();
    let mut seen_files = BTreeSet::new();
    let mut previous = 0u64;
    let mut total = 0u64;
    let mut digest = Sha256::new();
    digest.update(b"kelson-tenant-module-shipment:v1\0");
    digest.update(module.as_bytes());
    let mut validated = Vec::with_capacity(entries.len());

    for entry in entries {
        validate_migration_entry(module, &entry, &mut seen_versions, &mut seen_files)?;
        if entry.version <= previous {
            return Err(AppError::validation(format!(
                "module {module} migration versions must ascend"
            )));
        }
        previous = entry.version;

        let candidate = canonical.join(&entry.file);
        let canonical_file = std::fs::canonicalize(&candidate).map_err(|error| {
            AppError::validation(format!(
                "module {module} migration {} cannot be resolved: {error}",
                entry.file
            ))
        })?;
        if !canonical_file.starts_with(&canonical) || !canonical_file.is_file() {
            return Err(AppError::denied(format!(
                "module {module} migration {} escaped its module dir",
                entry.file
            )));
        }
        let sql = read_and_check_sql(module, &entry, &canonical_file)?;
        total = total.saturating_add(sql.len() as u64);
        if total > MAX_SHIPMENT_BYTES {
            return Err(AppError::validation(format!(
                "module {module} migrations exceed the total SQL limit"
            )));
        }
        digest.update(entry.version.to_be_bytes());
        digest.update(entry.name.as_bytes());
        digest.update(entry.sha256.as_bytes());
        validated.push((entry, sql));
    }

    Ok((validated, format!("{:x}", digest.finalize())))
}

#[derive(Debug, Deserialize)]
struct ModuleToml {
    module: ModuleName,
    #[serde(default)]
    module_migrations: Option<Vec<Migration>>,
}

#[derive(Debug, Deserialize)]
struct ModuleName {
    name: String,
}

/// Shared entry-level checks for a module migration (naming/shape only; the file
/// and SQL checks live in `read_and_check_sql`). Mirrors the base shipment rules.
fn validate_migration_entry(
    module: &str,
    entry: &Migration,
    seen_versions: &mut BTreeSet<u64>,
    seen_files: &mut BTreeSet<String>,
) -> Result<(), AppError> {
    if entry.version == 0
        || !seen_versions.insert(entry.version)
        || entry.name.is_empty()
        || entry.name.len() > 96
        || !entry.name.is_ascii()
        || !entry
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        || entry.file.is_empty()
        || entry.file.len() > 128
        || !entry.file.is_ascii()
        || !entry.file.ends_with(".sql")
        || !entry
            .file
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        || !seen_files.insert(entry.file.clone())
        || entry.sha256.len() != 64
        || !entry.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        || entry.sha256.bytes().any(|byte| byte.is_ascii_uppercase())
    {
        return Err(AppError::validation(format!(
            "module {module} migration manifest contains an invalid or duplicate entry"
        )));
    }
    Ok(())
}

/// Read a module's SQL file and enforce the same byte/operation/checksum rules
/// the base shipment enforces.
fn read_and_check_sql(
    module: &str,
    entry: &Migration,
    file: &Path,
) -> Result<String, AppError> {
    let metadata = std::fs::metadata(file).map_err(|error| {
        AppError::persistence(format!(
            "module {module} migration metadata failed: {error}"
        ))
    })?;
    if metadata.len() == 0 || metadata.len() > MAX_MIGRATION_BYTES {
        return Err(AppError::validation(format!(
            "module {module} migration SQL must be between 1 byte and 1 MiB"
        )));
    }
    let sql = std::fs::read_to_string(file).map_err(|error| {
        AppError::persistence(format!("module {module} migration SQL read failed: {error}"))
    })?;
    if sql.trim().is_empty() {
        return Err(AppError::validation(format!(
            "module {module} migration SQL cannot be blank"
        )));
    }
    let upper = sql.to_ascii_uppercase();
    for forbidden in [
        "GRANT ",
        "REVOKE ",
        "CREATE USER",
        "ALTER USER",
        "DROP USER",
        "CREATE DATABASE",
        "DROP DATABASE",
        "USE ",
        "SET GLOBAL",
        "SET PERSIST",
    ] {
        if upper.contains(forbidden) {
            return Err(AppError::denied(format!(
                "module {module} migration {} contains forbidden server/account operation: {forbidden}",
                entry.file
            )));
        }
    }
    let checksum = format!("{:x}", Sha256::digest(sql.as_bytes()));
    if checksum != entry.sha256 {
        return Err(AppError::denied(format!(
            "module {module} migration checksum mismatch for {}",
            entry.file
        )));
    }
    Ok(sql)
}

#[cfg(test)]
mod tests {
    use super::{expected_schema, validate_shipment};
    use keel_foundation::TenantId;
    use std::path::PathBuf;

    #[test]
    fn checked_in_tenant_data_plane_shipment_is_valid() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../database/tenant-migrations-mysql");
        let shipment = match validate_shipment(&root) {
            Ok(shipment) => shipment,
            Err(e) => panic!("checked-in tenant data-plane shipment must validate: {e}"),
        };
        assert_eq!(shipment.profile, "kelson-tenant-data-plane-v2");
        assert_eq!(shipment.migrations.len(), 2);
        assert_eq!(shipment.migrations[1].0.version, 2);
        assert_eq!(shipment.migrations[1].0.name, "tenant_business_domains");
        assert_eq!(shipment.digest.len(), 64);
    }

    #[test]
    fn system_tenant_cannot_resolve_application_schema() {
        assert!(expected_schema(TenantId::system()).is_err());
    }

    // ---- per-module migrations (L16 A16), pure loader tests ----

    use super::{
        ledger_len_for_manifest_prefix, load_shipment_with_modules, Migration, CORE_MODULE,
    };
    use std::collections::BTreeMap;

    fn base_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../database/tenant-migrations-mysql")
    }

    /// A minimal valid BASE shipment, independent of the checked-in SQL files.
    ///
    /// The checked-in files are LF in the manifest but CRLF on a Windows
    /// checkout, so `validate_shipment` on the real root is a pre-existing
    /// failure there. Merge-semantics tests must not inherit it.
    fn synthetic_base() -> PathBuf {
        let dir = unique("base");
        std::fs::create_dir_all(&dir).unwrap();
        let sql = "CREATE TABLE core (id INT);";
        std::fs::write(dir.join("0001_core.sql"), sql).unwrap();
        let manifest = format!(
            "schema_version = 1
profile = \"kelson-tenant-data-plane-v2\"

[[migration]]
version = 1
name = \"core_v1\"
file = \"0001_core.sql\"
sha256 = \"{}\"
",
            sha(sql)
        );
        std::fs::write(dir.join("manifest.toml"), manifest).unwrap();
        dir
    }

    fn sha(sql: &str) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(sql.as_bytes()))
    }

    /// Write a module dir with a module.toml and one migration; return its path.
    fn unique(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "kelson-{}-{}-{}",
            tag,
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn module_dir(name: &str, version: u64, sql_file: &str, sql: &str) -> PathBuf {
        let dir = unique(&format!("mod-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(sql_file), sql).unwrap();
        let manifest = format!(
            "[module]\nname = \"{name}\"\n\n[[module_migrations]]\nversion = {version}\nname = \"{name}_v{version}\"\nfile = \"{sql_file}\"\nsha256 = \"{}\"\n",
            sha(sql)
        );
        std::fs::write(dir.join("module.toml"), manifest).unwrap();
        dir
    }

    #[test]
    fn no_modules_reproduces_the_base_shipment() {
        let base_root = synthetic_base();
        let merged = load_shipment_with_modules(&base_root, &[]).expect("base merges");
        let base = validate_shipment(&base_root).expect("base validates");
        assert_eq!(merged.migrations.len(), base.migrations.len());
        // Core entries retain the core sentinel.
        assert!(merged
            .migrations
            .iter()
            .all(|(entry, _)| entry.module == CORE_MODULE));
        assert_eq!(merged.migrations[0].0.version, 1);
        let _ = std::fs::remove_dir_all(&base_root);
    }

    #[test]
    fn a_module_migration_merges_beside_the_core_shipment() {
        let dir = module_dir("billing", 1, "0001_billing.sql", "CREATE TABLE invoices (id INT);");
        let merged = load_shipment_with_modules(&synthetic_base(), &[("billing".into(), dir.clone())])
            .expect("module merges");
        let billing = merged
            .migrations
            .iter()
            .find(|(entry, _)| entry.module == "billing")
            .expect("the module entry is present");
        assert_eq!(billing.0.version, 1, "module keeps its own version 1");
        // The core shipment is untouched.
        assert_eq!(
            merged
                .migrations
                .iter()
                .filter(|(entry, _)| entry.module == CORE_MODULE)
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_modules_may_each_own_version_one() {
        let a = module_dir("alpha", 1, "0001_a.sql", "CREATE TABLE a (id INT);");
        let b = module_dir("beta", 1, "0001_b.sql", "CREATE TABLE b (id INT);");
        let merged = load_shipment_with_modules(
            &synthetic_base(),
            &[("alpha".into(), a.clone()), ("beta".into(), b.clone())],
        )
        .expect("distinct module versions do not collide");
        assert_eq!(
            merged
                .migrations
                .iter()
                .filter(|(entry, _)| entry.version == 1 && !entry.module.is_empty())
                .count(),
            2,
            "both modules keep version 1 under their own key"
        );
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn a_module_checksum_mismatch_is_refused() {
        let dir = unique("badsum");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("0001_x.sql"), "CREATE TABLE x (id INT);").unwrap();
        // A checksum that does not match the file.
        let manifest = "[module]\nname = \"billing\"\n\n[[module_migrations]]\nversion = 1\nname = \"billing_v1\"\nfile = \"0001_x.sql\"\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\n";
        std::fs::write(dir.join("module.toml"), manifest).unwrap();
        let result = load_shipment_with_modules(&base_root(), &[("billing".into(), dir.clone())]);
        assert!(result.is_err(), "a tampered module checksum must fail closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_module_name_mismatch_is_refused() {
        // Directory declares `other`, but the caller says `billing`.
        let dir = module_dir("other", 1, "0001_o.sql", "CREATE TABLE o (id INT);");
        let result = load_shipment_with_modules(&base_root(), &[("billing".into(), dir.clone())]);
        assert!(result.is_err(), "the module.toml name must match the requested module");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_forbidden_operation_in_module_sql_is_refused() {
        let sql = "CREATE USER evil; CREATE TABLE x (id INT);";
        let dir = module_dir("billing", 1, "0001_x.sql", sql);
        let result = load_shipment_with_modules(&base_root(), &[("billing".into(), dir.clone())]);
        assert!(result.is_err(), "account operations are forbidden in module SQL");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry(module: &str, version: u64) -> (Migration, String) {
        (
            Migration {
                version,
                name: format!("{module}_v{version}"),
                file: format!("{version:04}.sql"),
                sha256: "0".repeat(64),
                module: module.to_string(),
            },
            String::new(),
        )
    }

    #[test]
    fn prefix_is_contiguous_per_module() {
        // Two modules, each with versions 1,2. Applied: core v1, alpha v1, beta
        // v1,v2 — alpha is at its prefix (v1 only), beta complete.
        let migrations = vec![
            entry(CORE_MODULE, 1),
            entry(CORE_MODULE, 2),
            entry("alpha", 1),
            entry("alpha", 2),
            entry("beta", 1),
            entry("beta", 2),
        ];
        let mut applied = BTreeMap::new();
        applied.insert((CORE_MODULE.to_string(), 1), String::new());
        applied.insert(("alpha".to_string(), 1), String::new());
        applied.insert(("beta".to_string(), 1), String::new());
        applied.insert(("beta".to_string(), 2), String::new());
        assert_eq!(
            ledger_len_for_manifest_prefix(&applied, &migrations),
            4,
            "3 module entries + core v1 form prefixes; core v2 is a gap and does not count"
        );
    }
}
