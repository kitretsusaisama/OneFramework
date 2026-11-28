-- Canonical RLS policies for membership-scoped identity tables (4 tables).
-- Scoped via `memberships` join to `kelson_current_tenant()`.

ALTER TABLE principals ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_principals ON principals;
CREATE POLICY tenant_isolation_principals ON principals
    USING (
        EXISTS (
            SELECT 1 FROM memberships m
            WHERE m.principal_id = principals.id
              AND m.tenant_id = kelson_current_tenant()
        )
        OR current_user = 'kelson_platform'
    );

ALTER TABLE credentials ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_credentials ON credentials;
CREATE POLICY tenant_isolation_credentials ON credentials
    USING (
        EXISTS (
            SELECT 1 FROM memberships m
            WHERE m.principal_id = credentials.principal_id
              AND m.tenant_id = kelson_current_tenant()
        )
        OR current_user = 'kelson_platform'
    );

ALTER TABLE sessions ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_sessions ON sessions;
CREATE POLICY tenant_isolation_sessions ON sessions
    USING (
        EXISTS (
            SELECT 1 FROM memberships m
            WHERE m.principal_id = sessions.principal_id
              AND m.tenant_id = kelson_current_tenant()
        )
        OR current_user = 'kelson_platform'
    );

ALTER TABLE auth_tokens ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_auth_tokens ON auth_tokens;
CREATE POLICY tenant_isolation_auth_tokens ON auth_tokens
    USING (
        EXISTS (
            SELECT 1 FROM memberships m
            WHERE m.principal_id = auth_tokens.principal_id
              AND m.tenant_id = kelson_current_tenant()
        )
        OR current_user = 'kelson_platform'
    );

