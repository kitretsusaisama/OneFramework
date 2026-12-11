-- KF19: authoritative expected-serving-node inventory and irreversible legacy bridge retirement.
CREATE TABLE eghil_runtime_fleet_heads (
    authority_key VARCHAR(160) PRIMARY KEY REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    membership_epoch BIGINT NOT NULL DEFAULT 1 CHECK (membership_epoch > 0),
    minimum_protocol_version INTEGER NOT NULL DEFAULT 19 CHECK (minimum_protocol_version >= 19),
    inventory_complete BOOLEAN NOT NULL DEFAULT FALSE,
    inventory_sha256 VARCHAR(64) CHECK (inventory_sha256 IS NULL OR inventory_sha256 ~ '^[0-9a-f]{64}$'),
    legacy_bridge_sealed BOOLEAN NOT NULL DEFAULT FALSE,
    sealed_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT ck_kf19_seal_fields CHECK ((legacy_bridge_sealed = FALSE AND sealed_at IS NULL AND inventory_complete = FALSE AND inventory_sha256 IS NULL) OR (legacy_bridge_sealed = TRUE AND sealed_at IS NOT NULL AND inventory_sha256 IS NOT NULL))
);

CREATE TABLE eghil_runtime_fleet_members (
    authority_key VARCHAR(160) NOT NULL REFERENCES eghil_runtime_fleet_heads(authority_key) ON DELETE RESTRICT,
    node_id VARCHAR(128) NOT NULL CHECK (node_id <> '' AND node_id ~ '^[!-~]+$'),
    status TEXT NOT NULL CHECK (status IN ('expected','enrolled','serving','draining','drained','retired','quarantined')),
    membership_epoch BIGINT NOT NULL CHECK (membership_epoch > 0),
    node_incarnation_id UUID,
    protocol_version INTEGER NOT NULL DEFAULT 0 CHECK (protocol_version >= 0),
    capabilities_sha256 VARCHAR(64) CHECK (capabilities_sha256 IS NULL OR capabilities_sha256 ~ '^[0-9a-f]{64}$'),
    failure_code VARCHAR(64) CHECK (failure_code IS NULL OR failure_code ~ '^[a-z0-9_-]{1,64}$'),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,node_id),
    CONSTRAINT ck_kf19_expected_shape CHECK (status <> 'expected' OR (node_incarnation_id IS NULL AND protocol_version = 0 AND capabilities_sha256 IS NULL)),
    CONSTRAINT ck_kf19_enrolled_shape CHECK (status NOT IN ('enrolled','serving') OR (node_incarnation_id IS NOT NULL AND protocol_version >= 19 AND capabilities_sha256 IS NOT NULL)),
    CONSTRAINT ck_kf19_quarantine_shape CHECK ((status = 'quarantined' AND failure_code IS NOT NULL) OR (status <> 'quarantined' AND failure_code IS NULL)),
    CONSTRAINT ck_kf19_drained_shape CHECK (status NOT IN ('draining','drained') OR (node_incarnation_id IS NOT NULL AND protocol_version >= 19 AND capabilities_sha256 IS NOT NULL))
);

CREATE TABLE eghil_runtime_fleet_member_events (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    node_membership_epoch BIGINT NOT NULL CHECK (node_membership_epoch > 0),
    fleet_epoch BIGINT NOT NULL CHECK (fleet_epoch > 0),
    operation_id UUID NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('expected','enrolled','serving','draining','drained','retired','quarantined')),
    node_incarnation_id UUID,
    protocol_version INTEGER NOT NULL,
    capabilities_sha256 VARCHAR(64),
    failure_code VARCHAR(64),
    request_payload_sha256 VARCHAR(64) NOT NULL CHECK (request_payload_sha256 ~ '^[0-9a-f]{64}$'),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,node_id,node_membership_epoch),
    CONSTRAINT uq_kf19_member_operation UNIQUE(authority_key,operation_id),
    CONSTRAINT fk_kf19_member_event_projection FOREIGN KEY(authority_key,node_id) REFERENCES eghil_runtime_fleet_members(authority_key,node_id) ON DELETE RESTRICT
);
CREATE INDEX ix_kf19_member_events_fleet_epoch ON eghil_runtime_fleet_member_events(authority_key,fleet_epoch,node_id);
CREATE INDEX ix_kf19_members_status ON eghil_runtime_fleet_members(authority_key,status,node_id);

-- A new stable node identity changes the expected roster after sealing. The
-- attestation is invalidated in the same transaction, before any admission or
-- activation reader can observe the new member with the old completeness bit.
CREATE OR REPLACE FUNCTION kf19_invalidate_inventory_on_member_insert() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE eghil_runtime_fleet_heads
       SET inventory_complete = FALSE, updated_at = clock_timestamp()
     WHERE authority_key = NEW.authority_key AND legacy_bridge_sealed = TRUE;
    RETURN NEW;
END;
$$;
CREATE TRIGGER trg_kf19_member_insert_invalidates_inventory
AFTER INSERT ON eghil_runtime_fleet_members
FOR EACH ROW EXECUTE FUNCTION kf19_invalidate_inventory_on_member_insert();

CREATE TABLE eghil_runtime_fleet_head_events (
    authority_key VARCHAR(160) NOT NULL REFERENCES eghil_runtime_fleet_heads(authority_key) ON DELETE RESTRICT,
    fleet_epoch BIGINT NOT NULL CHECK (fleet_epoch > 0),
    event_kind TEXT NOT NULL CHECK (event_kind IN ('legacy_bridge_sealed','inventory_attested')),
    inventory_sha256 VARCHAR(64) NOT NULL CHECK (inventory_sha256 ~ '^[0-9a-f]{64}$'),
    actor TEXT NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(authority_key,fleet_epoch)
);

ALTER TABLE eghil_runtime_fleet_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_heads FORCE ROW LEVEL SECURITY;
CREATE POLICY kf19_fleet_heads_platform_only ON eghil_runtime_fleet_heads FOR ALL USING(current_user='eghil_platform') WITH CHECK(current_user='eghil_platform');
ALTER TABLE eghil_runtime_fleet_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_members FORCE ROW LEVEL SECURITY;
CREATE POLICY kf19_fleet_members_platform_only ON eghil_runtime_fleet_members FOR ALL USING(current_user='eghil_platform') WITH CHECK(current_user='eghil_platform');
ALTER TABLE eghil_runtime_fleet_member_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_member_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf19_fleet_member_events_platform_only ON eghil_runtime_fleet_member_events FOR ALL USING(current_user='eghil_platform') WITH CHECK(current_user='eghil_platform');
ALTER TABLE eghil_runtime_fleet_head_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_fleet_head_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf19_fleet_head_events_platform_only ON eghil_runtime_fleet_head_events FOR ALL USING(current_user='eghil_platform') WITH CHECK(current_user='eghil_platform');

REVOKE ALL ON eghil_runtime_fleet_heads,eghil_runtime_fleet_members,eghil_runtime_fleet_member_events,eghil_runtime_fleet_head_events FROM PUBLIC;
GRANT SELECT,INSERT,UPDATE ON eghil_runtime_fleet_heads,eghil_runtime_fleet_members TO eghil_platform;
GRANT SELECT,INSERT ON eghil_runtime_fleet_member_events,eghil_runtime_fleet_head_events TO eghil_platform;
CREATE TRIGGER trg_kf19_fleet_member_events_immutable BEFORE UPDATE OR DELETE ON eghil_runtime_fleet_member_events FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();
CREATE TRIGGER trg_kf19_fleet_head_events_immutable BEFORE UPDATE OR DELETE ON eghil_runtime_fleet_head_events FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();

-- Backfill one empty fleet head for every currently known activation authority.
INSERT INTO eghil_runtime_fleet_heads(authority_key) SELECT authority_key FROM eghil_runtime_activation_heads ON CONFLICT(authority_key) DO NOTHING;
