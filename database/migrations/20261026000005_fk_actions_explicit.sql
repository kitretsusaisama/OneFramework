-- MNC-015 (S2 defect): every foreign key states what a hard delete MAY do.
--
-- 20261026000002 named the eight principal-side edges (ON DELETE CASCADE, so
-- an Art.17 erasure can delete the principal row at all); this file states
-- the REST, so no foreign key in the shipped PostgreSQL schema inherits its
-- delete action from the server default. The whole policy, in one place:
--
-- * -> principals          CASCADE   the erasure deletes the principal, and
--                                    every row pointing at one dies with it
-- * -> memberships,
--   -> scope_nodes         CASCADE   these rows are deleted BY the cascades
--                                    above (a principal delete removes its
--                                    memberships; a grant row left at NO
--                                    ACTION would wedge that cascade on the
--                                    first scope_grants row)
-- * tenant_id on outbox    CASCADE   operational rows die with their tenant
-- * tenant_id elsewhere    RESTRICT  clinical, consent, identity and evidence
--                                    rows are never silently dissolved by a
--                                    tenant delete -- the erasure runbook
--                                    deletes them in dependency order instead
-- * delta_stones.stream_key RESTRICT the stream registry is evidence too
--
-- RESTRICT rather than the inherited NO ACTION: identical behaviour on these
-- non-deferrable constraints, but the schema now SAYS it, and a migration-set
-- test can assert it instead of trusting the server default.
--
-- The notification's PRINCIPAL reference stays ON DELETE CASCADE (the
-- 20261026000002 ruling, kept): an Art.17 erasure must remove the row itself,
-- because a notification's payload can name the subject -- SET NULL would
-- keep the text and lose only the link.
--
-- Idempotent by construction: every edge is DROP IF EXISTS + ADD, and
-- PostgreSQL runs each migration inside one transaction, so a re-apply or a
-- crash cannot leave an edge half-renamed.

ALTER TABLE memberships DROP CONSTRAINT IF EXISTS memberships_tenant_id_fkey;
ALTER TABLE memberships ADD CONSTRAINT memberships_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE scope_nodes DROP CONSTRAINT IF EXISTS scope_nodes_tenant_id_fkey;
ALTER TABLE scope_nodes ADD CONSTRAINT scope_nodes_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE scope_grants DROP CONSTRAINT IF EXISTS scope_grants_tenant_id_fkey;
ALTER TABLE scope_grants ADD CONSTRAINT scope_grants_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;
ALTER TABLE scope_grants DROP CONSTRAINT IF EXISTS scope_grants_membership_id_fkey;
ALTER TABLE scope_grants ADD CONSTRAINT scope_grants_membership_id_fkey
    FOREIGN KEY (membership_id) REFERENCES memberships(id) ON DELETE CASCADE;
ALTER TABLE scope_grants DROP CONSTRAINT IF EXISTS scope_grants_node_id_fkey;
ALTER TABLE scope_grants ADD CONSTRAINT scope_grants_node_id_fkey
    FOREIGN KEY (node_id) REFERENCES scope_nodes(id) ON DELETE CASCADE;

ALTER TABLE capability_grants DROP CONSTRAINT IF EXISTS capability_grants_tenant_id_fkey;
ALTER TABLE capability_grants ADD CONSTRAINT capability_grants_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;
ALTER TABLE capability_grants DROP CONSTRAINT IF EXISTS capability_grants_membership_id_fkey;
ALTER TABLE capability_grants ADD CONSTRAINT capability_grants_membership_id_fkey
    FOREIGN KEY (membership_id) REFERENCES memberships(id) ON DELETE CASCADE;

ALTER TABLE delta_stones DROP CONSTRAINT IF EXISTS delta_stones_stream_key_fkey;
ALTER TABLE delta_stones ADD CONSTRAINT delta_stones_stream_key_fkey
    FOREIGN KEY (stream_key) REFERENCES delta_streams(stream_key) ON DELETE RESTRICT;
ALTER TABLE delta_stones DROP CONSTRAINT IF EXISTS delta_stones_tenant_id_fkey;
ALTER TABLE delta_stones ADD CONSTRAINT delta_stones_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE audit_records DROP CONSTRAINT IF EXISTS audit_records_tenant_id_fkey;
ALTER TABLE audit_records ADD CONSTRAINT audit_records_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE outbox DROP CONSTRAINT IF EXISTS outbox_tenant_id_fkey;
ALTER TABLE outbox ADD CONSTRAINT outbox_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE CASCADE;

ALTER TABLE elevation_leases DROP CONSTRAINT IF EXISTS elevation_leases_target_tenant_fkey;
ALTER TABLE elevation_leases ADD CONSTRAINT elevation_leases_target_tenant_fkey
    FOREIGN KEY (target_tenant) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE appointments DROP CONSTRAINT IF EXISTS appointments_tenant_id_fkey;
ALTER TABLE appointments ADD CONSTRAINT appointments_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE notifications DROP CONSTRAINT IF EXISTS notifications_tenant_id_fkey;
ALTER TABLE notifications ADD CONSTRAINT notifications_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE consent_records DROP CONSTRAINT IF EXISTS consent_records_tenant_id_fkey;
ALTER TABLE consent_records ADD CONSTRAINT consent_records_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;

ALTER TABLE appointments_daily DROP CONSTRAINT IF EXISTS appointments_daily_tenant_id_fkey;
ALTER TABLE appointments_daily ADD CONSTRAINT appointments_daily_tenant_id_fkey
    FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT;
