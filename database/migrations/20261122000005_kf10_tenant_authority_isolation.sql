-- KF10: tenant database-principal binding, restrictive RLS, lifecycle ledger,
-- idempotency receipts and durable elevation audit.
-- The tenant GUC remains a transaction consistency hint; it is no longer the
-- source of database identity. Tenant rows are additionally bound to
-- session_user through a platform-maintained principal map.

-- The platform authority anchor is a reserved tenant row used only for
-- operator membership/snapshot hydration. It deliberately creates no principal,
-- membership, credential or grant: first-operator enrollment is a separate,
-- audited bootstrap operation and must never be fabricated by schema migration.
INSERT INTO tenants (id, slug, name, status, plan)
VALUES (
    '00000000-0000-0000-0000-000000000000'::uuid,
    'kelson-system',
    'Kelson Platform Authority Anchor',
    'active',
    'system'
)
ON CONFLICT (id) DO NOTHING;
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM tenants
        WHERE id = '00000000-0000-0000-0000-000000000000'::uuid
          AND slug = 'kelson-system'
          AND name = 'Kelson Platform Authority Anchor'
          AND status = 'active'
          AND plan = 'system'
    ) THEN
        RAISE EXCEPTION 'KF10 reserved system tenant anchor conflicts with an existing tenant row';
    END IF;
END $$;
ALTER TABLE tenants
    ADD CONSTRAINT ck_kelson_system_tenant_reserved CHECK (
        (id = '00000000-0000-0000-0000-000000000000'::uuid
            AND slug = 'kelson-system' AND plan = 'system')
        OR
        (id <> '00000000-0000-0000-0000-000000000000'::uuid
            AND slug <> 'kelson-system')
    );

CREATE TABLE IF NOT EXISTS kelson_tenant_db_principals (
    role_name   name PRIMARY KEY,
    tenant_id   uuid NOT NULL UNIQUE REFERENCES tenants(id) ON DELETE RESTRICT,
    created_at  timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz,
    CHECK (role_name::text ~ '^kelson_t_[0-9a-f]{32}$')
);

CREATE OR REPLACE FUNCTION kelson_session_tenant() RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT p.tenant_id
    FROM public.kelson_tenant_db_principals AS p
    WHERE p.role_name = session_user::name
      AND p.disabled_at IS NULL
$$;
ALTER FUNCTION kelson_session_tenant() OWNER TO kelson_owner;
REVOKE ALL ON FUNCTION kelson_session_tenant() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION kelson_session_tenant() TO kelson_tenant, kelson_platform;

ALTER TABLE kelson_tenant_db_principals ENABLE ROW LEVEL SECURITY;
ALTER TABLE kelson_tenant_db_principals FORCE ROW LEVEL SECURITY;
CREATE POLICY kf10_tenant_principal_owner ON kelson_tenant_db_principals
    FOR ALL USING (current_user = 'kelson_owner')
    WITH CHECK (current_user = 'kelson_owner');


-- Preserve pre-migration FORCE/ENABLE flags so rollback does not silently
-- weaken a table that was already FORCE ROW LEVEL SECURITY. Existing policy
-- definitions are not rewritten; KF10 adds separate restrictive policies.
CREATE TABLE kf10_rls_force_state (
    relation_name text PRIMARY KEY,
    was_enabled boolean NOT NULL,
    was_forced boolean NOT NULL
);
INSERT INTO kf10_rls_force_state (relation_name, was_enabled, was_forced)
SELECT format('%I.%I', n.nspname, c.relname), c.relrowsecurity, c.relforcerowsecurity
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p');
REVOKE ALL ON kf10_rls_force_state FROM PUBLIC, kelson_tenant, kelson_platform, kelson_report;

-- Record direct tenant-role grants before revoking broad historical access.
-- Rollback replays only grants that existed at migration time; it does not
-- grant tenant access to tables created after KF10.
CREATE TABLE kf10_tenant_acl_state (
    relation_name text NOT NULL,
    object_kind char(1) NOT NULL CHECK (object_kind IN ('T', 'S')),
    privilege_type text NOT NULL,
    is_grantable boolean NOT NULL,
    PRIMARY KEY (relation_name, object_kind, privilege_type)
);
INSERT INTO kf10_tenant_acl_state (relation_name, object_kind, privilege_type, is_grantable)
SELECT format('%I.%I', n.nspname, c.relname),
       CASE WHEN c.relkind = 'S' THEN 'S' ELSE 'T' END,
       acl.privilege_type, acl.is_grantable
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
CROSS JOIN LATERAL aclexplode(coalesce(
    c.relacl,
    acldefault(CASE WHEN c.relkind = 'S' THEN 'S'::"char" ELSE 'r'::"char" END, c.relowner)
)) AS acl
WHERE n.nspname = 'public'
  AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
  AND c.relname NOT IN ('kelson_tenant_db_principals', 'kf10_rls_force_state', 'kf10_tenant_acl_state')
  AND acl.grantee = (SELECT oid FROM pg_roles WHERE rolname = 'kelson_tenant');
REVOKE ALL ON kf10_tenant_acl_state FROM PUBLIC, kelson_tenant, kelson_platform, kelson_report;

-- Remove historical broad default-table grants from tenant runtime. Access
-- is re-granted below only to tables with an explicit tenant_id contract or
-- the narrow membership-owned identity tables protected by restrictive RLS.
REVOKE ALL PRIVILEGES ON ALL TABLES IN SCHEMA public FROM kelson_tenant;
REVOKE ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public FROM kelson_tenant;

-- Create a restrictive identity guard for EVERY table with tenant_id. The
-- restrictive policy intersects with legacy permissive policies, so a forged
-- `SET kelson.tenant_id` can never widen a tenant session beyond session_user.
DO $$
DECLARE r record;
BEGIN
    FOR r IN
        SELECT c.oid::regclass AS table_ref, n.nspname, c.relname
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        JOIN information_schema.columns col
          ON col.table_schema = n.nspname AND col.table_name = c.relname
        WHERE n.nspname = 'public'
          AND c.relkind IN ('r', 'p')
          AND col.column_name = 'tenant_id'
          AND c.relname <> 'kelson_tenant_db_principals'
    LOOP
        EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', r.table_ref);
        EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', r.table_ref);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_access ON %s', r.table_ref);
        EXECUTE format('DROP POLICY IF EXISTS kf10_tenant_identity_guard ON %s', r.table_ref);
        EXECUTE format(
            'CREATE POLICY kf10_tenant_access ON %s FOR ALL USING (tenant_id = public.kelson_session_tenant() OR current_user IN (''kelson_platform'', ''kelson_owner'')) WITH CHECK (tenant_id = public.kelson_session_tenant() OR current_user IN (''kelson_platform'', ''kelson_owner''))',
            r.table_ref
        );
        EXECUTE format(
            'CREATE POLICY kf10_tenant_identity_guard ON %s AS RESTRICTIVE FOR ALL USING (tenant_id = public.kelson_session_tenant() OR current_user IN (''kelson_platform'', ''kelson_owner'')) WITH CHECK (tenant_id = public.kelson_session_tenant() OR current_user IN (''kelson_platform'', ''kelson_owner''))',
            r.table_ref
        );
        EXECUTE format('DROP POLICY IF EXISTS kf10_owner_maintenance ON %s', r.table_ref);
        EXECUTE format(
            'CREATE POLICY kf10_owner_maintenance ON %s FOR ALL USING (current_user = ''kelson_owner'') WITH CHECK (current_user = ''kelson_owner'')',
            r.table_ref
        );
        EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON %s TO kelson_tenant', r.table_ref);
    END LOOP;
END $$;

-- `tenants` is the root registry and uses `id` rather than `tenant_id`.
-- It must not become a cross-tenant directory through default grants.
ALTER TABLE tenants ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenants FORCE ROW LEVEL SECURITY;
CREATE POLICY kf10_tenant_registry_access ON tenants FOR ALL
    USING (id = public.kelson_session_tenant() OR current_user IN ('kelson_platform', 'kelson_owner'))
    WITH CHECK (id = public.kelson_session_tenant() OR current_user IN ('kelson_platform', 'kelson_owner'));
CREATE POLICY kf10_tenant_registry_identity_guard ON tenants AS RESTRICTIVE FOR ALL
    USING (id = public.kelson_session_tenant() OR current_user IN ('kelson_platform', 'kelson_owner'))
    WITH CHECK (id = public.kelson_session_tenant() OR current_user IN ('kelson_platform', 'kelson_owner'));
CREATE POLICY kf10_tenant_registry_owner ON tenants FOR ALL
    USING (current_user = 'kelson_owner') WITH CHECK (current_user = 'kelson_owner');
GRANT SELECT ON tenants TO kelson_tenant;

-- Membership-owned identity rows have no tenant_id column. Resolve visibility
-- through the session-bound tenant, never through the mutable GUC.
CREATE POLICY kf10_tenant_identity_guard ON principals AS RESTRICTIVE FOR ALL
    USING (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = principals.id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'))
    WITH CHECK (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = principals.id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'));
CREATE POLICY kf10_tenant_identity_guard ON credentials AS RESTRICTIVE FOR ALL
    USING (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = credentials.principal_id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'))
    WITH CHECK (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = credentials.principal_id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'));
CREATE POLICY kf10_tenant_identity_guard ON sessions AS RESTRICTIVE FOR ALL
    USING (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = sessions.principal_id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'))
    WITH CHECK (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = sessions.principal_id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'));
CREATE POLICY kf10_tenant_identity_guard ON auth_tokens AS RESTRICTIVE FOR ALL
    USING (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = auth_tokens.principal_id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'))
    WITH CHECK (EXISTS (SELECT 1 FROM memberships m WHERE m.principal_id = auth_tokens.principal_id AND m.tenant_id = public.kelson_session_tenant()) OR current_user IN ('kelson_platform', 'kelson_owner'));
GRANT SELECT, INSERT, UPDATE, DELETE ON principals, credentials, sessions, auth_tokens TO kelson_tenant;

-- FORCE RLS on all previously RLS-enabled public tables and retain a narrow
-- migration-owner policy. Tables without a tenant or platform policy remain
-- default-deny for tenant connections.
DO $$
DECLARE r record;
BEGIN
    FOR r IN
        SELECT c.oid::regclass AS table_ref
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p') AND c.relrowsecurity
    LOOP
        EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', r.table_ref);
        EXECUTE format('DROP POLICY IF EXISTS kf10_owner_maintenance ON %s', r.table_ref);
        EXECUTE format('CREATE POLICY kf10_owner_maintenance ON %s FOR ALL USING (current_user = ''kelson_owner'') WITH CHECK (current_user = ''kelson_owner'')', r.table_ref);
    END LOOP;
END $$;

CREATE TABLE tenant_lifecycle_records (
    tenant_id          uuid PRIMARY KEY REFERENCES tenants(id) ON DELETE RESTRICT,
    organization_id    uuid NOT NULL,
    state              text NOT NULL CHECK (state IN ('requested','provisioning','active','suspended','quarantined','migrating','exporting','deleting','deleted','restoring','terminated')),
    state_data         jsonb NOT NULL CHECK (jsonb_typeof(state_data) IN ('object','string')),
    region             varchar(32) NOT NULL CHECK (region ~ '^[A-Za-z0-9_-]{1,32}$'),
    quota              jsonb NOT NULL CHECK (jsonb_typeof(quota) = 'object'),
    usage              jsonb NOT NULL CHECK (jsonb_typeof(usage) = 'object'),
    lifecycle_revision bigint NOT NULL DEFAULT 0 CHECK (lifecycle_revision >= 0),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT ck_tenant_lifecycle_state_payload CHECK (
        (state = 'requested' AND state_data = '"Requested"'::jsonb) OR
        (state = 'provisioning' AND state_data = '"Provisioning"'::jsonb) OR
        (state = 'active' AND state_data = '"Active"'::jsonb) OR
        (state = 'suspended' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Suspended' AND state_data = jsonb_build_object('Suspended', state_data -> 'Suspended') AND jsonb_typeof(state_data -> 'Suspended') = 'object') OR
        (state = 'quarantined' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Quarantined' AND state_data = jsonb_build_object('Quarantined', state_data -> 'Quarantined') AND jsonb_typeof(state_data -> 'Quarantined') = 'object') OR
        (state = 'migrating' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Migrating' AND state_data = jsonb_build_object('Migrating', state_data -> 'Migrating') AND jsonb_typeof(state_data -> 'Migrating') = 'object') OR
        (state = 'exporting' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Exporting' AND state_data = jsonb_build_object('Exporting', state_data -> 'Exporting') AND jsonb_typeof(state_data -> 'Exporting') = 'object') OR
        (state = 'deleting' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Deleting' AND state_data = jsonb_build_object('Deleting', state_data -> 'Deleting') AND jsonb_typeof(state_data -> 'Deleting') = 'object') OR
        (state = 'deleted' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Deleted' AND state_data = jsonb_build_object('Deleted', state_data -> 'Deleted') AND jsonb_typeof(state_data -> 'Deleted') = 'object') OR
        (state = 'restoring' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Restoring' AND state_data = jsonb_build_object('Restoring', state_data -> 'Restoring') AND jsonb_typeof(state_data -> 'Restoring') = 'object') OR
        (state = 'terminated' AND jsonb_typeof(state_data) = 'object' AND state_data ? 'Terminated' AND state_data = jsonb_build_object('Terminated', state_data -> 'Terminated') AND jsonb_typeof(state_data -> 'Terminated') = 'object')
    )
);

CREATE TABLE tenant_lifecycle_events (
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    revision           bigint NOT NULL CHECK (revision > 0),
    event_id            uuid NOT NULL UNIQUE,
    operation_key      varchar(128) NOT NULL CHECK (operation_key ~ '^[A-Za-z0-9._:-]{1,128}$'),
    actor_principal_id  uuid NOT NULL REFERENCES principals(id) ON DELETE RESTRICT,
    approver_principal_id uuid REFERENCES principals(id) ON DELETE RESTRICT,
    action              varchar(48) NOT NULL,
    from_state          text,
    to_state            text NOT NULL,
    reason              varchar(2048) NOT NULL CHECK (length(btrim(reason)) BETWEEN 8 AND 2048),
    previous_hash       bytea,
    event_hash          bytea NOT NULL CHECK (octet_length(event_hash) = 32),
    occurred_at         timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, revision),
    UNIQUE (tenant_id, operation_key),
    CHECK (previous_hash IS NULL OR octet_length(previous_hash) = 32),
    CHECK (
        (action = 'quarantine_release' AND approver_principal_id IS NOT NULL
            AND approver_principal_id <> actor_principal_id)
        OR (action <> 'quarantine_release' AND approver_principal_id IS NULL)
    )
);

CREATE TABLE tenant_lifecycle_idempotency (
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    operation_key  varchar(128) NOT NULL,
    request_hash   bytea NOT NULL CHECK (octet_length(request_hash) = 32),
    response       jsonb NOT NULL CHECK (jsonb_typeof(response) = 'object'),
    created_at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, operation_key)
);

ALTER TABLE elevation_leases
    ADD COLUMN revoked_at timestamptz,
    ADD COLUMN revoked_by uuid REFERENCES principals(id) ON DELETE RESTRICT,
    ADD COLUMN revocation_reason varchar(512),
    ADD CONSTRAINT ck_elevation_revocation_reason CHECK (revocation_reason IS NULL OR length(btrim(revocation_reason)) BETWEEN 1 AND 512),
    ADD CONSTRAINT ck_elevation_revocation_attribution CHECK ((revoked_at IS NULL AND revoked_by IS NULL AND revocation_reason IS NULL) OR (revoked_at IS NOT NULL AND revoked_by IS NOT NULL AND revocation_reason IS NOT NULL));

CREATE TABLE elevation_lease_events (
    lease_id            uuid NOT NULL REFERENCES elevation_leases(id) ON DELETE RESTRICT,
    event_id            uuid NOT NULL UNIQUE,
    target_tenant        uuid NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    actor_principal_id   uuid NOT NULL REFERENCES principals(id) ON DELETE RESTRICT,
    action               varchar(32) NOT NULL CHECK (action IN ('granted','revoked','expired')),
    reason               varchar(2048) NOT NULL CHECK (length(btrim(reason)) BETWEEN 8 AND 2048),
    operation_key        varchar(128) NOT NULL CHECK (operation_key ~ '^[A-Za-z0-9._:-]{1,128}$'),
    request_hash         bytea NOT NULL CHECK (octet_length(request_hash) = 32),
    occurred_at          timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (lease_id, event_id),
    UNIQUE (lease_id, operation_key)
);

-- Governance ledgers are platform-control-plane tables. Their policies are
-- explicit; tenant sessions do not get write access to lifecycle or elevation.
DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['tenant_lifecycle_records','tenant_lifecycle_events','tenant_lifecycle_idempotency','elevation_lease_events'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('CREATE POLICY kf10_platform_governance ON %I FOR ALL USING (current_user IN (''kelson_platform'', ''kelson_owner'')) WITH CHECK (current_user IN (''kelson_platform'', ''kelson_owner''))', t);
    END LOOP;
END $$;

CREATE OR REPLACE FUNCTION kf10_reject_ledger_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'KF10 governance ledgers are append-only';
END;
$$;
CREATE TRIGGER trg_tenant_lifecycle_events_immutable BEFORE UPDATE OR DELETE ON tenant_lifecycle_events
    FOR EACH ROW EXECUTE FUNCTION kf10_reject_ledger_mutation();
CREATE TRIGGER trg_tenant_lifecycle_idempotency_immutable BEFORE UPDATE OR DELETE ON tenant_lifecycle_idempotency
    FOR EACH ROW EXECUTE FUNCTION kf10_reject_ledger_mutation();
CREATE TRIGGER trg_elevation_lease_events_immutable BEFORE UPDATE OR DELETE ON elevation_lease_events
    FOR EACH ROW EXECUTE FUNCTION kf10_reject_ledger_mutation();

-- A lease may only receive one irreversible state change: revocation. All
-- grant fields are immutable after creation, and a revocation tombstone can
-- never be rewritten or cleared.
CREATE OR REPLACE FUNCTION kf10_guard_elevation_lease_update() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.id IS DISTINCT FROM OLD.id
       OR NEW.operator IS DISTINCT FROM OLD.operator
       OR NEW.target_tenant IS DISTINCT FROM OLD.target_tenant
       OR NEW.capability IS DISTINCT FROM OLD.capability
       OR NEW.scope_paths IS DISTINCT FROM OLD.scope_paths
       OR NEW.reason IS DISTINCT FROM OLD.reason
       OR NEW.approver IS DISTINCT FROM OLD.approver
       OR NEW.read_only IS DISTINCT FROM OLD.read_only
       OR NEW.granted_at IS DISTINCT FROM OLD.granted_at
       OR NEW.expires_at IS DISTINCT FROM OLD.expires_at THEN
        RAISE EXCEPTION 'elevation lease grant fields are immutable';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND (
        NEW.revoked_at IS DISTINCT FROM OLD.revoked_at
        OR NEW.revoked_by IS DISTINCT FROM OLD.revoked_by
        OR NEW.revocation_reason IS DISTINCT FROM OLD.revocation_reason
    ) THEN
        RAISE EXCEPTION 'elevation lease revocation is permanent';
    END IF;
    IF OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL
       AND (NEW.revoked_by IS NULL OR NEW.revocation_reason IS NULL
            OR length(btrim(NEW.revocation_reason)) NOT BETWEEN 1 AND 512) THEN
        RAISE EXCEPTION 'elevation lease revocation requires actor and reason';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_elevation_lease_revocation_guard BEFORE UPDATE ON elevation_leases
    FOR EACH ROW EXECUTE FUNCTION kf10_guard_elevation_lease_update();

CREATE INDEX ix_tenant_lifecycle_events_tenant_time ON tenant_lifecycle_events (tenant_id, occurred_at DESC);
CREATE INDEX ix_elevation_lease_events_tenant_time ON elevation_lease_events (target_tenant, occurred_at DESC);
