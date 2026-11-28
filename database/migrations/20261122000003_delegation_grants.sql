-- KF09: immutable tenant-scoped delegated authority. Revocation is a tombstone;
-- the composite parent FK prevents a child from naming another tenant's grant.
CREATE TABLE IF NOT EXISTS delegation_grants (
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    grant_id VARCHAR(128) COLLATE "C" NOT NULL,
    parent_grant_id VARCHAR(128) COLLATE "C",
    issuer_principal UUID NOT NULL REFERENCES principals(id) ON DELETE RESTRICT,
    target_agent UUID NOT NULL,
    grant_payload JSONB NOT NULL,
    grant_digest BYTEA NOT NULL CHECK (octet_length(grant_digest) = 32),
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    PRIMARY KEY (tenant_id, grant_id),
    CONSTRAINT fk_delegation_parent_tenant
        FOREIGN KEY (tenant_id, parent_grant_id)
        REFERENCES delegation_grants (tenant_id, grant_id) ON DELETE RESTRICT,
    CONSTRAINT ck_delegation_not_self_parent
        CHECK (parent_grant_id IS NULL OR parent_grant_id <> grant_id),
    CONSTRAINT ck_delegation_expiry_after_creation
        CHECK (expires_at > created_at)
);
CREATE INDEX IF NOT EXISTS ix_delegation_grants_active_expiry
    ON delegation_grants (tenant_id, expires_at)
    WHERE revoked_at IS NULL;
CREATE INDEX IF NOT EXISTS ix_delegation_grants_parent
    ON delegation_grants (tenant_id, parent_grant_id)
    WHERE parent_grant_id IS NOT NULL;
ALTER TABLE delegation_grants ENABLE ROW LEVEL SECURITY;
CREATE POLICY delegation_grants_tenant_isolation ON delegation_grants
    FOR ALL
    USING (tenant_id = kelson_current_tenant())
    WITH CHECK (tenant_id = kelson_current_tenant());

-- A grant's authority payload is immutable. Only a one-way revoked_at
-- transition is permitted after issue; rows cannot be deleted/revived.
CREATE OR REPLACE FUNCTION kf09_guard_delegation_grant_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF ROW(NEW.tenant_id, NEW.grant_id, NEW.parent_grant_id, NEW.issuer_principal,
           NEW.target_agent, NEW.grant_payload, NEW.grant_digest, NEW.created_at, NEW.expires_at)
       IS DISTINCT FROM
       ROW(OLD.tenant_id, OLD.grant_id, OLD.parent_grant_id, OLD.issuer_principal,
           OLD.target_agent, OLD.grant_payload, OLD.grant_digest, OLD.created_at, OLD.expires_at) THEN
        RAISE EXCEPTION 'delegation grant authority is immutable' USING ERRCODE = '55000';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND NEW.revoked_at IS DISTINCT FROM OLD.revoked_at THEN
        RAISE EXCEPTION 'delegation grant revocation is permanent' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_delegation_grants_immutable_update
    BEFORE UPDATE ON delegation_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_guard_delegation_grant_mutation();
CREATE OR REPLACE FUNCTION kf09_reject_delegation_grant_delete() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'delegation grant tombstones cannot be deleted' USING ERRCODE = '55000';
END;
$$;
CREATE TRIGGER trg_delegation_grants_no_delete
    BEFORE DELETE ON delegation_grants
    FOR EACH ROW EXECUTE FUNCTION kf09_reject_delegation_grant_delete();
ALTER TABLE delegation_grants FORCE ROW LEVEL SECURITY;
REVOKE UPDATE, DELETE ON TABLE delegation_grants FROM kelson_platform, kelson_tenant;
GRANT UPDATE (revoked_at) ON TABLE delegation_grants TO kelson_platform, kelson_tenant;
