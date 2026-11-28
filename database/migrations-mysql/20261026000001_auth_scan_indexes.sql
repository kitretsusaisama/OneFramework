-- MySQL 8 dialect twin of database/migrations/20261026000001_auth_scan_indexes.sql.
-- MNC-014 (S2 performance), with the MNC-017 idempotency posture.
--
-- What is ACTUALLY missing here differs from what the register names, and the
-- difference is the engine: InnoDB refuses a foreign key whose child column is
-- unindexed, so it auto-created a supporting index for `credentials`,
-- `sessions` and `http_sessions` when 20260819000001/20260822000001 defined
-- those keys. `SELECT * FROM credentials WHERE principal_id = ?` (every
-- sign-in) and `DELETE FROM http_sessions WHERE principal_id = ?` (every
-- identity wipe) are already index scans on MySQL, and adding a second
-- identical index would only tax every write. PostgreSQL does NOT do this, so
-- the same three indexes are real gaps there and ship in the pg twin.
--
-- The two columns no foreign key can index are the sweep's bounds, and both
-- engines genuinely lack them:
--   * `sessions.expires_at`      — the legacy identity-session expiry scan
--   * `http_sessions.created_at` — the sweeper's absolute-age branch
--     (`OR created_at < $n`, which `ix_http_sessions_last_seen` cannot serve)
--
-- MNC-017: MySQL 8 has no CREATE INDEX IF NOT EXISTS and DDL auto-commits, so
-- a run that dies between two statements bricks the retry with error 1061.
-- Every statement here is existence-guarded and executed through PREPARE, so
-- re-applying the file is a NO-OP rather than an error. `information_schema`
-- is read with DATABASE(), so the guard follows the connection's schema.
SET @ddl := IF((SELECT COUNT(*) FROM information_schema.statistics
                WHERE table_schema = DATABASE() AND table_name = 'sessions'
                  AND index_name = 'ix_sessions_expires_at') = 0,
               'CREATE INDEX ix_sessions_expires_at ON sessions (expires_at)',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IF((SELECT COUNT(*) FROM information_schema.statistics
                WHERE table_schema = DATABASE() AND table_name = 'http_sessions'
                  AND index_name = 'ix_http_sessions_created_at') = 0,
               'CREATE INDEX ix_http_sessions_created_at ON http_sessions (created_at)',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
