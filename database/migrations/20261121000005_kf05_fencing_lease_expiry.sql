-- KF05 CONT-02 correction: turn monotonic counters into authoritative leases.
-- Existing rows are expired at migration time: pre-upgrade counter-only tokens
-- must not retain write authority after the schema cutover.
ALTER TABLE eghil_coordination_fence_counters
    ADD COLUMN IF NOT EXISTS lease_expires_at TIMESTAMPTZ;

UPDATE eghil_coordination_fence_counters
SET lease_expires_at = clock_timestamp()
WHERE lease_expires_at IS NULL;

ALTER TABLE eghil_coordination_fence_counters
    ALTER COLUMN lease_expires_at SET NOT NULL;
