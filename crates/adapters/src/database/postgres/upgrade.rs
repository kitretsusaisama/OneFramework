//! The schema-version contract (Postgres twin of `eghil_mysql::upgrade`).
//!
//! MNC-031: the MySQL blade carried this contract and the Postgres bridge did
//! not, so a production deployment that does not migrate at boot could start
//! against a schema the framework does not understand and serve traffic into
//! it. The contract is the same here:
//!
//! * **the schema has a version** — a content digest over the migration set
//!   that is actually applied (the sqlx singles plus the rollback-capable
//!   pairs), not a hand-maintained number that can drift from reality;
//! * **the boot refuses a stale schema** — behind the non-migrating posture,
//!   a schema that is behind the framework's requirement is a **refusal**:
//!   `assert_current` is what [`crate::run_migrations`] is not, because the
//!   deployment deliberately does not write DDL at boot;
//! * **the version is comparable across instances** — two hosts with the same
//!   applied set hash the same, so a rolling deploy can assert that every
//!   instance sees one schema.
//!
//! The bookkeeping reads are deliberately fail-closed: an absent
//! `_sqlx_migrations` (a fresh database) or an absent `eghil_migrations`
//! answers "nothing applied", which makes every required migration pending
//! and refuses the boot rather than trusting a schema it cannot see.

use eghil_foundation::AppError;
use sqlx::Row;

/// The sqlx migrator's bookkeeping table (the singles).
const SQLX_TABLE: &str = "_sqlx_migrations";

fn is_missing_table(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("42P01"))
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
/// A stable, non-cryptographic FNV-1a over the sorted version list, identical
/// in shape to the MySQL twin's `guarded::checksum`: its only job is to make
/// two applied sets comparable, so the same set on two hosts hashes the same
/// and a drifted set hashes differently.
pub fn version_of(migrations: &[String]) -> String {
    let mut sorted: Vec<&String> = migrations.iter().collect();
    sorted.sort();
    let joined = sorted
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in joined.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The migrations the framework requires: the singles plus the pairs.
pub fn required_migrations(root: &std::path::Path) -> Result<Vec<String>, AppError> {
    let mut names: Vec<String> = Vec::new();

    // The singles: the migrator's own list -- MNC-017 resolves the runtime
    // directory first (fused `assets/...` or workspace layout) and falls back
    // to the embedded set, which is exactly why a shipped migration file can
    // never be edited.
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
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|e| AppError::persistence(format!("schema state: connect: {e}")))?;
    let mut names: Vec<String> = Vec::new();

    // The singles. The table may not exist yet (a fresh database), and a read
    // that cannot answer is treated as "nothing applied" — fail-closed, so the
    // boot sees every migration as pending and refuses.
    let rows = sqlx::query(&format!(
        "SELECT version::text FROM {SQLX_TABLE} WHERE success = TRUE"
    ))
    .fetch_all(&mut *conn)
    .await;
    match rows {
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
            )))
        }
    }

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
            )))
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
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    let mut conn = acquire
        .acquire()
        .await
        .map_err(|error| AppError::persistence(format!("schema state: connect: {error}")))?;
    let applied = applied_migrations(&mut *conn).await?;
    // Startup qualification authenticates the applied pair source, not only
    // its filename. Missing/legacy checksum history is a release blocker.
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
/// The production posture: the deployment does not migrate at boot (the
/// migrations are a separate, gated step), so a stale schema stops the host
/// instead of letting it serve traffic against a schema it does not
/// understand.
pub async fn assert_current<'a, A>(acquire: A, root: &std::path::Path) -> Result<(), AppError>
where
    A: sqlx::Acquire<'a, Database = sqlx::Postgres>,
    A::Connection: std::ops::DerefMut<Target = sqlx::PgConnection>,
{
    let state = schema_state(acquire, root).await?;
    if state.is_current() {
        return Ok(());
    }
    Err(AppError::persistence(format!(
        "the schema is behind what this framework requires: {} - pending: {} (run the migrations before \
         starting this instance)",
        state.describe(),
        state.pending.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnc_031_the_version_is_a_digest_of_the_applied_set() {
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
    fn mnc_031_the_required_set_includes_every_shipped_single() {
        // The compiled-in set is the framework's requirement: a migration on
        // disk is required whether or not any database has applied it.
        let required = required_migrations(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
            .expect("the required set reads");
        assert!(
            required.iter().any(|v| v == "20260822000002"),
            "the appointments single is required: {required:?}"
        );
        assert!(
            required.iter().any(|v| v == "20261025000001"),
            "the MNC-011 slot-capacity realignment is required from this build on: {required:?}"
        );
        let mut sorted = required.clone();
        sorted.sort();
        assert_eq!(sorted, required, "the required set is sorted and deduped");
    }

    #[test]
    fn mnc_031_a_pending_migration_describes_itself_as_stale() {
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
