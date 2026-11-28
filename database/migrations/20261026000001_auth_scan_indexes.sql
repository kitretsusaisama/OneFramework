-- MNC-014 (S2 performance): the auth plane's per-request lookups were seq scans.
--
-- The register names `sessions`; the live tables the middleware actually hits
-- are `credentials` (every sign-in runs
-- `SELECT * FROM credentials WHERE principal_id = $1 AND kind = 'password_argon2'`)
-- and `http_sessions` (every identity wipe runs
-- `DELETE FROM http_sessions WHERE principal_id = $1`, and the sweeper filters
-- on created_at/last_seen). Both sets ship here: the three indexes the finding
-- names, plus the two the live session table needs to make those statements
-- index scans.
--
-- `ix_http_sessions_last_seen` already exists from 20260822000001; the sweep's
-- `OR created_at < $1` branch could not use it, so created_at gets its own.
CREATE INDEX IF NOT EXISTS ix_credentials_principal ON credentials (principal_id);
CREATE INDEX IF NOT EXISTS ix_sessions_principal ON sessions (principal_id);
CREATE INDEX IF NOT EXISTS ix_sessions_expires_at ON sessions (expires_at);
CREATE INDEX IF NOT EXISTS ix_http_sessions_principal ON http_sessions (principal_id);
CREATE INDEX IF NOT EXISTS ix_http_sessions_created_at ON http_sessions (created_at);
