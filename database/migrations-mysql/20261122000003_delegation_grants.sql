-- KF09: MySQL tenant-scoped delegated authority. The composite parent FK
-- prevents cross-tenant ancestry; all adapter reads/writes include tenant_id.
CREATE TABLE IF NOT EXISTS delegation_grants (
    tenant_id BINARY(16) NOT NULL,
    grant_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    parent_grant_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NULL,
    issuer_principal BINARY(16) NOT NULL,
    target_agent BINARY(16) NOT NULL,
    grant_payload JSON NOT NULL,
    grant_digest BINARY(32) NOT NULL,
    created_at DATETIME(6) NOT NULL,
    expires_at DATETIME(6) NOT NULL,
    revoked_at DATETIME(6) NULL,
    PRIMARY KEY (tenant_id, grant_id),
    KEY ix_delegation_grants_active_expiry (tenant_id, revoked_at, expires_at),
    KEY ix_delegation_grants_parent (tenant_id, parent_grant_id),
    CONSTRAINT fk_delegation_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_delegation_issuer FOREIGN KEY (issuer_principal) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT fk_delegation_parent_tenant FOREIGN KEY (tenant_id, parent_grant_id)
        REFERENCES delegation_grants (tenant_id, grant_id) ON DELETE RESTRICT,
    CONSTRAINT ck_delegation_not_self_parent CHECK (parent_grant_id IS NULL OR parent_grant_id <> grant_id),
    CONSTRAINT ck_delegation_expiry_after_creation CHECK (expires_at > created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

DELIMITER $$
CREATE TRIGGER trg_delegation_grants_immutable_update BEFORE UPDATE ON delegation_grants
FOR EACH ROW BEGIN
    IF NOT (NEW.tenant_id <=> OLD.tenant_id)
       OR NOT (NEW.grant_id <=> OLD.grant_id)
       OR NOT (NEW.parent_grant_id <=> OLD.parent_grant_id)
       OR NOT (NEW.issuer_principal <=> OLD.issuer_principal)
       OR NOT (NEW.target_agent <=> OLD.target_agent)
       OR NOT (CAST(NEW.grant_payload AS CHAR) <=> CAST(OLD.grant_payload AS CHAR))
       OR NOT (NEW.grant_digest <=> OLD.grant_digest)
       OR NOT (NEW.created_at <=> OLD.created_at)
       OR NOT (NEW.expires_at <=> OLD.expires_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'delegation grant authority is immutable';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND NOT (NEW.revoked_at <=> OLD.revoked_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'delegation grant revocation is permanent';
    END IF;
END$$
CREATE TRIGGER trg_delegation_grants_no_delete BEFORE DELETE ON delegation_grants
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'delegation grant tombstones cannot be deleted'$$
DELIMITER ;
