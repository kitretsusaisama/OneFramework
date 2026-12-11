-- KF20: database-persisted host trust policy, single-use challenges and immutable proofs.
CREATE TABLE eghil_runtime_fleet_trust_policies (
    authority_key VARCHAR(160) PRIMARY KEY,
    policy_epoch BIGINT NOT NULL CHECK (policy_epoch > 0),
    operation_id UUID NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL CHECK (trust_root_sha256 ~ '^[0-9a-f]{64}$'),
    identity_provider_root_sha256 CHAR(64) NOT NULL CHECK (identity_provider_root_sha256 ~ '^[0-9a-f]{64}$'),
    minimum_protocol_version INTEGER NOT NULL CHECK (minimum_protocol_version >= 20),
    max_attestation_ttl_ms BIGINT NOT NULL CHECK (max_attestation_ttl_ms BETWEEN 1 AND 900000),
    max_attestation_age_ms BIGINT NOT NULL CHECK (max_attestation_age_ms BETWEEN 1 AND 900000),
    clock_skew_allowance_ms BIGINT NOT NULL CHECK (clock_skew_allowance_ms BETWEEN 0 AND 120000),
    require_hardware_backed BOOLEAN NOT NULL,
    allowed_identity_issuers TEXT[] NOT NULL CHECK (cardinality(allowed_identity_issuers) BETWEEN 1 AND 16),
    required_runtime_measurement_sha256 CHAR(64),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CHECK (required_runtime_measurement_sha256 IS NULL OR required_runtime_measurement_sha256 ~ '^[0-9a-f]{64}$')
);

CREATE TABLE eghil_runtime_fleet_trust_policy_events (
    authority_key VARCHAR(160) NOT NULL,
    policy_epoch BIGINT NOT NULL CHECK (policy_epoch > 0),
    operation_id UUID NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL CHECK (trust_root_sha256 ~ '^[0-9a-f]{64}$'),
    identity_provider_root_sha256 CHAR(64) NOT NULL CHECK (identity_provider_root_sha256 ~ '^[0-9a-f]{64}$'),
    policy_json JSONB NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key, policy_epoch),
    UNIQUE(authority_key, operation_id),
    UNIQUE(authority_key, policy_epoch, trust_root_sha256, identity_provider_root_sha256)
);

CREATE TABLE eghil_runtime_fleet_expected_host_identities (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    identity_epoch BIGINT NOT NULL CHECK (identity_epoch > 0),
    operation_id UUID NOT NULL,
    host_identity_issuer VARCHAR(96) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL CHECK (host_identity_sha256 ~ '^[0-9a-f]{64}$'),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,node_id),
    UNIQUE(authority_key,operation_id),
    FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT
);
CREATE TABLE eghil_runtime_fleet_expected_host_identity_events (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    identity_epoch BIGINT NOT NULL CHECK (identity_epoch > 0),
    operation_id UUID NOT NULL,
    host_identity_issuer VARCHAR(96) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL CHECK (host_identity_sha256 ~ '^[0-9a-f]{64}$'),
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,node_id,identity_epoch),
    UNIQUE(authority_key,operation_id),
    FOREIGN KEY(authority_key,node_id)
      REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT
);

CREATE TABLE eghil_runtime_fleet_attestation_challenges (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    challenge_id UUID NOT NULL,
    host_identity_epoch BIGINT NOT NULL CHECK (host_identity_epoch > 0),
    policy_epoch BIGINT NOT NULL CHECK (policy_epoch > 0),
    trust_root_sha256 CHAR(64) NOT NULL CHECK (trust_root_sha256 ~ '^[0-9a-f]{64}$'),
    identity_provider_root_sha256 CHAR(64) NOT NULL CHECK (identity_provider_root_sha256 ~ '^[0-9a-f]{64}$'),
    nonce CHAR(32) NOT NULL CHECK (nonce ~ '^[0-9a-f]{32}$'),
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ,
    PRIMARY KEY(authority_key, node_id, challenge_id),
    UNIQUE(authority_key, nonce),
    FOREIGN KEY(authority_key, node_id)
        REFERENCES eghil_runtime_fleet_members(authority_key, node_id) ON DELETE RESTRICT,
    FOREIGN KEY(authority_key, node_id)
        REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key, node_id) ON DELETE RESTRICT,
    FOREIGN KEY(authority_key, node_id, host_identity_epoch)
        REFERENCES eghil_runtime_fleet_expected_host_identity_events(authority_key, node_id, identity_epoch) ON DELETE RESTRICT,
    FOREIGN KEY(authority_key, policy_epoch, trust_root_sha256, identity_provider_root_sha256)
        REFERENCES eghil_runtime_fleet_trust_policy_events(authority_key, policy_epoch, trust_root_sha256, identity_provider_root_sha256) ON DELETE RESTRICT,
    CHECK (expires_at > issued_at),
    CHECK (consumed_at IS NULL OR consumed_at >= issued_at)
);
CREATE INDEX ix_kf20_challenge_expiry ON eghil_runtime_fleet_attestation_challenges(expires_at) WHERE consumed_at IS NULL;

CREATE TABLE eghil_runtime_fleet_host_attestations (
    attestation_id UUID PRIMARY KEY,
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    node_incarnation_id UUID NOT NULL,
    challenge_id UUID NOT NULL,
    challenge_nonce CHAR(32) NOT NULL CHECK (challenge_nonce ~ '^[0-9a-f]{32}$'),
    key_id VARCHAR(128) NOT NULL,
    statement_sha256 CHAR(64) NOT NULL CHECK (statement_sha256 ~ '^[0-9a-f]{64}$'),
    signed_statement BYTEA NOT NULL,
    signature_envelope_json TEXT NOT NULL,
    trust_root_sha256 CHAR(64) NOT NULL CHECK (trust_root_sha256 ~ '^[0-9a-f]{64}$'),
    policy_epoch BIGINT NOT NULL CHECK (policy_epoch > 0),
    protocol_version INTEGER NOT NULL CHECK (protocol_version >= 20),
    capabilities_sha256 CHAR(64) NOT NULL CHECK (capabilities_sha256 ~ '^[0-9a-f]{64}$'),
    executable_bundle_sha256 CHAR(64) NOT NULL CHECK (executable_bundle_sha256 ~ '^[0-9a-f]{64}$'),
    runtime_measurement_sha256 CHAR(64) NOT NULL CHECK (runtime_measurement_sha256 ~ '^[0-9a-f]{64}$'),
    host_identity_epoch BIGINT NOT NULL CHECK (host_identity_epoch > 0),
    host_identity_issuer VARCHAR(96) NOT NULL,
    host_identity_sha256 CHAR(64) NOT NULL CHECK (host_identity_sha256 ~ '^[0-9a-f]{64}$'),
    boot_id_sha256 CHAR(64) NOT NULL CHECK (boot_id_sha256 ~ '^[0-9a-f]{64}$'),
    hardware_backed BOOLEAN NOT NULL,
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    verified_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    UNIQUE(authority_key, node_id, challenge_id),
    FOREIGN KEY(authority_key, node_id, challenge_id)
        REFERENCES eghil_runtime_fleet_attestation_challenges(authority_key, node_id, challenge_id) ON DELETE RESTRICT,
    FOREIGN KEY(authority_key, node_id)
        REFERENCES eghil_runtime_fleet_expected_host_identities(authority_key, node_id) ON DELETE RESTRICT,
    FOREIGN KEY(authority_key, node_id, host_identity_epoch)
        REFERENCES eghil_runtime_fleet_expected_host_identity_events(authority_key, node_id, identity_epoch) ON DELETE RESTRICT,
    CHECK (expires_at > issued_at)
);
CREATE INDEX ix_kf20_host_attestation_current ON eghil_runtime_fleet_host_attestations(authority_key, node_id, verified_at DESC);

CREATE OR REPLACE FUNCTION kf20_challenge_consume_once() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.consumed_at IS NOT NULL OR NEW.consumed_at IS NULL
       OR NEW.authority_key <> OLD.authority_key OR NEW.node_id <> OLD.node_id
       OR NEW.challenge_id <> OLD.challenge_id OR NEW.host_identity_epoch <> OLD.host_identity_epoch
       OR NEW.policy_epoch <> OLD.policy_epoch OR NEW.trust_root_sha256 <> OLD.trust_root_sha256
       OR NEW.identity_provider_root_sha256 <> OLD.identity_provider_root_sha256 OR NEW.nonce <> OLD.nonce
       OR NEW.issued_at <> OLD.issued_at OR NEW.expires_at <> OLD.expires_at THEN
        RAISE EXCEPTION 'KF20 challenge is immutable and may be consumed exactly once';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER trg_kf20_challenge_consume_once
BEFORE UPDATE ON eghil_runtime_fleet_attestation_challenges
FOR EACH ROW EXECUTE FUNCTION kf20_challenge_consume_once();
CREATE TRIGGER trg_kf20_attestations_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_fleet_host_attestations
FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();
CREATE TRIGGER trg_kf20_host_identity_events_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_fleet_expected_host_identity_events
FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();
CREATE TRIGGER trg_kf20_policy_events_immutable
BEFORE UPDATE OR DELETE ON eghil_runtime_fleet_trust_policy_events
FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();

-- The verifier is permitted to inspect membership and incumbent leases, but
-- cannot mutate KF18/KF19 serving state. UPDATE privilege on one inert member
-- column is needed by PostgreSQL SELECT ... FOR UPDATE; no UPDATE RLS policy is
-- granted to this principal, so it cannot change membership rows.
CREATE POLICY kf20_fleet_members_verifier_read ON eghil_runtime_fleet_members FOR SELECT
  USING(current_user='eghil_trust_verifier');
CREATE POLICY kf20_serving_leases_verifier_read ON eghil_runtime_serving_admission_leases FOR SELECT
  USING(current_user='eghil_trust_verifier');
GRANT SELECT, UPDATE (membership_epoch) ON eghil_runtime_fleet_members TO eghil_trust_verifier;
GRANT SELECT ON eghil_runtime_serving_admission_leases TO eghil_trust_verifier;

ALTER TABLE eghil_runtime_fleet_trust_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_trust_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY kf20_trust_policies_read ON eghil_runtime_fleet_trust_policies FOR SELECT
  USING(current_user IN ('eghil_platform','eghil_trust_verifier'));
CREATE POLICY kf20_trust_policies_verifier_insert ON eghil_runtime_fleet_trust_policies FOR INSERT
  WITH CHECK(current_user='eghil_trust_verifier');
CREATE POLICY kf20_trust_policies_verifier_update ON eghil_runtime_fleet_trust_policies FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(current_user='eghil_trust_verifier');

ALTER TABLE eghil_runtime_fleet_trust_policy_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_trust_policy_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf20_trust_policy_events_read ON eghil_runtime_fleet_trust_policy_events FOR SELECT
  USING(current_user IN ('eghil_platform','eghil_trust_verifier'));
CREATE POLICY kf20_trust_policy_events_verifier_insert ON eghil_runtime_fleet_trust_policy_events FOR INSERT
  WITH CHECK(current_user='eghil_trust_verifier');

ALTER TABLE eghil_runtime_fleet_expected_host_identities ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_expected_host_identities FORCE ROW LEVEL SECURITY;
CREATE POLICY kf20_expected_host_identities_read ON eghil_runtime_fleet_expected_host_identities FOR SELECT
  USING(current_user IN ('eghil_platform','eghil_trust_verifier'));
CREATE POLICY kf20_expected_host_identities_verifier_insert ON eghil_runtime_fleet_expected_host_identities FOR INSERT
  WITH CHECK(current_user='eghil_trust_verifier');
CREATE POLICY kf20_expected_host_identities_verifier_update ON eghil_runtime_fleet_expected_host_identities FOR UPDATE
  USING(current_user='eghil_trust_verifier') WITH CHECK(current_user='eghil_trust_verifier');

ALTER TABLE eghil_runtime_fleet_expected_host_identity_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_expected_host_identity_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf20_expected_host_identity_events_read ON eghil_runtime_fleet_expected_host_identity_events FOR SELECT
  USING(current_user IN ('eghil_platform','eghil_trust_verifier'));
CREATE POLICY kf20_expected_host_identity_events_verifier_insert ON eghil_runtime_fleet_expected_host_identity_events FOR INSERT
  WITH CHECK(current_user='eghil_trust_verifier');

ALTER TABLE eghil_runtime_fleet_attestation_challenges ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_attestation_challenges FORCE ROW LEVEL SECURITY;
CREATE POLICY kf20_challenges_verifier_only ON eghil_runtime_fleet_attestation_challenges FOR ALL
  USING(current_user='eghil_trust_verifier') WITH CHECK(current_user='eghil_trust_verifier');

ALTER TABLE eghil_runtime_fleet_host_attestations ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_host_attestations FORCE ROW LEVEL SECURITY;
CREATE POLICY kf20_host_attestations_read ON eghil_runtime_fleet_host_attestations FOR SELECT
  USING(current_user IN ('eghil_platform','eghil_trust_verifier'));
CREATE POLICY kf20_host_attestations_verifier_insert ON eghil_runtime_fleet_host_attestations FOR INSERT
  WITH CHECK(current_user='eghil_trust_verifier');

REVOKE ALL ON eghil_runtime_fleet_trust_policies, eghil_runtime_fleet_trust_policy_events,
  eghil_runtime_fleet_expected_host_identities, eghil_runtime_fleet_expected_host_identity_events,
  eghil_runtime_fleet_attestation_challenges, eghil_runtime_fleet_host_attestations FROM PUBLIC;
REVOKE ALL ON eghil_runtime_fleet_trust_policies, eghil_runtime_fleet_trust_policy_events,
  eghil_runtime_fleet_expected_host_identities, eghil_runtime_fleet_expected_host_identity_events,
  eghil_runtime_fleet_attestation_challenges, eghil_runtime_fleet_host_attestations FROM eghil_platform;
GRANT SELECT ON eghil_runtime_fleet_trust_policies, eghil_runtime_fleet_trust_policy_events,
  eghil_runtime_fleet_expected_host_identities, eghil_runtime_fleet_expected_host_identity_events,
  eghil_runtime_fleet_host_attestations TO eghil_platform;
GRANT SELECT, INSERT, UPDATE ON eghil_runtime_fleet_trust_policies,
  eghil_runtime_fleet_expected_host_identities, eghil_runtime_fleet_attestation_challenges TO eghil_trust_verifier;
GRANT SELECT, INSERT ON eghil_runtime_fleet_trust_policy_events,
  eghil_runtime_fleet_expected_host_identity_events, eghil_runtime_fleet_host_attestations TO eghil_trust_verifier;
