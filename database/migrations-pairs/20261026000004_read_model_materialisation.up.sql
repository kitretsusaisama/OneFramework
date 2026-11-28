-- MNC-012: the materialised read model gets a table of its own.
--
-- The read-model plane declared projections and a refresh policy but had no
-- durable surface to write them to: `MySqlReadModelStore` interpolated its
-- DELETE+INSERT outside any transaction, so a refresh that failed between the
-- two statements left readers staring at an EMPTY window that had been full a
-- moment before. With the refresh wrapped (the store's own fix), this table is
-- the thing the transaction writes.
--
-- The key is the SOURCE row's id, so a re-refresh replaces a row rather than
-- appending a second one, and the projection is a whitelist on purpose:
-- `patient` is deliberately NOT carried. A materialised copy of a PHI column
-- would be a second PHI store — a store the sealed-envelope story (MNC-019)
-- does not reach, because the read-model plane reads raw columns. The clinic-day
-- report needs the slot and the status; the name belongs on the model path,
-- where the cast lives.
CREATE TABLE IF NOT EXISTS appointments_daily (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL REFERENCES tenants(id),
    slot       text NOT NULL,
    status     text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS ix_appointments_daily_tenant
    ON appointments_daily (tenant_id, created_at);

ALTER TABLE appointments_daily ENABLE ROW LEVEL SECURITY;
-- PostgreSQL has no CREATE POLICY IF NOT EXISTS; the drop-first shape (the
-- MNC-010 deny migration uses it too) keeps the file re-applicable.
DROP POLICY IF EXISTS tenant_isolation_appointments_daily ON appointments_daily;
CREATE POLICY tenant_isolation_appointments_daily ON appointments_daily
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
