DROP TRIGGER IF EXISTS trg_elevation_lease_revocation_guard;
DROP TRIGGER IF EXISTS trg_tenant_lifecycle_idempotency_no_delete;
DROP TRIGGER IF EXISTS trg_tenant_lifecycle_idempotency_no_update;
DROP TRIGGER IF EXISTS trg_elevation_lease_events_no_delete;
DROP TRIGGER IF EXISTS trg_elevation_lease_events_no_update;
DROP TRIGGER IF EXISTS trg_tenant_db_binding_events_no_delete;
DROP TRIGGER IF EXISTS trg_tenant_db_binding_events_no_update;
DROP TRIGGER IF EXISTS trg_tenant_lifecycle_events_no_delete;
DROP TRIGGER IF EXISTS trg_tenant_lifecycle_events_no_update;
DROP TABLE IF EXISTS elevation_lease_events;
ALTER TABLE elevation_leases
    DROP CHECK ck_elevation_lease_revocation_attribution,
    DROP CHECK ck_elevation_lease_revocation_reason,
    DROP FOREIGN KEY fk_elevation_lease_revoked_by,
    DROP COLUMN revocation_reason,
    DROP COLUMN revoked_by,
    DROP COLUMN revoked_at;
DROP TABLE IF EXISTS tenant_db_binding_events;
DROP TABLE IF EXISTS tenant_lifecycle_idempotency;
DROP TABLE IF EXISTS tenant_lifecycle_events;
DROP TABLE IF EXISTS tenant_lifecycle_records;
DROP TABLE IF EXISTS tenant_db_bindings;

-- Removing the anchor is allowed only when no operator membership or other
-- FK-backed tenant record references it. A populated authority is not erased.
ALTER TABLE tenants DROP CHECK ck_kelson_system_tenant_reserved;
DELETE FROM tenants
WHERE id = UNHEX('00000000000000000000000000000000')
  AND slug = 'kelson-system';
