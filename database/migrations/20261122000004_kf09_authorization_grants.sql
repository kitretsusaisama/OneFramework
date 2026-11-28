-- KF09: tenant-scoped authorization roles and membership grants.
-- Existing capability_grants remain the direct-grant source; this migration
-- adds lifecycle metadata and role-based grant paths without copying the
-- global module capability catalogue into principal snapshots.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM capability_grants cg
        LEFT JOIN memberships m ON m.id = cg.membership_id AND m.tenant_id = cg.tenant_id
        WHERE m.id IS NULL
    ) THEN
        RAISE EXCEPTION 'KF09 authorization migration refused: capability_grants contains cross-tenant or orphan membership rows';
    END IF;
END;
$$;

ALTER TABLE memberships
    ADD CONSTRAINT uq_memberships_tenant_id_id UNIQUE (tenant_id, id);

ALTER TABLE capability_grants
    ADD COLUMN granted_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    ADD COLUMN granted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ADD COLUMN expires_at TIMESTAMPTZ,
    ADD COLUMN revoked_at TIMESTAMPTZ,
    ADD COLUMN revoked_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    ADD COLUMN revocation_reason VARCHAR(512),
    ADD CONSTRAINT ck_capability_grants_revocation_reason CHECK (revocation_reason IS NULL OR (length(btrim(revocation_reason)) BETWEEN 1 AND 512)),
    ADD CONSTRAINT fk_capability_grants_tenant_membership
        FOREIGN KEY (tenant_id, membership_id)
        REFERENCES memberships (tenant_id, id) ON DELETE RESTRICT,
    ADD CONSTRAINT ck_capability_grants_expiry
        CHECK (expires_at IS NULL OR expires_at > granted_at),
    ADD CONSTRAINT ck_capability_grants_revocation
        CHECK (revoked_at IS NULL OR revoked_at >= granted_at);
CREATE INDEX ix_capability_grants_active_membership
    ON capability_grants (tenant_id, membership_id, capability)
    WHERE revoked_at IS NULL;
CREATE INDEX ix_capability_grants_expiry
    ON capability_grants (expires_at)
    WHERE revoked_at IS NULL AND expires_at IS NOT NULL;

CREATE TABLE authorization_roles (
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    id UUID NOT NULL,
    role_key VARCHAR(96) COLLATE "C" NOT NULL,
    display_name VARCHAR(160) NOT NULL,
    created_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    updated_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, role_key),
    CONSTRAINT ck_authorization_role_key
        CHECK (role_key ~ '^[a-z][a-z0-9_-]{0,95}$'),
    CONSTRAINT ck_authorization_role_name
        CHECK (length(btrim(display_name)) BETWEEN 1 AND 160),
    CONSTRAINT ck_authorization_role_timestamps CHECK (updated_at >= created_at)
);
CREATE INDEX ix_authorization_roles_active
    ON authorization_roles (tenant_id, role_key) WHERE is_active;
CREATE OR REPLACE FUNCTION kf09_guard_authorization_role_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF ROW(NEW.tenant_id, NEW.id, NEW.role_key, NEW.display_name, NEW.created_by, NEW.created_at)
       IS DISTINCT FROM ROW(OLD.tenant_id, OLD.id, OLD.role_key, OLD.display_name, OLD.created_by, OLD.created_at) THEN
        RAISE EXCEPTION 'authorization role identity is immutable' USING ERRCODE = '55000';
    END IF;
    IF NEW.is_active IS DISTINCT FROM OLD.is_active THEN
        IF NEW.updated_by IS NULL THEN
            RAISE EXCEPTION 'authorization role state changes require an actor' USING ERRCODE = '55000';
        END IF;
    ELSIF NEW.updated_by IS DISTINCT FROM OLD.updated_by THEN
        RAISE EXCEPTION 'authorization role actor may change only with an active-state transition' USING ERRCODE = '55000';
    END IF;
    IF NEW.updated_at < OLD.updated_at THEN
        RAISE EXCEPTION 'authorization role update timestamp cannot regress' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_authorization_roles_immutable BEFORE UPDATE ON authorization_roles
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_authorization_role_mutation();

CREATE TABLE authorization_role_capabilities (
    tenant_id UUID NOT NULL,
    id UUID NOT NULL,
    role_id UUID NOT NULL,
    capability VARCHAR(128) COLLATE "C" NOT NULL,
    granted_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    conditions JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    revoked_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    revocation_reason VARCHAR(512),
    PRIMARY KEY (tenant_id, id),
    CONSTRAINT fk_role_capability_role FOREIGN KEY (tenant_id, role_id)
        REFERENCES authorization_roles (tenant_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_role_capability_name
        CHECK (capability ~ '^[a-z][a-z0-9._:-]{0,127}$' AND position('.' in capability) > 0),
    CONSTRAINT ck_role_capability_conditions CHECK (jsonb_typeof(conditions) = 'array'),
    CONSTRAINT ck_role_capability_revocation CHECK (revoked_at IS NULL OR revoked_at >= created_at),
    CONSTRAINT ck_role_capability_revocation_reason CHECK (revocation_reason IS NULL OR (length(btrim(revocation_reason)) BETWEEN 1 AND 512))
);
CREATE UNIQUE INDEX uq_authorization_role_capability_active
    ON authorization_role_capabilities (tenant_id, role_id, capability)
    WHERE revoked_at IS NULL;
CREATE INDEX ix_authorization_role_capabilities_role
    ON authorization_role_capabilities (tenant_id, role_id) WHERE revoked_at IS NULL;

CREATE TABLE membership_role_assignments (
    tenant_id UUID NOT NULL,
    id UUID NOT NULL,
    membership_id UUID NOT NULL,
    role_id UUID NOT NULL,
    assigned_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    assigned_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ,
    revoked_by UUID REFERENCES principals(id) ON DELETE RESTRICT,
    revocation_reason VARCHAR(512),
    PRIMARY KEY (tenant_id, id),
    CONSTRAINT fk_membership_role_membership FOREIGN KEY (tenant_id, membership_id)
        REFERENCES memberships (tenant_id, id) ON DELETE RESTRICT,
    CONSTRAINT fk_membership_role_role FOREIGN KEY (tenant_id, role_id)
        REFERENCES authorization_roles (tenant_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_membership_role_expiry CHECK (expires_at IS NULL OR expires_at > assigned_at),
    CONSTRAINT ck_membership_role_revocation CHECK (revoked_at IS NULL OR revoked_at >= assigned_at),
    CONSTRAINT ck_membership_role_revocation_reason CHECK (revocation_reason IS NULL OR (length(btrim(revocation_reason)) BETWEEN 1 AND 512))
);
CREATE UNIQUE INDEX uq_membership_role_assignment_active
    ON membership_role_assignments (tenant_id, membership_id, role_id)
    WHERE revoked_at IS NULL;
CREATE INDEX ix_membership_role_assignments_membership
    ON membership_role_assignments (tenant_id, membership_id, expires_at)
    WHERE revoked_at IS NULL;

-- Append-only security audit for every authorization mutation. The digest
-- commits to canonical event data while the grant rows retain the exact state.
CREATE TABLE authorization_audit_events (
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    event_id UUID NOT NULL,
    actor_id UUID NOT NULL REFERENCES principals(id) ON DELETE RESTRICT,
    action VARCHAR(64) COLLATE "C" NOT NULL,
    subject_type VARCHAR(64) COLLATE "C" NOT NULL,
    subject_id UUID NOT NULL,
    payload_sha256 BYTEA NOT NULL CHECK (octet_length(payload_sha256) = 32),
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata) = 'object'),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (tenant_id, event_id),
    CONSTRAINT ck_authorization_audit_action CHECK (action ~ '^[a-z][a-z0-9_.-]{0,63}$'),
    CONSTRAINT ck_authorization_audit_subject CHECK (subject_type ~ '^[a-z][a-z0-9_.-]{0,63}$')
);
CREATE INDEX ix_authorization_audit_subject
    ON authorization_audit_events (tenant_id, subject_type, subject_id, occurred_at DESC);

CREATE OR REPLACE FUNCTION kf09_validate_authorization_audit_actor() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM memberships
        WHERE tenant_id = NEW.tenant_id
          AND principal_id = NEW.actor_id
          AND status = 'active'
    ) THEN
        RAISE EXCEPTION 'authorization audit actor must be an active tenant member' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_authorization_audit_actor BEFORE INSERT ON authorization_audit_events
    FOR EACH ROW EXECUTE FUNCTION kf09_validate_authorization_audit_actor();

-- RLS is the final containment layer; adapter code also predicates every query
-- by tenant_id and sets the transaction-local tenant GUC.
ALTER TABLE authorization_roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE authorization_roles FORCE ROW LEVEL SECURITY;
CREATE POLICY authorization_roles_tenant_isolation ON authorization_roles
    FOR ALL USING (tenant_id = kelson_current_tenant())
    WITH CHECK (tenant_id = kelson_current_tenant());
ALTER TABLE authorization_role_capabilities ENABLE ROW LEVEL SECURITY;
ALTER TABLE authorization_role_capabilities FORCE ROW LEVEL SECURITY;
CREATE POLICY authorization_role_capabilities_tenant_isolation ON authorization_role_capabilities
    FOR ALL USING (tenant_id = kelson_current_tenant())
    WITH CHECK (tenant_id = kelson_current_tenant());
ALTER TABLE membership_role_assignments ENABLE ROW LEVEL SECURITY;
ALTER TABLE membership_role_assignments FORCE ROW LEVEL SECURITY;
CREATE POLICY membership_role_assignments_tenant_isolation ON membership_role_assignments
    FOR ALL USING (tenant_id = kelson_current_tenant())
    WITH CHECK (tenant_id = kelson_current_tenant());
ALTER TABLE authorization_audit_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE authorization_audit_events FORCE ROW LEVEL SECURITY;
CREATE POLICY authorization_audit_events_tenant_isolation ON authorization_audit_events
    FOR ALL USING (tenant_id = kelson_current_tenant())
    WITH CHECK (tenant_id = kelson_current_tenant());

-- Direct grants, role capability grants and role assignments are immutable
-- except for one-way revocation tombstones. No application hard-delete path.
CREATE OR REPLACE FUNCTION kf09_guard_capability_grant_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF ROW(NEW.id, NEW.tenant_id, NEW.membership_id, NEW.capability, NEW.conditions, NEW.granted_by, NEW.granted_at, NEW.expires_at)
       IS DISTINCT FROM
       ROW(OLD.id, OLD.tenant_id, OLD.membership_id, OLD.capability, OLD.conditions, OLD.granted_by, OLD.granted_at, OLD.expires_at) THEN
        RAISE EXCEPTION 'capability grant is immutable' USING ERRCODE = '55000';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND NEW.revoked_at IS DISTINCT FROM OLD.revoked_at THEN
        RAISE EXCEPTION 'capability grant revocation is permanent' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_capability_grants_immutable BEFORE UPDATE ON capability_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_capability_grant_mutation();
CREATE OR REPLACE FUNCTION kf09_reject_capability_grant_delete() RETURNS trigger
LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'capability grants are retained tombstones' USING ERRCODE = '55000'; END; $$;
CREATE TRIGGER trg_capability_grants_no_delete BEFORE DELETE ON capability_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_reject_capability_grant_delete();

CREATE OR REPLACE FUNCTION kf09_guard_role_capability_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF ROW(NEW.tenant_id, NEW.id, NEW.role_id, NEW.capability, NEW.granted_by, NEW.conditions, NEW.created_at)
       IS DISTINCT FROM ROW(OLD.tenant_id, OLD.id, OLD.role_id, OLD.capability, OLD.granted_by, OLD.conditions, OLD.created_at) THEN
        RAISE EXCEPTION 'role capability grant is immutable' USING ERRCODE = '55000';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND NEW.revoked_at IS DISTINCT FROM OLD.revoked_at THEN
        RAISE EXCEPTION 'role capability revocation is permanent' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_role_capabilities_immutable BEFORE UPDATE ON authorization_role_capabilities
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_role_capability_mutation();
CREATE OR REPLACE FUNCTION kf09_reject_role_capability_delete() RETURNS trigger
LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'role capability grants are retained tombstones' USING ERRCODE = '55000'; END; $$;
CREATE TRIGGER trg_role_capabilities_no_delete BEFORE DELETE ON authorization_role_capabilities
    FOR EACH ROW EXECUTE FUNCTION kf09_reject_role_capability_delete();

CREATE OR REPLACE FUNCTION kf09_guard_role_assignment_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF ROW(NEW.tenant_id, NEW.id, NEW.membership_id, NEW.role_id, NEW.assigned_by, NEW.assigned_at, NEW.expires_at)
       IS DISTINCT FROM ROW(OLD.tenant_id, OLD.id, OLD.membership_id, OLD.role_id, OLD.assigned_by, OLD.assigned_at, OLD.expires_at) THEN
        RAISE EXCEPTION 'membership role assignment is immutable' USING ERRCODE = '55000';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND NEW.revoked_at IS DISTINCT FROM OLD.revoked_at THEN
        RAISE EXCEPTION 'membership role revocation is permanent' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_membership_role_assignments_immutable BEFORE UPDATE ON membership_role_assignments
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_role_assignment_mutation();
CREATE OR REPLACE FUNCTION kf09_reject_role_assignment_delete() RETURNS trigger
LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'membership role assignments are retained tombstones' USING ERRCODE = '55000'; END; $$;
CREATE TRIGGER trg_membership_role_assignments_no_delete BEFORE DELETE ON membership_role_assignments
    FOR EACH ROW EXECUTE FUNCTION kf09_reject_role_assignment_delete();

CREATE OR REPLACE FUNCTION kf09_guard_one_way_revocation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.revoked_at IS NULL AND NEW.revoked_at IS NULL THEN
        IF NEW.revoked_by IS NOT NULL OR NEW.revocation_reason IS NOT NULL THEN
            RAISE EXCEPTION 'revocation attribution cannot be set without revocation' USING ERRCODE = '55000';
        END IF;
    ELSIF OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL THEN
        IF NEW.revoked_by IS NULL OR NEW.revocation_reason IS NULL OR length(btrim(NEW.revocation_reason)) NOT BETWEEN 1 AND 512 THEN
            RAISE EXCEPTION 'revocation requires an authenticated actor and bounded reason' USING ERRCODE = '55000';
        END IF;
    ELSIF ROW(NEW.revoked_at, NEW.revoked_by, NEW.revocation_reason)
          IS DISTINCT FROM ROW(OLD.revoked_at, OLD.revoked_by, OLD.revocation_reason) THEN
        RAISE EXCEPTION 'authorization revocation is a permanent attributed tombstone' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_capability_grants_revocation_attribution BEFORE UPDATE ON capability_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_one_way_revocation();
CREATE TRIGGER trg_role_capabilities_revocation_attribution BEFORE UPDATE ON authorization_role_capabilities
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_one_way_revocation();
CREATE TRIGGER trg_role_assignments_revocation_attribution BEFORE UPDATE ON membership_role_assignments
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_one_way_revocation();

CREATE OR REPLACE FUNCTION kf09_reject_authorization_audit_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'authorization audit events are append-only' USING ERRCODE = '55000'; END; $$;
CREATE TRIGGER trg_authorization_audit_no_update BEFORE UPDATE ON authorization_audit_events
    FOR EACH ROW EXECUTE FUNCTION kf09_reject_authorization_audit_mutation();
CREATE TRIGGER trg_authorization_audit_no_delete BEFORE DELETE ON authorization_audit_events
    FOR EACH ROW EXECUTE FUNCTION kf09_reject_authorization_audit_mutation();

-- A database-level revision bump makes revocation visible to all hydrators,
-- regardless of which service performed the mutation.
CREATE OR REPLACE FUNCTION kf09_bump_authorization_revision() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE;
    -- AFTER-trigger return values are ignored; NULL is explicit and avoids
    -- treating OLD/NEW records as scalar coalesce arguments.
    RETURN NULL;
END;
$$;
CREATE TRIGGER trg_kf09_capability_grants_revision AFTER INSERT OR UPDATE ON capability_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_bump_authorization_revision();
CREATE TRIGGER trg_kf09_authorization_roles_revision AFTER INSERT OR UPDATE ON authorization_roles
    FOR EACH ROW EXECUTE FUNCTION kf09_bump_authorization_revision();
CREATE TRIGGER trg_kf09_role_capabilities_revision AFTER INSERT OR UPDATE ON authorization_role_capabilities
    FOR EACH ROW EXECUTE FUNCTION kf09_bump_authorization_revision();
CREATE TRIGGER trg_kf09_role_assignments_revision AFTER INSERT OR UPDATE ON membership_role_assignments
    FOR EACH ROW EXECUTE FUNCTION kf09_bump_authorization_revision();
CREATE TRIGGER trg_kf09_scope_grants_revision AFTER INSERT OR UPDATE OR DELETE ON scope_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_bump_authorization_revision();
CREATE TRIGGER trg_kf09_memberships_revision AFTER INSERT OR UPDATE ON memberships
    FOR EACH ROW EXECUTE FUNCTION kf09_bump_authorization_revision();
