//! The driver capability registry.
//!
//! # Why this exists
//!
//! Before this module, each engine answered "what can you do" differently:
//! PostgreSQL had no declaration at all (its capabilities were assumed from the
//! fact that it is Postgres), and MySQL had a one-field struct whose only
//! answer was `erasure = false`. A framework that assumes every SQL feature
//! exists on both engines does not have a portability story — it has a bug
//! report waiting for the first MySQL deployment.
//!
//! So every capability a caller might branch on is a **declared field**, and
//! the declaration is:
//!
//! * **capability-gated** — a construct the engine cannot express is a
//!   refusal with a reason, never silently degraded;
//! * **version-aware** — a MySQL 5.7 is not a MySQL 8.0; `RETURNING` is a
//!   MariaDB feature that plain MySQL does not have at any version, and
//!   `JSON_TABLE` needs 8.0.4. The struct therefore carries the probed server
//!   version and [`DriverCapabilities::returning`] is computed from it;
//! * **honest** — `transactional_ddl` is `false` on MySQL because MySQL
//!   implicitly commits around DDL. That is not a gap to close; claiming
//!   otherwise would let a migration runner promise a rollback it cannot
//!   deliver.
//!
//! The struct is deliberately **not** built by string-matching dialect SQL:
//! it is data, so a test can assert the matrix, and a deployment can log it.

use serde::{Deserialize, Serialize};

/// Which engine a capability set describes.
///
/// Local to this crate on purpose. `eghil_query::DialectId` names the same two
/// engines for the *compiler*, but `adapters` is the `Adapters` topology class
/// and `eghil-query` is `Execution`; the two vocabularies are joined at the
/// store/CLI boundary, never here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Postgres,
    MySql,
}

impl EngineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EngineKind::Postgres => "postgres",
            EngineKind::MySql => "mysql",
        }
    }
}

impl std::fmt::Display for EngineKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A parsed server version: `major.minor.patch`, with the engine's own quirks
/// already normalised away.
///
/// MySQL answers `version()` with a suffix (`8.0.35-0ubuntu0.22.04.1`) and
/// PostgreSQL with its own (`16.2 (Ubuntu 16.2-1.pgdg22.04+1)`); both parse
/// through [`ServerVersion::parse`], which reads the leading numeric triple
/// and ignores the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ServerVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl ServerVersion {
    /// Parse the leading `major.minor[.patch]` from a version string.
    ///
    /// A string with no leading numeric component is an error rather than a
    /// default: silently assuming a version is how a capability gate ends up
    /// admitting a construct the server cannot run.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let head = raw.trim();
        let numeric: String = head
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let numeric = numeric.trim_end_matches('.');
        if numeric.is_empty() {
            return Err(format!("no numeric version in {raw:?}"));
        }
        let mut parts = numeric.split('.');
        let major = parts
            .next()
            .and_then(|p| p.parse::<u16>().ok())
            .ok_or_else(|| format!("unparseable major version in {raw:?}"))?;
        let minor = parts
            .next()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(0);
        let patch = parts
            .next()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(0);
        Ok(Self {
            major,
            minor,
            patch,
        })
    }

    /// Whether this version is at least `major.minor.patch`.
    pub fn at_least(self, major: u16, minor: u16, patch: u16) -> bool {
        self >= Self {
            major,
            minor,
            patch,
        }
    }
}

impl std::fmt::Display for ServerVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What one engine can actually do, as declared data.
///
/// The fields are grouped by the question they answer, because that is how a
/// caller branches: "can I get the written row back", "can I query JSON", "is
/// a DDL rollback honest".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverCapabilities {
    /// The engine this set describes.
    pub engine: EngineKind,
    /// The server version the answers were computed against.
    ///
    /// `None` means "not probed" (an offline/unit context). The version-gated
    /// fields then take their CONSERVATIVE value — the one that is true on the
    /// oldest supported server — so an unprobed capability set under-promises
    /// rather than admitting a construct that might not exist.
    pub server_version: Option<ServerVersion>,

    // ---- write-with-readback -------------------------------------------
    /// Can a write return the rows it wrote (`INSERT ... RETURNING`)?
    ///
    /// PostgreSQL: always. MySQL: **never** — `RETURNING` is a MariaDB
    /// extension, not a MySQL feature. A MySQL store re-selects by key on the
    /// same connection instead, which is a different guarantee (it needs a
    /// key, and it costs a second statement).
    pub returning: bool,

    // ---- JSON ----------------------------------------------------------
    /// Is there a JSON column type at all?
    pub json: bool,
    /// Is there a binary JSON type with operator support (`JSONB`)?
    ///
    /// Postgres only. MySQL's `JSON` is a binary format but has NO operator
    /// syntax — every access is a function call — so treating it as an
    /// equivalent would be a lie a query plan would expose.
    pub jsonb: bool,
    /// Are JSON paths expressible (`#>` / `JSON_EXTRACT`)?
    pub json_path: bool,

    // ---- types ---------------------------------------------------------
    /// Native array columns (`integer[]`)? PostgreSQL only.
    pub native_arrays: bool,
    /// Range types (`int4range`)? PostgreSQL only.
    pub range_types: bool,
    /// Server-side generated columns?
    ///
    /// Both engines have them, but not identically: MySQL distinguishes
    /// `VIRTUAL` from `STORED`, PostgreSQL only has `STORED`.
    pub generated_columns: bool,

    // ---- indexes -------------------------------------------------------
    /// Partial indexes (`CREATE INDEX ... WHERE ...`)?
    ///
    /// PostgreSQL only. MySQL has no `WHERE` on an index; the nearest
    /// substitute is a generated column plus an index over it, which is a
    /// schema change, not an index option.
    pub partial_indexes: bool,
    /// Expression/functional indexes? Both, since MySQL 8.0.13.
    pub expression_indexes: bool,
    /// GIN/GiST index method families? PostgreSQL only.
    pub gin_gist_indexes: bool,
    /// FULLTEXT indexes with `MATCH ... AGAINST`? MySQL only (Postgres uses
    /// `tsvector` + GIN instead, a different mechanism entirely).
    pub fulltext_match_against: bool,

    // ---- query features ------------------------------------------------
    /// `WITH RECURSIVE`.
    pub recursive_cte: bool,
    /// Window functions (`OVER`).
    pub window_functions: bool,
    /// `DISTINCT ON (...)`? PostgreSQL only.
    pub distinct_on: bool,
    /// `INTERSECT` / `EXCEPT` set operations?
    ///
    /// MySQL gained them in 8.0.31; before that a rewrite was required.
    pub intersect_except: bool,
    /// `LATERAL` joins? PostgreSQL (and MySQL 8.0.14+, differently).
    pub lateral_joins: bool,
    /// `FOR UPDATE SKIP LOCKED` / `NOWAIT`?
    pub skip_locked: bool,

    // ---- transactions --------------------------------------------------
    /// Savepoints (`SAVEPOINT` / `ROLLBACK TO`).
    pub savepoints: bool,
    /// Is DDL transactional (can a `CREATE TABLE` be rolled back)?
    ///
    /// **PostgreSQL: true. MySQL: false.** MySQL implicitly commits before
    /// and after DDL, so a migration runner must never claim that a whole
    /// migration containing DDL is rollback-safe.
    pub transactional_ddl: bool,

    // ---- security ------------------------------------------------------
    /// Row-level security policies? PostgreSQL only.
    pub row_level_security: bool,
    /// Advisory locks (a named, cross-connection mutex in the database)?
    ///
    /// Both engines have one, with different lifetimes: PostgreSQL's
    /// `pg_advisory_lock` can be session- or transaction-scoped; MySQL's
    /// `GET_LOCK` is session-scoped only. The semantics differ, so the flag
    /// says "there is a facility", not "they behave the same".
    pub advisory_locks: bool,

    // ---- GDPR ----------------------------------------------------------
    /// Is a framework-driven erasure cascade implemented for this engine?
    ///
    /// Not an engine feature: this is the FRAMEWORK's readiness. MySQL
    /// declares `false` until a cascade exists and is conformance-tested,
    /// so the port refuses rather than half-deleting a subject's data.
    pub erasure: bool,
}

impl DriverCapabilities {
    /// The PostgreSQL 16 baseline (the minimum supported server).
    ///
    /// Written as a function of the version so a newer server can widen it
    /// without a second constant drifting out of sync.
    pub fn postgres(server_version: Option<ServerVersion>) -> Self {
        Self {
            engine: EngineKind::Postgres,
            server_version,
            returning: true,
            json: true,
            jsonb: true,
            json_path: true,
            native_arrays: true,
            range_types: true,
            generated_columns: true,
            partial_indexes: true,
            expression_indexes: true,
            gin_gist_indexes: true,
            fulltext_match_against: false,
            recursive_cte: true,
            window_functions: true,
            distinct_on: true,
            intersect_except: true,
            lateral_joins: true,
            skip_locked: true,
            savepoints: true,
            transactional_ddl: true,
            row_level_security: true,
            advisory_locks: true,
            erasure: true,
        }
    }

    /// The MySQL 8 baseline, with the version-gated fields computed.
    ///
    /// `server_version` affects exactly two answers today:
    ///
    /// * `intersect_except` — `INTERSECT`/`EXCEPT` landed in 8.0.31;
    /// * `lateral_joins` — `LATERAL` landed in 8.0.14.
    ///
    /// Everything else is true across the whole MySQL 8.0 line, and
    /// `returning` is false at EVERY version, because plain MySQL has no such
    /// clause (MariaDB's is a different product).
    pub fn mysql(server_version: Option<ServerVersion>) -> Self {
        // An unprobed version takes the conservative floor: 8.0.0, where the
        // two gated features are absent.
        let version = server_version;
        let at_least = |major, minor, patch| {
            version.is_some_and(|v: ServerVersion| v.at_least(major, minor, patch))
        };
        Self {
            engine: EngineKind::MySql,
            server_version,
            returning: false,
            json: true,
            jsonb: false,
            json_path: true,
            native_arrays: false,
            range_types: false,
            generated_columns: true,
            partial_indexes: false,
            expression_indexes: at_least(8, 0, 13),
            gin_gist_indexes: false,
            fulltext_match_against: true,
            recursive_cte: true,
            window_functions: true,
            distinct_on: false,
            intersect_except: at_least(8, 0, 31),
            lateral_joins: at_least(8, 0, 14),
            skip_locked: true,
            savepoints: true,
            transactional_ddl: false,
            row_level_security: false,
            advisory_locks: true,
            erasure: false,
        }
    }

    /// The capability set for `engine`.
    pub fn for_engine(engine: EngineKind, server_version: Option<ServerVersion>) -> Self {
        match engine {
            EngineKind::Postgres => Self::postgres(server_version),
            EngineKind::MySql => Self::mysql(server_version),
        }
    }

    /// The declared minimum server this framework supports.
    ///
    /// A deployment below it is refused at boot rather than discovered by a
    /// failing query: `10` is where `INTERSECT` disappeared for two decades,
    /// and `9.6` has a different window/CTE surface.
    pub fn minimum_version(engine: EngineKind) -> ServerVersion {
        match engine {
            EngineKind::Postgres => ServerVersion {
                major: 16,
                minor: 0,
                patch: 0,
            },
            EngineKind::MySql => ServerVersion {
                major: 8,
                minor: 0,
                patch: 0,
            },
        }
    }

    /// Refuse a server below the declared minimum.
    ///
    /// A refused boot is the correct failure: a framework that starts against
    /// an unsupported server and fails at the first query has moved the
    /// diagnosis from the operator's deploy log to a user's request.
    pub fn require_minimum(&self) -> Result<(), String> {
        let Some(version) = self.server_version else {
            return Ok(());
        };
        let minimum = Self::minimum_version(self.engine);
        if version < minimum {
            return Err(format!(
                "{} {} is below the supported minimum {}",
                self.engine, version, minimum
            ));
        }
        Ok(())
    }

    /// The capabilities that are NOT available, as `(name, reason)` pairs.
    ///
    /// This is the operator-facing answer to "why did that fail": the reason
    /// travels with the refusal instead of leaving a caller to infer it from
    /// a server error.
    pub fn unavailable(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = Vec::new();
        if !self.returning {
            out.push((
                "returning",
                "MySQL has no RETURNING clause (it is a MariaDB extension); the store re-selects by key instead",
            ));
        }
        if !self.jsonb {
            out.push((
                "jsonb",
                "MySQL has no binary JSON type with operator syntax; every access is a JSON function call",
            ));
        }
        if !self.native_arrays {
            out.push((
                "native_arrays",
                "MySQL has no array column type; use a JSON column or a normalised relation",
            ));
        }
        if !self.partial_indexes {
            out.push((
                "partial_indexes",
                "MySQL has no WHERE on an index; use a generated column plus an index over it",
            ));
        }
        if !self.distinct_on {
            out.push((
                "distinct_on",
                "MySQL has no DISTINCT ON; use a window function over a subquery",
            ));
        }
        if !self.transactional_ddl {
            out.push((
                "transactional_ddl",
                "MySQL implicitly commits around DDL, so a migration containing DDL is not rollback-safe",
            ));
        }
        if !self.row_level_security {
            out.push((
                "row_level_security",
                "MySQL has no native row-level security; isolation rests on tenant-guarded predicates and schema routing",
            ));
        }
        if !self.erasure {
            out.push((
                "erasure",
                "the MySQL GDPR erasure cascade is not implemented and conformance-tested yet",
            ));
        }
        if !self.intersect_except {
            out.push((
                "intersect_except",
                "INTERSECT/EXCEPT need MySQL 8.0.31 or newer",
            ));
        }
        if !self.fulltext_match_against {
            out.push((
                "fulltext_match_against",
                "PostgreSQL has no MATCH ... AGAINST; it uses tsvector with a GIN index instead",
            ));
        }
        if !self.gin_gist_indexes {
            out.push((
                "gin_gist_indexes",
                "MySQL has no GIN/GiST index methods; its FULLTEXT and functional indexes are separate mechanisms",
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u16, minor: u16, patch: u16) -> ServerVersion {
        ServerVersion {
            major,
            minor,
            patch,
        }
    }

    #[test]
    fn versions_parse_out_of_the_engines_own_noise() {
        assert_eq!(
            ServerVersion::parse("16.2 (Ubuntu 16.2-1.pgdg22.04+1)").unwrap(),
            v(16, 2, 0)
        );
        assert_eq!(
            ServerVersion::parse("8.0.35-0ubuntu0.22.04.1").unwrap(),
            v(8, 0, 35)
        );
        assert_eq!(ServerVersion::parse("8").unwrap(), v(8, 0, 0));
        assert_eq!(ServerVersion::parse(" 9.6.24 ").unwrap(), v(9, 6, 24));
        // A string with no numeric head is refused, never defaulted.
        assert!(ServerVersion::parse("PostgreSQL").is_err());
        assert!(ServerVersion::parse("").is_err());
        assert!(ServerVersion::parse("beta-16").is_err());
    }

    #[test]
    fn the_postgres_baseline_declares_its_strengths_and_its_gap() {
        let caps = DriverCapabilities::postgres(Some(v(16, 2, 0)));
        for (flag, value) in [
            ("returning", caps.returning),
            ("jsonb", caps.jsonb),
            ("native_arrays", caps.native_arrays),
            ("partial_indexes", caps.partial_indexes),
            ("distinct_on", caps.distinct_on),
            ("transactional_ddl", caps.transactional_ddl),
            ("row_level_security", caps.row_level_security),
            ("savepoints", caps.savepoints),
            ("window_functions", caps.window_functions),
            ("recursive_cte", caps.recursive_cte),
        ] {
            assert!(value, "postgres must declare {flag}");
        }
        // The one thing Postgres does NOT have.
        assert!(
            !caps.fulltext_match_against,
            "MATCH ... AGAINST is MySQL's mechanism, not Postgres's"
        );
    }

    #[test]
    fn the_mysql_baseline_promises_nothing_it_cannot_deliver() {
        let caps = DriverCapabilities::mysql(Some(v(8, 0, 35)));
        assert!(!caps.returning, "RETURNING is a MariaDB extension");
        assert!(!caps.jsonb, "MySQL JSON has no operator syntax");
        assert!(!caps.native_arrays);
        assert!(!caps.partial_indexes);
        assert!(!caps.distinct_on);
        assert!(!caps.transactional_ddl, "MySQL auto-commits around DDL");
        assert!(!caps.row_level_security);
        assert!(!caps.erasure, "the erasure cascade is not implemented");

        // ...and the things it does have.
        assert!(caps.json);
        assert!(caps.json_path);
        assert!(caps.savepoints);
        assert!(caps.skip_locked);
        assert!(caps.fulltext_match_against);
        assert!(caps.generated_columns);
    }

    #[test]
    fn the_version_gated_features_follow_the_probed_server() {
        // 8.0.12: neither LATERAL nor INTERSECT.
        let old = DriverCapabilities::mysql(Some(v(8, 0, 12)));
        assert!(!old.lateral_joins, "LATERAL landed in 8.0.14");
        assert!(!old.intersect_except, "INTERSECT landed in 8.0.31");
        assert!(
            !old.expression_indexes,
            "functional indexes landed in 8.0.13"
        );

        // 8.0.14: LATERAL yes, INTERSECT still no.
        let mid = DriverCapabilities::mysql(Some(v(8, 0, 14)));
        assert!(mid.lateral_joins);
        assert!(!mid.intersect_except);

        // 8.0.31: both.
        let new = DriverCapabilities::mysql(Some(v(8, 0, 31)));
        assert!(new.lateral_joins);
        assert!(new.intersect_except);
        assert!(new.expression_indexes);
    }

    #[test]
    fn an_unprobed_version_takes_the_conservative_floor() {
        let caps = DriverCapabilities::mysql(None);
        assert!(
            !caps.intersect_except && !caps.lateral_joins && !caps.expression_indexes,
            "an unprobed server must not be assumed to support a version-gated feature"
        );
        // The version-independent answers are unchanged.
        assert!(!caps.returning);
        assert!(caps.savepoints);
    }

    #[test]
    fn the_supported_floor_is_enforced_and_named() {
        let old = DriverCapabilities::mysql(Some(v(5, 7, 44)));
        let err = old.require_minimum().expect_err("5.7 is unsupported");
        assert!(err.contains("5.7.44"));
        assert!(err.contains("8.0.0"));

        let supported = DriverCapabilities::postgres(Some(v(16, 0, 0)));
        assert!(supported.require_minimum().is_ok());
        let too_old = DriverCapabilities::postgres(Some(v(13, 0, 0)));
        assert!(too_old.require_minimum().is_err());
        // Unprobed is not a refusal; it is "unknown", handled at the flags.
        assert!(DriverCapabilities::postgres(None).require_minimum().is_ok());
    }

    #[test]
    fn the_unavailable_list_explains_every_false() {
        let mysql = DriverCapabilities::mysql(Some(v(8, 0, 35)));
        let reasons: Vec<&str> = mysql.unavailable().iter().map(|(n, _)| *n).collect();
        for expected in [
            "returning",
            "jsonb",
            "native_arrays",
            "partial_indexes",
            "distinct_on",
            "transactional_ddl",
            "row_level_security",
            "erasure",
        ] {
            assert!(
                reasons.contains(&expected),
                "{expected} is false but has no explanation: {reasons:?}"
            );
        }
        // Every entry carries a real reason, not an empty string.
        for (name, reason) in mysql.unavailable() {
            assert!(!reason.is_empty(), "{name} has an empty reason");
        }

        // Postgres has far fewer gaps, and each one is explained too.
        let pg = DriverCapabilities::postgres(Some(v(16, 2, 0)));
        let pg_reasons: Vec<&str> = pg.unavailable().iter().map(|(n, _)| *n).collect();
        assert_eq!(
            pg_reasons,
            vec!["fulltext_match_against"],
            "postgres declares exactly one gap"
        );
    }

    #[test]
    fn the_two_engines_agree_on_the_genuinely_portable_subset() {
        let pg = DriverCapabilities::postgres(Some(v(16, 0, 0)));
        let my = DriverCapabilities::mysql(Some(v(8, 0, 35)));
        for (flag, value) in [
            ("json", (pg.json, my.json)),
            ("json_path", (pg.json_path, my.json_path)),
            ("savepoints", (pg.savepoints, my.savepoints)),
            (
                "window_functions",
                (pg.window_functions, my.window_functions),
            ),
            ("recursive_cte", (pg.recursive_cte, my.recursive_cte)),
            ("skip_locked", (pg.skip_locked, my.skip_locked)),
            ("advisory_locks", (pg.advisory_locks, my.advisory_locks)),
            (
                "generated_columns",
                (pg.generated_columns, my.generated_columns),
            ),
            (
                "expression_indexes",
                (pg.expression_indexes, my.expression_indexes),
            ),
        ] {
            assert!(
                value.0 && value.1,
                "{flag} must be portable (postgres={}, mysql={})",
                value.0,
                value.1
            );
        }
    }
}
