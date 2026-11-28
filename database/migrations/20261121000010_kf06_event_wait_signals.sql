-- KF06 CONT-05-03-02-02: durable one-shot event waits and authenticated signal inbox.
-- The instance row is the serialization point for register/signal/timeout/cancel races.
CREATE TABLE platform_workflow_event_waits (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    run_generation bigint NOT NULL CHECK (run_generation > 0),
    wait_id uuid NOT NULL,
    event_type varchar(128) NOT NULL,
    correlation_key varchar(256) COLLATE "C" NOT NULL,
    timeout_after_ms bigint NOT NULL CHECK (timeout_after_ms BETWEEN 1 AND 2592000000),
    expires_at timestamptz NOT NULL,
    timeout_timer_id uuid NULL,
    status varchar(24) NOT NULL CHECK (status IN ('waiting','matched','matched_suspended','timed_out','cancelled')),
    registered_by_lease_id uuid NOT NULL,
    registered_by_owner_id varchar(128) NOT NULL,
    registered_by_fence_generation bigint NOT NULL CHECK (registered_by_fence_generation > 0),
    signal_id uuid NULL,
    signal_payload_digest char(64) NULL,
    matched_at timestamptz NULL,
    record_payload jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, wait_id),
    UNIQUE (scope_kind, tenant_scope_id, timeout_timer_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL))),
    CHECK (length(event_type) BETWEEN 1 AND 128),
    CHECK (length(correlation_key) BETWEEN 1 AND 256),
    CHECK (
        (status='waiting' AND timeout_timer_id IS NOT NULL AND signal_id IS NULL AND signal_payload_digest IS NULL AND matched_at IS NULL)
        OR (status IN ('matched','matched_suspended') AND signal_id IS NOT NULL AND signal_payload_digest IS NOT NULL AND signal_payload_digest ~ '^[0-9a-f]{64}$' AND matched_at IS NOT NULL)
        OR (status IN ('timed_out','cancelled') AND signal_id IS NULL AND signal_payload_digest IS NULL AND matched_at IS NULL)
    )
);
CREATE UNIQUE INDEX uq_kf06_active_event_wait_instance
    ON platform_workflow_event_waits(scope_kind,tenant_scope_id,instance_id)
    WHERE status='waiting';
CREATE INDEX ix_kf06_event_wait_timeout
    ON platform_workflow_event_waits(scope_kind,tenant_scope_id,expires_at,instance_id)
    WHERE status='waiting';

CREATE TABLE platform_workflow_signals (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    signal_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    run_generation bigint NOT NULL CHECK (run_generation > 0),
    event_type varchar(128) NOT NULL,
    correlation_key varchar(256) COLLATE "C" NOT NULL,
    producer_id uuid NOT NULL,
    payload_digest char(64) NOT NULL CHECK (payload_digest ~ '^[0-9a-f]{64}$'),
    payload jsonb NOT NULL,
    retention_ms bigint NOT NULL CHECK (retention_ms BETWEEN 1 AND 2592000000),
    status varchar(16) NOT NULL CHECK (status IN ('pending','matched','expired')),
    matched_wait_id uuid NULL,
    received_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL,
    matched_at timestamptz NULL,
    record_payload jsonb NOT NULL,
    PRIMARY KEY (scope_kind, tenant_scope_id, signal_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    FOREIGN KEY (scope_kind, tenant_scope_id, matched_wait_id)
        REFERENCES platform_workflow_event_waits(scope_kind, tenant_scope_id, wait_id) ON DELETE CASCADE,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL))),
    CHECK (length(event_type) BETWEEN 1 AND 128),
    CHECK (length(correlation_key) BETWEEN 1 AND 256),
    CHECK (
        (status IN ('pending','expired') AND matched_wait_id IS NULL AND matched_at IS NULL)
        OR (status='matched' AND matched_wait_id IS NOT NULL AND matched_at IS NOT NULL)
    )
);
CREATE INDEX ix_kf06_pending_workflow_signals
    ON platform_workflow_signals(scope_kind,tenant_scope_id,instance_id,run_generation,event_type,correlation_key,received_at,signal_id)
    WHERE status='pending';
CREATE INDEX ix_kf06_signal_expiry
    ON platform_workflow_signals(scope_kind,tenant_scope_id,expires_at,signal_id)
    WHERE status='pending';

ALTER TABLE platform_workflow_event_waits ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_event_waits ON platform_workflow_event_waits
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
ALTER TABLE platform_workflow_signals ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_signals ON platform_workflow_signals
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');


-- Runtime adapters must have DML privileges; RLS still constrains tenant rows.
-- No DELETE is granted: retention/cleanup is performed by a separately privileged operator.
GRANT SELECT, INSERT, UPDATE ON TABLE platform_workflow_event_waits, platform_workflow_signals
    TO kelson_platform, kelson_tenant;
