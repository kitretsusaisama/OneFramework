-- Reversible teardown for KF17 runtime activation authority.
DROP TRIGGER IF EXISTS trg_kf17_runtime_activation_events_no_update;
DROP TRIGGER IF EXISTS trg_kf17_runtime_activation_events_no_delete;
DROP TABLE IF EXISTS eghil_runtime_activation_events;
DROP TABLE IF EXISTS eghil_runtime_activation_heads;
