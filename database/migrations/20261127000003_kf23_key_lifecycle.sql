-- KF23 credential lifecycle: monotonic peer-certificate/recipient-key epochs,
-- explicit one-way retirement/revocation and append-only operation receipts.
CREATE UNIQUE INDEX uq_kf23_peer_certificate_epoch
  ON eghil_runtime_hpke_peer_certificates(authority_key,node_id,certificate_epoch);
CREATE UNIQUE INDEX uq_kf23_recipient_key_epoch
  ON eghil_runtime_hpke_recipient_keys(authority_key,node_id,key_epoch);

-- Per-host monotonic counters avoid reading the table currently being modified
-- from a BEFORE INSERT trigger (required for MySQL compatibility). Existing
-- enrollment rows are folded into the counter before guards are installed.
CREATE TABLE eghil_runtime_hpke_credential_epoch_counters (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    credential_kind TEXT NOT NULL CHECK (credential_kind IN ('peer_certificate','recipient_key')),
    last_epoch BIGINT NOT NULL CHECK (last_epoch >= 0),
    PRIMARY KEY(authority_key,node_id,credential_kind),
    FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT
);
INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
SELECT authority_key,node_id,'peer_certificate',MAX(certificate_epoch)
FROM eghil_runtime_hpke_peer_certificates GROUP BY authority_key,node_id;
INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
SELECT authority_key,node_id,'recipient_key',MAX(key_epoch)
FROM eghil_runtime_hpke_recipient_keys GROUP BY authority_key,node_id;

CREATE TABLE eghil_runtime_hpke_key_lifecycle_events (
    event_id UUID PRIMARY KEY,
    correlation_id UUID NOT NULL UNIQUE,
    command_sha256 CHAR(64) NOT NULL CHECK (command_sha256 ~ '^[0-9a-f]{64}$'),
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    credential_kind TEXT NOT NULL CHECK (credential_kind IN ('peer_certificate','recipient_key')),
    action TEXT NOT NULL CHECK (action IN ('enrolled','rotated','revoked')),
    credential_id VARCHAR(512) NOT NULL,
    previous_credential_id VARCHAR(512),
    credential_sha256 CHAR(64) NOT NULL CHECK (credential_sha256 ~ '^[0-9a-f]{64}$'),
    epoch BIGINT NOT NULL CHECK (epoch > 0),
    actor_id VARCHAR(256) NOT NULL,
    reason_code VARCHAR(64) NOT NULL CHECK (reason_code ~ '^[a-z0-9._-]+$'),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    UNIQUE(authority_key,node_id,credential_kind,epoch,action)
);
CREATE INDEX ix_kf23_key_lifecycle_host_time
  ON eghil_runtime_hpke_key_lifecycle_events(authority_key,node_id,occurred_at DESC);

CREATE OR REPLACE FUNCTION kf23_peer_certificate_epoch_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE expected_epoch BIGINT;
DECLARE expected_host TEXT;
DECLARE current_epoch BIGINT;
BEGIN
    PERFORM 1 FROM eghil_runtime_fleet_expected_host_identities
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id FOR UPDATE;
    SELECT host_identity_sha256 INTO expected_host
      FROM eghil_runtime_fleet_expected_host_identities
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id;
    INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
      VALUES(NEW.authority_key,NEW.node_id,'peer_certificate',0)
      ON CONFLICT(authority_key,node_id,credential_kind) DO NOTHING;
    SELECT last_epoch INTO current_epoch
      FROM eghil_runtime_hpke_credential_epoch_counters
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id
        AND credential_kind='peer_certificate' FOR UPDATE;
    expected_epoch := current_epoch + 1;
    IF expected_host IS NULL OR NEW.host_identity_sha256 <> expected_host
       OR NEW.certificate_epoch <> expected_epoch THEN
      RAISE EXCEPTION 'KF23 peer certificate identity/epoch is not the next enrolled value';
    END IF;
    UPDATE eghil_runtime_hpke_credential_epoch_counters SET last_epoch=expected_epoch
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id AND credential_kind='peer_certificate';
    RETURN NEW;
END $$;
CREATE TRIGGER trg_kf23_peer_certificate_epoch_guard
BEFORE INSERT ON eghil_runtime_hpke_peer_certificates
FOR EACH ROW EXECUTE FUNCTION kf23_peer_certificate_epoch_guard();

CREATE OR REPLACE FUNCTION kf23_recipient_key_epoch_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE expected_epoch BIGINT;
DECLARE current_epoch BIGINT;
BEGIN
    PERFORM 1 FROM eghil_runtime_fleet_expected_host_identities
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id FOR UPDATE;
    INSERT INTO eghil_runtime_hpke_credential_epoch_counters(authority_key,node_id,credential_kind,last_epoch)
      VALUES(NEW.authority_key,NEW.node_id,'recipient_key',0)
      ON CONFLICT(authority_key,node_id,credential_kind) DO NOTHING;
    SELECT last_epoch INTO current_epoch
      FROM eghil_runtime_hpke_credential_epoch_counters
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id
        AND credential_kind='recipient_key' FOR UPDATE;
    expected_epoch := current_epoch + 1;
    IF NEW.key_epoch <> expected_epoch THEN
      RAISE EXCEPTION 'KF23 recipient key epoch is not the next enrolled value';
    END IF;
    UPDATE eghil_runtime_hpke_credential_epoch_counters SET last_epoch=expected_epoch
      WHERE authority_key=NEW.authority_key AND node_id=NEW.node_id AND credential_kind='recipient_key';
    RETURN NEW;
END $$;
CREATE TRIGGER trg_kf23_recipient_key_epoch_guard
BEFORE INSERT ON eghil_runtime_hpke_recipient_keys
FOR EACH ROW EXECUTE FUNCTION kf23_recipient_key_epoch_guard();

CREATE OR REPLACE FUNCTION kf23_peer_certificate_lifecycle_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' THEN
      RAISE EXCEPTION 'KF23 peer certificate lifecycle rows cannot be deleted';
    END IF;
    IF NEW.authority_key <> OLD.authority_key OR NEW.node_id <> OLD.node_id
       OR NEW.certificate_sha256 <> OLD.certificate_sha256
       OR NEW.host_identity_sha256 <> OLD.host_identity_sha256
       OR NEW.certificate_epoch <> OLD.certificate_epoch
       OR NEW.not_before <> OLD.not_before OR NEW.not_after <> OLD.not_after
       OR NEW.created_at <> OLD.created_at OR OLD.status <> 'active'
       OR NEW.status NOT IN ('retired','revoked')
       OR (NEW.status='retired' AND NEW.revoked_at IS NOT NULL)
       OR (NEW.status='revoked' AND (NEW.revoked_at IS NULL OR OLD.revoked_at IS NOT NULL)) THEN
      RAISE EXCEPTION 'KF23 peer certificate permits only one-way active->retired/revoked transition';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER trg_kf23_peer_certificate_lifecycle_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_hpke_peer_certificates
FOR EACH ROW EXECUTE FUNCTION kf23_peer_certificate_lifecycle_immutable();

CREATE OR REPLACE FUNCTION kf23_recipient_key_lifecycle_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' THEN
      RAISE EXCEPTION 'KF23 recipient key lifecycle rows cannot be deleted';
    END IF;
    IF NEW.authority_key <> OLD.authority_key OR NEW.node_id <> OLD.node_id
       OR NEW.recipient_key_id <> OLD.recipient_key_id
       OR NEW.public_key_sha256 <> OLD.public_key_sha256
       OR NEW.key_epoch <> OLD.key_epoch
       OR NEW.not_before <> OLD.not_before OR NEW.not_after <> OLD.not_after
       OR NEW.created_at <> OLD.created_at OR OLD.status <> 'active'
       OR NEW.status NOT IN ('retired','revoked')
       OR (NEW.status='retired' AND NEW.revoked_at IS NOT NULL)
       OR (NEW.status='revoked' AND (NEW.revoked_at IS NULL OR OLD.revoked_at IS NOT NULL)) THEN
      RAISE EXCEPTION 'KF23 recipient key permits only one-way active->retired/revoked transition';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER trg_kf23_recipient_key_lifecycle_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_hpke_recipient_keys
FOR EACH ROW EXECUTE FUNCTION kf23_recipient_key_lifecycle_immutable();

CREATE OR REPLACE FUNCTION kf23_key_lifecycle_event_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'KF23 key lifecycle events are append-only' USING ERRCODE='55000';
END $$;
CREATE TRIGGER trg_kf23_key_lifecycle_event_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_hpke_key_lifecycle_events
FOR EACH ROW EXECUTE FUNCTION kf23_key_lifecycle_event_immutable();

ALTER TABLE eghil_runtime_hpke_key_lifecycle_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_hpke_key_lifecycle_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf23_key_lifecycle_verifier_insert ON eghil_runtime_hpke_key_lifecycle_events
  FOR INSERT WITH CHECK (current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_lifecycle_verifier_read ON eghil_runtime_hpke_key_lifecycle_events
  FOR SELECT USING (current_user IN ('eghil_trust_verifier','eghil_platform'));
GRANT SELECT,INSERT ON eghil_runtime_hpke_key_lifecycle_events TO eghil_trust_verifier;
GRANT SELECT ON eghil_runtime_hpke_key_lifecycle_events TO eghil_platform;
-- Trigger functions execute with invoker privileges in PostgreSQL, so the
-- trust-verifier needs counter DML; the key-agent/platform do not.
GRANT SELECT,INSERT,UPDATE ON eghil_runtime_hpke_credential_epoch_counters TO eghil_trust_verifier;
REVOKE ALL ON eghil_runtime_hpke_credential_epoch_counters FROM PUBLIC,eghil_tenant,eghil_key_agent,eghil_platform;
REVOKE ALL ON eghil_runtime_hpke_key_lifecycle_events FROM PUBLIC,eghil_tenant,eghil_key_agent;
