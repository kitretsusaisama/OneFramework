-- KF17: durable cross-host runtime activation authority.
-- Activation head and immutable event records are mutated in the same transaction
-- that validates the live KF05 fencing token. Local serving pointers are projections.
CREATE TABLE eghil_runtime_activation_heads (
    authority_key VARCHAR(160) PRIMARY KEY CHECK (authority_key <> '' AND authority_key ~ '^[ -~]+$'),
    event_sequence BIGINT NOT NULL DEFAULT 0 CHECK (event_sequence >= 0),
    highest_generation BIGINT NOT NULL DEFAULT 0 CHECK (highest_generation >= 0),
    fencing_epoch BIGINT NOT NULL DEFAULT 0 CHECK (fencing_epoch >= 0),
    active_generation BIGINT,
    active_sha256 VARCHAR(64),
    active_activation_id UUID,
    pending_activation_id UUID,
    pending_fencing_epoch BIGINT,
    pending_generation BIGINT,
    pending_sha256 VARCHAR(64),
    pending_expected_generation BIGINT,
    pending_expected_sha256 VARCHAR(64),
    status TEXT NOT NULL DEFAULT 'empty' CHECK (status IN ('empty','prepared','active')),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT ck_kf17_active_identity CHECK (
        (active_generation IS NULL AND active_sha256 IS NULL AND active_activation_id IS NULL)
        OR (active_generation IS NOT NULL AND active_generation > 0 AND active_sha256 IS NOT NULL AND active_sha256 ~ '^[0-9a-f]{64}$' AND active_activation_id IS NOT NULL)
    ),
    CONSTRAINT ck_kf17_pending_identity CHECK (
        (pending_activation_id IS NULL AND pending_fencing_epoch IS NULL AND pending_generation IS NULL AND pending_sha256 IS NULL)
        OR (pending_activation_id IS NOT NULL AND pending_fencing_epoch IS NOT NULL AND pending_fencing_epoch > 0 AND pending_generation IS NOT NULL AND pending_generation > 0 AND pending_sha256 IS NOT NULL AND pending_sha256 ~ '^[0-9a-f]{64}$')
    ),
    CONSTRAINT ck_kf17_pending_expected_pair CHECK (
        (pending_expected_generation IS NULL AND pending_expected_sha256 IS NULL)
        OR (pending_expected_generation IS NOT NULL AND pending_expected_generation > 0 AND pending_expected_sha256 IS NOT NULL AND pending_expected_sha256 ~ '^[0-9a-f]{64}$')
    ),
    CONSTRAINT ck_kf17_status_projection CHECK (
        (status = 'prepared' AND pending_activation_id IS NOT NULL)
        OR (status = 'active' AND pending_activation_id IS NULL AND active_generation IS NOT NULL)
        OR (status = 'empty' AND pending_activation_id IS NULL AND active_generation IS NULL)
    )
);

CREATE TABLE eghil_runtime_activation_events (
    authority_key VARCHAR(160) NOT NULL REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT CHECK (authority_key ~ '^[ -~]+$'),
    event_sequence BIGINT NOT NULL CHECK (event_sequence > 0),
    activation_id UUID NOT NULL,
    event_type TEXT NOT NULL CHECK (event_type IN ('prepared','activated','rejected')),
    fencing_epoch BIGINT NOT NULL CHECK (fencing_epoch > 0),
    intent_fencing_epoch BIGINT NOT NULL CHECK (intent_fencing_epoch > 0),
    target_generation BIGINT NOT NULL CHECK (target_generation > 0),
    target_sha256 VARCHAR(64) NOT NULL CHECK (target_sha256 ~ '^[0-9a-f]{64}$'),
    expected_generation BIGINT,
    expected_sha256 VARCHAR(64),
    reason_code TEXT,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (authority_key, event_sequence),
    CONSTRAINT uq_kf17_activation_event UNIQUE (authority_key, activation_id, event_type),
    CONSTRAINT ck_kf17_event_expected_pair CHECK (
        (expected_generation IS NULL AND expected_sha256 IS NULL)
        OR (expected_generation IS NOT NULL AND expected_generation > 0 AND expected_sha256 IS NOT NULL AND expected_sha256 ~ '^[0-9a-f]{64}$')
    ),
    CONSTRAINT ck_kf17_event_reason CHECK (
        (event_type = 'rejected' AND reason_code IS NOT NULL AND reason_code ~ '^[a-z0-9_-]{1,64}$')
        OR (event_type <> 'rejected' AND reason_code IS NULL)
    ),
    CONSTRAINT ck_kf17_intent_epoch_not_future CHECK (intent_fencing_epoch <= fencing_epoch)
);

CREATE INDEX ix_kf17_runtime_activation_events_activation
    ON eghil_runtime_activation_events(authority_key, activation_id, event_sequence);

-- This authority is platform-global. RLS prevents tenant-scoped application
-- credentials from reading or mutating cluster activation state.
ALTER TABLE eghil_runtime_activation_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_activation_heads FORCE ROW LEVEL SECURITY;
CREATE POLICY kf17_runtime_activation_heads_platform_only
    ON eghil_runtime_activation_heads FOR ALL
    USING (current_user = 'eghil_platform')
    WITH CHECK (current_user = 'eghil_platform');

ALTER TABLE eghil_runtime_activation_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_activation_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf17_runtime_activation_events_platform_only
    ON eghil_runtime_activation_events FOR ALL
    USING (current_user = 'eghil_platform')
    WITH CHECK (current_user = 'eghil_platform');

REVOKE ALL ON eghil_runtime_activation_heads FROM PUBLIC;
REVOKE ALL ON eghil_runtime_activation_events FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE ON eghil_runtime_activation_heads TO eghil_platform;
GRANT SELECT, INSERT ON eghil_runtime_activation_events TO eghil_platform;
REVOKE ALL ON TABLE eghil_coordination_fence_counters, eghil_resource_fences FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE ON TABLE eghil_coordination_fence_counters, eghil_resource_fences TO eghil_platform;

CREATE OR REPLACE FUNCTION kf17_reject_runtime_activation_event_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'runtime activation events are append-only' USING ERRCODE = '55000';
END;
$$;
CREATE TRIGGER trg_kf17_runtime_activation_events_immutable
    BEFORE UPDATE OR DELETE ON eghil_runtime_activation_events
    FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();
