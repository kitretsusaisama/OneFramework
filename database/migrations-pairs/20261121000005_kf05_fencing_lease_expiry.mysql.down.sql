-- Disable KF05 fenced writers before removing their authoritative lease expiry.
ALTER TABLE keel_coordination_fence_counters DROP COLUMN lease_expires_at;
