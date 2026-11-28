-- KF-03: make the live lease an explicit persisted deadline so a fenced
-- heartbeat can extend it without mutating the historical claimed_at value.
ALTER TABLE jobs_queue
    ADD COLUMN IF NOT EXISTS lease_expires_at timestamptz;

-- Malformed running rows cannot be safely renewed or completed. Terminalize
-- them before enforcing the running/non-running lease-state invariant.
UPDATE jobs_queue
   SET status = 'dead',
       last_error = COALESCE(last_error, 'invalid running claim metadata during lease-expiry migration'),
       finished_at = now(),
       claimed_by = NULL,
       claimed_at = NULL
 WHERE status = 'running'
   AND (claimed_by IS NULL OR claimed_at IS NULL);

-- Preserve the existing fixed 900-second lease for already-running jobs.
UPDATE jobs_queue
   SET lease_expires_at = LEAST(claimed_at + INTERVAL '900 seconds', deadline)
 WHERE status = 'running'
   AND lease_expires_at IS NULL;

-- Non-running states must never retain an active claim lease.
UPDATE jobs_queue
   SET lease_expires_at = NULL
 WHERE status <> 'running'
   AND lease_expires_at IS NOT NULL;

ALTER TABLE jobs_queue
    ADD CONSTRAINT ck_jobs_queue_lease_state
    CHECK (
        (status = 'running' AND lease_expires_at IS NOT NULL AND lease_expires_at <= deadline)
        OR (status <> 'running' AND lease_expires_at IS NULL)
    ) NOT VALID;
ALTER TABLE jobs_queue VALIDATE CONSTRAINT ck_jobs_queue_lease_state;

CREATE INDEX IF NOT EXISTS ix_jobs_queue_running_lease_expiry
    ON jobs_queue (lease_expires_at, priority DESC, available_at, enqueued_at)
    WHERE status = 'running';
