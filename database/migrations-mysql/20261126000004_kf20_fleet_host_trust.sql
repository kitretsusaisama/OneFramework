-- KF20: MySQL/InnoDB mirror of challenge-bound serving-host trust persistence.
CREATE TABLE eghil_runtime_fleet_trust_policies (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin PRIMARY KEY,
    policy_epoch BIGINT NOT NULL,
    operation_id BINARY(16) NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL,
    identity_provider_root_sha256 CHAR(64) NOT NULL,
    minimum_protocol_version INT NOT NULL,
    max_attestation_ttl_ms BIGINT NOT NULL,
    max_attestation_age_ms BIGINT NOT NULL,
    clock_skew_allowance_ms BIGINT NOT NULL,
    require_hardware_backed BOOLEAN NOT NULL,
    allowed_identity_issuers JSON NOT NULL,
    required_runtime_measurement_sha256 CHAR(64),
    updated_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    CONSTRAINT ck_kf20_policy_epoch CHECK (policy_epoch > 0),
    CONSTRAINT ck_kf20_policy_roots CHECK (trust_root_sha256 REGEXP '^[0-9a-f]{64}$' AND identity_provider_root_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf20_policy_protocol CHECK (minimum_protocol_version >= 20),
    CONSTRAINT ck_kf20_policy_ttl CHECK (max_attestation_ttl_ms BETWEEN 1 AND 900000),
    CONSTRAINT ck_kf20_policy_age CHECK (max_attestation_age_ms BETWEEN 1 AND 900000),
    CONSTRAINT ck_kf20_policy_skew CHECK (clock_skew_allowance_ms BETWEEN 0 AND 120000)
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_trust_policy_events (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    policy_epoch BIGINT NOT NULL,
    operation_id BINARY(16) NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL,
    identity_provider_root_sha256 CHAR(64) NOT NULL,
    policy_json JSON NOT NULL,
    recorded_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    PRIMARY KEY(authority_key, policy_epoch),
    UNIQUE KEY uq_kf20_policy_operation(authority_key, operation_id),
    UNIQUE KEY uq_kf20_policy_roots(authority_key, policy_epoch, trust_root_sha256, identity_provider_root_sha256),
    CONSTRAINT ck_kf20_policy_event_roots CHECK (trust_root_sha256 REGEXP '^[0-9a-f]{64}$' AND identity_provider_root_sha256 REGEXP '^[0-9a-f]{64}$')
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_expected_host_identities (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    identity_epoch BIGINT NOT NULL,
    operation_id BINARY(16) NOT NULL,
    host_identity_issuer VARCHAR(96) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    PRIMARY KEY(authority_key,node_id),
    UNIQUE KEY uq_kf20_expected_host_operation(authority_key,operation_id),
    CONSTRAINT fk_kf20_expected_host_member FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf20_expected_host_epoch CHECK (identity_epoch > 0),
    CONSTRAINT ck_kf20_expected_host_digest CHECK (host_identity_sha256 REGEXP '^[0-9a-f]{64}$')
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_expected_host_identity_events (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    identity_epoch BIGINT NOT NULL,
    operation_id BINARY(16) NOT NULL,
    host_identity_issuer VARCHAR(96) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL,
    recorded_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    PRIMARY KEY(authority_key,node_id,identity_epoch),
    UNIQUE KEY uq_kf20_expected_host_event_operation(authority_key,operation_id),
    CONSTRAINT fk_kf20_expected_host_event_member FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf20_expected_host_event_epoch CHECK (identity_epoch > 0),
    CONSTRAINT ck_kf20_expected_host_event_digest CHECK (host_identity_sha256 REGEXP '^[0-9a-f]{64}$')
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_attestation_challenges (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    challenge_id BINARY(16) NOT NULL,
    host_identity_epoch BIGINT NOT NULL,
    policy_epoch BIGINT NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL,
    identity_provider_root_sha256 CHAR(64) NOT NULL,
    nonce CHAR(32) NOT NULL,
    issued_at DATETIME(6) NOT NULL,
    expires_at DATETIME(6) NOT NULL,
    consumed_at DATETIME(6),
    PRIMARY KEY(authority_key, node_id, challenge_id),
    UNIQUE KEY uq_kf20_challenge_nonce(authority_key, nonce),
    KEY ix_kf20_challenge_expiry(expires_at),
    CONSTRAINT fk_kf20_challenge_member FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf20_challenge_host_identity FOREIGN KEY(authority_key,node_id) REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf20_challenge_identity_event FOREIGN KEY(authority_key,node_id,host_identity_epoch) REFERENCES eghil_runtime_fleet_expected_host_identity_events(authority_key,node_id,identity_epoch) ON DELETE RESTRICT,
    CONSTRAINT fk_kf20_challenge_policy_event FOREIGN KEY(authority_key,policy_epoch,trust_root_sha256,identity_provider_root_sha256) REFERENCES eghil_runtime_fleet_trust_policy_events(authority_key,policy_epoch,trust_root_sha256,identity_provider_root_sha256) ON DELETE RESTRICT,
    CONSTRAINT ck_kf20_challenge_epoch CHECK (host_identity_epoch > 0 AND policy_epoch > 0),
    CONSTRAINT ck_kf20_challenge_roots CHECK (trust_root_sha256 REGEXP '^[0-9a-f]{64}$' AND identity_provider_root_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf20_challenge_nonce CHECK (nonce REGEXP '^[0-9a-f]{32}$'),
    CONSTRAINT ck_kf20_challenge_time CHECK (expires_at > issued_at)
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_fleet_host_attestations (
    attestation_id BINARY(16) PRIMARY KEY,
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_incarnation_id BINARY(16) NOT NULL,
    challenge_id BINARY(16) NOT NULL,
    challenge_nonce CHAR(32) NOT NULL,
    key_id VARCHAR(128) NOT NULL,
    statement_sha256 CHAR(64) NOT NULL,
    signed_statement MEDIUMBLOB NOT NULL,
    signature_envelope_json TEXT NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL,
    policy_epoch BIGINT NOT NULL,
    protocol_version INT NOT NULL,
    capabilities_sha256 CHAR(64) NOT NULL,
    executable_bundle_sha256 CHAR(64) NOT NULL,
    runtime_measurement_sha256 CHAR(64) NOT NULL,
    host_identity_epoch BIGINT NOT NULL,
    host_identity_issuer VARCHAR(96) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL,
    boot_id_sha256 CHAR(64) NOT NULL,
    hardware_backed BOOLEAN NOT NULL,
    issued_at DATETIME(6) NOT NULL,
    expires_at DATETIME(6) NOT NULL,
    verified_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    UNIQUE KEY uq_kf20_attestation_challenge(authority_key,node_id,challenge_id),
    KEY ix_kf20_attestation_current(authority_key,node_id,verified_at),
    CONSTRAINT fk_kf20_attestation_challenge FOREIGN KEY(authority_key,node_id,challenge_id)
      REFERENCES eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf20_attestation_host_identity FOREIGN KEY(authority_key,node_id) REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf20_attestation_identity_event FOREIGN KEY(authority_key,node_id,host_identity_epoch) REFERENCES eghil_runtime_fleet_expected_host_identity_events(authority_key,node_id,identity_epoch) ON DELETE RESTRICT,
    CONSTRAINT ck_kf20_attestation_epoch CHECK (host_identity_epoch > 0),
    CONSTRAINT ck_kf20_attestation_protocol CHECK (protocol_version >= 20),
    CONSTRAINT ck_kf20_attestation_expiry CHECK (expires_at > issued_at)
) ENGINE=InnoDB;

DELIMITER $$
CREATE TRIGGER trg_kf20_challenge_consume_once BEFORE UPDATE ON eghil_runtime_fleet_attestation_challenges FOR EACH ROW
BEGIN
  IF OLD.consumed_at IS NOT NULL OR NEW.consumed_at IS NULL
     OR NEW.authority_key <> OLD.authority_key OR NEW.node_id <> OLD.node_id
     OR NEW.challenge_id <> OLD.challenge_id OR NEW.host_identity_epoch <> OLD.host_identity_epoch
     OR NEW.policy_epoch <> OLD.policy_epoch OR NEW.trust_root_sha256 <> OLD.trust_root_sha256
     OR NEW.identity_provider_root_sha256 <> OLD.identity_provider_root_sha256 OR NEW.nonce <> OLD.nonce
     OR NEW.issued_at <> OLD.issued_at OR NEW.expires_at <> OLD.expires_at THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 challenge is immutable and may be consumed exactly once';
  END IF;
END$$
CREATE TRIGGER trg_kf20_attestations_no_update BEFORE UPDATE ON eghil_runtime_fleet_host_attestations FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 host attestations are append-only'; END$$
CREATE TRIGGER trg_kf20_attestations_no_delete BEFORE DELETE ON eghil_runtime_fleet_host_attestations FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 host attestations are append-only'; END$$
CREATE TRIGGER trg_kf20_expected_host_events_no_update BEFORE UPDATE ON eghil_runtime_fleet_expected_host_identity_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 expected host identity events are append-only'; END$$
CREATE TRIGGER trg_kf20_expected_host_events_no_delete BEFORE DELETE ON eghil_runtime_fleet_expected_host_identity_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 expected host identity events are append-only'; END$$
CREATE TRIGGER trg_kf20_policy_events_no_update BEFORE UPDATE ON eghil_runtime_fleet_trust_policy_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 trust policy events are append-only'; END$$
CREATE TRIGGER trg_kf20_policy_events_no_delete BEFORE DELETE ON eghil_runtime_fleet_trust_policy_events FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF20 trust policy events are append-only'; END$$
DELIMITER ;

-- MySQL accounts are provisioned outside migrations. The migration runner's DBA
-- account must create `eghil_platform` and `eghil_trust_verifier` before this
-- migration. Apply least-privilege grants for the configured schema:
--   platform: SELECT on trust_policies, policy_events, expected_host_identities,
--             expected_host_identity_events and host_attestations; no challenge
--             access and no writes to any KF20 trust table.
--   trust_verifier: SELECT/INSERT/UPDATE on trust_policies and expected_host_identities;
--                   SELECT/INSERT on policy_events, expected_host_identity_events,
--                   and host_attestations; SELECT/INSERT/UPDATE on challenges.
-- The verifier account must not be shared with ordinary APIs or fleet workers.

