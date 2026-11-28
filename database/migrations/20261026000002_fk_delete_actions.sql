-- MNC-015 (S2 defect): say what a hard delete is ALLOWED to do.
--
-- Every foreign key in the shipped schema was created bare, so all of them
-- inherit NO ACTION (≈ RESTRICT). That is the right rule for the evidence
-- tables and the WRONG rule for the identity plane: erasing a data subject
-- (GDPR Art.17, the MNC-023 erasure job) has to delete the principal row, and
-- with NO ACTION the delete wedges on the first dependent — credentials,
-- sessions, tokens, notifications, memberships, leases.
--
-- This migration names the action for the eight principal-side edges
-- explicitly: ON DELETE CASCADE. The tenant-side and evidence-side edges stay
-- at the server default ON PURPOSE (deleting a tenant must not silently
-- dissolve audit_records, delta_stones or appointments — those are the tables
-- whose whole job is to survive); they are declared RESTRICT in the MNC-023
-- erasure runbook, which deletes them in dependency order instead.
--
-- Idempotent by construction: the drop is guarded, so re-applying the file
-- answers "constraint does not exist" as a no-op. PostgreSQL runs each
-- migration inside a transaction, so a failed statement leaves nothing half
-- renamed.
--
-- The principal_id indexes land in 20261026000001 (before this file), so the
-- cascade checks are index scans from the first statement.
ALTER TABLE credentials DROP CONSTRAINT IF EXISTS credentials_principal_id_fkey;
ALTER TABLE credentials ADD CONSTRAINT credentials_principal_id_fkey
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE sessions DROP CONSTRAINT IF EXISTS sessions_principal_id_fkey;
ALTER TABLE sessions ADD CONSTRAINT sessions_principal_id_fkey
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE http_sessions DROP CONSTRAINT IF EXISTS http_sessions_principal_id_fkey;
ALTER TABLE http_sessions ADD CONSTRAINT http_sessions_principal_id_fkey
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE auth_tokens DROP CONSTRAINT IF EXISTS auth_tokens_principal_id_fkey;
ALTER TABLE auth_tokens ADD CONSTRAINT auth_tokens_principal_id_fkey
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE notifications DROP CONSTRAINT IF EXISTS notifications_principal_id_fkey;
ALTER TABLE notifications ADD CONSTRAINT notifications_principal_id_fkey
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE memberships DROP CONSTRAINT IF EXISTS memberships_principal_id_fkey;
ALTER TABLE memberships ADD CONSTRAINT memberships_principal_id_fkey
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE elevation_leases DROP CONSTRAINT IF EXISTS elevation_leases_operator_fkey;
ALTER TABLE elevation_leases ADD CONSTRAINT elevation_leases_operator_fkey
    FOREIGN KEY (operator) REFERENCES principals(id) ON DELETE CASCADE;

ALTER TABLE elevation_leases DROP CONSTRAINT IF EXISTS elevation_leases_approver_fkey;
ALTER TABLE elevation_leases ADD CONSTRAINT elevation_leases_approver_fkey
    FOREIGN KEY (approver) REFERENCES principals(id) ON DELETE CASCADE;
