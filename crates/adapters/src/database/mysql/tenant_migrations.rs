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

use eghil_foundation::{AppError, TenantId};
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
    "eghil_tenant_migration_ledger",
    "eghil_tenant_migration_attempts",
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
}

struct ValidatedShipment {
    /// The declared schema profile, carried past validation so the checked-in
    /// shipment test can assert it. Validation and digest input read the parsed
    /// Shipment, so in a non-test build this field is written and never read.
    #[cfg_attr(not(test), allow(dead_code))]
    profile: String,
    migrations: Vec<(Migration, String)>,
    digest: String,
}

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
    Ok(format!("eghil_t_{hex}"))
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
        || shipment.profile != "eghil-tenant-data-plane-v2"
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
    digest.update(b"eghil-tenant-mysql-schema-shipment:v1\0");
    digest.update(shipment.schema_version.to_be_bytes());
    digest.update(shipment.profile.as_bytes());

    for migration in shipment.migrations {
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
         WHERE table_schema = DATABASE() AND table_name IN ('eghil_migrations', 'eghil_migration_checksums')",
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
        "CREATE TABLE IF NOT EXISTS eghil_tenant_migration_ledger (\
             version BIGINT UNSIGNED NOT NULL PRIMARY KEY,\
             name VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             checksum_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             applied_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)\
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\
         CREATE TABLE IF NOT EXISTS eghil_tenant_migration_attempts (\
             version BIGINT UNSIGNED NOT NULL PRIMARY KEY,\
             name VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             checksum_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             state VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,\
             failure_code VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,\
             started_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),\
             updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),\
             CONSTRAINT ck_tenant_migration_attempt_state CHECK (state IN ('started','failed','completed'))\
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;",
    )
    .execute(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("failed to create tenant migration ledger"))?;
    Ok(())
}

async fn validate_existing_ledger(
    conn: &mut MySqlConnection,
    shipment: &ValidatedShipment,
) -> Result<BTreeMap<u64, String>, AppError> {
    let manifest: BTreeMap<u64, (String, String)> = shipment
        .migrations
        .iter()
        .map(|(entry, sql)| {
            let checksum = format!("{:x}", Sha256::digest(sql.as_bytes()));
            (entry.version, (entry.name.clone(), checksum))
        })
        .collect();
    let ledger: Vec<(u64, String, String)> = sqlx::query_as(
        "SELECT version, name, checksum_sha256 FROM eghil_tenant_migration_ledger ORDER BY version",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("failed to read tenant migration ledger"))?;
    let attempts: Vec<(u64, String, String, String)> = sqlx::query_as(
        "SELECT version, name, checksum_sha256, state FROM eghil_tenant_migration_attempts ORDER BY version",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::persistence("failed to read tenant migration attempts"))?;

    let mut applied = BTreeMap::new();
    for (version, name, checksum) in ledger {
        let Some((expected_name, expected_checksum)) = manifest.get(&version) else {
            return Err(AppError::conflict(
                "tenant migration ledger contains a version absent from the approved manifest",
            ));
        };
        if name.as_str() != expected_name.as_str()
            || checksum.as_str() != expected_checksum.as_str()
        {
            return Err(AppError::conflict(
                "tenant migration ledger name/checksum differs from the approved manifest",
            ));
        }
        applied.insert(version, checksum);
    }
    let mut attempted_versions = BTreeSet::new();
    for (version, name, checksum, state) in attempts {
        let Some((expected_name, expected_checksum)) = manifest.get(&version) else {
            return Err(AppError::conflict(
                "tenant migration attempt contains a version absent from the approved manifest",
            ));
        };
        if name.as_str() != expected_name.as_str()
            || checksum.as_str() != expected_checksum.as_str()
        {
            return Err(AppError::conflict(
                "tenant migration attempt differs from the approved manifest",
            ));
        }
        if state != "completed" || applied.get(&version) != Some(&checksum) {
            return Err(AppError::conflict(
                "tenant schema has an ambiguous or inconsistent migration attempt; manual reconciliation is required",
            ));
        }
        attempted_versions.insert(version);
    }
    if attempted_versions.len() != applied.len() {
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

fn ledger_len_for_manifest_prefix(
    applied: &BTreeMap<u64, String>,
    migrations: &[(Migration, String)],
) -> usize {
    migrations
        .iter()
        .take_while(|(entry, _)| applied.contains_key(&entry.version))
        .count()
}

async fn apply_shipment(
    conn: &mut MySqlConnection,
    shipment: &ValidatedShipment,
) -> Result<(), AppError> {
    ensure_ledger(conn).await?;
    let applied = validate_existing_ledger(conn, shipment).await?;
    for (entry, sql) in &shipment.migrations {
        if applied.contains_key(&entry.version) {
            continue;
        }
        sqlx::query(
            "INSERT INTO eghil_tenant_migration_attempts \
             (version, name, checksum_sha256, state, failure_code) VALUES (?, ?, ?, 'started', NULL)",
        )
        .bind(entry.version)
        .bind(&entry.name)
        .bind(&entry.sha256)
        .execute(&mut *conn)
        .await
        .map_err(|_| AppError::persistence("failed to record tenant migration attempt before DDL"))?;

        if let Err(error) = sqlx::raw_sql(sql).execute(&mut *conn).await {
            tracing::error!(migration = %entry.name, error = %error, "tenant MySQL migration failed; DDL may have partially committed");
            let _ = sqlx::query(
                "UPDATE eghil_tenant_migration_attempts SET state = 'failed', failure_code = 'ddl_failed', updated_at = UTC_TIMESTAMP(6) WHERE version = ? AND state = 'started'",
            )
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
                "UPDATE eghil_tenant_migration_attempts SET state = 'failed', failure_code = 'unexpected_schema_object', updated_at = UTC_TIMESTAMP(6) WHERE version = ? AND state = 'started'",
            )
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
            "INSERT INTO eghil_tenant_migration_ledger (version, name, checksum_sha256, applied_at) VALUES (?, ?, ?, UTC_TIMESTAMP(6))",
        )
        .bind(entry.version)
        .bind(&entry.name)
        .bind(&entry.sha256)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::persistence("failed to record completed tenant migration"))?;
        let changed = sqlx::query(
            "UPDATE eghil_tenant_migration_attempts SET state = 'completed', failure_code = NULL, updated_at = UTC_TIMESTAMP(6) WHERE version = ? AND state = 'started' AND checksum_sha256 = ?",
        )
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
    let shipment = validate_shipment(root)?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|_| AppError::persistence("failed to acquire tenant DDL connection"))?;
    let schema = verify_database_identity(&mut conn, tenant_id).await?;
    reject_legacy_global_ledger(&mut conn).await?;
    reject_unknown_relations(&mut conn).await?;
    let schema_hash = format!("{:x}", Sha256::digest(schema.as_bytes()));
    let lock_suffix = &schema_hash[..32];
    let lock_name = format!("eghil.tenant.migration:{lock_suffix}");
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
    let shipment = validate_shipment(root)?;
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

#[cfg(test)]
mod tests {
    use super::{expected_schema, validate_shipment};
    use eghil_foundation::TenantId;
    use std::path::PathBuf;

    #[test]
    fn checked_in_tenant_data_plane_shipment_is_valid() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../database/tenant-migrations-mysql");
        let shipment = match validate_shipment(&root) {
            Ok(shipment) => shipment,
            Err(_) => panic!("checked-in tenant data-plane shipment must validate"),
        };
        assert_eq!(shipment.profile, "eghil-tenant-data-plane-v2");
        // Three migrations ship in the tenant data plane: the base tenant
        // schema, the KF11 idempotency table and its index pass. The manifest
        // and the checked-in SHA-256s are authoritative — this assertion pins
        // the *shipment*, not a historical count.
        assert_eq!(shipment.migrations.len(), 3);
        assert_eq!(shipment.migrations[1].0.version, 2);
        assert_eq!(shipment.migrations[1].0.name, "tenant_business_domains");
        assert_eq!(shipment.digest.len(), 64);
    }

    #[test]
    fn system_tenant_cannot_resolve_application_schema() {
        assert!(expected_schema(TenantId::system()).is_err());
    }
}
