-- Requires MySQL >= 8.0.16 so CHECK constraints are enforced.
-- KF-03: persisted lease expiry for fenced heartbeat and renewal.
ALTER TABLE jobs_queue
    ADD COLUMN lease_expires_at DATETIME(6) NULL;

-- Invalid running rows cannot be safely renewed or completed. Terminalize
-- before adding the state check.
UPDATE jobs_queue
   SET status = 'dead',
       last_error = COALESCE(last_error, 'invalid running claim metadata during lease-expiry migration'),
       finished_at = UTC_TIMESTAMP(6),
       claimed_by = NULL,
       claimed_at = NULL
 WHERE status = 'running'
   AND (claimed_by IS NULL OR claimed_at IS NULL);

-- Backfill the prior fixed lease for currently-running jobs.
UPDATE jobs_queue
   SET lease_expires_at = LEAST(DATE_ADD(claimed_at, INTERVAL 900 SECOND), deadline)
 WHERE status = 'running'
   AND lease_expires_at IS NULL;

UPDATE jobs_queue
   SET lease_expires_at = NULL
 WHERE status <> 'running'
   AND lease_expires_at IS NOT NULL;

ALTER TABLE jobs_queue
    ADD CONSTRAINT ck_jobs_queue_lease_state
    CHECK (
        (status = 'running' AND lease_expires_at IS NOT NULL AND lease_expires_at <= deadline)
        OR (status <> 'running' AND lease_expires_at IS NULL)
    );

CREATE INDEX ix_jobs_queue_running_lease_expiry
    ON jobs_queue (status, lease_expires_at, priority, available_at, enqueued_at);
