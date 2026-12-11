-- KF23: dedicated mTLS peer/recipient enrollment, durable signed-grant
-- reservation/consumption, and secret-free key-agent audit.
-- The grant row is created by the trusted release authority before it signs
-- and returns a capability. The key agent consumes that exact row exactly once.

CREATE TABLE eghil_runtime_hpke_peer_certificates (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    certificate_sha256 CHAR(64) NOT NULL CHECK (certificate_sha256 ~ '^[0-9a-f]{64}$'),
    host_identity_sha256 CHAR(64) NOT NULL CHECK (host_identity_sha256 ~ '^[0-9a-f]{64}$'),
    certificate_epoch BIGINT NOT NULL CHECK (certificate_epoch > 0),
    status TEXT NOT NULL CHECK (status IN ('active','revoked','retired')),
    not_before TIMESTAMPTZ NOT NULL,
    not_after TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,node_id,certificate_sha256),
    UNIQUE(certificate_sha256),
    FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CHECK (not_after > not_before),
    CHECK ((status = 'revoked' AND revoked_at IS NOT NULL) OR (status <> 'revoked' AND revoked_at IS NULL))
);
CREATE UNIQUE INDEX uq_kf23_one_active_peer_certificate
  ON eghil_runtime_hpke_peer_certificates(authority_key,node_id) WHERE status='active';

CREATE TABLE eghil_runtime_hpke_recipient_keys (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    recipient_key_id VARCHAR(512) NOT NULL,
    public_key_sha256 CHAR(64) NOT NULL CHECK (public_key_sha256 ~ '^[0-9a-f]{64}$'),
    key_epoch BIGINT NOT NULL CHECK (key_epoch > 0),
    status TEXT NOT NULL CHECK (status IN ('active','revoked','retired')),
    not_before TIMESTAMPTZ NOT NULL,
    not_after TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,node_id,recipient_key_id),
    UNIQUE(authority_key,node_id,public_key_sha256),
    FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key,node_id) ON DELETE RESTRICT,
    CHECK (not_after > not_before),
    CHECK ((status = 'revoked' AND revoked_at IS NOT NULL) OR (status <> 'revoked' AND revoked_at IS NULL))
);
CREATE UNIQUE INDEX uq_kf23_one_active_recipient_key
  ON eghil_runtime_hpke_recipient_keys(authority_key,node_id) WHERE status='active';

CREATE TABLE eghil_runtime_hpke_key_agent_grants (
    jti VARCHAR(256) PRIMARY KEY CHECK (jti <> ''),
    grant_id VARCHAR(256) NOT NULL UNIQUE CHECK (grant_id <> ''),
    challenge_id UUID NOT NULL UNIQUE,
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    attestation_id UUID NOT NULL REFERENCES eghil_runtime_fleet_host_attestations(attestation_id) ON DELETE RESTRICT,
    claims_sha256 CHAR(64) NOT NULL CHECK (claims_sha256 ~ '^[0-9a-f]{64}$'),
    host_identity_sha256 CHAR(64) NOT NULL CHECK (host_identity_sha256 ~ '^[0-9a-f]{64}$'),
    client_certificate_sha256 CHAR(64) NOT NULL CHECK (client_certificate_sha256 ~ '^[0-9a-f]{64}$'),
    tenant_id VARCHAR(512) NOT NULL,
    artifact_id VARCHAR(512) NOT NULL,
    release_id VARCHAR(512) NOT NULL,
    recipient_key_id VARCHAR(512) NOT NULL,
    recipient_public_key_sha256 CHAR(64) NOT NULL CHECK (recipient_public_key_sha256 ~ '^[0-9a-f]{64}$'),
    envelope_sha256 CHAR(64) NOT NULL CHECK (envelope_sha256 ~ '^[0-9a-f]{64}$'),
    aad_sha256 CHAR(64) NOT NULL CHECK (aad_sha256 ~ '^[0-9a-f]{64}$'),
    runtime_generation BIGINT NOT NULL CHECK (runtime_generation > 0),
    fencing_token BIGINT NOT NULL CHECK (fencing_token > 0),
    policy_epoch BIGINT NOT NULL CHECK (policy_epoch > 0),
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY(authority_key,node_id,recipient_key_id)
      REFERENCES eghil_runtime_hpke_recipient_keys(authority_key,node_id,recipient_key_id) ON DELETE RESTRICT,
    FOREIGN KEY(authority_key,node_id,challenge_id)
      REFERENCES eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id) ON DELETE RESTRICT,
    UNIQUE (jti,grant_id,challenge_id),
    CHECK (expires_at > issued_at),
    CHECK (expires_at - issued_at <= INTERVAL '5 minutes'),
    CHECK (consumed_at IS NULL OR consumed_at >= created_at)
);
CREATE INDEX ix_kf23_key_agent_grants_pending
  ON eghil_runtime_hpke_key_agent_grants(authority_key,node_id,expires_at) WHERE consumed_at IS NULL;

CREATE TABLE eghil_runtime_hpke_key_agent_audit (
    event_id UUID PRIMARY KEY,
    outcome TEXT NOT NULL CHECK (outcome IN ('authorization_consumed','decryption_succeeded','decryption_rejected')),
    jti VARCHAR(256) NOT NULL,
    grant_id VARCHAR(256) NOT NULL,
    challenge_id UUID NOT NULL,
    attestation_id UUID NOT NULL REFERENCES eghil_runtime_fleet_host_attestations(attestation_id) ON DELETE RESTRICT,
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL CHECK (host_identity_sha256 ~ '^[0-9a-f]{64}$'),
    client_certificate_sha256 CHAR(64) NOT NULL CHECK (client_certificate_sha256 ~ '^[0-9a-f]{64}$'),
    tenant_id VARCHAR(512) NOT NULL,
    artifact_id VARCHAR(512) NOT NULL,
    release_id VARCHAR(512) NOT NULL,
    recipient_key_id VARCHAR(512) NOT NULL,
    recipient_public_key_sha256 CHAR(64) NOT NULL CHECK (recipient_public_key_sha256 ~ '^[0-9a-f]{64}$'),
    envelope_sha256 CHAR(64) NOT NULL CHECK (envelope_sha256 ~ '^[0-9a-f]{64}$'),
    aad_sha256 CHAR(64) NOT NULL CHECK (aad_sha256 ~ '^[0-9a-f]{64}$'),
    runtime_generation BIGINT NOT NULL CHECK (runtime_generation > 0),
    fencing_token BIGINT NOT NULL CHECK (fencing_token > 0),
    policy_epoch BIGINT NOT NULL CHECK (policy_epoch > 0),
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY(authority_key,node_id) REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT,
    FOREIGN KEY(jti,grant_id,challenge_id)
      REFERENCES eghil_runtime_hpke_key_agent_grants(jti,grant_id,challenge_id) ON DELETE RESTRICT
);
CREATE UNIQUE INDEX uq_kf23_key_agent_audit_grant_outcome
  ON eghil_runtime_hpke_key_agent_audit(grant_id,outcome);
CREATE UNIQUE INDEX uq_kf23_key_agent_audit_one_terminal_outcome
  ON eghil_runtime_hpke_key_agent_audit(grant_id)
  WHERE outcome IN ('decryption_succeeded','decryption_rejected');
CREATE INDEX ix_kf23_key_agent_audit_grant ON eghil_runtime_hpke_key_agent_audit(grant_id,recorded_at);

CREATE OR REPLACE FUNCTION kf23_grant_consume_once() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.consumed_at IS NOT NULL OR NEW.consumed_at IS NULL
       OR NEW.jti <> OLD.jti OR NEW.grant_id <> OLD.grant_id
       OR NEW.challenge_id <> OLD.challenge_id OR NEW.authority_key <> OLD.authority_key
       OR NEW.node_id <> OLD.node_id OR NEW.attestation_id <> OLD.attestation_id
       OR NEW.claims_sha256 <> OLD.claims_sha256 OR NEW.host_identity_sha256 <> OLD.host_identity_sha256
       OR NEW.client_certificate_sha256 <> OLD.client_certificate_sha256
       OR NEW.tenant_id <> OLD.tenant_id OR NEW.artifact_id <> OLD.artifact_id
       OR NEW.release_id <> OLD.release_id OR NEW.recipient_key_id <> OLD.recipient_key_id
       OR NEW.recipient_public_key_sha256 <> OLD.recipient_public_key_sha256
       OR NEW.envelope_sha256 <> OLD.envelope_sha256 OR NEW.aad_sha256 <> OLD.aad_sha256
       OR NEW.runtime_generation <> OLD.runtime_generation OR NEW.fencing_token <> OLD.fencing_token
       OR NEW.policy_epoch <> OLD.policy_epoch OR NEW.issued_at <> OLD.issued_at
       OR NEW.expires_at <> OLD.expires_at OR NEW.created_at <> OLD.created_at THEN
        RAISE EXCEPTION 'KF23 grant is immutable and may be consumed exactly once';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER trg_kf23_grant_consume_once
BEFORE UPDATE ON eghil_runtime_hpke_key_agent_grants
FOR EACH ROW EXECUTE FUNCTION kf23_grant_consume_once();

CREATE OR REPLACE FUNCTION kf23_key_agent_audit_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'KF23 key-agent audit is append-only' USING ERRCODE='55000';
END $$;
CREATE TRIGGER trg_kf23_key_agent_audit_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_hpke_key_agent_audit
FOR EACH ROW EXECUTE FUNCTION kf23_key_agent_audit_immutable();

-- Dedicated runtime identity. It can read only trust/activation projections,
-- consume pre-registered grants, and append secret-free audit events.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='eghil_key_agent') THEN
    RAISE EXCEPTION 'Create eghil_key_agent via database/roles.sql before applying KF23 migration';
  END IF;
END $$;

CREATE POLICY kf23_key_agent_activation_read ON eghil_runtime_activation_heads FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_activation_read ON eghil_runtime_activation_heads FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_activation_events_read ON eghil_runtime_activation_events FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_activation_events_read ON eghil_runtime_activation_events FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_fleet_heads_read ON eghil_runtime_fleet_heads FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_fleet_heads_read ON eghil_runtime_fleet_heads FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_fleet_head_events_read ON eghil_runtime_fleet_head_events FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_fleet_head_events_read ON eghil_runtime_fleet_head_events FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_fleet_member_events_read ON eghil_runtime_fleet_member_events FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_fleet_member_events_read ON eghil_runtime_fleet_member_events FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_serving_node_events_read ON eghil_runtime_serving_node_events FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_serving_node_events_read ON eghil_runtime_serving_node_events FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_fleet_members_read ON eghil_runtime_fleet_members FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_key_agent_serving_nodes_read ON eghil_runtime_serving_nodes FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_trust_verifier_serving_nodes_read ON eghil_runtime_serving_nodes FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf23_key_agent_admission_leases_read ON eghil_runtime_serving_admission_leases FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_key_agent_trust_policies_read ON eghil_runtime_fleet_trust_policies FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_key_agent_expected_identity_read ON eghil_runtime_fleet_expected_host_identities FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_key_agent_attestations_read ON eghil_runtime_fleet_host_attestations FOR SELECT
  USING(current_user='eghil_key_agent');
CREATE POLICY kf23_key_agent_consumed_challenge_read ON eghil_runtime_fleet_attestation_challenges FOR SELECT
  USING(current_user='eghil_key_agent');
GRANT SELECT (authority_key,node_id,challenge_id,consumed_at)
  ON eghil_runtime_fleet_attestation_challenges TO eghil_key_agent;

ALTER TABLE eghil_runtime_hpke_peer_certificates ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_hpke_peer_certificates FORCE ROW LEVEL SECURITY;
CREATE POLICY kf23_peer_certificate_read ON eghil_runtime_hpke_peer_certificates FOR SELECT
  USING(current_user IN ('eghil_trust_verifier','eghil_key_agent'));
CREATE POLICY kf23_peer_certificate_verifier_write ON eghil_runtime_hpke_peer_certificates FOR ALL
  USING(current_user='eghil_trust_verifier') WITH CHECK(current_user='eghil_trust_verifier');
ALTER TABLE eghil_runtime_hpke_recipient_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_hpke_recipient_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY kf23_recipient_key_read ON eghil_runtime_hpke_recipient_keys FOR SELECT
  USING(current_user IN ('eghil_trust_verifier','eghil_key_agent'));
CREATE POLICY kf23_recipient_key_verifier_write ON eghil_runtime_hpke_recipient_keys FOR ALL
  USING(current_user='eghil_trust_verifier') WITH CHECK(current_user='eghil_trust_verifier');
ALTER TABLE eghil_runtime_hpke_key_agent_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_hpke_key_agent_grants FORCE ROW LEVEL SECURITY;
CREATE POLICY kf23_grant_read ON eghil_runtime_hpke_key_agent_grants FOR SELECT
  USING(current_user IN ('eghil_trust_verifier','eghil_key_agent'));
CREATE POLICY kf23_grant_verifier_insert ON eghil_runtime_hpke_key_agent_grants FOR INSERT
  WITH CHECK(current_user='eghil_trust_verifier');
CREATE POLICY kf23_grant_agent_consume ON eghil_runtime_hpke_key_agent_grants FOR UPDATE
  USING(current_user='eghil_key_agent' AND consumed_at IS NULL)
  WITH CHECK(current_user='eghil_key_agent' AND consumed_at IS NOT NULL);
ALTER TABLE eghil_runtime_hpke_key_agent_audit ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_hpke_key_agent_audit FORCE ROW LEVEL SECURITY;
CREATE POLICY kf23_key_agent_audit_insert ON eghil_runtime_hpke_key_agent_audit FOR INSERT
  WITH CHECK(current_user='eghil_key_agent');
CREATE POLICY kf23_platform_key_agent_audit_read ON eghil_runtime_hpke_key_agent_audit FOR SELECT
  USING(current_user='eghil_platform');

-- PostgreSQL requires UPDATE privilege on at least one column of each relation
-- selected by a locking clause. These column-scoped grants exist only to permit
-- FOR SHARE row locks while validating current authority. The key-agent UPDATE
-- policies below admit row locking but WITH CHECK(false) denies row mutation.
-- Identity replacement is fenced separately with FOR UPDATE on the parent row.
GRANT UPDATE (attestation_id) ON eghil_runtime_fleet_host_attestations TO eghil_key_agent, eghil_trust_verifier;
GRANT UPDATE (policy_epoch) ON eghil_runtime_fleet_trust_policies TO eghil_key_agent;
GRANT UPDATE (identity_epoch) ON eghil_runtime_fleet_expected_host_identities TO eghil_key_agent;
GRANT UPDATE (authority_key) ON eghil_runtime_fleet_heads TO eghil_key_agent, eghil_trust_verifier;
GRANT UPDATE (membership_epoch) ON eghil_runtime_fleet_members TO eghil_key_agent, eghil_trust_verifier;
GRANT UPDATE (active_generation) ON eghil_runtime_activation_heads TO eghil_key_agent, eghil_trust_verifier;
GRANT UPDATE (state_sequence) ON eghil_runtime_serving_nodes TO eghil_key_agent, eghil_trust_verifier;
GRANT UPDATE (lease_expires_at) ON eghil_runtime_serving_admission_leases TO eghil_key_agent, eghil_trust_verifier;
GRANT UPDATE (certificate_epoch) ON eghil_runtime_hpke_peer_certificates TO eghil_key_agent;
GRANT UPDATE (key_epoch) ON eghil_runtime_hpke_recipient_keys TO eghil_key_agent;

-- UPDATE policies are also consulted by SELECT FOR SHARE. USING admits the
-- read-lock operation; WITH CHECK(false) categorically rejects actual row updates.
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_fleet_host_attestations FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_fleet_trust_policies FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_fleet_expected_host_identities FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_fleet_heads FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_fleet_members FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_activation_heads FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_serving_nodes FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_serving_admission_leases FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_hpke_peer_certificates FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_key_agent_lock_only ON eghil_runtime_hpke_recipient_keys FOR UPDATE
  USING(current_user='eghil_key_agent') WITH CHECK(false);
CREATE POLICY kf23_trust_verifier_lock_only ON eghil_runtime_fleet_host_attestations FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(false);
CREATE POLICY kf23_trust_verifier_lock_only ON eghil_runtime_fleet_heads FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(false);
CREATE POLICY kf23_trust_verifier_lock_only ON eghil_runtime_fleet_members FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(false);
CREATE POLICY kf23_trust_verifier_lock_only ON eghil_runtime_activation_heads FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(false);
CREATE POLICY kf23_trust_verifier_lock_only ON eghil_runtime_serving_nodes FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(false);
CREATE POLICY kf23_trust_verifier_lock_only ON eghil_runtime_serving_admission_leases FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(false);

-- The trust verifier performs grant registration and therefore independently
-- reads every authority/serving projection used by CURRENT_BINDING_SQL.
GRANT SELECT ON eghil_runtime_activation_heads,eghil_runtime_activation_events,
  eghil_runtime_fleet_heads,eghil_runtime_fleet_member_events,eghil_runtime_fleet_head_events,
  eghil_runtime_serving_nodes,eghil_runtime_serving_node_events TO eghil_trust_verifier;
GRANT SELECT ON eghil_runtime_activation_heads,eghil_runtime_activation_events,
  eghil_runtime_fleet_heads,eghil_runtime_fleet_members,eghil_runtime_fleet_member_events,
  eghil_runtime_fleet_head_events,eghil_runtime_serving_nodes,eghil_runtime_serving_node_events,eghil_runtime_serving_admission_leases,
  eghil_runtime_fleet_trust_policies,eghil_runtime_fleet_expected_host_identities,
  eghil_runtime_fleet_host_attestations TO eghil_key_agent;
GRANT SELECT ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys,
  eghil_runtime_hpke_key_agent_grants TO eghil_key_agent;
GRANT UPDATE (consumed_at) ON eghil_runtime_hpke_key_agent_grants TO eghil_key_agent;
GRANT INSERT ON eghil_runtime_hpke_key_agent_audit TO eghil_key_agent;
GRANT SELECT,INSERT,UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys TO eghil_trust_verifier;
GRANT SELECT,INSERT ON eghil_runtime_hpke_key_agent_grants TO eghil_trust_verifier;
GRANT SELECT ON eghil_runtime_hpke_key_agent_audit TO eghil_platform;
REVOKE ALL ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys,
  eghil_runtime_hpke_key_agent_grants,eghil_runtime_hpke_key_agent_audit FROM PUBLIC;
