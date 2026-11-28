ALTER TABLE jobs_queue DROP CONSTRAINT IF EXISTS ck_jobs_claim_generation_nonnegative;
ALTER TABLE jobs_queue DROP COLUMN IF EXISTS claim_generation;
