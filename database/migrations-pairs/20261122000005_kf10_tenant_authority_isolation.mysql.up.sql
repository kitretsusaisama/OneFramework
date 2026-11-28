-- KF10 MySQL 8.0+: isolation is database-principal + schema boundary, NOT
-- mutable session variables. Run this file only in the central control DB.

-- Reserved platform authority anchor. This creates no operator, membership,
-- credential or grant; first-operator enrollment is a separate audited bootstrap.
INSERT INTO tenants (id, slug, name, status, plan)
VALUES (UNHEX('00000000000000000000000000000000'), 'kelson-system',
        'Kelson Platform Authority Anchor', 'active', 'system')
ON DUPLICATE KEY UPDATE id = id;

-- Adding the constraint both reserves the nil UUID/slug pair and makes an
-- incompatible pre-existing row fail closed without a client-side procedure.
ALTER TABLE tenants
    ADD CONSTRAINT ck_kelson_system_tenant_reserved CHECK (
        (id = UNHEX('00000000000000000000000000000000')
            AND slug = 'kelson-system'
            AND name = 'Kelson Platform Authority Anchor'
            AND status = 'active'
            AND plan = 'system')
        OR
        (id <> UNHEX('00000000000000000000000000000000')
            AND slug <> 'kelson-system')
    );

CREATE TABLE tenant_db_bindings (
    tenant_id       BINARY(16) NOT NULL,
    schema_name     VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    principal_name  VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    account_host    VARCHAR(255) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    credential_secret_provider VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    credential_secret_name VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    migration_principal_name VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    migration_secret_provider VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    migration_secret_name VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    schema_version  VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    binding_revision BIGINT NOT NULL DEFAULT 0,
    binding_state   VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL DEFAULT 'provisioning',
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    PRIMARY KEY (tenant_id),
    UNIQUE KEY uq_tenant_db_schema (schema_name),
    UNIQUE KEY uq_tenant_db_principal (principal_name),
    UNIQUE KEY uq_tenant_db_migration_principal (migration_principal_name),
    CONSTRAINT fk_tenant_db_binding_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT ck_tenant_db_schema_name CHECK (schema_name REGEXP '^kelson_t_[0-9a-f]{32}$'),
    CONSTRAINT ck_tenant_db_principal_name CHECK (principal_name REGEXP '^kelson_t_[0-9a-f]{32}$'),
    CONSTRAINT ck_tenant_db_account_host CHECK (account_host REGEXP '^[A-Za-z0-9.:-]{1,255}$'),
    CONSTRAINT ck_tenant_db_credential_provider CHECK (credential_secret_provider REGEXP '^[a-z][a-z0-9_-]{0,31}$'),
    CONSTRAINT ck_tenant_db_credential_name CHECK (credential_secret_name REGEXP '^[A-Za-z0-9._-]{1,128}$'),
    CONSTRAINT ck_tenant_db_migration_principal CHECK (migration_principal_name REGEXP '^kelson_m_[0-9a-f]{32}$'),
    CONSTRAINT ck_tenant_db_migration_provider CHECK (migration_secret_provider REGEXP '^[a-z][a-z0-9_-]{0,31}$'),
    CONSTRAINT ck_tenant_db_migration_name CHECK (migration_secret_name REGEXP '^[A-Za-z0-9._-]{1,128}$'),
    CONSTRAINT ck_tenant_db_binding_revision CHECK (binding_revision >= 0),
    CONSTRAINT ck_tenant_db_binding_state CHECK (binding_state IN ('provisioning','ready','suspended','quarantined','deleted'))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE tenant_db_binding_events (
    tenant_id BINARY(16) NOT NULL,
    revision BIGINT NOT NULL,
    event_id BINARY(16) NOT NULL,
    operation_key VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    actor_principal_id BINARY(16) NOT NULL,
    action VARCHAR(48) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    schema_version VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    request_hash BINARY(32) NOT NULL,
    previous_hash BINARY(32) NULL,
    event_hash BINARY(32) NOT NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (tenant_id, revision),
    UNIQUE KEY uq_tenant_db_binding_event_id (event_id),
    UNIQUE KEY uq_tenant_db_binding_operation (tenant_id, operation_key),
    CONSTRAINT fk_tenant_db_binding_event_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_tenant_db_binding_event_actor FOREIGN KEY (actor_principal_id) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_tenant_db_binding_event_revision CHECK (revision > 0),
    CONSTRAINT ck_tenant_db_binding_event_action CHECK (action = 'schema_migration_completed'),
    CONSTRAINT ck_tenant_db_binding_event_digest CHECK (OCTET_LENGTH(request_hash) = 32 AND OCTET_LENGTH(event_hash) = 32)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE tenant_lifecycle_records (
    tenant_id          BINARY(16) NOT NULL,
    organization_id    BINARY(16) NOT NULL,
    state              VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    state_data         JSON NOT NULL CHECK (JSON_TYPE(state_data) IN ('OBJECT','STRING')),
    region             VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    quota              JSON NOT NULL,
    usage              JSON NOT NULL,
    lifecycle_revision BIGINT NOT NULL DEFAULT 0,
    updated_at         DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    PRIMARY KEY (tenant_id),
    CONSTRAINT fk_tenant_lifecycle_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT ck_tenant_lifecycle_state CHECK (state IN ('requested','provisioning','active','suspended','quarantined','migrating','exporting','deleting','deleted','restoring','terminated')),
    CONSTRAINT ck_tenant_lifecycle_region CHECK (region REGEXP '^[A-Za-z0-9_-]{1,32}$'),
    CONSTRAINT ck_tenant_lifecycle_quota CHECK (JSON_TYPE(quota) = 'OBJECT'),
    CONSTRAINT ck_tenant_lifecycle_usage CHECK (JSON_TYPE(usage) = 'OBJECT'),
    CONSTRAINT ck_tenant_lifecycle_revision CHECK (lifecycle_revision >= 0),
    CONSTRAINT ck_tenant_lifecycle_state_payload CHECK (
        (state = 'requested' AND JSON_TYPE(state_data) = 'STRING' AND JSON_UNQUOTE(state_data) = 'Requested') OR
        (state = 'provisioning' AND JSON_TYPE(state_data) = 'STRING' AND JSON_UNQUOTE(state_data) = 'Provisioning') OR
        (state = 'active' AND JSON_TYPE(state_data) = 'STRING' AND JSON_UNQUOTE(state_data) = 'Active') OR
        (state = 'suspended' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Suspended') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Suspended')) = 'OBJECT') OR
        (state = 'quarantined' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Quarantined') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Quarantined')) = 'OBJECT') OR
        (state = 'migrating' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Migrating') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Migrating')) = 'OBJECT') OR
        (state = 'exporting' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Exporting') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Exporting')) = 'OBJECT') OR
        (state = 'deleting' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Deleting') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Deleting')) = 'OBJECT') OR
        (state = 'deleted' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Deleted') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Deleted')) = 'OBJECT') OR
        (state = 'restoring' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Restoring') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Restoring')) = 'OBJECT') OR
        (state = 'terminated' AND JSON_TYPE(state_data) = 'OBJECT' AND JSON_LENGTH(state_data) = 1 AND JSON_CONTAINS_PATH(state_data, 'one', '$.Terminated') AND JSON_TYPE(JSON_EXTRACT(state_data, '$.Terminated')) = 'OBJECT')
    )
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE tenant_lifecycle_events (
    tenant_id          BINARY(16) NOT NULL,
    revision           BIGINT NOT NULL,
    event_id            BINARY(16) NOT NULL,
    operation_key      VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    actor_principal_id  BINARY(16) NOT NULL,
    approver_principal_id BINARY(16) NULL,
    action              VARCHAR(48) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    from_state          VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NULL,
    to_state            VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    reason              VARCHAR(2048) NOT NULL,
    previous_hash       BINARY(32) NULL,
    event_hash          BINARY(32) NOT NULL,
    occurred_at         DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (tenant_id, revision),
    UNIQUE KEY uq_tenant_lifecycle_event_id (event_id),
    UNIQUE KEY uq_tenant_lifecycle_operation (tenant_id, operation_key),
    KEY ix_tenant_lifecycle_events_tenant_time (tenant_id, occurred_at),
    CONSTRAINT fk_tenant_lifecycle_event_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_tenant_lifecycle_event_actor FOREIGN KEY (actor_principal_id) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT fk_tenant_lifecycle_event_approver FOREIGN KEY (approver_principal_id) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_tenant_lifecycle_event_revision CHECK (revision > 0),
    CONSTRAINT ck_tenant_lifecycle_event_reason CHECK (CHAR_LENGTH(TRIM(reason)) BETWEEN 8 AND 2048),
    CONSTRAINT ck_tenant_lifecycle_event_approver CHECK (
        (action = 'quarantine_release' AND approver_principal_id IS NOT NULL
            AND approver_principal_id <> actor_principal_id)
        OR (action <> 'quarantine_release' AND approver_principal_id IS NULL)
    )
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE tenant_lifecycle_idempotency (
    tenant_id      BINARY(16) NOT NULL,
    operation_key  VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    request_hash   BINARY(32) NOT NULL,
    response       JSON NOT NULL,
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (tenant_id, operation_key),
    CONSTRAINT fk_tenant_lifecycle_idempotency_tenant FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT ck_tenant_lifecycle_idempotency_response CHECK (JSON_TYPE(response) = 'OBJECT')
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

ALTER TABLE elevation_leases
    ADD COLUMN revoked_at DATETIME(6) NULL,
    ADD COLUMN revoked_by BINARY(16) NULL,
    ADD COLUMN revocation_reason VARCHAR(512) NULL,
    ADD CONSTRAINT fk_elevation_lease_revoked_by FOREIGN KEY (revoked_by) REFERENCES principals(id) ON DELETE RESTRICT,
    ADD CONSTRAINT ck_elevation_lease_revocation_reason CHECK (revocation_reason IS NULL OR CHAR_LENGTH(TRIM(revocation_reason)) BETWEEN 1 AND 512),
    ADD CONSTRAINT ck_elevation_lease_revocation_attribution CHECK ((revoked_at IS NULL AND revoked_by IS NULL AND revocation_reason IS NULL) OR (revoked_at IS NOT NULL AND revoked_by IS NOT NULL AND revocation_reason IS NOT NULL));

CREATE TABLE elevation_lease_events (
    lease_id            BINARY(16) NOT NULL,
    event_id            BINARY(16) NOT NULL,
    target_tenant        BINARY(16) NOT NULL,
    actor_principal_id   BINARY(16) NOT NULL,
    action               VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    reason               VARCHAR(2048) NOT NULL,
    operation_key        VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    request_hash         BINARY(32) NOT NULL,
    occurred_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (lease_id, event_id),
    UNIQUE KEY uq_elevation_event_operation (lease_id, operation_key),
    KEY ix_elevation_lease_events_tenant_time (target_tenant, occurred_at),
    CONSTRAINT fk_elevation_lease_event_lease FOREIGN KEY (lease_id) REFERENCES elevation_leases(id) ON DELETE RESTRICT,
    CONSTRAINT fk_elevation_lease_event_tenant FOREIGN KEY (target_tenant) REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_elevation_lease_event_actor FOREIGN KEY (actor_principal_id) REFERENCES principals(id) ON DELETE RESTRICT,
    CONSTRAINT ck_elevation_lease_event_action CHECK (action IN ('granted','revoked','expired')),
    CONSTRAINT ck_elevation_lease_event_reason CHECK (CHAR_LENGTH(TRIM(reason)) BETWEEN 8 AND 2048)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

DELIMITER $$
CREATE TRIGGER trg_tenant_db_binding_events_no_update BEFORE UPDATE ON tenant_db_binding_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 tenant DB binding events are append-only'$$
CREATE TRIGGER trg_tenant_db_binding_events_no_delete BEFORE DELETE ON tenant_db_binding_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 tenant DB binding events are append-only'$$
CREATE TRIGGER trg_tenant_lifecycle_events_no_update BEFORE UPDATE ON tenant_lifecycle_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 lifecycle events are append-only'$$
CREATE TRIGGER trg_tenant_lifecycle_events_no_delete BEFORE DELETE ON tenant_lifecycle_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 lifecycle events are append-only'$$
CREATE TRIGGER trg_tenant_lifecycle_idempotency_no_update BEFORE UPDATE ON tenant_lifecycle_idempotency
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 lifecycle idempotency receipts are append-only'$$
CREATE TRIGGER trg_tenant_lifecycle_idempotency_no_delete BEFORE DELETE ON tenant_lifecycle_idempotency
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 lifecycle idempotency receipts are append-only'$$
CREATE TRIGGER trg_elevation_lease_events_no_update BEFORE UPDATE ON elevation_lease_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 elevation events are append-only'$$
CREATE TRIGGER trg_elevation_lease_events_no_delete BEFORE DELETE ON elevation_lease_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'KF10 elevation events are append-only'$$

CREATE TRIGGER trg_elevation_lease_revocation_guard BEFORE UPDATE ON elevation_leases
FOR EACH ROW BEGIN
    IF NOT (NEW.id <=> OLD.id) OR NOT (NEW.target_tenant <=> OLD.target_tenant)
       OR NOT (NEW.operator <=> OLD.operator) OR NOT (NEW.capability <=> OLD.capability)
       OR NOT (NEW.scope_paths <=> OLD.scope_paths) OR NOT (NEW.reason <=> OLD.reason)
       OR NOT (NEW.approver <=> OLD.approver) OR NOT (NEW.read_only <=> OLD.read_only)
       OR NOT (NEW.granted_at <=> OLD.granted_at) OR NOT (NEW.expires_at <=> OLD.expires_at) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'elevation lease grant fields are immutable';
    END IF;
    IF OLD.revoked_at IS NOT NULL AND (NOT (NEW.revoked_at <=> OLD.revoked_at)
       OR NOT (NEW.revoked_by <=> OLD.revoked_by)
       OR NOT (NEW.revocation_reason <=> OLD.revocation_reason)) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'elevation lease revocation is permanent';
    END IF;
    IF OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL
       AND (NEW.revoked_by IS NULL OR NEW.revocation_reason IS NULL OR CHAR_LENGTH(TRIM(NEW.revocation_reason)) NOT BETWEEN 1 AND 512) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'elevation lease revocation requires actor and reason';
    END IF;
END$$
DELIMITER ;
