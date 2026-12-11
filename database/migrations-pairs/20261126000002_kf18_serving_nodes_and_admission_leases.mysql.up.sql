-- KF18: durable per-node serving reconciliation evidence and DB-clock admission leases (MySQL/InnoDB).
CREATE TABLE eghil_runtime_serving_nodes (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_incarnation_id BINARY(16) NOT NULL,
    activation_id BINARY(16) NOT NULL,
    authority_event_sequence BIGINT NOT NULL,
    fencing_epoch BIGINT NOT NULL,
    generation BIGINT NOT NULL,
    manifest_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    status VARCHAR(16) NOT NULL,
    state_sequence BIGINT NOT NULL,
    runtime_snapshot_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    executable_bundle_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    verification_report_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    readiness_report_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    failure_code VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (authority_key, node_id),
    KEY ix_kf18_nodes_activation (authority_key, activation_id, status),
    CONSTRAINT fk_kf18_node_head FOREIGN KEY (authority_key)
        REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    CONSTRAINT ck_kf18_node_id CHECK (node_id <> '' AND node_id REGEXP '^[!-~]+$'),
    CONSTRAINT ck_kf18_node_numbers CHECK (authority_event_sequence > 0 AND fencing_epoch > 0 AND generation > 0 AND state_sequence > 0),
    CONSTRAINT ck_kf18_node_digest CHECK (manifest_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf18_node_state CHECK (status IN ('observed','fetching','verified','materialized','published','probing','ready','serving','failed','uncertain','superseded')),
    CONSTRAINT ck_kf18_node_failure CHECK ((status = 'failed' AND failure_code IS NOT NULL) OR status <> 'failed'),
    CONSTRAINT ck_kf18_node_verified CHECK (status NOT IN ('verified','materialized','published','probing','ready','serving') OR (executable_bundle_sha256 IS NOT NULL AND executable_bundle_sha256 REGEXP '^[0-9a-f]{64}$' AND verification_report_sha256 IS NOT NULL AND verification_report_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf18_node_materialized CHECK (status NOT IN ('materialized','published','probing','ready','serving') OR (runtime_snapshot_sha256 IS NOT NULL AND runtime_snapshot_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf18_node_ready CHECK (status NOT IN ('ready','serving') OR (readiness_report_sha256 IS NOT NULL AND readiness_report_sha256 REGEXP '^[0-9a-f]{64}$'))
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_serving_node_events (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    state_sequence BIGINT NOT NULL,
    operation_id BINARY(16) NOT NULL,
    node_incarnation_id BINARY(16) NOT NULL,
    activation_id BINARY(16) NOT NULL,
    authority_event_sequence BIGINT NOT NULL,
    fencing_epoch BIGINT NOT NULL,
    generation BIGINT NOT NULL,
    manifest_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    status VARCHAR(16) NOT NULL,
    runtime_snapshot_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    executable_bundle_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    verification_report_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    readiness_report_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    failure_code VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    request_payload_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (authority_key, node_id, state_sequence),
    UNIQUE KEY uq_kf18_node_operation (authority_key, node_id, operation_id),
    KEY ix_kf18_node_events_activation (authority_key, activation_id, node_id, state_sequence),
    CONSTRAINT fk_kf18_node_event_projection FOREIGN KEY (authority_key, node_id)
        REFERENCES eghil_runtime_serving_nodes(authority_key, node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf18_node_event_numbers CHECK (state_sequence > 0 AND authority_event_sequence > 0 AND fencing_epoch > 0 AND generation > 0),
    CONSTRAINT ck_kf18_node_event_digest CHECK (manifest_sha256 REGEXP '^[0-9a-f]{64}$' AND request_payload_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf18_node_event_optional_digests CHECK ((runtime_snapshot_sha256 IS NULL OR runtime_snapshot_sha256 REGEXP '^[0-9a-f]{64}$') AND (executable_bundle_sha256 IS NULL OR executable_bundle_sha256 REGEXP '^[0-9a-f]{64}$') AND (verification_report_sha256 IS NULL OR verification_report_sha256 REGEXP '^[0-9a-f]{64}$') AND (readiness_report_sha256 IS NULL OR readiness_report_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf18_node_event_state CHECK (status IN ('observed','fetching','verified','materialized','published','probing','ready','serving','failed','uncertain','superseded')),
    CONSTRAINT ck_kf18_node_event_failed CHECK ((status = 'failed' AND failure_code IS NOT NULL) OR status <> 'failed'),
    CONSTRAINT ck_kf18_node_event_verified CHECK (status NOT IN ('verified','materialized','published','probing','ready','serving') OR (executable_bundle_sha256 IS NOT NULL AND executable_bundle_sha256 REGEXP '^[0-9a-f]{64}$' AND verification_report_sha256 IS NOT NULL AND verification_report_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf18_node_event_materialized CHECK (status NOT IN ('materialized','published','probing','ready','serving') OR (runtime_snapshot_sha256 IS NOT NULL AND runtime_snapshot_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf18_node_event_ready CHECK (status NOT IN ('ready','serving') OR (readiness_report_sha256 IS NOT NULL AND readiness_report_sha256 REGEXP '^[0-9a-f]{64}$'))
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_serving_admission_leases (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_incarnation_id BINARY(16) NOT NULL,
    lease_id BINARY(16) NOT NULL,
    activation_id BINARY(16) NOT NULL,
    authority_event_sequence BIGINT NOT NULL,
    fencing_epoch BIGINT NOT NULL,
    generation BIGINT NOT NULL,
    manifest_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    lease_expires_at DATETIME(6) NOT NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (authority_key, node_id),
    UNIQUE KEY uq_kf18_admission_lease (authority_key, lease_id),
    KEY ix_kf18_admission_expiry (authority_key, lease_expires_at),
    KEY ix_kf18_admission_activation_expiry (authority_key, activation_id, lease_expires_at),
    CONSTRAINT fk_kf18_admission_head FOREIGN KEY (authority_key)
        REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    CONSTRAINT fk_kf18_admission_node FOREIGN KEY (authority_key, node_id)
        REFERENCES eghil_runtime_serving_nodes(authority_key, node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf18_admission_numbers CHECK (authority_event_sequence > 0 AND fencing_epoch > 0 AND generation > 0),
    CONSTRAINT ck_kf18_admission_digest CHECK (manifest_sha256 REGEXP '^[0-9a-f]{64}$')
) ENGINE=InnoDB;

DELIMITER $$
CREATE TRIGGER trg_kf18_serving_node_events_no_update
BEFORE UPDATE ON eghil_runtime_serving_node_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'serving node events are append-only'; END$$
CREATE TRIGGER trg_kf18_serving_node_events_no_delete
BEFORE DELETE ON eghil_runtime_serving_node_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'serving node events are append-only'; END$$
DELIMITER ;
