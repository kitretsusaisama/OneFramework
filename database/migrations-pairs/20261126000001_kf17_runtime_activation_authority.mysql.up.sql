-- KF17: durable cross-host runtime activation authority (MySQL/InnoDB).
-- All head/event mutations must share a transaction with the live KF05 fence check.
CREATE TABLE eghil_runtime_activation_heads (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL PRIMARY KEY,
    CONSTRAINT ck_kf17_authority_key CHECK (authority_key <> '' AND authority_key REGEXP '^[ -~]+$'),
    event_sequence BIGINT NOT NULL DEFAULT 0,
    highest_generation BIGINT NOT NULL DEFAULT 0,
    fencing_epoch BIGINT NOT NULL DEFAULT 0,
    active_generation BIGINT NULL,
    active_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    active_activation_id BINARY(16) NULL,
    pending_activation_id BINARY(16) NULL,
    pending_fencing_epoch BIGINT NULL,
    pending_generation BIGINT NULL,
    pending_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    pending_expected_generation BIGINT NULL,
    pending_expected_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'empty',
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT ck_kf17_head_event_sequence CHECK (event_sequence >= 0),
    CONSTRAINT ck_kf17_head_fencing_epoch CHECK (fencing_epoch >= 0),
    CONSTRAINT ck_kf17_head_highest_generation CHECK (highest_generation >= 0),
    CONSTRAINT ck_kf17_head_status CHECK (status IN ('empty','prepared','active')),
    CONSTRAINT ck_kf17_active_identity CHECK (
        (active_generation IS NULL AND active_sha256 IS NULL AND active_activation_id IS NULL)
        OR (active_generation IS NOT NULL AND active_generation > 0 AND active_sha256 IS NOT NULL AND active_sha256 REGEXP '^[0-9a-f]{64}$' AND active_activation_id IS NOT NULL)
    ),
    CONSTRAINT ck_kf17_pending_identity CHECK (
        (pending_activation_id IS NULL AND pending_fencing_epoch IS NULL AND pending_generation IS NULL AND pending_sha256 IS NULL)
        OR (pending_activation_id IS NOT NULL AND pending_fencing_epoch IS NOT NULL AND pending_fencing_epoch > 0 AND pending_generation IS NOT NULL AND pending_generation > 0 AND pending_sha256 IS NOT NULL AND pending_sha256 REGEXP '^[0-9a-f]{64}$')
    ),
    CONSTRAINT ck_kf17_pending_expected_pair CHECK (
        (pending_expected_generation IS NULL AND pending_expected_sha256 IS NULL)
        OR (pending_expected_generation IS NOT NULL AND pending_expected_generation > 0 AND pending_expected_sha256 IS NOT NULL AND pending_expected_sha256 REGEXP '^[0-9a-f]{64}$')
    ),
    CONSTRAINT ck_kf17_status_projection CHECK (
        (status = 'prepared' AND pending_activation_id IS NOT NULL)
        OR (status = 'active' AND pending_activation_id IS NULL AND active_generation IS NOT NULL)
        OR (status = 'empty' AND pending_activation_id IS NULL AND active_generation IS NULL)
    )
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_activation_events (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    event_sequence BIGINT NOT NULL,
    activation_id BINARY(16) NOT NULL,
    event_type VARCHAR(16) NOT NULL,
    fencing_epoch BIGINT NOT NULL,
    intent_fencing_epoch BIGINT NOT NULL,
    target_generation BIGINT NOT NULL,
    target_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    expected_generation BIGINT NULL,
    expected_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    reason_code VARCHAR(64) NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (authority_key, event_sequence),
    UNIQUE KEY uq_kf17_activation_event (authority_key, activation_id, event_type),
    KEY ix_kf17_activation_event_id (authority_key, activation_id, event_sequence),
    CONSTRAINT fk_kf17_activation_event_head FOREIGN KEY (authority_key)
        REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    CONSTRAINT ck_kf17_event_authority_key CHECK (authority_key REGEXP '^[ -~]+$'),
    CONSTRAINT ck_kf17_event_type CHECK (event_type IN ('prepared','activated','rejected')),
    CONSTRAINT ck_kf17_event_fencing CHECK (fencing_epoch > 0 AND intent_fencing_epoch > 0 AND intent_fencing_epoch <= fencing_epoch),
    CONSTRAINT ck_kf17_event_target CHECK (target_generation > 0 AND target_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf17_event_expected_pair CHECK (
        (expected_generation IS NULL AND expected_sha256 IS NULL)
        OR (expected_generation IS NOT NULL AND expected_generation > 0 AND expected_sha256 IS NOT NULL AND expected_sha256 REGEXP '^[0-9a-f]{64}$')
    ),
    CONSTRAINT ck_kf17_event_reason CHECK (
        (event_type = 'rejected' AND reason_code IS NOT NULL AND reason_code REGEXP '^[a-z0-9_-]{1,64}$')
        OR (event_type <> 'rejected' AND reason_code IS NULL)
    )
) ENGINE=InnoDB;


CREATE TRIGGER trg_kf17_runtime_activation_events_no_update
BEFORE UPDATE ON eghil_runtime_activation_events FOR EACH ROW
SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'runtime activation events are append-only';

CREATE TRIGGER trg_kf17_runtime_activation_events_no_delete
BEFORE DELETE ON eghil_runtime_activation_events FOR EACH ROW
SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'runtime activation events are append-only';
