-- MNC-022: the consent ledger -- the table the dispatch hub consults
-- (through `ConsentPort`) before every routing-channel dispatch to a
-- principal. One row per (tenant, principal, subject, kind).
--
-- `subject` is the notification type key the hub gates on (for example
-- `appointment.booked`); `kind` is the processing channel family
-- (`email` | `sms` | `push`). A grant is LIVE while `revoked_at` is NULL; a
-- revocation stamps it and keeps the row, so the ledger can answer what the
-- patient agreed to, and when -- grant history is evidence, not garbage.
-- Re-granting re-stamps `granted_at` on that same row: the unique key below
-- is the idempotency guarantee.
--
-- Delete actions follow the MNC-015 posture: the principal edge CASCADEs,
-- so an Art.17 erasure (MNC-023) takes the subject's consent rows with it,
-- while the tenant edge RESTRICTs like every other tenant-scoped table: a
-- tenant row is never deleted while it still holds evidence.
--
-- Tenant isolation: RLS, deny on an UNSET tenant GUC (MNC-010), platform
-- access named explicitly.
CREATE TABLE IF NOT EXISTS consents (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    principal_id uuid NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    subject      text NOT NULL,
    kind         text NOT NULL,
    granted_at   timestamptz NOT NULL DEFAULT now(),
    revoked_at   timestamptz
);

-- The gate's lookup key; also the grant/revoke idempotency target. Named
-- `ux_consents_subject` because the subject is the unit of consent.
CREATE UNIQUE INDEX IF NOT EXISTS ux_consents_subject
    ON consents (tenant_id, principal_id, subject, kind);

-- "Which consents does this principal hold?" -- the patient-facing read
-- (subject roll-up) and the Art.17 erasure's lookup.
CREATE INDEX IF NOT EXISTS ix_consents_principal
    ON consents (tenant_id, principal_id);

-- Containment: same posture as every other tenant table. A session with no
-- tenant GUC sees nothing; the platform role sees everything it must.
ALTER TABLE consents ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_consents ON consents
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
