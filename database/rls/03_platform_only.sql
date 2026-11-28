-- Canonical RLS policies for platform-plane / global tables (7 tables).
-- Accessible only to `kelson_platform` (never `kelson_tenant` or `kelson_report`).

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

