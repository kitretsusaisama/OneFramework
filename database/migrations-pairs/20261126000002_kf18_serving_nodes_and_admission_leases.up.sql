-- KF18: durable per-node serving reconciliation evidence and DB-clock admission leases.
-- Node projections are not activation authority. The FK ties every node record to KF17.
CREATE TABLE eghil_runtime_serving_nodes (
    authority_key VARCHAR(160) NOT NULL REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    node_id VARCHAR(128) NOT NULL CHECK (node_id <> '' AND node_id ~ '^[!-~]+$'),
    node_incarnation_id UUID NOT NULL,
    activation_id UUID NOT NULL,
    authority_event_sequence BIGINT NOT NULL CHECK (authority_event_sequence > 0),
    fencing_epoch BIGINT NOT NULL CHECK (fencing_epoch > 0),
    generation BIGINT NOT NULL CHECK (generation > 0),
    manifest_sha256 VARCHAR(64) NOT NULL CHECK (manifest_sha256 ~ '^[0-9a-f]{64}$'),
    status TEXT NOT NULL CHECK (status IN ('observed','fetching','verified','materialized','published','probing','ready','serving','failed','uncertain','superseded')),
    state_sequence BIGINT NOT NULL CHECK (state_sequence > 0),
    runtime_snapshot_sha256 VARCHAR(64) CHECK (runtime_snapshot_sha256 IS NULL OR runtime_snapshot_sha256 ~ '^[0-9a-f]{64}$'),
    executable_bundle_sha256 VARCHAR(64) CHECK (executable_bundle_sha256 IS NULL OR executable_bundle_sha256 ~ '^[0-9a-f]{64}$'),
    verification_report_sha256 VARCHAR(64) CHECK (verification_report_sha256 IS NULL OR verification_report_sha256 ~ '^[0-9a-f]{64}$'),
    readiness_report_sha256 VARCHAR(64) CHECK (readiness_report_sha256 IS NULL OR readiness_report_sha256 ~ '^[0-9a-f]{64}$'),
    failure_code VARCHAR(64) CHECK (failure_code IS NULL OR failure_code ~ '^[a-z0-9_-]{1,64}$'),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (authority_key, node_id),
    CONSTRAINT ck_kf18_failed_code CHECK ((status = 'failed' AND failure_code IS NOT NULL) OR status <> 'failed'),
    CONSTRAINT ck_kf18_verified_evidence CHECK (status NOT IN ('verified','materialized','published','probing','ready','serving') OR (executable_bundle_sha256 IS NOT NULL AND verification_report_sha256 IS NOT NULL)),
    CONSTRAINT ck_kf18_materialized_evidence CHECK (status NOT IN ('materialized','published','probing','ready','serving') OR runtime_snapshot_sha256 IS NOT NULL),
    CONSTRAINT ck_kf18_ready_evidence CHECK (status NOT IN ('ready','serving') OR readiness_report_sha256 IS NOT NULL)
);

CREATE TABLE eghil_runtime_serving_node_events (
    authority_key VARCHAR(160) NOT NULL,
    node_id VARCHAR(128) NOT NULL,
    state_sequence BIGINT NOT NULL CHECK (state_sequence > 0),
    operation_id UUID NOT NULL,
    node_incarnation_id UUID NOT NULL,
    activation_id UUID NOT NULL,
    authority_event_sequence BIGINT NOT NULL CHECK (authority_event_sequence > 0),
    fencing_epoch BIGINT NOT NULL CHECK (fencing_epoch > 0),
    generation BIGINT NOT NULL CHECK (generation > 0),
    manifest_sha256 VARCHAR(64) NOT NULL CHECK (manifest_sha256 ~ '^[0-9a-f]{64}$'),
    status TEXT NOT NULL CHECK (status IN ('observed','fetching','verified','materialized','published','probing','ready','serving','failed','uncertain','superseded')),
    runtime_snapshot_sha256 VARCHAR(64) CHECK (runtime_snapshot_sha256 IS NULL OR runtime_snapshot_sha256 ~ '^[0-9a-f]{64}$'),
    executable_bundle_sha256 VARCHAR(64) CHECK (executable_bundle_sha256 IS NULL OR executable_bundle_sha256 ~ '^[0-9a-f]{64}$'),
    verification_report_sha256 VARCHAR(64) CHECK (verification_report_sha256 IS NULL OR verification_report_sha256 ~ '^[0-9a-f]{64}$'),
    readiness_report_sha256 VARCHAR(64) CHECK (readiness_report_sha256 IS NULL OR readiness_report_sha256 ~ '^[0-9a-f]{64}$'),
    failure_code VARCHAR(64) CHECK (failure_code IS NULL OR failure_code ~ '^[a-z0-9_-]{1,64}$'),
    request_payload_sha256 VARCHAR(64) NOT NULL CHECK (request_payload_sha256 ~ '^[0-9a-f]{64}$'),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (authority_key, node_id, state_sequence),
    CONSTRAINT uq_kf18_node_operation UNIQUE (authority_key, node_id, operation_id),
    CONSTRAINT fk_kf18_node_event_projection FOREIGN KEY (authority_key, node_id)
        REFERENCES eghil_runtime_serving_nodes(authority_key, node_id) ON DELETE RESTRICT,
    CONSTRAINT ck_kf18_node_event_failed_code CHECK ((status = 'failed' AND failure_code IS NOT NULL) OR status <> 'failed'),
    CONSTRAINT ck_kf18_node_event_verified_evidence CHECK (status NOT IN ('verified','materialized','published','probing','ready','serving') OR (executable_bundle_sha256 IS NOT NULL AND verification_report_sha256 IS NOT NULL)),
    CONSTRAINT ck_kf18_node_event_materialized_evidence CHECK (status NOT IN ('materialized','published','probing','ready','serving') OR runtime_snapshot_sha256 IS NOT NULL),
    CONSTRAINT ck_kf18_node_event_ready_evidence CHECK (status NOT IN ('ready','serving') OR readiness_report_sha256 IS NOT NULL)
);

CREATE INDEX ix_kf18_node_events_activation
    ON eghil_runtime_serving_node_events(authority_key, activation_id, node_id, state_sequence);
CREATE INDEX ix_kf18_nodes_activation
    ON eghil_runtime_serving_nodes(authority_key, activation_id, status);

-- One current DB-clock admission lease per stable node identity. Renewal is
-- impossible while KF17 has a pending activation; KF17 commit locks the head
-- and waits for all leases belonging to the incumbent activation to expire.
CREATE TABLE eghil_runtime_serving_admission_leases (
    authority_key VARCHAR(160) NOT NULL REFERENCES eghil_runtime_activation_heads(authority_key) ON DELETE RESTRICT,
    node_id VARCHAR(128) NOT NULL,
    node_incarnation_id UUID NOT NULL,
    lease_id UUID NOT NULL,
    activation_id UUID NOT NULL,
    authority_event_sequence BIGINT NOT NULL CHECK (authority_event_sequence > 0),
    fencing_epoch BIGINT NOT NULL CHECK (fencing_epoch > 0),
    generation BIGINT NOT NULL CHECK (generation > 0),
    manifest_sha256 VARCHAR(64) NOT NULL CHECK (manifest_sha256 ~ '^[0-9a-f]{64}$'),
    lease_expires_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (authority_key, node_id),
    CONSTRAINT uq_kf18_admission_lease UNIQUE (authority_key, lease_id),
    CONSTRAINT fk_kf18_admission_node FOREIGN KEY (authority_key, node_id)
        REFERENCES eghil_runtime_serving_nodes(authority_key, node_id) ON DELETE RESTRICT
);
CREATE INDEX ix_kf18_admission_expiry
    ON eghil_runtime_serving_admission_leases(authority_key, lease_expires_at);
CREATE INDEX ix_kf18_admission_activation_expiry
    ON eghil_runtime_serving_admission_leases(authority_key, activation_id, lease_expires_at);

ALTER TABLE eghil_runtime_serving_nodes ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_serving_nodes FORCE ROW LEVEL SECURITY;
CREATE POLICY kf18_serving_nodes_platform_only ON eghil_runtime_serving_nodes FOR ALL
    USING (current_user = 'eghil_platform') WITH CHECK (current_user = 'eghil_platform');
ALTER TABLE eghil_runtime_serving_node_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_serving_node_events FORCE ROW LEVEL SECURITY;
CREATE POLICY kf18_serving_node_events_platform_only ON eghil_runtime_serving_node_events FOR ALL
    USING (current_user = 'eghil_platform') WITH CHECK (current_user = 'eghil_platform');
ALTER TABLE eghil_runtime_serving_admission_leases ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_runtime_serving_admission_leases FORCE ROW LEVEL SECURITY;
CREATE POLICY kf18_admission_leases_platform_only ON eghil_runtime_serving_admission_leases FOR ALL
    USING (current_user = 'eghil_platform') WITH CHECK (current_user = 'eghil_platform');

REVOKE ALL ON eghil_runtime_serving_nodes, eghil_runtime_serving_node_events, eghil_runtime_serving_admission_leases FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE ON eghil_runtime_serving_nodes TO eghil_platform;
GRANT SELECT, INSERT ON eghil_runtime_serving_node_events TO eghil_platform;
GRANT SELECT, INSERT, UPDATE ON eghil_runtime_serving_admission_leases TO eghil_platform;

CREATE TRIGGER trg_kf18_serving_node_events_immutable
    BEFORE UPDATE OR DELETE ON eghil_runtime_serving_node_events
    FOR EACH ROW EXECUTE FUNCTION kf17_reject_runtime_activation_event_mutation();
