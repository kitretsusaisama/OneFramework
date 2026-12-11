//! Wave 5: rollback-capable pair migrations.
//!
//! Forward-only single-file migrations stay sqlx-owned (`database/migrations`,
//! `_sqlx_migrations`) and never roll back. Each rollback-capable migration
//! ships as a pair under [`PAIRS_DIR`]:
//!
//! ```text
//! <ts>_<name>.up.sql     applied by `kelson migrate` (filename order)
//! <ts>_<name>.down.sql   required; applied by `kelson migrate:rollback`
//! ```
//!
//! Applied pairs are recorded in the [`PAIRS_TABLE`] bookkeeping table with
//! one batch number per `migrate` run that applied at least one pair
//! (Laravel semantics): `rollback --step n` reverts the last n batches in
//! reverse filename order, `reset` reverts every batch, `refresh` rolls back
//! then re-applies. A `.up.sql` without its `.down.sql` (or an orphan
//! `.down.sql`) is a broken shipment and is refused at scan time —
//! fail-closed, before any DDL runs.
//!
//! Migrations are applied in one numeric-version stream across SQLx-owned
//! irreversible singles and pair-runner-owned reversible migrations. Rollback
//! is pair-only and refuses to cross any later applied SQLx-owned migration.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eghil_foundation::AppError;
use sha2::{Digest, Sha384};
use sqlx::Connection as _; // `begin()` on the acquired connection

/// Pair-migration directory, relative to the workspace root. Separate from
/// `database/migrations` on purpose: sqlx's embedded migrator treats every
/// `*.sql` file as one migration, so `<ts>_<name>.up.sql` and
/// `<ts>_<name>.down.sql` would collide on a single version and refuse the
/// run.
pub const PAIRS_DIR: &str = "database/migrations-pairs";

/// Bookkeeping table: one row per applied pair with its batch number.
pub const PAIRS_TABLE: &str = "eghil_migrations";

/// One migration pair resolved from disk (filename order upstream).
#[derive(Debug, Clone)]
pub struct PairMigration {
    /// Base filename `<ts>_<name>` (primary key in [`PAIRS_TABLE`]).
    pub migration: String,
    /// Forward SQL, applied by `migrate` inside its own transaction.
    pub up_sql: String,
    /// Reverse SQL, required — applied by `rollback`/`reset`.
    pub down_sql: String,
    /// SHA-256 of the selected dialect-specific up/down pair.
    pub checksum_sha256: String,
}

/// Resolve the pairs directory against the workspace root.
pub fn pairs_dir(root: &Path) -> PathBuf {
    root.join(PAIRS_DIR)
}

/// Scan the pairs directory: every `<ts>_<name>.up.sql` with a required
/// sibling `.down.sql`, sorted by filename. A missing directory means "no
/// pair migrations yet" (additive); a malformed base name, a missing down
/// file, or an orphan down file is refused (fail-closed).
pub fn scan_pairs(root: &Path) -> Result<Vec<PairMigration>, AppError> {
    super::super::pair_manifest::scan(
        root,
        super::super::pair_manifest::MigrationDialect::Postgres,
    )
    .map(|pairs| {
        pairs
            .into_iter()
            .map(|pair| PairMigration {
                migration: pair.migration,
                up_sql: pair.up_sql,
                down_sql: pair.down_sql,
                checksum_sha256: pair.checksum_sha256,
            })
            .collect()
    })
}

/// Create the bookkeeping table if it does not exist (idempotent; runs no
/// migration files — this is `kelson migrate:install`). Any executor works:
/// a pool, the connection currently holding the migration lock, or a
/// transaction.
pub async fn install<'e, E>(exec: E) -> Result<(), AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    const INSTALL_DDL: &str = r#"
        CREATE TABLE IF NOT EXISTS eghil_migrations (
             migration text PRIMARY KEY,
             batch integer NOT NULL,
             applied_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE TABLE IF NOT EXISTS eghil_migration_checksums (
             migration text PRIMARY KEY,
             checksum_sha256 char(64) NOT NULL,
             dialect text NOT NULL CHECK (dialect = 'postgres'),
             recorded_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE TABLE IF NOT EXISTS eghil_migration_adoptions (
             migration text PRIMARY KEY,
             source_version bigint NOT NULL UNIQUE,
             source_checksum_sha384 char(96) NOT NULL,
             state text NOT NULL CHECK (state IN ('adopted', 'rolled_back', 'reapplied')),
             adopted_at timestamptz NOT NULL DEFAULT now(),
             updated_at timestamptz NOT NULL DEFAULT now()
         );
    "#;
    sqlx::raw_sql(INSTALL_DDL)
        .execute(exec)
        .await
        .map_err(|e| AppError::persistence(format!("migrate:install: {e}")))?;
    Ok(())
}

/// Every applied pair as `(migration, batch)`, filename order. Requires the
/// bookkeeping table (call [`install`] first).
pub async fn applied<'e, E>(exec: E) -> Result<Vec<(String, i32)>, AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_as::<_, (String, i32)>(&format!(
        "SELECT migration, batch FROM {PAIRS_TABLE} ORDER BY migration"
    ))
    .fetch_all(exec)
    .await
    .map_err(|e| AppError::persistence(format!("{} read: {e}", PAIRS_TABLE)))
}

/// Pairs on disk that are not yet recorded, in filename order.
pub fn pending_pairs<'a>(
    applied: &[(String, i32)],
    scanned: &'a [PairMigration],
) -> Vec<&'a PairMigration> {
    scanned
        .iter()
        .filter(|p| !applied.iter().any(|(m, _)| m == &p.migration))
        .collect()
}

/// Revert order for `rollback --step n`: the last `steps` batches, newest
/// batch first, each batch in reverse filename order. `steps == u32::MAX`
/// (the `reset` sentinel) reverts every batch — a full reverse walk of the
/// applied history.
pub fn rollback_order(applied: &[(String, i32)], steps: u32) -> Vec<String> {
    let mut batches: Vec<i32> = applied.iter().map(|(_, b)| *b).collect();
    batches.sort_unstable();
    batches.dedup(); // ascending distinct batches
    let take = (steps as usize).min(batches.len());
    let selected = &batches[batches.len() - take..];
    let mut out: Vec<String> = Vec::new();
    for batch in selected.iter().rev() {
        let mut names: Vec<&str> = applied
            .iter()
            .filter(|(_, b)| b == batch)
            .map(|(m, _)| m.as_str())
            .collect();
        names.sort_unstable();
        out.extend(names.into_iter().rev().map(String::from));
    }
    out
}

/// Verify every applied migration against the selected dialect's immutable
/// source pair. Missing files and legacy rows without a checksum are hard
/// blockers: the runner will not extend a history whose deployed SQL cannot
/// be authenticated. A historical baseline requires an explicit operator-
/// reviewed procedure; it is never inferred from the current source tree.
pub(super) async fn verify_recorded_checksums(
    conn: &mut sqlx::PgConnection,
    applied: &[(String, i32)],
    scanned: &[PairMigration],
) -> Result<(), AppError> {
    for (name, _) in applied {
        let Some(pair) = scanned.iter().find(|pair| pair.migration == *name) else {
            return Err(AppError::persistence(format!(
                "{name} is applied but its dialect pair is missing; migration history cannot be authenticated"
            )));
        };
        let recorded: Option<String> = sqlx::query_scalar(
            "SELECT checksum_sha256 FROM eghil_migration_checksums WHERE migration = $1",
        )
        .bind(name)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|error| {
            AppError::persistence(format!("migration checksum read {name}: {error}"))
        })?;
        let Some(recorded) = recorded else {
            return Err(AppError::persistence(format!(
                "{name} is a legacy applied migration without a recorded checksum; applying further migrations is blocked pending an operator-reviewed baseline"
            )));
        };
        if recorded.trim() != pair.checksum_sha256 {
            return Err(AppError::persistence(format!(
                "migration {name} checksum drift: applied SQL differs from the recorded pair"
            )));
        }
    }
    Ok(())
}

fn sqlx_checksum_sha384(sql: &str) -> (Vec<u8>, String) {
    let digest = Sha384::digest(sql.as_bytes()).to_vec();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in &digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    (digest, hex)
}

/// Adopt pair versions previously applied by SQLx, but only when the
/// successful SQLx ledger checksum matches the exact pair `up` bytes.
/// This is necessary for upgrades from the pre-pair runtime: without it the
/// pair runner would execute the same DDL a second time. A durable adoption
/// row prevents a rolled-back pair from being re-adopted from SQLx history.
async fn adopt_sqlx_pairs(
    conn: &mut sqlx::PgConnection,
    scanned: &[PairMigration],
    applied: &[(String, i32)],
) -> Result<(), AppError> {
    let has_sqlx_ledger: bool =
        sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| {
                AppError::persistence(format!(
                    "pair migration adoption: inspect SQLx ledger: {error}"
                ))
            })?;
    if !has_sqlx_ledger {
        return Ok(());
    }

    let mut next_batch = applied
        .iter()
        .map(|(_, batch)| *batch)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| {
            AppError::persistence("migration batch counter exhausted during adoption")
        })?;
    let mut tx = conn.begin().await.map_err(|error| {
        AppError::persistence(format!("pair migration adoption: begin: {error}"))
    })?;

    for pair in scanned {
        if applied.iter().any(|(name, _)| name == &pair.migration) {
            continue;
        }
        let adoption_state: Option<String> =
            sqlx::query_scalar("SELECT state FROM eghil_migration_adoptions WHERE migration = $1")
                .bind(&pair.migration)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|error| {
                    AppError::persistence(format!(
                        "{}: read adoption state: {error}",
                        pair.migration
                    ))
                })?;
        match adoption_state.as_deref() {
            Some("rolled_back") => continue,
            Some(state) => return Err(AppError::persistence(format!(
                "{}: pair ledger is missing but adoption state is {state}; refusing to infer schema state",
                pair.migration
            ))),
            None => {}
        }

        let version = pair
            .migration
            .split_once('_')
            .and_then(|(timestamp, _)| timestamp.parse::<i64>().ok())
            .ok_or_else(|| {
                AppError::persistence(format!(
                    "{}: invalid SQLx migration version",
                    pair.migration
                ))
            })?;
        let source: Option<(Vec<u8>, bool)> =
            sqlx::query_as("SELECT checksum, success FROM _sqlx_migrations WHERE version = $1")
                .bind(version)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|error| {
                    AppError::persistence(format!(
                        "{}: read SQLx migration history: {error}",
                        pair.migration
                    ))
                })?;
        let Some((recorded_checksum, success)) = source else {
            continue;
        };
        let (expected_checksum, checksum_hex) = sqlx_checksum_sha384(&pair.up_sql);
        if !success || recorded_checksum != expected_checksum {
            return Err(AppError::persistence(format!(
                "{}: SQLx history exists but is unsuccessful or its SHA-384 does not match the exact PostgreSQL pair up file; operator reconciliation required",
                pair.migration
            )));
        }

        sqlx::query("INSERT INTO eghil_migrations (migration, batch) VALUES ($1, $2)")
            .bind(&pair.migration)
            .bind(next_batch)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                AppError::persistence(format!("{}: adopt pair ledger: {error}", pair.migration))
            })?;
        sqlx::query(
            "INSERT INTO eghil_migration_checksums (migration, checksum_sha256, dialect) VALUES ($1, $2, 'postgres')",
        )
        .bind(&pair.migration)
        .bind(&pair.checksum_sha256)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::persistence(format!("{}: adopt pair checksum: {error}", pair.migration)))?;
        sqlx::query(
            "INSERT INTO eghil_migration_adoptions (migration, source_version, source_checksum_sha384, state) VALUES ($1, $2, $3, 'adopted')",
        )
        .bind(&pair.migration)
        .bind(version)
        .bind(checksum_hex)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::persistence(format!("{}: record SQLx adoption: {error}", pair.migration)))?;
        next_batch = next_batch.checked_add(1).ok_or_else(|| {
            AppError::persistence("migration batch counter exhausted during adoption")
        })?;
    }
    tx.commit().await.map_err(|error| {
        AppError::persistence(format!("pair migration adoption: commit: {error}"))
    })?;
    Ok(())
}

/// Apply every pending pair in filename order, each inside its own
/// transaction (forward SQL + bookkeeping row commit together or not at
/// all). All newly applied pairs share the next batch number. Accepts any
/// Acquire (pool, or the connection holding the migration lock). Returns
/// the applied migration names.
pub async fn apply_pending<'a, A>(acquire: A, root: &Path) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    let scanned = scan_pairs(root)?;
    apply_selected(acquire, &scanned, &scanned, None).await
}

/// Reconcile the legacy SQLx ledger once before the ordered mixed migration
/// stream starts, then reserve one batch number for every pair applied by
/// this `migrate` invocation.
pub(super) async fn prepare_ordered_run(
    conn: &mut sqlx::PgConnection,
    all_scanned: &[PairMigration],
) -> Result<i32, AppError> {
    if all_scanned.is_empty() {
        return Ok(1);
    }
    install(&mut *conn).await?;
    let initial_applied = applied(&mut *conn).await?;
    adopt_sqlx_pairs(&mut *conn, all_scanned, &initial_applied).await?;
    let current = applied(&mut *conn).await?;
    verify_recorded_checksums(&mut *conn, &current, all_scanned).await?;
    current
        .iter()
        .map(|(_, batch)| *batch)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| AppError::persistence("migration batch counter exhausted"))
}

/// Apply a selected, already manifest-validated subset of paired migrations.
/// This is used by the unified migration orchestrator to preserve numeric
/// ordering between SQLx-owned singles and reversible pairs.
pub async fn apply_selected<'a, A>(
    acquire: A,
    selected: &[PairMigration],
    all_scanned: &[PairMigration],
    batch_override: Option<i32>,
) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("pair migrations: begin run: {e}")))?;
    install(&mut *conn).await?;
    let initial_applied = applied(&mut *conn).await?;
    adopt_sqlx_pairs(&mut *conn, selected, &initial_applied).await?;
    let applied = applied(&mut *conn).await?;
    verify_recorded_checksums(&mut *conn, &applied, all_scanned).await?;
    let queued = pending_pairs(&applied, selected);
    if queued.is_empty() {
        return Ok(Vec::new());
    }
    let next_batch = match batch_override {
        Some(batch) if batch > 0 => batch,
        Some(_) => {
            return Err(AppError::persistence(
                "migration batch override must be positive",
            ))
        }
        None => applied
            .iter()
            .map(|(_, batch)| *batch)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| AppError::persistence("migration batch counter exhausted"))?,
    };
    let mut done = Vec::with_capacity(queued.len());
    for pair in queued {
        let mut tx = conn
            .begin()
            .await
            .map_err(|e| AppError::persistence(format!("{} (up): begin: {e}", pair.migration)))?;
        sqlx::raw_sql(&pair.up_sql)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("{} (up): {e}", pair.migration)))?;
        sqlx::query(&format!(
            "INSERT INTO {PAIRS_TABLE} (migration, batch) VALUES ($1, $2)"
        ))
        .bind(&pair.migration)
        .bind(next_batch)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("{} (up): record: {e}", pair.migration)))?;
        sqlx::query(
            "INSERT INTO eghil_migration_checksums (migration, checksum_sha256, dialect) VALUES ($1, $2, 'postgres')",
        )
        .bind(&pair.migration)
        .bind(&pair.checksum_sha256)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("{} (up): checksum record: {e}", pair.migration)))?;
        sqlx::query(
            "UPDATE eghil_migration_adoptions SET state = 'reapplied', updated_at = now() WHERE migration = $1 AND state = 'rolled_back'",
        )
        .bind(&pair.migration)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("{} (up): adoption state: {e}", pair.migration)))?;
        tx.commit()
            .await
            .map_err(|e| AppError::persistence(format!("{} (up): commit: {e}", pair.migration)))?;
        done.push(pair.migration.clone());
    }
    Ok(done)
}

fn migration_version(name: &str) -> Result<i64, AppError> {
    name.split_once('_')
        .and_then(|(timestamp, _)| timestamp.parse::<i64>().ok())
        .ok_or_else(|| AppError::persistence(format!("invalid migration version {name}")))
}

/// Revert the last `steps` batches in [`rollback_order`]: reverse SQL, then
/// the bookkeeping row, per migration inside its own transaction. Applied
/// rows without a pair file on disk are refused (fail-closed — the down
/// migration is missing, so reverting is impossible). Returns the reverted
/// names in revert order.
pub async fn rollback<'a, A>(acquire: A, root: &Path, steps: u32) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("pair migrations: begin rollback: {e}")))?;
    install(&mut *conn).await?;
    // Reconcile successful pre-transition SQLx pair rows before deriving the
    // rollback order. Otherwise a pair whose DDL is present but whose new
    // ledger row has not yet been adopted could be mistaken for a harmless
    // SQLx duplicate by the forward-only migration guard below.
    let scanned = scan_pairs(root)?;
    let initial_applied = applied(&mut *conn).await?;
    adopt_sqlx_pairs(&mut *conn, &scanned, &initial_applied).await?;
    let applied = applied(&mut *conn).await?;
    verify_recorded_checksums(&mut *conn, &applied, &scanned).await?;
    let order = rollback_order(&applied, steps);
    if order.is_empty() {
        return Ok(Vec::new());
    }
    // Forward-only SQLx migrations cannot be crossed by a pair rollback. The
    // unified runner interleaves singles and pairs by numeric version, so
    // rolling back an older pair while retaining a newer single could leave
    // the schema in a dependency-invalid state. Pair-owned versions may
    // also exist in _sqlx_migrations from the pre-transition runner; exclude
    // those only after authenticating them against the manifest inventory.
    let rollback_floor = order
        .iter()
        .map(|name| migration_version(name))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .min()
        .ok_or_else(|| AppError::persistence("pair rollback selection has no version"))?;
    let pair_versions: BTreeSet<i64> = scanned
        .iter()
        .map(|pair| migration_version(&pair.migration))
        .collect::<Result<_, _>>()?;
    let rollback_names: BTreeSet<String> = order.iter().cloned().collect();
    for (name, _) in &applied {
        let version = migration_version(name)?;
        if version > rollback_floor && !rollback_names.contains(name) {
            return Err(AppError::persistence(format!(
                "pair rollback refused: later pair migration {name} is applied outside the selected rollback batches"
            )));
        }
    }
    let sqlx_table_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| {
                AppError::persistence(format!("pair rollback: inspect SQLx ledger: {error}"))
            })?;
    if sqlx_table_exists {
        let later_sqlx: Vec<i64> = sqlx::query_scalar(
            "SELECT version FROM _sqlx_migrations WHERE success = TRUE AND version > $1 ORDER BY version",
        )
        .bind(rollback_floor)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| AppError::persistence(format!("pair rollback: inspect forward-only migrations: {error}")))?;
        if let Some(blocking) = later_sqlx
            .into_iter()
            .find(|version| !pair_versions.contains(version))
        {
            return Err(AppError::persistence(format!(
                "pair rollback refused: later forward-only SQLx migration {blocking} is applied; rolling back an earlier pair would leave a mixed schema. Use a reviewed restore/rebuild plan"
            )));
        }
    }
    // Authenticate the entire rollback selection before the first down DDL.
    for name in &order {
        let Some(pair) = scanned.iter().find(|pair| pair.migration == *name) else {
            return Err(AppError::persistence(format!(
                "{name}: recorded as applied but no pair file present (rollback impossible)"
            )));
        };
        let recorded: Option<String> = sqlx::query_scalar(
            "SELECT checksum_sha256 FROM eghil_migration_checksums WHERE migration = $1",
        )
        .bind(name)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|error| AppError::persistence(format!("{name}: checksum read: {error}")))?;
        let Some(recorded) = recorded else {
            return Err(AppError::persistence(format!(
                "{name}: legacy migration has no recorded checksum; rollback is blocked pending a reviewed baseline"
            )));
        };
        if recorded.trim() != pair.checksum_sha256 {
            return Err(AppError::persistence(format!(
                "{name}: rollback refused because the migration pair checksum has drifted"
            )));
        }
    }
    let mut done = Vec::with_capacity(order.len());
    for name in order {
        let Some(pair) = scanned.iter().find(|p| p.migration == name) else {
            return Err(AppError::persistence(format!(
                "{name}: recorded as applied but no pair file present (rollback impossible)"
            )));
        };
        let recorded: Option<String> = sqlx::query_scalar(
            "SELECT checksum_sha256 FROM eghil_migration_checksums WHERE migration = $1",
        )
        .bind(&name)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| AppError::persistence(format!("{name}: checksum read: {e}")))?;
        let Some(recorded) = recorded else {
            return Err(AppError::persistence(format!(
                "{name}: legacy migration has no recorded checksum; rollback is blocked pending a reviewed baseline"
            )));
        };
        if recorded.trim() != pair.checksum_sha256 {
            return Err(AppError::persistence(format!(
                "{name}: rollback refused because the migration pair checksum has drifted"
            )));
        }
        let mut tx = conn
            .begin()
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): begin: {e}")))?;
        sqlx::raw_sql(&pair.down_sql)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): {e}")))?;
        sqlx::query(&format!("DELETE FROM {PAIRS_TABLE} WHERE migration = $1"))
            .bind(&name)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): record: {e}")))?;
        sqlx::query("DELETE FROM eghil_migration_checksums WHERE migration = $1")
            .bind(&name)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): checksum record: {e}")))?;
        sqlx::query(
            "UPDATE eghil_migration_adoptions SET state = 'rolled_back', updated_at = now() WHERE migration = $1 AND state IN ('adopted', 'reapplied')",
        )
        .bind(&name)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::persistence(format!("{name} (down): adoption state: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): commit: {e}")))?;
        done.push(name);
    }
    Ok(done)
}

/// Revert every applied pair (`rollback` with the full-history sentinel).
pub async fn reset<'a, A>(acquire: A, root: &Path) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    rollback(acquire, root, u32::MAX).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kelson-pairs-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(dir.join(PAIRS_DIR)).unwrap();
        dir
    }

    fn write_pair(root: &Path, base: &str, up: &str, down: &str) {
        let dir = pairs_dir(root);
        std::fs::write(dir.join(format!("{base}.up.sql")), up).unwrap();
        std::fs::write(dir.join(format!("{base}.down.sql")), down).unwrap();
        std::fs::write(dir.join(format!("{base}.mysql.up.sql")), up).unwrap();
        std::fs::write(dir.join(format!("{base}.mysql.down.sql")), down).unwrap();
        let mut manifest =
            std::fs::read_to_string(dir.join("manifest.toml")).unwrap_or_else(|_| {
                "schema_version = 1\n[allowlist_irreversible]\nowner = \"tests\"\nmigrations = []\n"
                    .to_string()
            });
        manifest.push_str(&format!(
            "\n[[migration]]\nname = \"{base}\"\nup = \"{base}.up.sql\"\ndown = \"{base}.down.sql\"\nmysql_up = \"{base}.mysql.up.sql\"\nmysql_down = \"{base}.mysql.down.sql\"\n"
        ));
        std::fs::write(dir.join("manifest.toml"), manifest).unwrap();
    }

    /// AppError's Display is the public envelope (`[DB_ERROR] ...`); the
    /// pair-scan detail lives in `internal` — assert on that, exactly as
    /// the console renders it for the operator.
    fn detail(e: &AppError) -> String {
        e.internal.clone().unwrap_or_else(|| e.to_string())
    }

    /// Scan: filename order and both files captured; then fail-closed refusals
    /// (missing down, orphan down, bad base name).
    ///
    /// The pair directory is a **closed set**: every file in it must be
    /// referenced by `manifest.toml`, so an unreferenced `README.md` or
    /// `stray.sql` is a refusal, not something to skip. That rule is what makes
    /// a half-copied or half-renamed shipment fail loudly instead of silently
    /// shipping the migrations that happened to parse.
    #[test]
    fn scan_pairs_orders_files_and_refuses_broken_shipments() {
        let root = temp_root("scan");
        // Written out of order to prove sorting is by filename.
        write_pair(
            &root,
            "20260902000001_beta",
            "CREATE TABLE beta (id int);",
            "DROP TABLE beta;",
        );
        write_pair(
            &root,
            "20260901000001_alpha",
            "CREATE TABLE alpha (id int);",
            "DROP TABLE alpha;",
        );

        let scanned = scan_pairs(&root).expect("scan runs");
        let names: Vec<&str> = scanned.iter().map(|p| p.migration.as_str()).collect();
        assert_eq!(
            names,
            ["20260901000001_alpha", "20260902000001_beta"],
            "filename order"
        );
        assert_eq!(scanned[0].down_sql, "DROP TABLE alpha;");

        // Missing down file -> refused (pair cannot roll back).
        std::fs::write(
            pairs_dir(&root).join("20260903000001_gamma.up.sql"),
            "CREATE TABLE gamma (id int);",
        )
        .unwrap();
        let mut manifest = std::fs::read_to_string(pairs_dir(&root).join("manifest.toml")).unwrap();
        manifest.push_str("\n[[migration]]\nname = \"20260903000001_gamma\"\nup = \"20260903000001_gamma.up.sql\"\ndown = \"20260903000001_gamma.down.sql\"\nmysql_up = \"20260903000001_gamma.mysql.up.sql\"\nmysql_down = \"20260903000001_gamma.mysql.down.sql\"\n");
        std::fs::write(pairs_dir(&root).join("manifest.toml"), manifest).unwrap();
        let err = scan_pairs(&root).expect_err("missing down refuses the scan");
        assert!(detail(&err).contains("20260903000001_gamma"), "{err:?}");

        // Complete the pair; add an orphan down file -> refused.
        std::fs::write(
            pairs_dir(&root).join("20260903000001_gamma.down.sql"),
            "DROP TABLE gamma;",
        )
        .unwrap();
        std::fs::write(
            pairs_dir(&root).join("20260903000001_gamma.mysql.up.sql"),
            "CREATE TABLE gamma (id int);",
        )
        .unwrap();
        std::fs::write(
            pairs_dir(&root).join("20260903000001_gamma.mysql.down.sql"),
            "DROP TABLE gamma;",
        )
        .unwrap();
        std::fs::write(
            pairs_dir(&root).join("20260904000001_delta.down.sql"),
            "DROP TABLE delta;",
        )
        .unwrap();
        let err = scan_pairs(&root).expect_err("unreferenced rollback file refuses the scan");
        assert!(detail(&err).contains("not referenced"), "{err:?}");

        // Bad base name (no numeric <ts>) -> refused even with both files.
        std::fs::remove_file(pairs_dir(&root).join("20260904000001_delta.down.sql")).unwrap();
        write_pair(&root, "no_timestamp_pair", "SELECT 1;", "SELECT 1;");
        let err = scan_pairs(&root).expect_err("bad base name refuses the scan");
        // The refusal names the offending migration and says its name is
        // invalid; it does not spell out that the timestamp must be numeric.
        assert!(
            detail(&err).contains("invalid migration name")
                && detail(&err).contains("no_timestamp_pair"),
            "{err:?}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// The pair directory is a closed set: a file nothing references is a
    /// refusal. Half-copied shipments are the failure this prevents.
    #[test]
    fn scan_pairs_refuses_unreferenced_files_in_the_closed_set() {
        let root = temp_root("closed-set");
        write_pair(
            &root,
            "20260901000001_alpha",
            "CREATE TABLE alpha (id int);",
            "DROP TABLE alpha;",
        );

        for stray in ["README.md", "stray.sql", "notes.txt"] {
            std::fs::write(pairs_dir(&root).join(stray), "not a migration").unwrap();
            let err = scan_pairs(&root)
                .expect_err("an unreferenced file must refuse the scan, not be skipped");
            assert!(
                detail(&err).contains("not referenced"),
                "stray {stray} should be reported as unreferenced, got {err:?}"
            );
            std::fs::remove_file(pairs_dir(&root).join(stray)).unwrap();
        }

        // Removing them restores a legal shipment.
        scan_pairs(&root).expect("the closed set passes once the strays are gone");
        std::fs::remove_dir_all(&root).ok();
    }

    /// A missing pairs directory scans as empty (additive: workspaces with
    /// no pair migrations boot and migrate normally).
    #[test]
    fn scan_pairs_treats_a_missing_directory_as_empty() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "kelson-pairs-absent-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        assert!(scan_pairs(&root).expect("absent dir scans").is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    /// Rollback order: last n batches, newest first, reverse filename order
    /// within a batch; `u32::MAX` (reset) walks the whole history backwards.
    #[test]
    fn rollback_order_walks_batches_newest_first_in_reverse_filename_order() {
        let applied: Vec<(String, i32)> = vec![
            ("20260901_a".into(), 1),
            ("20260902_b".into(), 1),
            ("20260903_c".into(), 1),
            ("20260910_d".into(), 2),
            ("20260911_e".into(), 2),
            ("20260920_f".into(), 3),
        ];
        assert_eq!(rollback_order(&applied, 0), Vec::<String>::new());
        // Default step 1: only the newest batch, reverse filename order.
        assert_eq!(rollback_order(&applied, 1), ["20260920_f"]);
        // Step 2: batch 3, then batch 2 newest-first.
        assert_eq!(
            rollback_order(&applied, 2),
            ["20260920_f", "20260911_e", "20260910_d"]
        );
        // Full history (reset sentinel): strict reverse walk.
        assert_eq!(
            rollback_order(&applied, u32::MAX),
            [
                "20260920_f",
                "20260911_e",
                "20260910_d",
                "20260903_c",
                "20260902_b",
                "20260901_a",
            ]
        );
        // Over-asking is clamped to the applied history.
        assert_eq!(rollback_order(&applied, 99).len(), 6);
    }

    /// Pending computation: applied pairs are skipped, new ones stay queued
    /// in filename order (including legacy rows whose files are gone).
    #[test]
    fn pending_pairs_skips_applied_rows() {
        let scan = |names: &[&str]| -> Vec<PairMigration> {
            names
                .iter()
                .map(|n| PairMigration {
                    migration: (*n).to_string(),
                    up_sql: String::new(),
                    down_sql: String::new(),
                    checksum_sha256: String::new(),
                })
                .collect()
        };
        let scanned = scan(&["20260901_a", "20260902_b", "20260903_c"]);
        let applied: Vec<(String, i32)> = vec![("20260902_b".into(), 1)];
        let queued: Vec<&str> = pending_pairs(&applied, &scanned)
            .iter()
            .map(|p| p.migration.as_str())
            .collect();
        assert_eq!(queued, ["20260901_a", "20260903_c"]);
        // Everything applied -> nothing queued (idempotent second run).
        let all_applied: Vec<(String, i32)> =
            scanned.iter().map(|p| (p.migration.clone(), 2)).collect();
        assert!(pending_pairs(&all_applied, &scanned).is_empty());
    }
}
