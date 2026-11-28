-- Canonical RLS policies for direct `tenant_id` tables (15 tables total).
-- Foundation (11): memberships, scope_nodes, scope_grants, capability_grants,
--   delta_stones, audit_records, outbox, idempotency_keys, consent_records,
--   appointments_daily, consents.
-- P6.1.1c (4): http_sessions, jobs_queue, notifications, appointments.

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

