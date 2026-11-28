-- KF-06 CONT-04-02: queue-qualified indexes for workflow-only durable claims.
-- MySQL has no partial indexes, so the lease index includes the status column.
CREATE INDEX ix_jobs_queue_name_claimable
    ON jobs_queue (queue, status, priority DESC, available_at, enqueued_at);

CREATE INDEX ix_jobs_queue_name_lease_expiry
    ON jobs_queue (queue, status, lease_expires_at, priority DESC, enqueued_at);

CREATE INDEX ix_jobs_queue_name_deadline
    ON jobs_queue (queue, status, deadline);
