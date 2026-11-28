-- Operational prerequisite: drain workers before removing lease expiry.
ALTER TABLE jobs_queue DROP INDEX ix_jobs_queue_running_lease_expiry;
ALTER TABLE jobs_queue DROP CHECK ck_jobs_queue_lease_state;
ALTER TABLE jobs_queue DROP COLUMN lease_expires_at;
