-- KF-06 CONT-04-02: queue-qualified indexes for the workflow-only durable job
-- claim path. Query-plan validation on supported PostgreSQL versions remains
-- part of native database qualification.
CREATE INDEX IF NOT EXISTS ix_jobs_queue_name_claimable
    ON jobs_queue (queue, status, priority DESC, available_at, enqueued_at);

CREATE INDEX IF NOT EXISTS ix_jobs_queue_name_lease_expiry
    ON jobs_queue (queue, lease_expires_at, priority DESC, enqueued_at)
    WHERE status = 'running';

CREATE INDEX IF NOT EXISTS ix_jobs_queue_name_deadline
    ON jobs_queue (queue, status, deadline);
