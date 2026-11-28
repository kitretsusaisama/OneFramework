-- Separate monotonically increasing claim epoch from retry attempt.
-- Admission deferrals may refund `attempt`; they must never refund this fence.
ALTER TABLE jobs_queue
    ADD COLUMN IF NOT EXISTS claim_generation bigint NOT NULL DEFAULT 0;

ALTER TABLE jobs_queue
    ADD CONSTRAINT ck_jobs_claim_generation_nonnegative
    CHECK (claim_generation >= 0) NOT VALID;
ALTER TABLE jobs_queue VALIDATE CONSTRAINT ck_jobs_claim_generation_nonnegative;
