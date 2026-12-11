-- Reversible teardown for KF05 durable fencing primitives.
DROP POLICY IF EXISTS tenant_or_platform_resource_fences ON eghil_resource_fences;
DROP POLICY IF EXISTS tenant_or_platform_fence_counters ON eghil_coordination_fence_counters;
DROP TABLE IF EXISTS eghil_resource_fences;
DROP TABLE IF EXISTS eghil_coordination_fence_counters;
