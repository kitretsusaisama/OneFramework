-- KF19: authoritative expected-serving-node inventory and irreversible legacy bridge retirement (MySQL/InnoDB).
CREATE TABLE eghil_runtime_fleet_heads (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL PRIMARY KEY,
    membership_epoch BIGINT NOT NULL DEFAULT 1,
    minimum_protocol_version INT NOT NULL DEFAULT 19,
    inventory_complete BOOLEAN NOT NULL DEFAULT FALSE,
    inventory_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    legacy_bridge_sealed BOOLEAN NOT NULL DEFAULT FALSE,
    sealed_at DATETIME(6) NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT fk_kf19_fleet_head_authority FOREIGN KEY(authority_key) REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    CONSTRAINT ck_kf19_fleet_head_epoch CHECK (membership_epoch > 0),
    CONSTRAINT ck_kf19_fleet_head_protocol CHECK (minimum_protocol_version >= 19),
    CONSTRAINT ck_kf19_fleet_head_seal CHECK ((legacy_bridge_sealed=FALSE AND sealed_at IS NULL AND inventory_complete=FALSE AND inventory_sha256 IS NULL) OR (legacy_bridge_sealed=TRUE AND sealed_at IS NOT NULL AND inventory_sha256 REGEXP '^[0-9a-f]{64}$'))
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_members (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    status VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    membership_epoch BIGINT NOT NULL,
    node_incarnation_id BINARY(16) NULL,
    protocol_version INT NOT NULL DEFAULT 0,
    capabilities_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    failure_code VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY(authority_key,node_id),
    CONSTRAINT fk_kf19_member_head FOREIGN KEY(authority_key) REFERENCES eghil_runtime_fleet_heads(authority_key) ON DELETE RESTRICT,
    CONSTRAINT ck_kf19_member_node CHECK (node_id<>'' AND node_id REGEXP '^[!-~]+$'),
    CONSTRAINT ck_kf19_member_status CHECK (status IN ('expected','enrolled','serving','draining','drained','retired','quarantined')),
    CONSTRAINT ck_kf19_member_numbers CHECK (membership_epoch>0 AND protocol_version>=0),
    CONSTRAINT ck_kf19_member_expected CHECK (status<>'expected' OR (node_incarnation_id IS NULL AND protocol_version=0 AND capabilities_sha256 IS NULL)),
    CONSTRAINT ck_kf19_member_enrolled CHECK (status NOT IN ('enrolled','serving') OR (node_incarnation_id IS NOT NULL AND protocol_version>=19 AND capabilities_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf19_member_failure CHECK ((status='quarantined' AND failure_code IS NOT NULL AND failure_code REGEXP '^[a-z0-9_-]{1,64}$') OR (status<>'quarantined' AND failure_code IS NULL)),
    CONSTRAINT ck_kf19_member_drained CHECK (status NOT IN ('draining','drained') OR (node_incarnation_id IS NOT NULL AND protocol_version>=19 AND capabilities_sha256 REGEXP '^[0-9a-f]{64}$')),
    CONSTRAINT ck_kf19_member_digest CHECK (capabilities_sha256 IS NULL OR capabilities_sha256 REGEXP '^[0-9a-f]{64}$')
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_member_events (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_membership_epoch BIGINT NOT NULL,
    fleet_epoch BIGINT NOT NULL,
    operation_id BINARY(16) NOT NULL,
    status VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_incarnation_id BINARY(16) NULL,
    protocol_version INT NOT NULL,
    capabilities_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    failure_code VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
    request_payload_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY(authority_key,node_id,node_membership_epoch),
    UNIQUE KEY uq_kf19_member_operation(authority_key,operation_id),
    KEY ix_kf19_member_event_fleet_epoch(authority_key,fleet_epoch,node_id),
    CONSTRAINT fk_kf19_member_event FOREIGN KEY(authority_key,node_id) REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf19_member_event_numbers CHECK (node_membership_epoch>0 AND fleet_epoch>0 AND protocol_version>=0),
    CONSTRAINT ck_kf19_member_event_status CHECK (status IN ('expected','enrolled','serving','draining','drained','retired','quarantined')),
    CONSTRAINT ck_kf19_member_event_digest CHECK (request_payload_sha256 REGEXP '^[0-9a-f]{64}$' AND (capabilities_sha256 IS NULL OR capabilities_sha256 REGEXP '^[0-9a-f]{64}$'))
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_head_events (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    fleet_epoch BIGINT NOT NULL,
    event_kind VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    inventory_sha256 VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    actor VARCHAR(512) NOT NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY(authority_key,fleet_epoch),
    CONSTRAINT fk_kf19_fleet_head_event FOREIGN KEY(authority_key) REFERENCES eghil_runtime_fleet_heads(authority_key) ON DELETE RESTRICT,
    CONSTRAINT ck_kf19_fleet_head_event_kind CHECK (event_kind IN ('legacy_bridge_sealed','inventory_attested')),
    CONSTRAINT ck_kf19_fleet_head_event_digest CHECK (inventory_sha256 REGEXP '^[0-9a-f]{64}$')
) ENGINE=InnoDB;

DELIMITER $$
CREATE TRIGGER trg_kf19_member_insert_invalidates_inventory AFTER INSERT ON eghil_runtime_fleet_members FOR EACH ROW
BEGIN
    UPDATE eghil_runtime_fleet_heads SET inventory_complete=FALSE,updated_at=UTC_TIMESTAMP(6)
     WHERE authority_key=NEW.authority_key AND legacy_bridge_sealed=TRUE;
END$$
CREATE TRIGGER trg_kf19_fleet_member_events_no_update BEFORE UPDATE ON eghil_runtime_fleet_member_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF19 fleet member events are append-only'; END$$
CREATE TRIGGER trg_kf19_fleet_member_events_no_delete BEFORE DELETE ON eghil_runtime_fleet_member_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF19 fleet member events are append-only'; END$$
CREATE TRIGGER trg_kf19_fleet_head_events_no_update BEFORE UPDATE ON eghil_runtime_fleet_head_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF19 fleet head events are append-only'; END$$
CREATE TRIGGER trg_kf19_fleet_head_events_no_delete BEFORE DELETE ON eghil_runtime_fleet_head_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF19 fleet head events are append-only'; END$$
DELIMITER ;

INSERT IGNORE INTO eghil_runtime_fleet_heads(authority_key) SELECT authority_key FROM eghil_runtime_activation_heads;
