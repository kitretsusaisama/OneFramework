-- Downgrade removes lease expiry enforcement. This is operationally unsafe
-- while KF05 fenced writers are active; disable those writers before rollback.
ALTER TABLE eghil_coordination_fence_counters
    DROP COLUMN IF EXISTS lease_expires_at;
