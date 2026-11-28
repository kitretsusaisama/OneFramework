-- The PHI lane's schema, in one file per finding:
--
-- * MNC-020 (S1 security) — `Appointment.patient` is free text with no link to
--   a principal, so the module cannot answer "which appointments are MINE":
--   the ListHandler returns the whole TENANT's bookings (minimum-necessary
--   fails). The link lands as a nullable column: existing rows are backfilled
--   by an explicit operator step (the platform never guesses which principal
--   owned a free-text name), and the read path treats NULL as "tenant staff
--   only" rather than as everybody's.
-- * MNC-022 (S1 gap) — `consent_records`: GDPR Art.7 needs the capture, not
--   just the flag. Append-only: every grant and every revocation is its own
--   row, so the ledger can answer "what did this patient agree to, on what
--   evidence, at that instant".
-- * MNC-019 (S1 security) — no column change on PostgreSQL: `patient` is
--   already `text`, which holds the sealed envelope with room to spare. The
--   MySQL twin widens VARCHAR(191), which cannot (see migrations-mysql).
--
-- The new table follows the containment posture of every other tenant table:
-- RLS enabled, deny on an UNSET tenant GUC (MNC-010), platform access named
-- explicitly.
ALTER TABLE appointments ADD COLUMN IF NOT EXISTS principal_id uuid;
ALTER TABLE appointments DROP CONSTRAINT IF EXISTS fk_appointments_principal;
ALTER TABLE appointments ADD CONSTRAINT fk_appointments_principal
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;
CREATE INDEX IF NOT EXISTS ix_appointments_principal
    ON appointments (tenant_id, principal_id);

CREATE TABLE IF NOT EXISTS consent_records (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id),
    principal_id uuid NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    purpose      text NOT NULL,           -- mail | sms | outreach | research
    granted      boolean NOT NULL DEFAULT true,
    evidence     text,                    -- ip + user agent, or a document ref
    captured_at  timestamptz NOT NULL DEFAULT now(),
    version      bigint NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    deleted_at   timestamptz
);
-- The gate reads the LATEST row per (tenant, principal, purpose); the index
-- key is exactly that, newest first.
CREATE INDEX IF NOT EXISTS ix_consent_records_lookup
    ON consent_records (tenant_id, principal_id, purpose, captured_at DESC);

ALTER TABLE consent_records ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_consent_records ON consent_records
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
