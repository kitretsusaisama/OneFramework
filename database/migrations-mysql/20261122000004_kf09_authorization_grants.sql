-- KF09: MySQL 8 tenant-scoped authorization roles and membership grants.
-- All FKs and query predicates carry tenant_id; MySQL has no RLS equivalent.
ALTER TABLE memberships ADD UNIQUE KEY uq_memberships_tenant_id_id (tenant_id, id);
ALTER TABLE capability_grants
    ADD COLUMN granted_by BINARY(16) NULL,
    ADD COLUMN granted_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    ADD COLUMN expires_at DATETIME(6) NULL,
    ADD COLUMN revoked_at DATETIME(6) NULL,
    ADD COLUMN revoked_by BINARY(16) NULL,
    ADD COLUMN revocation_reason VARCHAR(512) NULL,
    ADD CONSTRAINT fk_capability_grants_revoked_by FOREIGN KEY (revoked_by) REFERENCES principals(id) ON DELETE RESTRICT,
    ADD CONSTRAINT ck_capability_grants_revocation_reason CHECK (revocation_reason IS NULL OR CHAR_LENGTH(TRIM(revocation_reason)) BETWEEN 1 AND 512),
    ADD CONSTRAINT fk_capability_grants_granted_by FOREIGN KEY (granted_by) REFERENCES principals(id) ON DELETE RESTRICT,
    ADD CONSTRAINT fk_capability_grants_tenant_membership FOREIGN KEY (tenant_id, membership_id) REFERENCES memberships(tenant_id, id) ON DELETE RESTRICT,
    ADD CONSTRAINT ck_capability_grants_expiry CHECK (expires_at IS NULL OR expires_at > granted_at),
    ADD CONSTRAINT ck_capability_grants_revocation CHECK (revoked_at IS NULL OR revoked_at >= granted_at),
    ADD KEY ix_capability_grants_active_membership (tenant_id, membership_id, capability, revoked_at),
    ADD KEY ix_capability_grants_expiry (expires_at, revoked_at);

CREATE TABLE authorization_roles (
    tenant_id BINARY(16) NOT NULL,
    id BINARY(16) NOT NULL,
    role_key VARCHAR(96) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    display_name VARCHAR(160) NOT NULL,
    created_by BINARY(16) NULL,
    updated_by BINARY(16) NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at DATETIME(6) NOT NULL,
    updated_at DATETIME(6) NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE KEY uq_authorization_roles_key (tenant_id, role_key),
    KEY ix_authorization_roles_active (tenant_id, is_active, role_key),
    CONSTRAINT fk_authorization_roles_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_authorization_roles_creator FOREIGN KEY (created_by) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT fk_authorization_roles_updater FOREIGN KEY (updated_by) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_authorization_role_key CHECK (role_key REGEXP '^[a-z][a-z0-9_-]{0,95}$'),
    CONSTRAINT ck_authorization_role_name CHECK (CHAR_LENGTH(TRIM(display_name)) BETWEEN 1 AND 160),
    CONSTRAINT ck_authorization_role_timestamps CHECK (updated_at >= created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE authorization_role_capabilities (
    tenant_id BINARY(16) NOT NULL,
    id BINARY(16) NOT NULL,
    role_id BINARY(16) NOT NULL,
    capability VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    granted_by BINARY(16) NULL,
    conditions JSON NOT NULL,
    created_at DATETIME(6) NOT NULL,
    revoked_at DATETIME(6) NULL,
    revoked_by BINARY(16) NULL,
    revocation_reason VARCHAR(512) NULL,
    active_marker TINYINT GENERATED ALWAYS AS (CASE WHEN revoked_at IS NULL THEN 1 ELSE NULL END) STORED,
    PRIMARY KEY (tenant_id, id),
    UNIQUE KEY uq_authorization_role_capability_active (tenant_id, role_id, capability, active_marker),
    KEY ix_authorization_role_capabilities_role (tenant_id, role_id, revoked_at),
    CONSTRAINT fk_role_capability_role FOREIGN KEY (tenant_id, role_id) REFERENCES authorization_roles(tenant_id, id) ON DELETE RESTRICT,
    CONSTRAINT fk_role_capability_granter FOREIGN KEY (granted_by) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT fk_role_capability_revoker FOREIGN KEY (revoked_by) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_role_capability_revocation_reason CHECK (revocation_reason IS NULL OR CHAR_LENGTH(TRIM(revocation_reason)) BETWEEN 1 AND 512),
    CONSTRAINT ck_role_capability_name CHECK (capability REGEXP '^[a-z][a-z0-9._:-]{0,127}$' AND LOCATE('.', capability) > 0),
    CONSTRAINT ck_role_capability_conditions CHECK (JSON_TYPE(conditions) = 'ARRAY'),
    CONSTRAINT ck_role_capability_revocation CHECK (revoked_at IS NULL OR revoked_at >= created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE membership_role_assignments (
    tenant_id BINARY(16) NOT NULL,
    id BINARY(16) NOT NULL,
    membership_id BINARY(16) NOT NULL,
    role_id BINARY(16) NOT NULL,
    assigned_by BINARY(16) NULL,
    assigned_at DATETIME(6) NOT NULL,
    expires_at DATETIME(6) NULL,
    revoked_at DATETIME(6) NULL,
    revoked_by BINARY(16) NULL,
    revocation_reason VARCHAR(512) NULL,
    active_marker TINYINT GENERATED ALWAYS AS (CASE WHEN revoked_at IS NULL THEN 1 ELSE NULL END) STORED,
    PRIMARY KEY (tenant_id, id),
    UNIQUE KEY uq_membership_role_assignment_active (tenant_id, membership_id, role_id, active_marker),
    KEY ix_membership_role_assignments_membership (tenant_id, membership_id, revoked_at, expires_at),
    CONSTRAINT fk_membership_role_membership FOREIGN KEY (tenant_id, membership_id) REFERENCES memberships(tenant_id, id) ON DELETE RESTRICT,
    CONSTRAINT fk_membership_role_role FOREIGN KEY (tenant_id, role_id) REFERENCES authorization_roles(tenant_id, id) ON DELETE RESTRICT,
    CONSTRAINT fk_membership_role_assigner FOREIGN KEY (assigned_by) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT fk_membership_role_revoker FOREIGN KEY (revoked_by) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_membership_role_revocation_reason CHECK (revocation_reason IS NULL OR CHAR_LENGTH(TRIM(revocation_reason)) BETWEEN 1 AND 512),
    CONSTRAINT ck_membership_role_expiry CHECK (expires_at IS NULL OR expires_at > assigned_at),
    CONSTRAINT ck_membership_role_revocation CHECK (revoked_at IS NULL OR revoked_at >= assigned_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE authorization_audit_events (
    tenant_id BINARY(16) NOT NULL,
    event_id BINARY(16) NOT NULL,
    actor_id BINARY(16) NOT NULL,
    action VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    subject_type VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    subject_id BINARY(16) NOT NULL,
    payload_sha256 BINARY(32) NOT NULL,
    metadata JSON NOT NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (tenant_id, event_id),
    KEY ix_authorization_audit_subject (tenant_id, subject_type, subject_id, occurred_at),
    CONSTRAINT fk_authorization_audit_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_authorization_audit_actor FOREIGN KEY (actor_id) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_authorization_audit_metadata CHECK (JSON_TYPE(metadata) = 'OBJECT')
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

DELIMITER $$
CREATE TRIGGER trg_authorization_roles_immutable BEFORE UPDATE ON authorization_roles
FOR EACH ROW BEGIN
    IF NOT (NEW.tenant_id <=> OLD.tenant_id) OR NOT (NEW.id <=> OLD.id)
       OR NOT (NEW.role_key <=> OLD.role_key) OR NOT (NEW.display_name <=> OLD.display_name)
       OR NOT (NEW.created_by <=> OLD.created_by) OR NOT (NEW.created_at <=> OLD.created_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization role identity is immutable';
    END IF;
    IF NOT (NEW.is_active <=> OLD.is_active) THEN
        IF NEW.updated_by IS NULL THEN
            SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization role state changes require an actor';
        END IF;
    ELSEIF NOT (NEW.updated_by <=> OLD.updated_by) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization role actor may change only with state transition';
    END IF;
    IF NEW.updated_at < OLD.updated_at THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization role update timestamp cannot regress';
    END IF;
END$$
CREATE TRIGGER trg_capability_grants_immutable BEFORE UPDATE ON capability_grants
FOR EACH ROW BEGIN
    IF NOT (NEW.id <=> OLD.id) OR NOT (NEW.tenant_id <=> OLD.tenant_id)
       OR NOT (NEW.membership_id <=> OLD.membership_id) OR NOT (NEW.capability <=> OLD.capability)
       OR NOT (CAST(NEW.conditions AS CHAR) <=> CAST(OLD.conditions AS CHAR))
       OR NOT (NEW.granted_by <=> OLD.granted_by) OR NOT (NEW.granted_at <=> OLD.granted_at)
       OR NOT (NEW.expires_at <=> OLD.expires_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'capability grant is immutable';
    END IF;
    IF OLD.revoked_at IS NULL AND NEW.revoked_at IS NULL AND (NEW.revoked_by IS NOT NULL OR NEW.revocation_reason IS NOT NULL) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'revocation attribution cannot precede revocation';
    ELSEIF OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL THEN
        IF NEW.revoked_by IS NULL OR NEW.revocation_reason IS NULL OR CHAR_LENGTH(TRIM(NEW.revocation_reason)) NOT BETWEEN 1 AND 512 THEN
            SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'revocation requires actor and bounded reason';
        END IF;
    ELSEIF OLD.revoked_at IS NOT NULL AND (NOT (NEW.revoked_at <=> OLD.revoked_at) OR NOT (NEW.revoked_by <=> OLD.revoked_by) OR NOT (NEW.revocation_reason <=> OLD.revocation_reason)) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'capability grant revocation is permanent';
    END IF;
END$$
CREATE TRIGGER trg_capability_grants_no_delete BEFORE DELETE ON capability_grants
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'capability grants are retained tombstones'$$
CREATE TRIGGER trg_role_capabilities_immutable BEFORE UPDATE ON authorization_role_capabilities
FOR EACH ROW BEGIN
    IF NOT (NEW.tenant_id <=> OLD.tenant_id) OR NOT (NEW.id <=> OLD.id)
       OR NOT (NEW.role_id <=> OLD.role_id) OR NOT (NEW.capability <=> OLD.capability)
       OR NOT (NEW.granted_by <=> OLD.granted_by) OR NOT (CAST(NEW.conditions AS CHAR) <=> CAST(OLD.conditions AS CHAR))
       OR NOT (NEW.created_at <=> OLD.created_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'role capability grant is immutable';
    END IF;
    IF OLD.revoked_at IS NULL AND NEW.revoked_at IS NULL AND (NEW.revoked_by IS NOT NULL OR NEW.revocation_reason IS NOT NULL) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'revocation attribution cannot precede revocation';
    ELSEIF OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL THEN
        IF NEW.revoked_by IS NULL OR NEW.revocation_reason IS NULL OR CHAR_LENGTH(TRIM(NEW.revocation_reason)) NOT BETWEEN 1 AND 512 THEN
            SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'revocation requires actor and bounded reason';
        END IF;
    ELSEIF OLD.revoked_at IS NOT NULL AND (NOT (NEW.revoked_at <=> OLD.revoked_at) OR NOT (NEW.revoked_by <=> OLD.revoked_by) OR NOT (NEW.revocation_reason <=> OLD.revocation_reason)) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'role capability revocation is permanent';
    END IF;
END$$
CREATE TRIGGER trg_role_capabilities_no_delete BEFORE DELETE ON authorization_role_capabilities
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'role capability grants are retained tombstones'$$
CREATE TRIGGER trg_membership_role_assignments_immutable BEFORE UPDATE ON membership_role_assignments
FOR EACH ROW BEGIN
    IF NOT (NEW.tenant_id <=> OLD.tenant_id) OR NOT (NEW.id <=> OLD.id)
       OR NOT (NEW.membership_id <=> OLD.membership_id) OR NOT (NEW.role_id <=> OLD.role_id)
       OR NOT (NEW.assigned_by <=> OLD.assigned_by) OR NOT (NEW.assigned_at <=> OLD.assigned_at)
       OR NOT (NEW.expires_at <=> OLD.expires_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'membership role assignment is immutable';
    END IF;
    IF OLD.revoked_at IS NULL AND NEW.revoked_at IS NULL AND (NEW.revoked_by IS NOT NULL OR NEW.revocation_reason IS NOT NULL) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'revocation attribution cannot precede revocation';
    ELSEIF OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL THEN
        IF NEW.revoked_by IS NULL OR NEW.revocation_reason IS NULL OR CHAR_LENGTH(TRIM(NEW.revocation_reason)) NOT BETWEEN 1 AND 512 THEN
            SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'revocation requires actor and bounded reason';
        END IF;
    ELSEIF OLD.revoked_at IS NOT NULL AND (NOT (NEW.revoked_at <=> OLD.revoked_at) OR NOT (NEW.revoked_by <=> OLD.revoked_by) OR NOT (NEW.revocation_reason <=> OLD.revocation_reason)) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'membership role revocation is permanent';
    END IF;
END$$
CREATE TRIGGER trg_membership_role_assignments_no_delete BEFORE DELETE ON membership_role_assignments
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'membership role assignments are retained tombstones'$$
CREATE TRIGGER trg_authorization_audit_actor BEFORE INSERT ON authorization_audit_events
FOR EACH ROW BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM memberships
        WHERE tenant_id = NEW.tenant_id
          AND principal_id = NEW.actor_id
          AND status = 'active'
    ) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization audit actor must be an active tenant member';
    END IF;
END$$
CREATE TRIGGER trg_authorization_audit_no_update BEFORE UPDATE ON authorization_audit_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization audit events are append-only'$$
CREATE TRIGGER trg_authorization_audit_no_delete BEFORE DELETE ON authorization_audit_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'authorization audit events are append-only'$$

CREATE TRIGGER trg_kf09_capability_grants_revision AFTER INSERT ON capability_grants
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_capability_grants_revoked_revision AFTER UPDATE ON capability_grants
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + IF(NOT (NEW.revoked_at <=> OLD.revoked_at), 1, 0) WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_roles_revision AFTER INSERT ON authorization_roles
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_roles_updated_revision AFTER UPDATE ON authorization_roles
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + IF(NOT (NEW.is_active <=> OLD.is_active), 1, 0) WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_role_capabilities_revision AFTER INSERT ON authorization_role_capabilities
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_role_capabilities_revoked_revision AFTER UPDATE ON authorization_role_capabilities
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + IF(NOT (NEW.revoked_at <=> OLD.revoked_at), 1, 0) WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_role_assignments_revision AFTER INSERT ON membership_role_assignments
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_role_assignments_revoked_revision AFTER UPDATE ON membership_role_assignments
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + IF(NOT (NEW.revoked_at <=> OLD.revoked_at), 1, 0) WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_scope_grants_insert_revision AFTER INSERT ON scope_grants
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_scope_grants_update_revision AFTER UPDATE ON scope_grants
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_scope_grants_delete_revision AFTER DELETE ON scope_grants
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_memberships_insert_revision AFTER INSERT ON memberships
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
CREATE TRIGGER trg_kf09_memberships_update_revision AFTER UPDATE ON memberships
FOR EACH ROW UPDATE revisions SET auth_rev = auth_rev + 1 WHERE id = TRUE$$
DELIMITER ;
