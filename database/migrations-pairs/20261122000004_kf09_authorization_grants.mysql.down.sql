-- Refuse destructive rollback after authorization role data is provisioned.
DELIMITER $$
CREATE PROCEDURE kf09_assert_authorization_rollback_empty()
BEGIN
    IF EXISTS (SELECT 1 FROM authorization_roles)
       OR EXISTS (SELECT 1 FROM authorization_role_capabilities)
       OR EXISTS (SELECT 1 FROM membership_role_assignments)
       OR EXISTS (SELECT 1 FROM authorization_audit_events)
       OR EXISTS (SELECT 1 FROM capability_grants WHERE granted_by IS NOT NULL OR revoked_at IS NOT NULL) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF09 authorization rollback refused: export/reconcile role data first';
    END IF;
END$$
DELIMITER ;
CALL kf09_assert_authorization_rollback_empty();
DROP PROCEDURE kf09_assert_authorization_rollback_empty;
DROP TRIGGER trg_authorization_audit_no_delete;
DROP TRIGGER trg_authorization_audit_actor;
DROP TRIGGER trg_authorization_audit_no_update;
DROP TRIGGER trg_kf09_memberships_update_revision;
DROP TRIGGER trg_kf09_memberships_insert_revision;
DROP TRIGGER trg_kf09_scope_grants_delete_revision;
DROP TRIGGER trg_kf09_scope_grants_update_revision;
DROP TRIGGER trg_kf09_scope_grants_insert_revision;
DROP TRIGGER trg_kf09_role_assignments_revoked_revision;
DROP TRIGGER trg_kf09_role_assignments_revision;
DROP TRIGGER trg_kf09_role_capabilities_revoked_revision;
DROP TRIGGER trg_kf09_role_capabilities_revision;
DROP TRIGGER trg_kf09_roles_updated_revision;
DROP TRIGGER trg_kf09_roles_revision;
DROP TRIGGER trg_kf09_capability_grants_revoked_revision;
DROP TRIGGER trg_kf09_capability_grants_revision;
DROP TRIGGER trg_membership_role_assignments_no_delete;
DROP TRIGGER trg_authorization_roles_immutable;
DROP TRIGGER trg_membership_role_assignments_immutable;
DROP TRIGGER trg_role_capabilities_no_delete;
DROP TRIGGER trg_role_capabilities_immutable;
DROP TRIGGER trg_capability_grants_no_delete;
DROP TRIGGER trg_capability_grants_immutable;
DROP TABLE authorization_audit_events;
DROP TABLE membership_role_assignments;
DROP TABLE authorization_role_capabilities;
DROP TABLE authorization_roles;
ALTER TABLE capability_grants
    DROP FOREIGN KEY fk_capability_grants_tenant_membership,
    DROP FOREIGN KEY fk_capability_grants_granted_by,
    DROP FOREIGN KEY fk_capability_grants_revoked_by,
    DROP CHECK ck_capability_grants_revocation_reason,
    DROP CHECK ck_capability_grants_revocation,
    DROP CHECK ck_capability_grants_expiry,
    DROP KEY ix_capability_grants_expiry,
    DROP KEY ix_capability_grants_active_membership,
    DROP COLUMN revocation_reason,
    DROP COLUMN revoked_by,
    DROP COLUMN revoked_at,
    DROP COLUMN expires_at,
    DROP COLUMN granted_at,
    DROP COLUMN granted_by;
ALTER TABLE memberships DROP INDEX uq_memberships_tenant_id_id;
