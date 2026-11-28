-- KF10 rollback. This migration is security-sensitive; do not run while tenant
-- sessions still depend on session_user principal binding or lifecycle ledgers.
DROP TRIGGER IF EXISTS trg_elevation_lease_revocation_guard ON elevation_leases;
DROP FUNCTION IF EXISTS kf10_guard_elevation_lease_update();
DROP TRIGGER IF EXISTS trg_elevation_lease_events_immutable ON elevation_lease_events;
DROP TRIGGER IF EXISTS trg_tenant_lifecycle_idempotency_immutable ON tenant_lifecycle_idempotency;
DROP TRIGGER IF EXISTS trg_tenant_lifecycle_events_immutable ON tenant_lifecycle_events;
DROP FUNCTION IF EXISTS kf10_reject_ledger_mutation();
DROP TABLE IF EXISTS elevation_lease_events;
ALTER TABLE elevation_leases
    DROP CONSTRAINT IF EXISTS ck_elevation_revocation_attribution,
    DROP CONSTRAINT IF EXISTS ck_elevation_revocation_reason,
    DROP COLUMN IF EXISTS revocation_reason,
    DROP COLUMN IF EXISTS revoked_by,
    DROP COLUMN IF EXISTS revoked_at;
DROP TABLE IF EXISTS tenant_lifecycle_idempotency;
DROP TABLE IF EXISTS tenant_lifecycle_events;
DROP TABLE IF EXISTS tenant_lifecycle_records;
-- Remove KF10 policies and restore the exact pre-migration RLS enable/FORCE
-- flags. Existing legacy policy definitions remain intact. Before rollback,
-- operators must route workloads away from per-tenant logins and restore any
-- external role definitions changed by roles.sql.
DO $$
DECLARE r record;
BEGIN
    FOR r IN SELECT relation_name, was_enabled, was_forced FROM kf10_rls_force_state LOOP
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_access ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_identity_guard ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_owner_maintenance ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_platform_governance ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_registry_access ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_registry_identity_guard ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_registry_owner ON %s', r.relation_name::regclass);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_principal_owner ON %s', r.relation_name::regclass);
        IF r.was_enabled THEN
            EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', r.relation_name::regclass);
        ELSE
            EXECUTE format('ALTER TABLE %s DISABLE ROW LEVEL SECURITY', r.relation_name::regclass);
        END IF;
        IF r.was_forced THEN
            EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', r.relation_name::regclass);
        ELSE
            EXECUTE format('ALTER TABLE %s NO FORCE ROW LEVEL SECURITY', r.relation_name::regclass);
        END IF;
    END LOOP;
END $$;
DROP FUNCTION IF EXISTS kelson_session_tenant();
DROP TABLE IF EXISTS kelson_tenant_db_principals;
DROP TABLE IF EXISTS kf10_rls_force_state;
-- Restore only the exact direct privileges held by kelson_tenant before KF10.
DO $$
DECLARE r record;
BEGIN
    FOR r IN SELECT relation_name, object_kind, privilege_type, is_grantable FROM kf10_tenant_acl_state LOOP
        IF r.object_kind = 'S' THEN
            EXECUTE format('GRANT %s ON SEQUENCE %s TO kelson_tenant%s',
                r.privilege_type, r.relation_name::regclass,
                CASE WHEN r.is_grantable THEN ' WITH GRANT OPTION' ELSE '' END);
        ELSE
            EXECUTE format('GRANT %s ON TABLE %s TO kelson_tenant%s',
                r.privilege_type, r.relation_name::regclass,
                CASE WHEN r.is_grantable THEN ' WITH GRANT OPTION' ELSE '' END);
        END IF;
    END LOOP;
END $$;
DROP TABLE IF EXISTS kf10_tenant_acl_state;

-- Remove the anchor only when no platform operator membership or other FK-backed
-- tenant record references it. A populated platform authority is not silently
-- erased by rolling back KF10.
ALTER TABLE tenants DROP CONSTRAINT IF EXISTS ck_kelson_system_tenant_reserved;
DELETE FROM tenants
WHERE id = '00000000-0000-0000-0000-000000000000'::uuid
  AND slug = 'kelson-system';
