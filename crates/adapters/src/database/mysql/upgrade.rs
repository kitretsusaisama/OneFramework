//! The schema-version contract.
//!
//! A framework's hardest promise is that upgrading it does not break the
//! data. This module makes that promise concrete:
//!
//! * **the schema has a version** — a content digest over the migration
//!   set that is actually applied (not a hand-maintained number that can
//!   drift from reality);
//! * **the boot refuses a stale schema** — when the deployment does not
//!   migrate at boot (the production posture), a schema that is behind the
//!   framework's requirement is a **refusal**, not a warning: the host does
//!   not serve traffic against a schema it does not understand;
//! * **the upgrade is fail-closed** — every statement is guarded and
//!   checksummed, a durable attempt journal blocks automatic replay after an
//!   ambiguous DDL failure, and only the narrowly qualified INSTANT
//!   `ADD COLUMN` subset is permitted for existing tables. Other ALTER forms
//!   are refused until online write capture and cutover reconciliation exist.
//!
//! The version is comparable across instances: two hosts with the same
//! applied set have the same version, so a rolling deploy can assert that
//! every instance sees the same schema.

use eghil_foundation::AppError;
use sqlx::Row;

use super::guarded;
use super::online;

/// The sqlx migrator's bookkeeping table (the singles).
const SQLX_TABLE: &str = "_sqlx_migrations";

/// MySQL's table-not-found error is expected before the first migration run;
/// every other query/decode failure must propagate rather than making a
/// broken schema look like an empty fresh database.
fn is_missing_table(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref().is_some_and(|code| code == "1146" || code == "42S02"))
}

/// What the schema currently is, and what it must become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaState {
    /// The migrations that are applied (the singles and the pairs).
    pub applied: Vec<String>,
    /// The migrations that are on disk but not applied.
    pub pending: Vec<String>,
    /// The digest of the applied set — the schema's version.
    pub version: String,
    /// The digest of the set the framework requires.
    pub required_version: String,
}

impl SchemaState {
    /// Whether the schema matches what the framework requires.
    pub fn is_current(&self) -> bool {
        self.pending.is_empty()
    }

    /// A one-line description for a log or an error message.
    pub fn describe(&self) -> String {
        format!(
            "schema version {} ({} applied, {} pending; the framework requires {})",
            self.version,
            self.applied.len(),
            self.pending.len(),
            self.required_version
        )
    }
}

/// The digest of a migration set — the schema's version.
///
/// Two hosts with the same applied set hash the same, and a host whose
/// schema drifted hashes differently, so the comparison is exact rather
/// than a count.
pub fn version_of(migrations: &[String]) -> String {
    let mut sorted: Vec<&String> = migrations.iter().collect();
    sorted.sort();
    let joined = sorted
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    guarded::checksum(&joined)
}

/// The migrations the framework requires: the singles plus the pairs.
pub fn required_migrations(root: &std::path::Path) -> Result<Vec<String>, AppError> {
    let mut names: Vec<String> = Vec::new();

    // The singles: the migrator's own list -- MNC-017 resolves the runtime
    // directory first (fused `assets/...` or workspace layout) and falls back
    // to the embedded set.
    let migrator = super::singles_migrator(root)?;
    for m in migrator.iter() {
        names.push(m.version.to_string());
    }

    // The pairs: the rollback-capable shipment.
    for pair in super::pairs::scan_pairs(root)? {
        names.push(pair.migration);
    }

    names.sort();
    names.dedup();
    Ok(names)
}

/// The migrations that are actually applied.
pub async fn applied_migrations<'a, A>(acquire: A) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("schema state: connect: {e}")))?;
    let mut names: Vec<String> = Vec::new();

    // The singles (the table may not exist yet - a fresh database). The
    // version column is a BIGINT, so it is cast to text to match the
    // migrator's own version spelling.
    let singles = sqlx::query(&format!(
        "SELECT CAST(version AS CHAR) FROM {SQLX_TABLE} WHERE success = TRUE"
    ))
    .fetch_all(&mut *conn)
    .await;
    match singles {
        Ok(rows) => {
            for row in rows {
                let version: String = row.try_get(0).map_err(|error| {
                    AppError::persistence(format!(
                        "schema state: decode applied SQLx migration: {error}"
                    ))
                })?;
                names.push(version);
            }
        }
        Err(error) if is_missing_table(&error) => {}
        Err(error) => {
            return Err(AppError::persistence(format!(
                "schema state: read {SQLX_TABLE}: {error}"
            )));
        }
    }

    // A fresh database may not have the pair ledger yet. Do not swallow any
    // other driver failure: readiness must not turn an outage/permission
    // error into an apparently empty schema.
    let pair_rows = sqlx::query(&format!(
        "SELECT migration FROM {} ORDER BY migration",
        super::pairs::PAIRS_TABLE
    ))
    .fetch_all(&mut *conn)
    .await;
    match pair_rows {
        Ok(rows) => {
            for row in rows {
                let migration: String = row.try_get(0).map_err(|error| {
                    AppError::persistence(format!(
                        "schema state: decode applied pair migration: {error}"
                    ))
                })?;
                names.push(migration);
            }
        }
        Err(error) if is_missing_table(&error) => {}
        Err(error) => {
            return Err(AppError::persistence(format!(
                "schema state: read pair ledger: {error}"
            )));
        }
    }

    names.sort();
    names.dedup();
    Ok(names)
}

/// The schema's state against the framework's requirement.
pub async fn schema_state<'a, A>(
    acquire: A,
    root: &std::path::Path,
) -> Result<SchemaState, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|error| AppError::persistence(format!("schema state: connect: {error}")))?;
    let applied = applied_migrations(&mut *conn).await?;
    // Readiness verifies immutable pair checksums, not just migration names.
    // Legacy databases without checksums are refused pending a reviewed
    // baseline operation, rather than silently blessed as current.
    let pair_history = sqlx::query_as::<_, (String, i32)>(&format!(
        "SELECT migration, batch FROM {} ORDER BY migration",
        super::pairs::PAIRS_TABLE
    ))
    .fetch_all(&mut *conn)
    .await;
    match pair_history {
        Ok(history) => {
            let scanned = super::pairs::scan_pairs(root)?;
            super::pairs::verify_recorded_checksums(&mut *conn, &history, &scanned).await?;
        }
        Err(error) if is_missing_table(&error) => {}
        Err(error) => {
            return Err(AppError::persistence(format!(
                "schema state: verify pair history: {error}"
            )))
        }
    }
    let required = required_migrations(root)?;
    let pending: Vec<String> = required
        .iter()
        .filter(|r| !applied.contains(r))
        .cloned()
        .collect();
    Ok(SchemaState {
        version: version_of(&applied),
        required_version: version_of(&required),
        applied,
        pending,
    })
}

/// **Refuse** when the schema is behind what the framework requires.
///
/// This is the production posture: the deployment does not migrate at boot
/// (the migrations are a separate, gated step), so a stale schema must stop
/// the host rather than let it serve traffic against a schema it does not
/// understand.
pub async fn assert_current<'a, A>(acquire: A, root: &std::path::Path) -> Result<(), AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    let state = schema_state(acquire, root).await?;
    if state.is_current() {
        return Ok(());
    }
    Err(AppError::persistence(format!(
        "the schema is behind what this framework requires: {} - pending: {} (run the migrations before \\
         starting this instance)",
        state.describe(),
        state.pending.join(", ")
    )))
}

/// Apply the pending pairs after acquiring the database-wide migration
/// lock. The runner uses per-statement guards and the durable attempt/checksum
/// ledger; a failed or interrupted DDL migration blocks automatic replay.
/// The singles are applied by [`crate::run_migrations`] before this phase.
pub async fn upgrade_pairs<'a, A>(
    acquire: A,
    root: &std::path::Path,
) -> Result<Vec<String>, AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::MySql>,
    A::Connection: std::ops::DerefMut<Target = sqlx::MySqlConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|error| AppError::persistence(format!("upgrade: connect: {error}")))?;
    super::acquire_migration_lock(&mut *conn).await?;
    let outcome = upgrade_pairs_held(&mut *conn, root).await;
    let released = super::release_migration_lock(&mut *conn).await;
    let applied = outcome?;
    released?;
    Ok(applied)
}

/// Apply pairs while the caller holds the database-wide migration lock.
/// This is the path used by `run_migrations_held`; direct callers must use
/// [`upgrade_pairs`] so the lock cannot be bypassed.
pub(super) async fn upgrade_pairs_held(
    conn: &mut sqlx::MySqlConnection,
    root: &std::path::Path,
) -> Result<Vec<String>, AppError> {
    // Validate the complete migration shipment before creating/updating any
    // migration bookkeeping tables.
    let scanned = super::pairs::scan_pairs(root)?;
    upgrade_pairs_selected_held(conn, &scanned, &scanned, None).await
}

/// Prepare one ordered migration invocation: install journals, reject
/// ambiguous prior DDL, reconcile authenticated SQLx history, and reserve a
/// single batch number for every pair applied by this invocation.
pub(super) async fn prepare_ordered_run(
    conn: &mut sqlx::MySqlConnection,
    all_scanned: &[super::pairs::PairMigration],
) -> Result<i32, AppError> {
    if all_scanned.is_empty() {
        return Ok(1);
    }
    super::pairs::install(&mut *conn).await?;
    guarded::install_steps(&mut *conn).await?;
    super::pairs::verify_no_incomplete_attempts(&mut *conn).await?;
    let initial_applied = super::pairs::applied(&mut *conn).await?;
    super::pairs::adopt_sqlx_pairs(&mut *conn, all_scanned, &initial_applied).await?;
    let current = super::pairs::applied(&mut *conn).await?;
    super::pairs::verify_recorded_checksums(&mut *conn, &current, all_scanned).await?;
    current
        .iter()
        .map(|(_, batch)| *batch)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| AppError::persistence("migration batch counter exhausted"))
}

/// Apply a selected, manifest-validated subset while the caller owns the
/// global migration lock. This lets the unified orchestrator keep SQLx and
/// reversible pair migrations in one numeric-version order.
pub(super) async fn upgrade_pairs_selected_held(
    conn: &mut sqlx::MySqlConnection,
    selected: &[super::pairs::PairMigration],
    all_scanned: &[super::pairs::PairMigration],
    batch_override: Option<i32>,
) -> Result<Vec<String>, AppError> {
    super::pairs::install(&mut *conn).await?;
    guarded::install_steps(&mut *conn).await?;
    super::pairs::verify_no_incomplete_attempts(&mut *conn).await?;

    let initial_applied = super::pairs::applied(&mut *conn).await?;
    super::pairs::adopt_sqlx_pairs(&mut *conn, selected, &initial_applied).await?;
    let applied = super::pairs::applied(&mut *conn).await?;
    super::pairs::verify_recorded_checksums(&mut *conn, &applied, all_scanned).await?;
    let queued = super::pairs::pending_pairs(&applied, selected);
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

    let mut done: Vec<String> = Vec::new();
    for pair in queued {
        let attempt_id =
            super::pairs::start_attempt(conn, &pair.migration, "up", &pair.checksum_sha256).await?;
        if let Err(error) = apply_pair(conn, &pair.migration, &pair.up_sql).await {
            let detail = format!("{error} ({})", super::pairs::NONTRANSACTIONAL_NOTE);
            super::pairs::mark_attempt_failed(conn, attempt_id, &detail).await;
            return Err(AppError::persistence(format!(
                "{} (up): {detail}",
                pair.migration
            )));
        }
        super::pairs::complete_up_attempt(
            conn,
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

/// Apply one pair's statements. Existing-table ALTERs are delegated to the
/// constrained INSTANT-only migration path; unsupported operations fail
/// closed. There is intentionally no shadow-copy fallback until a proven
/// concurrent-write capture and cutover protocol exists. Each step is recorded.
async fn apply_pair(
    conn: &mut sqlx::MySqlConnection,
    migration: &str,
    up_sql: &str,
) -> Result<guarded::PairVerdict, AppError> {
    let statements = guarded::split_statements(up_sql);
    let recorded = guarded::step_state(&mut *conn, migration).await?;
    let mut applied_steps = Vec::new();
    let mut resumed_steps = Vec::new();
    let mut auto_committing_steps = Vec::new();

    for (index, statement) in statements.iter().enumerate() {
        if guarded::auto_commits(statement) {
            auto_committing_steps.push(index);
        }
        let digest = guarded::checksum(statement);
        if let Some(previous) = recorded.iter().find(|r| r.step == index) {
            if previous.checksum != digest {
                return Err(AppError::persistence(format!(
                    "{migration}: step {index} changed since it was applied; refusing to resume"
                )));
            }
            resumed_steps.push(index);
            continue;
        }

        // Existing-table changes pass through the constrained INSTANT-only
        // path. Unsupported forms are refused; no unsafe table-copy fallback
        // is attempted.
        if let Some((table, rest)) = guarded::alter_target(statement) {
            // INSTANT ADD COLUMN does not copy rows and therefore does not
            // require a primary key. The legacy `key` field is retained only
            // for wire/API compatibility with the disabled shadow-copy path.
            let change = online::OnlineChange::new(&table, &rest, "");
            online::apply_online(&mut *conn, &change)
                .await
                .map_err(|e| {
                    AppError::persistence(format!(
                        "{migration}: step {index} (the online change on {table}) failed: {e}"
                    ))
                })?;
        } else {
            sqlx::raw_sql(statement)
                .execute(&mut *conn)
                .await
                .map_err(|e| {
                    AppError::persistence(format!(
                        "{migration}: step {index} failed: {e} ({})",
                        guarded::NONTRANSACTIONAL_NOTE
                    ))
                })?;
        }

        guarded::record_step(conn, migration, index, &digest).await?;
        applied_steps.push(index);
    }

    let transactional = auto_committing_steps.is_empty();
    Ok(guarded::PairVerdict {
        migration: migration.to_string(),
        applied_steps,
        resumed_steps,
        auto_committing_steps,
        transactional,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_a_digest_of_the_applied_set() {
        let a = vec![
            "20260101000000_a".to_string(),
            "20260102000000_b".to_string(),
        ];
        let b = vec![
            "20260102000000_b".to_string(),
            "20260101000000_a".to_string(),
        ];
        assert_eq!(version_of(&a), version_of(&b), "the order does not matter");
        let c = vec!["20260101000000_a".to_string()];
        assert_ne!(
            version_of(&a),
            version_of(&c),
            "a different set is a different version"
        );
    }

    #[test]
    fn the_version_changes_when_a_migration_is_added() {
        let before = version_of(&["a".to_string()]);
        let after = version_of(&["a".to_string(), "b".to_string()]);
        assert_ne!(before, after);
    }

    #[test]
    fn the_state_describes_itself() {
        let state = SchemaState {
            applied: vec!["a".into()],
            pending: vec!["b".into()],
            version: "v1".into(),
            required_version: "v2".into(),
        };
        assert!(!state.is_current());
        assert!(state.describe().contains("1 pending"));
    }
}
