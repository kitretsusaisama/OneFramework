-- KF23 durable grants, peer certificate enrollment, recipient-key enrollment,
-- and secret-free key-agent audit. Requires MySQL 8.0.22+ / InnoDB (FOR SHARE uses SELECT-only privilege).

CREATE TABLE eghil_runtime_hpke_peer_certificates (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    certificate_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    host_identity_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    certificate_epoch BIGINT NOT NULL,
    status VARCHAR(16) NOT NULL,
    not_before DATETIME(6) NOT NULL,
    not_after DATETIME(6) NOT NULL,
    revoked_at DATETIME(6),
    active_marker TINYINT GENERATED ALWAYS AS (CASE WHEN status='active' THEN 1 ELSE NULL END) STORED,
    created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    PRIMARY KEY(authority_key,node_id,certificate_sha256),
    UNIQUE KEY uq_kf23_peer_cert_digest(certificate_sha256),
    UNIQUE KEY uq_kf23_one_active_peer_cert(authority_key,node_id,active_marker),
    CONSTRAINT fk_kf23_peer_cert_identity FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf23_peer_cert_epoch CHECK(certificate_epoch>0),
    CONSTRAINT ck_kf23_peer_cert_status CHECK(status IN ('active','revoked','retired')),
    CONSTRAINT ck_kf23_peer_cert_digest CHECK(certificate_sha256 REGEXP '^[0-9a-f]{64}$' AND host_identity_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf23_peer_cert_time CHECK(not_after>not_before AND ((status='revoked' AND revoked_at IS NOT NULL) OR (status<>'revoked' AND revoked_at IS NULL)))
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_hpke_recipient_keys (
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    recipient_key_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    public_key_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    key_epoch BIGINT NOT NULL,
    status VARCHAR(16) NOT NULL,
    not_before DATETIME(6) NOT NULL,
    not_after DATETIME(6) NOT NULL,
    revoked_at DATETIME(6),
    active_marker TINYINT GENERATED ALWAYS AS (CASE WHEN status='active' THEN 1 ELSE NULL END) STORED,
    created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    PRIMARY KEY(authority_key,node_id,recipient_key_id),
    UNIQUE KEY uq_kf23_recipient_public_digest(authority_key,node_id,public_key_sha256),
    UNIQUE KEY uq_kf23_one_active_recipient(authority_key,node_id,active_marker),
    CONSTRAINT fk_kf23_recipient_identity FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf23_recipient_epoch CHECK(key_epoch>0),
    CONSTRAINT ck_kf23_recipient_status CHECK(status IN ('active','revoked','retired')),
    CONSTRAINT ck_kf23_recipient_digest CHECK(public_key_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf23_recipient_time CHECK(not_after>not_before AND ((status='revoked' AND revoked_at IS NOT NULL) OR (status<>'revoked' AND revoked_at IS NULL)))
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_hpke_key_agent_grants (
    jti VARCHAR(256) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL PRIMARY KEY,
    grant_id VARCHAR(256) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    challenge_id BINARY(16) NOT NULL,
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    attestation_id BINARY(16) NOT NULL,
    claims_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    host_identity_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    client_certificate_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    tenant_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    artifact_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    release_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    recipient_key_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    recipient_public_key_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    envelope_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    aad_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    runtime_generation BIGINT NOT NULL,
    fencing_token BIGINT NOT NULL,
    policy_epoch BIGINT NOT NULL,
    issued_at DATETIME(6) NOT NULL,
    expires_at DATETIME(6) NOT NULL,
    consumed_at DATETIME(6),
    created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    UNIQUE KEY uq_kf23_grant_id(grant_id),
    UNIQUE KEY uq_kf23_challenge_id(challenge_id),
    UNIQUE KEY uq_kf23_jti_grant_challenge(jti,grant_id,challenge_id),
    KEY ix_kf23_grants_pending(authority_key,node_id,expires_at),
    CONSTRAINT fk_kf23_grant_attestation FOREIGN KEY(attestation_id)
      REFERENCES eghil_runtime_fleet_host_attestations(attestation_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf23_grant_recipient FOREIGN KEY(authority_key,node_id,recipient_key_id)
      REFERENCES eghil_runtime_hpke_recipient_keys(authority_key,node_id,recipient_key_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf23_grant_challenge FOREIGN KEY(authority_key,node_id,challenge_id)
      REFERENCES eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf23_grant_hashes CHECK(claims_sha256 REGEXP '^[0-9a-f]{64}$' AND host_identity_sha256 REGEXP '^[0-9a-f]{64}$' AND client_certificate_sha256 REGEXP '^[0-9a-f]{64}$' AND recipient_public_key_sha256 REGEXP '^[0-9a-f]{64}$' AND envelope_sha256 REGEXP '^[0-9a-f]{64}$' AND aad_sha256 REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT ck_kf23_grant_epochs CHECK(runtime_generation>0 AND fencing_token>0 AND policy_epoch>0),
    CONSTRAINT ck_kf23_grant_time CHECK(expires_at>issued_at AND expires_at<=DATE_ADD(issued_at,INTERVAL 5 MINUTE)),
    CONSTRAINT ck_kf23_grant_consumed CHECK(consumed_at IS NULL OR consumed_at>=created_at)
) ENGINE=InnoDB;

CREATE TABLE eghil_runtime_hpke_key_agent_audit (
    event_id BINARY(16) NOT NULL PRIMARY KEY,
    outcome VARCHAR(32) NOT NULL,
    jti VARCHAR(256) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    grant_id VARCHAR(256) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    challenge_id BINARY(16) NOT NULL,
    attestation_id BINARY(16) NOT NULL,
    authority_key VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    node_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    host_identity_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    client_certificate_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    tenant_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    artifact_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    release_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    recipient_key_id VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    recipient_public_key_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    envelope_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    aad_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    runtime_generation BIGINT NOT NULL,
    fencing_token BIGINT NOT NULL,
    policy_epoch BIGINT NOT NULL,
    recorded_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    terminal_marker TINYINT GENERATED ALWAYS AS (CASE WHEN outcome IN ('decryption_succeeded','decryption_rejected') THEN 1 ELSE NULL END) STORED,
    UNIQUE KEY uq_kf23_audit_grant_outcome(grant_id,outcome),
    UNIQUE KEY uq_kf23_audit_one_terminal(grant_id,terminal_marker),
    KEY ix_kf23_key_agent_audit_grant(grant_id,recorded_at),
    CONSTRAINT fk_kf23_audit_grant FOREIGN KEY(jti,grant_id,challenge_id)
      REFERENCES eghil_runtime_hpke_key_agent_grants(jti,grant_id,challenge_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf23_audit_attestation FOREIGN KEY(attestation_id)
      REFERENCES eghil_runtime_fleet_host_attestations(attestation_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf23_audit_outcome CHECK(outcome IN ('authorization_consumed','decryption_succeeded','decryption_rejected'))
) ENGINE=InnoDB;

DELIMITER $$
CREATE TRIGGER trg_kf23_grant_consume_once BEFORE UPDATE ON eghil_runtime_hpke_key_agent_grants FOR EACH ROW
BEGIN
  IF OLD.consumed_at IS NOT NULL OR NEW.consumed_at IS NULL
     OR NEW.jti<>OLD.jti OR NEW.grant_id<>OLD.grant_id OR NEW.challenge_id<>OLD.challenge_id
     OR NEW.authority_key<>OLD.authority_key OR NEW.node_id<>OLD.node_id OR NEW.attestation_id<>OLD.attestation_id
     OR NEW.claims_sha256<>OLD.claims_sha256 OR NEW.host_identity_sha256<>OLD.host_identity_sha256
     OR NEW.client_certificate_sha256<>OLD.client_certificate_sha256 OR NEW.tenant_id<>OLD.tenant_id
     OR NEW.artifact_id<>OLD.artifact_id OR NEW.release_id<>OLD.release_id OR NEW.recipient_key_id<>OLD.recipient_key_id
     OR NEW.recipient_public_key_sha256<>OLD.recipient_public_key_sha256 OR NEW.envelope_sha256<>OLD.envelope_sha256
     OR NEW.aad_sha256<>OLD.aad_sha256 OR NEW.runtime_generation<>OLD.runtime_generation
     OR NEW.fencing_token<>OLD.fencing_token OR NEW.policy_epoch<>OLD.policy_epoch
     OR NEW.issued_at<>OLD.issued_at OR NEW.expires_at<>OLD.expires_at OR NEW.created_at<>OLD.created_at THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 grant is immutable and may be consumed exactly once';
  END IF;
END$$
CREATE TRIGGER trg_kf23_key_agent_audit_no_update BEFORE UPDATE ON eghil_runtime_hpke_key_agent_audit FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 key-agent audit is append-only'; END$$
CREATE TRIGGER trg_kf23_key_agent_audit_no_delete BEFORE DELETE ON eghil_runtime_hpke_key_agent_audit FOR EACH ROW
BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='KF23 key-agent audit is append-only'; END$$
DELIMITER ;

-- MySQL has no PostgreSQL-style row policies. Create separate accounts outside
-- migrations and grant only the following table/column rights:
--   eghil_key_agent: SELECT on KF17/KF18/KF19/KF20 state tables and peer,
--     recipient and grant tables; UPDATE(updated_at) on expected_host_identities
--     solely to acquire the parent-row FK fence with FOR UPDATE; UPDATE(consumed_at)
--     on grants; INSERT on audit. Do not grant broader UPDATE.
--   eghil_trust_verifier: KF20 issuer rights plus SELECT on the authority/serving
--     projections, peer/recipient registries, and SELECT/INSERT on grants.
-- Both CURRENT_BINDING_SQL paths use FOR SHARE (read-only state locks). The
-- separate identity-parent fence uses FOR UPDATE; grant consumption uses FOR
-- UPDATE on the grant row and only UPDATE(consumed_at).
-- Do not share either credential with tenant APIs or the general platform role.
