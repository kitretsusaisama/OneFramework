-- KF05 CONT-02 correction: durable fencing counter rows now own lease expiry.
-- Existing counter-only rows are expired at migration time; their old tokens
-- are no longer authorized after this migration.
ALTER TABLE eghil_coordination_fence_counters
    ADD COLUMN lease_expires_at DATETIME(6) NULL;

UPDATE eghil_coordination_fence_counters
SET lease_expires_at = UTC_TIMESTAMP(6)
WHERE lease_expires_at IS NULL;

ALTER TABLE eghil_coordination_fence_counters
    MODIFY COLUMN lease_expires_at DATETIME(6) NOT NULL;
