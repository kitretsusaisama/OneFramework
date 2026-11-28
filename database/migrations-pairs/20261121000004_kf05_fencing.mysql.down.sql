-- Reversing the fencing authority is unsafe while fenced writers are active.
DROP TABLE IF EXISTS keel_resource_fences;
DROP TABLE IF EXISTS keel_coordination_fence_counters;
