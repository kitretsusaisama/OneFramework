-- MySQL 8.0.16+ CHECK constraint and monotonic claim generation column.
ALTER TABLE jobs_queue DROP CHECK ck_jobs_claim_generation_nonnegative;
ALTER TABLE jobs_queue DROP COLUMN claim_generation;
