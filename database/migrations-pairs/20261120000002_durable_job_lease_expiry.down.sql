-- Operational rollback prerequisite: drain all workers before applying this
-- migration. Downgrading removes independently renewed expiries and restores
-- the old claimed_at-derived fixed lease semantics.
DROP INDEX IF EXISTS ix_jobs_queue_running_lease_expiry;
ALTER TABLE jobs_queue DROP CONSTRAINT IF EXISTS ck_jobs_queue_lease_state;
ALTER TABLE jobs_queue DROP COLUMN IF EXISTS lease_expires_at;
