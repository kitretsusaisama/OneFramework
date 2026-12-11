-- The platform DML grants on the pre-existing KF05 fencing tables are intentionally
-- retained: they correct the KF05 runtime-role contract and are used by other
-- platform fencing consumers even when the KF17 activation tables are removed.
-- Reversible teardown for KF17 runtime activation authority.
DROP TABLE IF EXISTS eghil_runtime_activation_events;
DROP FUNCTION IF EXISTS kf17_reject_runtime_activation_event_mutation();
DROP TABLE IF EXISTS eghil_runtime_activation_heads;
