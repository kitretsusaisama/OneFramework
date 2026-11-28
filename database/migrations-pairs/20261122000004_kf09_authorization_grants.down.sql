-- Refuse destructive rollback after authorization data was provisioned.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM authorization_roles)
       OR EXISTS (SELECT 1 FROM authorization_role_capabilities)
       OR EXISTS (SELECT 1 FROM membership_role_assignments)
       OR EXISTS (SELECT 1 FROM authorization_audit_events)
       OR EXISTS (SELECT 1 FROM capability_grants WHERE granted_by IS NOT NULL OR revoked_at IS NOT NULL) THEN
        RAISE EXCEPTION 'KF09 authorization rollback refused: role or assignment data exists; export/reconcile before rollback';
    END IF;
END;
$$;
DROP TRIGGER IF EXISTS trg_authorization_audit_no_delete ON authorization_audit_events;
DROP TRIGGER IF EXISTS trg_authorization_audit_actor ON authorization_audit_events;
DROP TRIGGER IF EXISTS trg_authorization_audit_no_update ON authorization_audit_events;
DROP TRIGGER IF EXISTS trg_role_assignments_revocation_attribution ON membership_role_assignments;
DROP TRIGGER IF EXISTS trg_role_capabilities_revocation_attribution ON authorization_role_capabilities;
DROP TRIGGER IF EXISTS trg_capability_grants_revocation_attribution ON capability_grants;
DROP TRIGGER IF EXISTS trg_kf09_memberships_revision ON memberships;
DROP TRIGGER IF EXISTS trg_kf09_scope_grants_revision ON scope_grants;
DROP TRIGGER IF EXISTS trg_kf09_role_assignments_revision ON membership_role_assignments;
DROP TRIGGER IF EXISTS trg_kf09_role_capabilities_revision ON authorization_role_capabilities;
DROP TRIGGER IF EXISTS trg_kf09_authorization_roles_revision ON authorization_roles;
DROP TRIGGER IF EXISTS trg_kf09_capability_grants_revision ON capability_grants;
DROP TRIGGER IF EXISTS trg_authorization_roles_immutable ON authorization_roles;
DROP TRIGGER IF EXISTS trg_membership_role_assignments_no_delete ON membership_role_assignments;
DROP TRIGGER IF EXISTS trg_membership_role_assignments_immutable ON membership_role_assignments;
DROP TRIGGER IF EXISTS trg_role_capabilities_no_delete ON authorization_role_capabilities;
DROP TRIGGER IF EXISTS trg_role_capabilities_immutable ON authorization_role_capabilities;
DROP TRIGGER IF EXISTS trg_capability_grants_no_delete ON capability_grants;
DROP TRIGGER IF EXISTS trg_capability_grants_immutable ON capability_grants;
DROP FUNCTION IF EXISTS kf09_reject_role_assignment_delete();
DROP FUNCTION IF EXISTS kf09_guard_role_assignment_mutation();
DROP FUNCTION IF EXISTS kf09_guard_authorization_role_mutation();
DROP FUNCTION IF EXISTS kf09_reject_role_capability_delete();
DROP FUNCTION IF EXISTS kf09_guard_role_capability_mutation();
DROP FUNCTION IF EXISTS kf09_reject_capability_grant_delete();
DROP FUNCTION IF EXISTS kf09_guard_capability_grant_mutation();
DROP FUNCTION IF EXISTS kf09_bump_authorization_revision();
DROP FUNCTION IF EXISTS kf09_reject_authorization_audit_mutation();
DROP FUNCTION IF EXISTS kf09_validate_authorization_audit_actor();
DROP FUNCTION IF EXISTS kf09_guard_one_way_revocation();
DROP TABLE authorization_audit_events;
DROP TABLE membership_role_assignments;
DROP TABLE authorization_role_capabilities;
DROP TABLE authorization_roles;
DROP INDEX IF EXISTS ix_capability_grants_expiry;
DROP INDEX IF EXISTS ix_capability_grants_active_membership;
ALTER TABLE capability_grants
    DROP CONSTRAINT fk_capability_grants_tenant_membership,
    DROP CONSTRAINT ck_capability_grants_revocation_reason,
    DROP CONSTRAINT ck_capability_grants_revocation,
    DROP CONSTRAINT ck_capability_grants_expiry,
    DROP COLUMN revocation_reason,
    DROP COLUMN revoked_by,
    DROP COLUMN revoked_at,
    DROP COLUMN expires_at,
    DROP COLUMN granted_at,
    DROP COLUMN granted_by;
ALTER TABLE authorization_roles DROP COLUMN updated_by;
ALTER TABLE memberships DROP CONSTRAINT uq_memberships_tenant_id_id;
