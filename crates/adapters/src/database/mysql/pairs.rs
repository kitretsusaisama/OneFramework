//! Wave 9 B-31: rollback-capable pair migrations on MySQL.
//!
//! The shipment, the bookkeeping table and the batch arithmetic are
//! `eghil_postgres::pairs` — same `<ts>_<name>.up.sql` / `<ts>_<name>.down.sql`
//! files under `database/migrations-pairs`, same `eghil_migrations` table,
//! same Laravel batch semantics, same fail-closed scan — so one directory
//! drives both fabrics and `eghil migrate:status` reads one bookkeeping
//! table with one statement. What differs is execution, and only because
//! MySQL DDL cannot be transactional:
//!
//! ```text
//! <ts>_<name>.up.sql     applied by `eghil migrate` (filename order)
//! <ts>_<name>.down.sql   required; applied by `eghil migrate:rollback`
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
//! Documented divergences (docs/05-DATABASE):
//! - **apply and rollback are non-transactional, fail-stop-and-report.**
//!   A durable attempt journal is committed before each DDL pair and marked
//!   complete atomically with the applied/checksum ledger after the DDL. A
//!   `started` or `failed` attempt blocks automatic retry after a process
//!   crash or partial DDL; the operator must inspect/reconcile the schema.
//!   MySQL DDL causes an implicit commit, so the Postgres runner's
//!   "forward SQL + bookkeeping row commit together or not at all" cannot
//!   hold: wrapping this pair's statements in a transaction would promise an
//!   atomicity the engine does not offer. Laravel concedes the same point —
//!   `MySQLGrammar` inherits `$transactions = false` from `Grammar` (only
//!   `PostgresGrammar`/`SqlServerGrammar` set `true`), so `Migrator`'s
//!   `supportsSchemaTransactions()` gate runs a MySQL `up`/`down` outside
//!   any transaction. Each pair therefore runs
//!   statement by statement, best effort — the first error stops the run,
//!   and the message says that statements before it remain applied, so the
//!   operator repairs the schema and re-runs instead of trusting a rollback
//!   that never happened. A pair whose DDL landed but whose bookkeeping row
//!   did not re-applies on the next run and fails visibly ("already exists"
//!   for a non-idempotent up), i.e. still fail-closed — reported one layer
//!   up rather than swallowed.
//! - **the bookkeeping row is written after the forward SQL**, where
//!   Postgres writes it inside the same transaction. sqlx's own MySQL
//!   migrator pre-writes its row with `success = FALSE` for the identical
//!   implicit-commit reason; this table deliberately stays column-for-column
//!   the Postgres one instead, because `migrate:status` reads it from both
//!   drivers and a `success` flag would need filtering the Postgres half
//!   does not do.
//! - **pair SQL runs over the text protocol** (`sqlx::raw_sql` -> `COM_QUERY`
//!   with the `MULTI_STATEMENTS` capability sqlx declares at handshake,
//!   `capabilities.rs` `1 << 16`), the same path `migrate` pushes the nine
//!   forward files through. Probed against 8.0.44: `COM_STMT_PREPARE`
//!   accepts exactly one statement (two `CREATE TABLE`s in one prepare ->
//!   ERROR 1064 near the second) and refuses transaction control outright
//!   (ERROR 1295 — `test_support::Savepoint`), while the single-statement
//!   bookkeeping DDL and DML prepare and execute normally.
//! - **`migration` is `VARCHAR(255)`, not `text`** — InnoDB needs a prefix
//!   length to key a TEXT column, and the value is a `<ts>_<name>` filename.
//!   **`applied_at` is `DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)`**
//!   — MySQL has no `timestamptz`; sqlx reads and writes `DATETIME(6)` as
//!   UTC (crate header).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eghil_foundation::AppError;
use sha2::{Digest, Sha384};
use sqlx::Connection as _;

/// Pair-migration directory, relative to the workspace root. Separate from
/// `database/migrations-mysql` on purpose: sqlx's embedded migrator treats
/// every `*.sql` file as one migration, so `<ts>_<name>.up.sql` and
/// `<ts>_<name>.down.sql` would collide on a single version and refuse the
/// run.
pub const PAIRS_DIR: &str = "database/migrations-pairs";

/// Bookkeeping table: one row per applied pair with its batch number. Same
/// name and columns as the Postgres runner's table — `migrate:status` and
/// the promotion watermark read it with the same statement whichever driver
/// created it.
pub const PAIRS_TABLE: &str = "eghil_migrations";

/// The report suffix every non-transactional failure carries: MySQL DDL
/// commits as it goes, so "it failed" must never be read as "nothing
/// happened".
pub(super) const NONTRANSACTIONAL_NOTE: &str = "MySQL DDL auto-commits: statements before this failure remain applied — inspect the schema before re-running";

/// One migration pair resolved from disk (filename order upstream).
#[derive(Debug, Clone)]
pub struct PairMigration {
    /// Base filename `<ts>_<name>` (primary key in [`PAIRS_TABLE`]).
    pub migration: String,
    /// Forward SQL, applied by `migrate` statement by statement (no
    /// transaction to wrap it in — see the module doc).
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
    super::super::pair_manifest::scan(root, super::super::pair_manifest::MigrationDialect::MySql)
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
/// migration files — this is `eghil migrate:install`). Any executor works:
/// a pool, or the connection currently holding the migration lock.
pub async fn install<'e, E>(exec: E) -> Result<(), AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::MySql>,
{
    const INSTALL_DDL: &str = r#"
        CREATE TABLE IF NOT EXISTS eghil_migrations (
             migration VARCHAR(255) PRIMARY KEY,
             batch INT NOT NULL,
             applied_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
         );
         CREATE TABLE IF NOT EXISTS eghil_migration_checksums (
             migration VARCHAR(255) PRIMARY KEY,
             checksum_sha256 CHAR(64) NOT NULL,
             dialect VARCHAR(16) NOT NULL,
             recorded_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
             CONSTRAINT chk_eghil_migration_checksum_dialect CHECK (dialect = 'mysql')
         );
         CREATE TABLE IF NOT EXISTS eghil_migration_adoptions (
             migration VARCHAR(255) PRIMARY KEY,
             source_version BIGINT NOT NULL UNIQUE,
             source_checksum_sha384 CHAR(96) NOT NULL,
             state VARCHAR(16) NOT NULL,
             adopted_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
             updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
             CONSTRAINT chk_eghil_migration_adoption_state CHECK (state IN ('adopted', 'rolled_back', 'reapplied'))
         );
         CREATE TABLE IF NOT EXISTS eghil_migration_attempts (
             id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
             migration VARCHAR(255) NOT NULL,
             direction VARCHAR(8) NOT NULL,
             checksum_sha256 CHAR(64) NOT NULL,
             state VARCHAR(16) NOT NULL,
             detail VARCHAR(1024) NULL,
             started_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
             finished_at DATETIME(6) NULL,
             INDEX idx_eghil_migration_attempt_state (state, id),
             CONSTRAINT chk_eghil_migration_attempt_direction CHECK (direction IN ('up', 'down')),
             CONSTRAINT chk_eghil_migration_attempt_state CHECK (state IN ('started', 'completed', 'failed'))
         );
    "#;
    sqlx::raw_sql(INSTALL_DDL)
        .execute(exec)
        .await
        .map_err(|e| AppError::persistence(format!("migrate:install: {e}")))?;
    Ok(())
}

/// Every applied pair as `(migration, batch)`, filename order. Requires the
/// bookkeeping table (call [`install`] first). Identical SQL to the
/// Postgres runner — nothing here is dialect-specific.
pub async fn applied<'e, E>(exec: E) -> Result<Vec<(String, i32)>, AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::MySql>,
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
    conn: &mut sqlx::MySqlConnection,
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
            "SELECT checksum_sha256 FROM eghil_migration_checksums WHERE migration = ?",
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

/// Adopt pre-pair SQLx migrations only when the successful SQLx checksum
/// authenticates the exact selected MySQL up file. A durable adoption row
/// prevents a later pair rollback from being re-adopted from the stale SQLx
/// history, and a missing pair ledger with an active adoption is a hard stop.
pub(super) async fn adopt_sqlx_pairs(
    conn: &mut sqlx::MySqlConnection,
    scanned: &[PairMigration],
    applied: &[(String, i32)],
) -> Result<(), AppError> {
    let ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = '_sqlx_migrations'",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| AppError::persistence(format!("pair migration adoption: inspect SQLx ledger: {error}")))?;
    if ledger_count == 0 {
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
            sqlx::query_scalar("SELECT state FROM eghil_migration_adoptions WHERE migration = ?")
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
            sqlx::query_as("SELECT checksum, success FROM _sqlx_migrations WHERE version = ?")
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
                "{}: SQLx history exists but is unsuccessful or its SHA-384 does not match the exact MySQL pair up file; operator reconciliation required",
                pair.migration
            )));
        }

        sqlx::query("INSERT INTO eghil_migrations (migration, batch) VALUES (?, ?)")
            .bind(&pair.migration)
            .bind(next_batch)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                AppError::persistence(format!("{}: adopt pair ledger: {error}", pair.migration))
            })?;
        sqlx::query(
            "INSERT INTO eghil_migration_checksums (migration, checksum_sha256, dialect) VALUES (?, ?, 'mysql')",
        )
        .bind(&pair.migration)
        .bind(&pair.checksum_sha256)
        .execute(&mut *tx)
        .await
        .map_err(|error| AppError::persistence(format!("{}: adopt pair checksum: {error}", pair.migration)))?;
        sqlx::query(
            "INSERT INTO eghil_migration_adoptions (migration, source_version, source_checksum_sha384, state) VALUES (?, ?, ?, 'adopted')",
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

/// Refuse to continue when an earlier MySQL DDL attempt did not reach a
/// durable completion marker. MySQL DDL auto-commits, so a process death may
/// leave a partially applied schema; automatic retry would be unsafe.
pub(super) async fn verify_no_incomplete_attempts(
    conn: &mut sqlx::MySqlConnection,
) -> Result<(), AppError> {
    let attempt: Option<(u64, String, String, String)> = sqlx::query_as(
        "SELECT id, migration, direction, state FROM eghil_migration_attempts
         WHERE state IN ('started', 'failed') ORDER BY id LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| AppError::persistence(format!("migration attempt ledger read: {error}")))?;
    if let Some((id, migration, direction, state)) = attempt {
        return Err(AppError::persistence(format!(
            "MySQL migration attempt {id} for {migration} ({direction}) is {state}; automatic migration is blocked until an operator inspects and reconciles the schema"
        )));
    }
    Ok(())
}

pub(super) async fn start_attempt(
    conn: &mut sqlx::MySqlConnection,
    migration: &str,
    direction: &str,
    checksum: &str,
) -> Result<u64, AppError> {
    let result = sqlx::query(
        "INSERT INTO eghil_migration_attempts (migration, direction, checksum_sha256, state)
         VALUES (?, ?, ?, 'started')",
    )
    .bind(migration)
    .bind(direction)
    .bind(checksum)
    .execute(&mut *conn)
    .await
    .map_err(|error| {
        AppError::persistence(format!(
            "{migration} ({direction}): write attempt journal: {error}"
        ))
    })?;
    Ok(result.last_insert_id())
}

pub(super) async fn mark_attempt_failed(
    conn: &mut sqlx::MySqlConnection,
    attempt_id: u64,
    detail: &str,
) {
    let bounded: String = detail.chars().take(1000).collect();
    let _ = sqlx::query(
        "UPDATE eghil_migration_attempts SET state = 'failed', detail = ?, finished_at = CURRENT_TIMESTAMP(6) WHERE id = ? AND state = 'started'",
    )
    .bind(bounded)
    .bind(attempt_id)
    .execute(&mut *conn)
    .await;
}

/// Atomically publish the applied migration, immutable checksum and the
/// completion marker for a non-transactional DDL attempt. The DDL itself has
/// already auto-committed; a crash before this transaction commits leaves the
/// durable attempt in `started`, which blocks blind replay.
pub(super) async fn complete_up_attempt(
    conn: &mut sqlx::MySqlConnection,
    attempt_id: u64,
    migration: &str,
    checksum: &str,
    batch: i32,
) -> Result<(), AppError> {
    let mut tx = conn.begin().await.map_err(|error| {
        AppError::persistence(format!("{migration}: migration ledger begin: {error}"))
    })?;
    sqlx::query(&format!(
        "INSERT INTO {PAIRS_TABLE} (migration, batch) VALUES (?, ?)"
    ))
    .bind(migration)
    .bind(batch)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        AppError::persistence(format!("{migration}: applied ledger write: {error}"))
    })?;
    sqlx::query(
        "INSERT INTO eghil_migration_checksums (migration, checksum_sha256, dialect) VALUES (?, ?, 'mysql')",
    )
    .bind(migration)
    .bind(checksum)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::persistence(format!("{migration}: checksum ledger write: {error}")))?;
    sqlx::query(
        "UPDATE eghil_migration_adoptions SET state = 'reapplied', updated_at = CURRENT_TIMESTAMP(6) WHERE migration = ? AND state = 'rolled_back'",
    )
    .bind(migration)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::persistence(format!("{migration}: adoption state: {error}")))?;
    let completed = sqlx::query(
        "UPDATE eghil_migration_attempts SET state = 'completed', finished_at = CURRENT_TIMESTAMP(6) WHERE id = ? AND state = 'started'",
    )
    .bind(attempt_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| AppError::persistence(format!("{migration}: attempt completion: {error}")))?;
    if completed.rows_affected() != 1 {
        return Err(AppError::persistence(format!(
            "{migration}: migration attempt {attempt_id} was not in started state; refusing ledger publication"
        )));
    }
    tx.commit().await.map_err(|error| {
        AppError::persistence(format!("{migration}: migration ledger commit: {error}"))
    })?;
    Ok(())
}

/// Apply every pending pair in filename order, each **without** a
/// transaction (MySQL DDL would commit it out from under the bookkeeping
/// row — see the module doc): forward SQL, then the bookkeeping row, the
/// first error stopping the run with the pair name and what already
/// happened. All newly applied pairs share the next batch number. Accepts
/// any Acquire (pool, or the connection holding the migration lock).
/// Returns the applied migration names.
pub async fn apply_pending<'a, A>(acquire: A, root: &Path) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("pair migrations: begin run: {e}")))?;
    let scanned = scan_pairs(root)?;
    install(&mut *conn).await?;
    verify_no_incomplete_attempts(&mut *conn).await?;
    let initial_applied = applied(&mut *conn).await?;
    adopt_sqlx_pairs(&mut *conn, &scanned, &initial_applied).await?;
    let applied = applied(&mut *conn).await?;
    verify_recorded_checksums(&mut *conn, &applied, &scanned).await?;
    let queued = pending_pairs(&applied, &scanned);
    if queued.is_empty() {
        return Ok(Vec::new());
    }
    let next_batch = applied
        .iter()
        .map(|(_, batch)| *batch)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| AppError::persistence("migration batch counter exhausted"))?;
    let mut done = Vec::with_capacity(queued.len());
    for pair in queued {
        let attempt_id =
            start_attempt(&mut conn, &pair.migration, "up", &pair.checksum_sha256).await?;
        if let Err(error) = sqlx::raw_sql(&pair.up_sql).execute(&mut *conn).await {
            let detail = format!("{error} ({NONTRANSACTIONAL_NOTE})");
            mark_attempt_failed(&mut conn, attempt_id, &detail).await;
            return Err(AppError::persistence(format!(
                "{} (up): {detail}",
                pair.migration
            )));
        }
        // DDL has auto-committed. Keep the applied row, immutable checksum,
        // and completion of the attempt journal atomic in a separate InnoDB
        // transaction. If the process dies before this commit, the durable
        // `started` row blocks unsafe automatic replay.
        complete_up_attempt(
            &mut conn,
            attempt_id,
            &pair.migration,
            &pair.checksum_sha256,
            next_batch,
        )
        .await?;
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
/// the removal of the bookkeeping row, per migration, fail-stop-and-report
/// (no transaction to give back the DDL — the report says so). Applied rows
/// without a pair file on disk are refused (fail-closed — the down
/// migration is missing, so reverting is impossible). Returns the reverted
/// names in revert order.
pub async fn rollback<'a, A>(acquire: A, root: &Path, steps: u32) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("pair migrations: begin rollback: {e}")))?;
    let scanned = scan_pairs(root)?;
    install(&mut *conn).await?;
    verify_no_incomplete_attempts(&mut *conn).await?;
    // Adopt successful pre-transition SQLx pair rows before computing the
    // rollback order; otherwise an applied pair missing from the new ledger
    // could be hidden by the forward-only SQLx-history filter.
    let initial_applied = applied(&mut *conn).await?;
    adopt_sqlx_pairs(&mut *conn, &scanned, &initial_applied).await?;
    let applied = applied(&mut *conn).await?;
    verify_recorded_checksums(&mut *conn, &applied, &scanned).await?;
    let order = rollback_order(&applied, steps);
    if order.is_empty() {
        return Ok(Vec::new());
    }
    // Forward-only SQLx migrations cannot be crossed by a pair rollback.
    // The unified runner interleaves singles and pairs by numeric version;
    // removing an older pair while retaining a later single can leave the
    // schema dependency-invalid. Exclude only pair-owned versions from the
    // SQLx history because older releases may have recorded them there too.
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
    let sqlx_table_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = '_sqlx_migrations'",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| AppError::persistence(format!("pair rollback: inspect SQLx ledger: {error}")))?;
    if sqlx_table_exists > 0 {
        let later_sqlx: Vec<i64> = sqlx::query_scalar(
            "SELECT version FROM _sqlx_migrations WHERE success = TRUE AND version > ? ORDER BY version",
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
    // Authenticate the complete rollback batch before executing the first
    // down migration. Otherwise an early valid rollback could commit before a
    // later selected migration is discovered to have drifted.
    for name in &order {
        let Some(pair) = scanned.iter().find(|pair| pair.migration == *name) else {
            return Err(AppError::persistence(format!(
                "{name}: recorded as applied but no pair file present (rollback impossible)"
            )));
        };
        let recorded: Option<String> = sqlx::query_scalar(
            "SELECT checksum_sha256 FROM eghil_migration_checksums WHERE migration = ?",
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
            "SELECT checksum_sha256 FROM eghil_migration_checksums WHERE migration = ?",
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
        let attempt_id = start_attempt(&mut conn, &name, "down", &pair.checksum_sha256).await?;
        if let Err(error) = sqlx::raw_sql(&pair.down_sql).execute(&mut *conn).await {
            let detail = format!("{error} ({NONTRANSACTIONAL_NOTE})");
            mark_attempt_failed(&mut conn, attempt_id, &detail).await;
            return Err(AppError::persistence(format!("{name} (down): {detail}")));
        }
        let mut record_tx = conn
            .begin()
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): ledger begin: {e}")))?;
        sqlx::query(&format!("DELETE FROM {PAIRS_TABLE} WHERE migration = ?"))
            .bind(&name)
            .execute(&mut *record_tx)
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): record: {e}")))?;
        sqlx::query("DELETE FROM eghil_migration_checksums WHERE migration = ?")
            .bind(&name)
            .execute(&mut *record_tx)
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): checksum record: {e}")))?;
        sqlx::query(
            "UPDATE eghil_migration_adoptions SET state = 'rolled_back', updated_at = CURRENT_TIMESTAMP(6) WHERE migration = ? AND state IN ('adopted', 'reapplied')",
        )
        .bind(&name)
        .execute(&mut *record_tx)
        .await
        .map_err(|e| AppError::persistence(format!("{name} (down): adoption state: {e}")))?;
        sqlx::query(
            "UPDATE eghil_migration_attempts SET state = 'completed', finished_at = CURRENT_TIMESTAMP(6) WHERE id = ? AND state = 'started'",
        )
        .bind(attempt_id)
        .execute(&mut *record_tx)
        .await
        .map_err(|e| AppError::persistence(format!("{name} (down): attempt completion: {e}")))?;
        record_tx
            .commit()
            .await
            .map_err(|e| AppError::persistence(format!("{name} (down): ledger commit: {e}")))?;
        done.push(name);
    }
    Ok(done)
}

/// Revert every applied pair (`rollback` with the full-history sentinel).
pub async fn reset<'a, A>(acquire: A, root: &Path) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    rollback(acquire, root, u32::MAX).await
}
