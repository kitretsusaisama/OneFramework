-- KF23 credential lifecycle: monotonic peer-certificate/recipient-key epochs,
-- explicit one-way retirement/revocation and append-only operation receipts.
ALTER TABLE eghil_runtime_hpke_peer_certificates
  ADD UNIQUE KEY uq_kf23_peer_certificate_epoch(authority_key,node_id,certificate_epoch);
ALTER TABLE eghil_runtime_hpke_recipient_keys
  ADD UNIQUE KEY uq_kf23_recipient_key_epoch(authority_key,node_id,key_epoch);

CREATE TABLE eghil_runtime_hpke_key_lifecycle_events (
    event_id BINARY(16) NOT NULL PRIMARY KEY,
    correlation_id BINARY(16) NOT NULL,
    command_sha256 CHAR(64) NOT NULL,
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    credential_kind VARCHAR(32) NOT NULL,
    action VARCHAR(16) NOT NULL,
    credential_id VARCHAR(512) NOT NULL,
    previous_credential_id VARCHAR(512),
    credential_sha256 CHAR(64) NOT NULL,
    epoch BIGINT NOT NULL,
    actor_id VARCHAR(256) NOT NULL,
    reason_code VARCHAR(64) NOT NULL,
    occurred_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    UNIQUE KEY uq_kf23_key_lifecycle_correlation(correlation_id),
    UNIQUE KEY uq_kf23_key_lifecycle_epoch_action(authority_key,node_id,credential_kind,epoch,action),
    KEY ix_kf23_key_lifecycle_host_time(authority_key,node_id,occurred_at),
    CONSTRAINT fk_kf23_key_lifecycle_host FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf23_key_lifecycle_kind CHECK (credential_kind IN ('peer_certificate','recipient_key')),
    CONSTRAINT ck_kf23_key_lifecycle_action CHECK (action IN ('enrolled','rotated','revoked')),
    CONSTRAINT ck_kf23_key_lifecycle_digest CHECK (command_sha256 REGEXP '^[0-9a-f]{64}$' AND credential_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf23_key_lifecycle_epoch CHECK (epoch > 0),
    CONSTRAINT ck_kf23_key_lifecycle_reason CHECK (reason_code REGEXP '^[a-z0-9._-]+$')
) ENGINE=InnoDB;

-- Transactional counters replace unsafe reads of the table currently modified
-- by a BEFORE INSERT trigger. Existing rows seed the monotonic epoch values.
CREATE TABLE eghil_runtime_hpke_credential_epoch_counters (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    credential_kind VARCHAR(32) NOT NULL,
    last_epoch BIGINT NOT NULL,
    PRIMARY KEY(authority_key,node_id,credential_kind),
    CONSTRAINT ck_kf23_credential_epoch_kind CHECK (credential_kind IN ('peer_certificate','recipient_key')),
    CONSTRAINT ck_kf23_credential_epoch_nonnegative CHECK (last_epoch >= 0),
    CONSTRAINT fk_kf23_credential_epoch_host FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT
) ENGINE=InnoDB;
INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
SELECT authority_key,node_id,'peer_certificate',MAX(certificate_epoch)
FROM eghil_runtime_hpke_peer_certificates GROUP BY authority_key,node_id;
INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
SELECT authority_key,node_id,'recipient_key',MAX(key_epoch)
FROM eghil_runtime_hpke_recipient_keys GROUP BY authority_key,node_id;

DELIMITER $$
CREATE TRIGGER trg_kf23_peer_certificate_epoch_guard
BEFORE INSERT ON eghil_runtime_hpke_peer_certificates
FOR EACH ROW
BEGIN
  DECLARE expected_epoch BIGINT;
  DECLARE current_epoch BIGINT;
  DECLARE expected_host VARCHAR(64);
  SELECT host_identity_sha256 INTO expected_host
    FROM eghil_runtime_fleet_expected_host_identities
    WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id FOR UPDATE;
  INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
    VALUES(NEW.authority_key,NEW.node_id,'peer_certificate',0)
    ON DUPLICATE KEY UPDATE last_epoch=last_epoch;
  SELECT last_epoch INTO current_epoch
    FROM eghil_runtime_hpke_credential_epoch_counters
    WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id
      AND credential_kind='peer_certificate' FOR UPDATE;
  SET expected_epoch = current_epoch + 1;
  IF expected_host IS NULL OR NEW.host_identity_sha256 <> expected_host
     OR NEW.certificate_epoch <> expected_epoch THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 peer certificate identity/epoch is not the next enrolled value';
  END IF;
  UPDATE eghil_runtime_hpke_credential_epoch_counters SET last_epoch=expected_epoch
    WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id AND credential_kind='peer_certificate';
END$$

CREATE TRIGGER trg_kf23_recipient_key_epoch_guard
BEFORE INSERT ON eghil_runtime_hpke_recipient_keys
FOR EACH ROW
BEGIN
  DECLARE expected_epoch BIGINT;
  DECLARE current_epoch BIGINT;
  DECLARE locked_authority VARCHAR(160);
  SELECT authority_key INTO locked_authority
    FROM eghil_runtime_fleet_expected_host_identities
    WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id FOR UPDATE;
  INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
    VALUES(NEW.authority_key,NEW.node_id,'recipient_key',0)
    ON DUPLICATE KEY UPDATE last_epoch=last_epoch;
  SELECT last_epoch INTO current_epoch
    FROM eghil_runtime_hpke_credential_epoch_counters
    WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id
      AND credential_kind='recipient_key' FOR UPDATE;
  SET expected_epoch = current_epoch + 1;
  IF expected_epoch IS NULL OR NEW.key_epoch <> expected_epoch THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 recipient key epoch is not the next enrolled value';
  END IF;
  UPDATE eghil_runtime_hpke_credential_epoch_counters SET last_epoch=expected_epoch
    WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id AND credential_kind='recipient_key';
END$$

CREATE TRIGGER trg_kf23_peer_certificate_lifecycle_immutable
BEFORE UPDATE ON eghil_runtime_hpke_peer_certificates
FOR EACH ROW
BEGIN
  IF NEW.authority_key <> OLD.authority_key OR NEW.node_id <> OLD.node_id
     OR NEW.certificate_sha256 <> OLD.certificate_sha256
     OR NEW.host_identity_sha256 <> OLD.host_identity_sha256
     OR NEW.certificate_epoch <> OLD.certificate_epoch
     OR NEW.not_before <> OLD.not_before OR NEW.not_after <> OLD.not_after
     OR NEW.created_at <> OLD.created_at OR OLD.status <> 'active'
     OR NEW.status NOT IN ('retired','revoked')
     OR (NEW.status='retired' AND NEW.revoked_at IS NOT NULL)
     OR (NEW.status='revoked' AND (NEW.revoked_at IS NULL OR OLD.revoked_at IS NOT NULL)) THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 peer certificate permits only one-way active->retired/revoked transition';
  END IF;
END$$
CREATE TRIGGER trg_kf23_peer_certificate_no_delete
BEFORE DELETE ON eghil_runtime_hpke_peer_certificates
FOR EACH ROW
BEGIN
  SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 peer certificate lifecycle rows cannot be deleted';
END$$

CREATE TRIGGER trg_kf23_recipient_key_lifecycle_immutable
BEFORE UPDATE ON eghil_runtime_hpke_recipient_keys
FOR EACH ROW
BEGIN
  IF NEW.authority_key <> OLD.authority_key OR NEW.node_id <> OLD.node_id
     OR NEW.recipient_key_id <> OLD.recipient_key_id
     OR NEW.public_key_sha256 <> OLD.public_key_sha256
     OR NEW.key_epoch <> OLD.key_epoch
     OR NEW.not_before <> OLD.not_before OR NEW.not_after <> OLD.not_after
     OR NEW.created_at <> OLD.created_at OR OLD.status <> 'active'
     OR NEW.status NOT IN ('retired','revoked')
     OR (NEW.status='retired' AND NEW.revoked_at IS NOT NULL)
     OR (NEW.status='revoked' AND (NEW.revoked_at IS NULL OR OLD.revoked_at IS NOT NULL)) THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 recipient key permits only one-way active->retired/revoked transition';
  END IF;
END$$
CREATE TRIGGER trg_kf23_recipient_key_no_delete
BEFORE DELETE ON eghil_runtime_hpke_recipient_keys
FOR EACH ROW
BEGIN
  SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 recipient key lifecycle rows cannot be deleted';
END$$

CREATE TRIGGER trg_kf23_key_lifecycle_event_immutable_update
BEFORE UPDATE ON eghil_runtime_hpke_key_lifecycle_events
FOR EACH ROW
BEGIN
  SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 key lifecycle events are append-only';
END$$
CREATE TRIGGER trg_kf23_key_lifecycle_event_immutable_delete
BEFORE DELETE ON eghil_runtime_hpke_key_lifecycle_events
FOR EACH ROW
BEGIN
  SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 key lifecycle events are append-only';
END$$
DELIMITER ;

GRANT SELECT,INSERT ON `YOUR_DB`.eghil_runtime_hpke_key_lifecycle_events TO 'eghil_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.eghil_runtime_hpke_key_lifecycle_events TO 'eghil_platform'@'%';
REVOKE ALL PRIVILEGES ON `YOUR_DB`.eghil_runtime_hpke_key_lifecycle_events FROM 'eghil_key_agent'@'%';
