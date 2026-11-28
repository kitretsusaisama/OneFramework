-- P6.1.1c: Complete RLS across the remaining 15 tables (26/26 total).
-- MNC-P6-1: Every policy is unset-deny by construction (no IS NULL tautology).
-- Applied by kelson_owner; binds kelson_tenant, kelson_platform, kelson_report.

-- 1. Direct tenant_id tables (4)
ALTER TABLE http_sessions ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_http_sessions ON http_sessions;
CREATE POLICY tenant_isolation_http_sessions ON http_sessions
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

ALTER TABLE jobs_queue ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_jobs_queue ON jobs_queue;
CREATE POLICY tenant_isolation_jobs_queue ON jobs_queue
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_notifications ON notifications;
CREATE POLICY tenant_isolation_notifications ON notifications
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

ALTER TABLE appointments ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_appointments ON appointments;
CREATE POLICY tenant_isolation_appointments ON appointments
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

-- 2. Membership-scoped identity tables (4)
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

-- 3. Platform-plane / global tables (7) — platform role only
ALTER TABLE tenants ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_tenants ON tenants;
CREATE POLICY platform_only_tenants ON tenants
    USING (current_user = 'kelson_platform');

ALTER TABLE revisions ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_revisions ON revisions;
CREATE POLICY platform_only_revisions ON revisions
    USING (current_user = 'kelson_platform');

ALTER TABLE delta_streams ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_delta_streams ON delta_streams;
CREATE POLICY platform_only_delta_streams ON delta_streams
    USING (current_user = 'kelson_platform');

ALTER TABLE elevation_leases ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_elevation_leases ON elevation_leases;
CREATE POLICY platform_only_elevation_leases ON elevation_leases
    USING (current_user = 'kelson_platform');

ALTER TABLE diag_chain ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_diag_chain ON diag_chain;
CREATE POLICY platform_only_diag_chain ON diag_chain
    USING (current_user = 'kelson_platform');

ALTER TABLE job_batches ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_job_batches ON job_batches;
CREATE POLICY platform_only_job_batches ON job_batches
    USING (current_user = 'kelson_platform');

ALTER TABLE oauth_clients ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_oauth_clients ON oauth_clients;
CREATE POLICY platform_only_oauth_clients ON oauth_clients
    USING (current_user = 'kelson_platform');

